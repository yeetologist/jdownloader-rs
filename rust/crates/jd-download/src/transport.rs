use bytes::Bytes;
use http::{
    HeaderMap, HeaderValue, Response,
    header::{ACCEPT_ENCODING, COOKIE, IF_RANGE, RANGE},
};
use reqwest::{Url, redirect, retry};
use std::{
    io::{self, Cursor, ErrorKind, Read},
    sync::mpsc::{Receiver, SyncSender, sync_channel},
    thread,
    time::Duration,
};
use tokio::{runtime, sync::oneshot};

#[derive(Clone)]
pub struct Client(reqwest::Client);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Timeouts {
    pub connect: Duration,
    pub stall: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(10),
            stall: Duration::from_secs(30),
        }
    }
}

type Chunk = io::Result<Option<Bytes>>;

struct Body {
    chunks: Receiver<Chunk>,
    current: Cursor<Bytes>,
    finished: bool,
    _cancel: oneshot::Sender<()>,
}

impl Read for Body {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while !self.finished && !buf.is_empty() {
            let n = self.current.read(buf)?;
            if n != 0 {
                return Ok(n);
            }
            match self.chunks.recv().map_err(worker_error)?? {
                Some(bytes) => self.current = Cursor::new(bytes),
                None => self.finished = true,
            }
        }
        Ok(0)
    }
}

fn worker_error(_: std::sync::mpsc::RecvError) -> io::Error {
    io::Error::new(ErrorKind::BrokenPipe, "HTTP worker stopped")
}

fn redacted(error: &reqwest::Error) -> io::Error {
    if error.is_timeout() {
        io::Error::new(ErrorKind::TimedOut, "HTTP timeout")
    } else if error.is_body() || error.is_decode() {
        io::Error::new(ErrorKind::UnexpectedEof, "HTTP body failed")
    } else {
        io::Error::other("HTTP request failed")
    }
}

fn checked_url(input: &str) -> io::Result<Url> {
    let invalid = || io::Error::new(ErrorKind::InvalidInput, "invalid HTTP URL");
    let (_, rest) = input.split_once("://").ok_or_else(invalid)?;
    let authority = rest.split(['/', '?', '#']).next().ok_or_else(invalid)?;
    if authority.is_empty()
        || authority.contains('@')
        || input.contains('\\')
        || input.chars().any(|c| c.is_ascii_control() || c == ' ')
    {
        return Err(invalid());
    }
    let url = Url::parse(input).map_err(|_| invalid())?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(invalid());
    }
    Ok(url)
}

impl Client {
    pub fn new() -> io::Result<Self> {
        Self::with_timeouts(Timeouts::default())
    }

    pub fn with_timeouts(timeouts: Timeouts) -> io::Result<Self> {
        if timeouts.connect.is_zero() || timeouts.stall.is_zero() {
            return Err(io::Error::new(ErrorKind::InvalidInput, "zero HTTP timeout"));
        }
        reqwest::Client::builder()
            .use_rustls_tls()
            .no_proxy()
            .redirect(redirect::Policy::none())
            .retry(retry::never())
            .pool_max_idle_per_host(0)
            .no_gzip()
            .no_deflate()
            .no_brotli()
            .no_zstd()
            .connect_timeout(timeouts.connect)
            .read_timeout(timeouts.stall)
            .build()
            .map(Self)
            .map_err(|e| redacted(&e))
    }

    pub fn get(
        &self,
        url: &str,
        headers: &HeaderMap,
    ) -> io::Result<Response<Box<dyn Read + Send>>> {
        self.get_scoped(url, headers, None)
    }

    pub(crate) fn get_scoped(
        &self,
        url: &str,
        headers: &HeaderMap,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response<Box<dyn Read + Send>>> {
        for (name, value) in headers {
            if !(matches!(*name, RANGE | IF_RANGE)
                || (name == ACCEPT_ENCODING && value.as_bytes().eq_ignore_ascii_case(b"identity")))
                || headers.get_all(name).iter().count() != 1
            {
                return Err(io::Error::new(
                    ErrorKind::InvalidInput,
                    "unsupported GET header",
                ));
            }
        }
        let mut request = self
            .0
            .get(checked_url(url)?)
            .header(ACCEPT_ENCODING, "identity")
            .headers(headers.clone());
        if let Some(mut value) = cookie {
            value.set_sensitive(true);
            request = request.header(COOKIE, value);
        }
        Self::send(request)
    }

    pub(crate) fn gofile_account(&self) -> io::Result<crate::probe::Response> {
        Self::send(
            self.0
                .post("https://api.gofile.io/accounts")
                .header(http::header::USER_AGENT, crate::gofile::UA)
                .header(http::header::CONTENT_TYPE, "application/json")
                .body("{}"),
        )
    }

    pub(crate) fn gofile_contents(
        &self,
        code: &str,
        token: &str,
        website: &str,
    ) -> io::Result<crate::probe::Response> {
        Self::send(
            self.0
                .get(format!(
                    "https://api.gofile.io/contents/{code}?contentId={code}"
                ))
                .header(http::header::USER_AGENT, crate::gofile::UA)
                .bearer_auth(token)
                .header("X-Website-Token", website)
                .header(http::header::ORIGIN, "https://gofile.io")
                .header(http::header::REFERER, "https://gofile.io/"),
        )
    }

    pub(crate) fn bunkr_metadata(&self, id: u64) -> io::Result<crate::probe::Response> {
        Self::send(
            self.0
                .post("https://dl.bunkr.cr/api/_001_v2")
                .header(http::header::CONTENT_TYPE, "application/json")
                .body(serde_json::json!({"id":id.to_string()}).to_string()),
        )
    }

    fn send(request: reqwest::RequestBuilder) -> io::Result<crate::probe::Response> {
        let (head, response) = sync_channel(1);
        let (sender, chunks) = sync_channel(1);
        let (cancel, dropped) = oneshot::channel();
        thread::Builder::new()
            .name("jd-http".into())
            .spawn(move || {
                let runtime = match runtime::Builder::new_current_thread().enable_all().build() {
                    Ok(runtime) => runtime,
                    Err(e) => {
                        let _ = head.send(Err(e));
                        return;
                    }
                };
                runtime.block_on(async {
                    tokio::select! {
                        _ = dropped => (),
                        () = stream(request, head, sender) => (),
                    }
                });
                runtime.shutdown_background();
            })?;
        let head = response.recv().map_err(worker_error)??;
        Ok(head.map(|()| {
            Box::new(Body {
                chunks,
                current: Cursor::default(),
                finished: false,
                _cancel: cancel,
            }) as Box<dyn Read + Send>
        }))
    }
}

async fn stream(
    request: reqwest::RequestBuilder,
    head: SyncSender<io::Result<Response<()>>>,
    chunks: SyncSender<Chunk>,
) {
    let mut response = match request.send().await {
        Ok(response) => response,
        Err(e) => {
            let _ = head.send(Err(redacted(&e)));
            return;
        }
    };
    let mut metadata = Response::new(());
    *metadata.status_mut() = response.status();
    *metadata.version_mut() = response.version();
    *metadata.headers_mut() = std::mem::take(response.headers_mut());
    if head.send(Ok(metadata)).is_err() {
        return;
    }
    loop {
        let chunk = response.chunk().await.map_err(|e| redacted(&e));
        let done = !matches!(chunk, Ok(Some(_)));
        if chunks.send(chunk).is_err() || done {
            return;
        }
    }
}
