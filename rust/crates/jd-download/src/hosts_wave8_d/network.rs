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
        self.0.get(url, headers, cookie)
    }
    fn post(
        &self,
        url: &Url,
        headers: &HeaderMap,
        body: String,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        if !matches!(url.host_str(), Some("www.boxca.com" | "boxca.com"))
            || url.path() != "/create_dw_link/"
            || url.query().is_some()
        {
            return Err(io::Error::other(Error::InvalidUrl));
        }
        validate("boxca.com", url).map_err(io::Error::other)?;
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
                        .block_on(request(target, body, headers, cookie))
                })?
                .join()
                .map_err(|_| io::Error::other(Error::Network))?
        })
    }
}
async fn request(
    url: Url,
    body: String,
    headers: &HeaderMap,
    cookie: Option<HeaderValue>,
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
    let mut req = client
        .post(url)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(body)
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
