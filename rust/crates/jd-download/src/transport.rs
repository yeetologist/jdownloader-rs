use bytes::Bytes;
use http::{
    HeaderMap, HeaderValue, Response,
    header::{ACCEPT_ENCODING, COOKIE, IF_RANGE, RANGE},
};
use reqwest::{Url, redirect, retry};
use std::{
    io::{self, Cursor, ErrorKind, Read},
    sync::{
        Arc, Mutex, PoisonError,
        mpsc::{SyncSender, sync_channel},
    },
    thread,
    time::Duration,
};
use tokio::{runtime, sync::oneshot};

#[derive(Clone)]
pub struct Client(Pool);

pub const IDLE_PER_HOST: usize = 8;
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Clone)]
struct Pool {
    http: reqwest::Client,
    worker: Arc<Mutex<Option<Worker>>>,
}

#[derive(Clone)]
struct Worker {
    handle: runtime::Handle,
    _stop: Arc<oneshot::Sender<()>>,
}

impl Worker {
    fn start() -> io::Result<Self> {
        let (ready, handle) = sync_channel(1);
        let (stop, stopped) = oneshot::channel::<()>();
        thread::Builder::new()
            .name("jd-http-pool".into())
            .spawn(move || {
                let runtime = match runtime::Builder::new_current_thread().enable_all().build() {
                    Ok(runtime) => runtime,
                    Err(e) => {
                        let _ = ready.send(Err(e));
                        return;
                    }
                };
                if ready.send(Ok(runtime.handle().clone())).is_ok() {
                    let _ = runtime.block_on(stopped);
                }
                runtime.shutdown_background();
            })?;
        Ok(Self {
            handle: handle.recv().map_err(worker_error)??,
            _stop: Arc::new(stop),
        })
    }
}

impl Pool {
    fn worker(&self) -> io::Result<Worker> {
        let mut slot = self.worker.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(worker) = slot.as_ref() {
            return Ok(worker.clone());
        }
        let worker = Worker::start()?;
        *slot = Some(worker.clone());
        Ok(worker)
    }
}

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
    chunks: async_channel::Receiver<Chunk>,
    current: Cursor<Bytes>,
    finished: bool,
    _cancel: oneshot::Sender<()>,
    _worker: Worker,
}

impl Read for Body {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while !self.finished && !buf.is_empty() {
            let n = self.current.read(buf)?;
            if n != 0 {
                return Ok(n);
            }
            match self
                .chunks
                .recv_blocking()
                .map_err(|_| io::Error::from(ErrorKind::BrokenPipe))??
            {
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
        let http = reqwest::Client::builder()
            .use_rustls_tls()
            .no_proxy()
            .redirect(redirect::Policy::none())
            .retry(retry::never())
            .pool_max_idle_per_host(IDLE_PER_HOST)
            .pool_idle_timeout(IDLE_TIMEOUT)
            .tcp_nodelay(true)
            .no_gzip()
            .no_deflate()
            .no_brotli()
            .no_zstd()
            .connect_timeout(timeouts.connect)
            .read_timeout(timeouts.stall)
            .build()
            .map_err(|e| redacted(&e))?;
        Ok(Self(Pool {
            http,
            worker: Arc::default(),
        }))
    }

    pub fn get(
        &self,
        url: &str,
        headers: &HeaderMap,
    ) -> io::Result<Response<Box<dyn Read + Send>>> {
        self.get_scoped(url, headers, None, None)
    }

    pub(crate) fn get_scoped(
        &self,
        url: &str,
        headers: &HeaderMap,
        cookie: Option<HeaderValue>,
        referer: Option<&str>,
    ) -> io::Result<Response<Box<dyn Read + Send>>> {
        self.get_as(url, headers, cookie, referer, None)
    }

    pub(crate) fn get_as(
        &self,
        url: &str,
        headers: &HeaderMap,
        cookie: Option<HeaderValue>,
        referer: Option<&str>,
        agent: Option<&str>,
    ) -> io::Result<Response<Box<dyn Read + Send>>> {
        for (name, value) in headers {
            if !(matches!(*name, RANGE | IF_RANGE)
                || (name == ACCEPT_ENCODING && value.as_bytes().eq_ignore_ascii_case(b"identity"))
                || (name.as_str() == "x-requested-with"
                    && value.as_bytes().eq_ignore_ascii_case(b"XMLHttpRequest")))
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
            .http
            .get(checked_url(url)?)
            .header(ACCEPT_ENCODING, "identity")
            .headers(headers.clone());
        if let Some(page) = referer {
            request = request.header(http::header::REFERER, page);
        }
        if let Some(agent) = agent {
            request = request.header(http::header::USER_AGENT, agent);
        }
        if let Some(mut value) = cookie {
            value.set_sensitive(true);
            request = request.header(COOKIE, value);
        }
        self.pooled(request)
    }

    pub(crate) fn get_with_headers(
        &self,
        url: &str,
        headers: &HeaderMap,
        cookie: Option<HeaderValue>,
        referer: Option<&str>,
        agent: Option<&str>,
    ) -> io::Result<Response<Box<dyn Read + Send>>> {
        validate_provider_headers(headers)?;
        let mut request = self
            .0
            .http
            .get(checked_url(url)?)
            .header(ACCEPT_ENCODING, "identity")
            .headers(headers.clone());
        if let Some(page) = referer {
            request = request.header(http::header::REFERER, page);
        }
        if let Some(agent) = agent {
            request = request.header(http::header::USER_AGENT, agent);
        }
        if let Some(mut value) = cookie {
            value.set_sensitive(true);
            request = request.header(COOKIE, value);
        }
        self.pooled(request)
    }

    pub(crate) fn post_with_headers(
        &self,
        url: &str,
        headers: &HeaderMap,
        body: String,
        cookie: Option<HeaderValue>,
        referer: Option<&str>,
        agent: Option<&str>,
    ) -> io::Result<crate::probe::Response> {
        validate_provider_headers(headers)?;
        let mut req = self
            .0
            .http
            .post(checked_url(url)?)
            .header(ACCEPT_ENCODING, "identity")
            .headers(headers.clone())
            .body(body);
        if let Some(page) = referer {
            req = req.header(http::header::REFERER, page);
        }
        if let Some(agent) = agent {
            req = req.header(http::header::USER_AGENT, agent);
        }
        if let Some(mut cookie) = cookie {
            cookie.set_sensitive(true);
            req = req.header(COOKIE, cookie);
        }
        self.pooled(req)
    }

    fn pooled(&self, request: reqwest::RequestBuilder) -> io::Result<crate::probe::Response> {
        let worker = self.0.worker()?;
        let (head, response) = sync_channel(1);
        let (sender, chunks) = async_channel::bounded(1);
        let (cancel, dropped) = oneshot::channel();
        worker.handle.spawn(async move {
            tokio::select! {
                _ = dropped => (),
                () = stream(request, head, sender) => (),
            }
        });
        let head = response.recv().map_err(worker_error)??;
        Ok(head.map(|()| {
            Box::new(Body {
                chunks,
                current: Cursor::default(),
                finished: false,
                _cancel: cancel,
                _worker: worker,
            }) as Box<dyn Read + Send>
        }))
    }

    pub(crate) fn gofile_account(&self) -> io::Result<crate::probe::Response> {
        self.pooled(
            self.0
                .http
                .post("https://api.gofile.io/accounts")
                .header(http::header::ORIGIN, "https://gofile.io")
                .header(http::header::REFERER, "https://gofile.io")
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
        password: Option<&str>,
    ) -> io::Result<crate::probe::Response> {
        let mut url = Url::parse("https://api.gofile.io/contents/")
            .map_err(|e| io::Error::new(ErrorKind::InvalidInput, e))?;
        url.path_segments_mut()
            .map_err(|()| io::Error::from(ErrorKind::InvalidInput))?
            .pop_if_empty()
            .push(code);
        url.query_pairs_mut().append_pair("contentId", code);
        if let Some(hash) = password {
            url.query_pairs_mut().append_pair("password", hash);
        }
        self.pooled(
            self.0
                .http
                .get(url)
                .header(http::header::USER_AGENT, crate::gofile::UA)
                .bearer_auth(token)
                .header("X-Website-Token", website)
                .header(http::header::ORIGIN, "https://gofile.io")
                .header(http::header::REFERER, "https://gofile.io/"),
        )
    }

    pub(crate) fn bunkr_metadata(&self, id: u64) -> io::Result<crate::probe::Response> {
        self.pooled(
            self.0
                .http
                .post("https://dl.bunkr.cr/api/_001_v2")
                .header(http::header::CONTENT_TYPE, "application/json")
                .body(serde_json::json!({"id":id.to_string()}).to_string()),
        )
    }

    pub(crate) fn post_form(
        &self,
        url: &str,
        body: String,
        cookie: Option<HeaderValue>,
    ) -> io::Result<crate::probe::Response> {
        self.post_form_as(url, body, cookie, None)
    }

    pub(crate) fn post_form_as(
        &self,
        url: &str,
        body: String,
        cookie: Option<HeaderValue>,
        agent: Option<&str>,
    ) -> io::Result<crate::probe::Response> {
        let mut req = self
            .0
            .http
            .post(checked_url(url)?)
            .header(
                http::header::CONTENT_TYPE,
                "application/x-www-form-urlencoded",
            )
            .body(body);
        if let Some(agent) = agent {
            req = req.header(http::header::USER_AGENT, agent);
        }
        if let Some(mut cookie) = cookie {
            cookie.set_sensitive(true);
            req = req.header(http::header::COOKIE, cookie);
        }
        self.pooled(req)
    }

    pub(crate) fn post_json(
        &self,
        url: &str,
        body: String,
        cookie: Option<HeaderValue>,
    ) -> io::Result<crate::probe::Response> {
        self.post_json_as(url, body, cookie, None, None)
    }

    pub(crate) fn post_json_as(
        &self,
        url: &str,
        body: String,
        cookie: Option<HeaderValue>,
        referer: Option<&str>,
        accept: Option<&str>,
    ) -> io::Result<crate::probe::Response> {
        let mut req = self
            .0
            .http
            .post(checked_url(url)?)
            .header(http::header::CONTENT_TYPE, "application/json")
            .body(body);
        if let Some(accept) = accept {
            req = req.header(http::header::ACCEPT, accept);
        }
        if let Some(referer) = referer {
            req = req.header(http::header::REFERER, referer);
        }
        if let Some(mut cookie) = cookie {
            cookie.set_sensitive(true);
            req = req.header(http::header::COOKIE, cookie);
        }
        self.pooled(req)
    }

    pub(crate) fn get_xhr(
        &self,
        url: &str,
        cookie: Option<HeaderValue>,
        accept: Option<&str>,
    ) -> io::Result<crate::probe::Response> {
        let mut req = self
            .0
            .http
            .get(checked_url(url)?)
            .header(ACCEPT_ENCODING, "identity")
            .header("X-Requested-With", "XMLHttpRequest");
        if let Some(accept) = accept {
            req = req.header(http::header::ACCEPT, accept);
        }
        if let Some(mut cookie) = cookie {
            cookie.set_sensitive(true);
            req = req.header(http::header::COOKIE, cookie);
        }
        self.pooled(req)
    }
}

async fn stream(
    request: reqwest::RequestBuilder,
    head: SyncSender<io::Result<Response<()>>>,
    chunks: async_channel::Sender<Chunk>,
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
        if chunks.send(chunk).await.is_err() || done {
            return;
        }
    }
}

fn validate_provider_headers(headers: &HeaderMap) -> io::Result<()> {
    for (name, value) in headers {
        let allowed = matches!(
            *name,
            RANGE
                | IF_RANGE
                | http::header::ACCEPT
                | http::header::ACCEPT_LANGUAGE
                | http::header::ORIGIN
                | http::header::CONTENT_TYPE
        ) || (name == ACCEPT_ENCODING
            && value.as_bytes().eq_ignore_ascii_case(b"identity"))
            || name.as_str().eq_ignore_ascii_case("x-requested-with")
            || name.as_str().eq_ignore_ascii_case("x-drive-first-party")
            || name
                .as_str()
                .eq_ignore_ascii_case("x-goog-drive-resource-keys")
            || name.as_str().eq_ignore_ascii_case("x-page-token")
            || name.as_str().eq_ignore_ascii_case("x-test-host");
        if !allowed || headers.get_all(name).iter().count() != 1 {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "unsupported provider header",
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        thread,
    };

    fn headers_seen(
        send: impl FnOnce(&Client, &str) -> io::Result<Response<Box<dyn Read + Send>>>,
    ) -> io::Result<String> {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
        let url = format!("http://{}/media.bin", listener.local_addr()?);
        let server = thread::spawn(move || -> io::Result<String> {
            let (socket, _) = listener.accept()?;
            let mut reader = BufReader::new(socket);
            let mut request = String::new();
            while !request.ends_with("\r\n\r\n") {
                if reader.read_line(&mut request)? == 0 {
                    break;
                }
            }
            reader
                .into_inner()
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")?;
            Ok(request.to_ascii_lowercase())
        });
        drop(send(&Client::new()?, &url)?);
        server.join().map_err(|_| io::Error::other("server"))?
    }

    #[test]
    fn provider_agent_and_referer_are_sent_only_when_requested() -> io::Result<()> {
        let plain = headers_seen(|c, u| c.get(u, &HeaderMap::new()))?;
        assert!(!plain.contains("jdownloader<->gofile"));
        assert!(!plain.contains("referer:"));
        let scoped = headers_seen(|c, u| {
            c.get_as(
                u,
                &HeaderMap::new(),
                None,
                Some("https://gofile.io/"),
                Some(crate::gofile::UA),
            )
        })?;
        assert!(
            scoped.contains("user-agent: jdownloader<->gofile\r\n"),
            "{scoped}"
        );
        assert!(
            scoped.contains("referer: https://gofile.io/\r\n"),
            "{scoped}"
        );
        Ok(())
    }
}
