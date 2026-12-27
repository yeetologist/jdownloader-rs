use super::{Error, LOOPBACK_VAR, List, Result, Url, decode, first, param, rx, unescape};
use std::time::Duration;

pub(super) fn list(share: &Url, out: &mut List<'_>) -> Result<()> {
    let path = param(share, "path").unwrap_or_else(|| "/".to_owned());
    let mut api = share
        .join("/public.php/webdav")
        .map_err(|_| Error::InvalidUrl)?;
    api.path_segments_mut()
        .map_err(|()| Error::InvalidUrl)?
        .extend(path.split('/').filter(|part| !part.is_empty()))
        .push("");
    if let Some(port) = std::env::var(LOOPBACK_VAR)
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|p| *p != 0)
    {
        api.set_host(Some("127.0.0.1"))
            .map_err(|_| Error::InvalidUrl)?;
        api.set_scheme("http").map_err(|()| Error::InvalidUrl)?;
        api.set_port(Some(port)).map_err(|()| Error::InvalidUrl)?;
    }
    let token = share.path().strip_prefix("/s/").ok_or(Error::InvalidUrl)?;
    let password = out.options.password.as_deref().unwrap_or_default();
    let body = std::thread::scope(|scope| {
        scope
            .spawn(|| {
                tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|_| Error::Io)?
                    .block_on(request(api, token, password))
            })
            .join()
            .map_err(|_| Error::Io)?
    })?;
    parse_listing(share, &path, &body, out)
}
async fn request(api: Url, token: &str, password: &str) -> Result<String> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|_| Error::Network)?;
    let method = http::Method::from_bytes(b"PROPFIND").map_err(|_| Error::Protocol)?;
    let mut response=client.request(method,api).basic_auth(token,Some(password)).header("Depth","1").header("Content-Type","application/xml")
 .body(r#"<d:propfind xmlns:d="DAV:"><d:prop><d:resourcetype/><d:getcontentlength/></d:prop></d:propfind>"#)
 .send().await.map_err(|_|Error::Network)?;
    match response.status().as_u16() {
        207 => (),
        401 | 403 => return Err(Error::PasswordRequired),
        404 | 410 => return Err(Error::NotFound),
        429 => return Err(Error::RateLimited(None)),
        _ => return Err(Error::Protocol),
    }
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Error::Network)? {
        if data.len() + chunk.len() > 4 << 20 {
            return Err(Error::Protocol);
        }
        data.extend_from_slice(&chunk);
    }
    String::from_utf8(data).map_err(|_| Error::Protocol)
}
pub(super) fn parse_listing(share: &Url, path: &str, body: &str, out: &mut List<'_>) -> Result<()> {
    let dir = path.trim_end_matches('/');
    out.title = dir
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .or_else(|| share.path().rsplit('/').next())
        .map(str::to_owned);
    for item in rx!(r"<(?:\w+:)?response\b[^>]*>(.*?)</(?:\w+:)?response>").captures_iter(body) {
        if !out.more() {
            break;
        }
        let row = &item[1];
        let href = first(rx!(r"<(?:\w+:)?href>([^<]+)"), row).ok_or(Error::Protocol)?;
        let decoded = unescape(&decode(href));
        let Some((_, child)) = decoded.split_once("/public.php/webdav/") else {
            continue;
        };
        let child = child.trim_end_matches('/');
        let Some(name) = child
            .strip_prefix(dir.trim_start_matches('/'))
            .and_then(|s| {
                if dir.is_empty() {
                    Some(s)
                } else {
                    s.strip_prefix('/')
                }
            })
        else {
            continue;
        };
        if name.is_empty() || name.contains(['/', '\\']) || matches!(name, "." | "..") {
            continue;
        }
        let mut link = share.clone();
        link.set_query(None);
        if rx!(r"<(?:\w+:)?collection\b").is_match(row) {
            link.query_pairs_mut()
                .append_pair("path", &format!("/{child}"));
        } else {
            link.path_segments_mut()
                .map_err(|()| Error::Protocol)?
                .push("download");
            link.query_pairs_mut()
                .append_pair("path", path)
                .append_pair("files", name);
        }
        let size =
            first(rx!(r"<(?:\w+:)?getcontentlength>(\d+)"), row).and_then(|s| s.parse().ok());
        out.add(link, Some(name.to_owned()), size, Some(dir.to_owned()));
    }
    Ok(())
}
