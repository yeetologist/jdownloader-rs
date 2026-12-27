use super::{
    Api, Duration, Error, HeaderMap, HeaderValue, LOOPBACK_VAR, Net, Response, Url, header,
    hostweb, io, validate,
};

pub(super) struct Pages(pub Net);

impl Api for Pages {
    fn get(
        &self,
        url: &Url,
        headers: &HeaderMap,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        if !headers.contains_key(header::AUTHORIZATION) {
            return self.0.get(url, headers, cookie);
        }
        if !matches!(url.host_str(), Some("www.tvigle.ru" | "cloud.tvigle.ru"))
            || !super::rx!(r"^/api/video/[0-9]+/$").is_match(url.path())
        {
            return Err(io::Error::other(Error::InvalidUrl));
        }
        authorized("tvigle.ru", url, headers, cookie, None)
    }
    fn post(
        &self,
        url: &Url,
        headers: &HeaderMap,
        body: String,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        if !headers.contains_key(header::AUTHORIZATION) {
            return self.0.post(url, headers, body, cookie);
        }
        if url.host_str() != Some("www.kshared.com") || url.path() != "/v1/drive/get_download" {
            return Err(io::Error::other(Error::InvalidUrl));
        }
        authorized("kshared.com", url, headers, cookie, Some(body))
    }
}
fn authorized(
    site: &str,
    url: &Url,
    headers: &HeaderMap,
    cookie: Option<HeaderValue>,
    body: Option<String>,
) -> io::Result<Response> {
    validate(site, url).map_err(io::Error::other)?;
    let mut target = url.clone();
    if let Some(port) = std::env::var(LOOPBACK_VAR)
        .ok()
        .and_then(|n| n.parse::<u16>().ok())
        .filter(|p| *p != 0)
    {
        target = Url::parse(&format!(
            "http://127.0.0.1:{port}{}",
            &url[url::Position::BeforePath..]
        ))
        .map_err(io::Error::other)?;
    }
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .spawn_scoped(scope, move || {
                tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()?
                    .block_on(request(target, headers, cookie, body))
            })?
            .join()
            .map_err(|_| io::Error::other(Error::Network))?
    })
}
async fn request(
    url: Url,
    headers: &HeaderMap,
    cookie: Option<HeaderValue>,
    body: Option<String>,
) -> io::Result<Response> {
    let failed = |_: reqwest::Error| io::Error::other(Error::Network);
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .timeout(Duration::from_secs(30))
        .user_agent(hostweb::UA)
        .build()
        .map_err(failed)?;
    let mut req = match body {
        Some(b) => client.post(url).body(b),
        None => client.get(url),
    }
    .headers(headers.clone())
    .header(header::ACCEPT_ENCODING, "identity");
    if let Some(c) = cookie {
        req = req.header(header::COOKIE, c);
    }
    let mut r = req.send().await.map_err(failed)?;
    let mut body = Vec::new();
    while let Some(chunk) = r.chunk().await.map_err(failed)? {
        if body.len() + chunk.len() > 4 << 20 {
            return Err(io::Error::other(Error::Protocol));
        }
        body.extend_from_slice(&chunk);
    }
    let mut response = Response::new(Box::new(io::Cursor::new(body)));
    *response.status_mut() = r.status();
    *response.headers_mut() = r.headers().clone();
    Ok(response)
}
