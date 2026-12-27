use super::{Error, HeaderMap, HeaderValue, LOOPBACK_VAR, Result, Url, header};
use crate::{hostweb::UA, probe::Response, transport::Timeouts};
use std::io::Cursor;

pub(super) fn token_post(
    u: &Url,
    h: &HeaderMap,
    body: String,
    cookie: Option<HeaderValue>,
) -> Result<Response> {
    let allowed = match u.host_str() {
        Some("myspace.com" | "www.myspace.com") => {
            u.path().starts_with("/ajax/")
                && u.path().ends_with("/photosStream")
                && h.contains_key("hash")
        }
        Some("od.lk") => u.path() == "/ajax" && h.contains_key("x-ajax-csrf-token"),
        Some("oii.io" | "www.oii.io") => h.contains_key("x-csrf-token"),
        _ => false,
    };
    if !allowed
        || u.port().is_some()
        || u.scheme() != "https"
        || !u.username().is_empty()
        || u.password().is_some()
    {
        return Err(Error::Restricted);
    }
    let mut target = u.clone();
    if let Ok(port) = std::env::var(LOOPBACK_VAR) {
        let port = port.parse::<u16>().map_err(|_| Error::InvalidUrl)?;
        target.set_scheme("http").map_err(|()| Error::Protocol)?;
        target
            .set_host(Some("127.0.0.1"))
            .map_err(|_| Error::Protocol)?;
        target.set_port(Some(port)).map_err(|()| Error::Protocol)?;
    }
    let mut headers = h.clone();
    if let Some(mut value) = cookie {
        value.set_sensitive(true);
        headers.insert(header::COOKIE, value);
    }
    std::thread::Builder::new()
        .spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| Error::Io)?
                .block_on(send(target, headers, body))
        })
        .map_err(|_| Error::Io)?
        .join()
        .map_err(|_| Error::Io)?
}

async fn send(target: Url, headers: HeaderMap, body: String) -> Result<Response> {
    let timeout = Timeouts::default();
    let mut res = reqwest::Client::builder()
        .use_rustls_tls()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .user_agent(UA)
        .connect_timeout(timeout.connect)
        .read_timeout(timeout.stall)
        .build()
        .map_err(|_| Error::Network)?
        .post(target)
        .headers(headers)
        .header(header::ACCEPT_ENCODING, "identity")
        .body(body)
        .send()
        .await
        .map_err(|_| Error::Network)?;
    let mut bytes = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|_| Error::Network)? {
        if bytes.len() + chunk.len() > 4 << 20 {
            return Err(Error::Protocol);
        }
        bytes.extend_from_slice(&chunk);
    }
    let mut out = Response::new(Box::new(Cursor::new(bytes)));
    *out.status_mut() = res.status();
    *out.headers_mut() = std::mem::take(res.headers_mut());
    Ok(out)
}
