use super::{
    Error, File, HeaderMap, Link, Method, Url, Value, Web, first, headers, hostweb, json,
    json_page, number, parse_url, rx, status, string,
};

const BOX_FIELDS: &str = "permissions,shared_link,sha1,file_version,name,size,extension,representations,watermark_info,authenticated_download_url,is_download_available";

fn json_request(
    session: &Web<'_>,
    url: &Url,
    h: &HeaderMap,
    body: Option<Value>,
) -> Result<Value, Error> {
    session.check()?;
    let cookie = session.cookies().header_for(url);
    let resp = match body {
        Some(data) => session.api.post(url, h, data.to_string(), cookie),
        None => session.api.get(url, h, cookie),
    }
    .map_err(|_| Error::Request)?;
    if let Some(wait) = crate::retry::response_delay(&resp) {
        return Err(Error::RateLimited(wait));
    }
    let code = resp.status().as_u16();
    let text = hostweb::read_text(resp)?;
    if code == 403 {
        if text.contains("invalid_transfer_password") {
            return Err(Error::Password);
        }
        if text.contains("No download access") || url.host_str() == Some("api.box.com") {
            return Err(Error::Account);
        }
    }
    status(code, &text)?;
    serde_json::from_str(&text).map_err(|_| Error::Invalid)
}
fn box_page(session: &mut Web<'_>, url: &Url) -> Result<String, Error> {
    let page = session.page_with_headers(
        Method::Get,
        url,
        &headers(&[("accept-language", "en-gb, en;q=0.8")])?,
    )?;
    let body = page.body;
    if body.contains("Box | 404 Page Not Found") || body.contains("error_message_not_found") {
        return Err(Error::Missing);
    }
    if body.contains("passwordRequired") || body.contains("incorrectPassword") {
        return Err(Error::Password);
    }
    status(page.status, &body)?;
    Ok(body)
}
pub(super) fn box_file(session: &mut Web<'_>, link: &Link, file: &mut File) -> Result<(), Error> {
    let page = &link.url;
    let root = parse_url(page.as_str().split_once("/file/").ok_or(Error::Invalid)?.0)?;
    let share = root.path().trim_start_matches("/s/");
    let body = box_page(session, &root)?;
    let token = first(rx!(r#"Box\.config\.requestToken\s*=\s*'([^']+)'"#), &body)
        .or_else(|| first(rx!(r#""requestToken"\s*:\s*"([^"]+)""#), &body))
        .ok_or(Error::Invalid)?;
    box_page(session, page)?;
    file.referer = Some(page.clone());
    let id = &link.key;
    let h = headers(&[
        ("accept-language", "en-gb, en;q=0.8"),
        ("referer", page.as_str()),
        ("content-type", "application/json"),
        ("request-token", token),
        ("x-request-token", token),
        ("x-box-enduser-api", &format!("sharedName={share}")),
        ("x-box-client-name", "box_preview_client"),
        ("x-box-client-version", "development"),
        ("origin", &page.origin().ascii_serialization()),
    ])?;
    let endpoint = page
        .join("/app-api/enduserapp/elements/tokens")
        .map_err(|_| Error::Invalid)?;
    let key = format!("file_{id}");
    let tokens = json_request(session, &endpoint, &h, Some(json!({"fileIDs":[key]})))?;
    let read = string(&tokens[&key]["read"])?;
    let shared = format!("https://app.box.com/s/{share}");
    let mut h = headers(&[
        ("referer", page.as_str()),
        ("accept-language", "en-gb, en;q=0.8"),
        ("authorization", &format!("Bearer {read}")),
        ("boxapi", &format!("shared_link={shared}")),
        ("x-box-client-name", "ContentPreview"),
        ("origin", "https://app.box.com"),
    ])?;
    let base = format!("https://api.box.com/2.0/files/{id}?fields=");
    let data = json_request(
        session,
        &parse_url(&format!("{base}{BOX_FIELDS}"))?,
        &h,
        None,
    )?;
    file.metadata(data["name"].as_str(), number(&data["size"]));
    if data["permissions"]["can_download"] == true {
        h.insert(
            "x-box-client-name",
            http::HeaderValue::from_static("box-content-preview"),
        );
        h.insert(
            "x-box-client-version",
            http::HeaderValue::from_static("1.54.0"),
        );
        let result = json_request(
            session,
            &parse_url(&format!("{base}download_url"))?,
            &h,
            None,
        )?;
        file.target(page, string(&result["download_url"])?)
    } else {
        box_preview(file, link, &data, read, &shared)
    }
}
fn box_preview(
    file: &mut File,
    link: &Link,
    data: &Value,
    read: &str,
    shared: &str,
) -> Result<(), Error> {
    let entries = data["representations"]["entries"]
        .as_array()
        .ok_or(Error::Account)?;
    let ext = entries
        .iter()
        .find_map(|entry| match entry["representation"].as_str() {
            Some("dash") => Some("mp4"),
            Some("pdf") => Some("pdf"),
            _ => None,
        })
        .ok_or(Error::Account)?;
    let version = string(&data["file_version"]["id"])?;
    if !version.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::Invalid);
    }
    let mut url = parse_url(&format!(
        "https://public.boxcloud.com/api/2.0/internal_files/{}/versions/{version}/representations/{ext}/content/",
        link.key
    ))?;
    url.query_pairs_mut()
        .append_pair("access_token", read)
        .append_pair("shared_link", shared);
    file.direct = url;
    file.preview = true;
    file.info.size = None;
    if let Some(name) = file.name() {
        file.info.name = Some(format!(
            "{}.{ext}",
            name.rsplit_once('.').map_or(name, |p| p.0)
        ));
    }
    Ok(())
}
pub(super) fn ice(
    session: &mut Web<'_>,
    link: &Link,
    file: &mut File,
    download: bool,
) -> Result<(), Error> {
    let mut id = link.key.clone();
    if link.url.path().starts_with("/0/") {
        let page = session.page(Method::Get, &link.url)?;
        status(page.status, &page.body)?;
        if page.body.contains("downloadFolderZip(") || page.body.contains(">Folder<") {
            return Err(Error::Unsupported);
        }
        first(rx!(r"previewItem\('([a-z0-9_-]+)'"), &page.body)
            .ok_or(Error::Invalid)?
            .clone_into(&mut id);
        file.metadata(
            first(
                rx!(r#"Filename\s*</p>\s*<p\s+class="value">\s*([^<]+)"#),
                &page.body,
            ),
            first(
                rx!(r#"Size\s*</p>\s*<p\s+class="value">\s*([^<]+)"#),
                &page.body,
            )
            .and_then(|s| super::size(s, None)),
        );
        if !download {
            return Ok(());
        }
    }
    let endpoint = parse_url(&format!(
        "https://apis.icedrive.net/v3/webapp/download-multi&items=file-{id}&public=1"
    ))?;
    let data = json_page(&session.page_with_headers(
        Method::Get,
        &endpoint,
        &headers(&[("x-requested-with", "XMLHttpRequest")])?,
    )?)?;
    if data["error"] == true {
        return Err(match data["message"].as_str() {
            Some("No files found" | "Error 5050") => Error::Missing,
            _ => Error::Unavailable(300),
        });
    }
    let mirror = data["urls"].get(0).ok_or(Error::Unavailable(300))?;
    file.metadata(mirror["filename"].as_str(), number(&mirror["filesize"]));
    file.target(&endpoint, string(&mirror["url"])?)
}
fn cloud_result(data: Value) -> Result<Value, Error> {
    match number(&data["result"]) {
        Some(0) => Ok(data),
        Some(1125 | 2258) => Err(Error::Password),
        Some(2009 | 7002 | 7003) => Err(Error::Missing),
        Some(1029 | 2000 | 2003 | 2008 | 2012) => Err(Error::Account),
        Some(7005 | 7014) => Err(Error::Premium),
        Some(5002) => Err(Error::Unavailable(300)),
        _ => Err(Error::Invalid),
    }
}
pub(super) fn cloud(session: &mut Web<'_>, link: &Link, file: &mut File) -> Result<(), Error> {
    let region = if rx!(r"e[0-9]*\.pcloud\.").is_match(link.url.host_str().ok_or(Error::Invalid)?) {
        "eapi"
    } else {
        "api"
    };
    let code = &link.key;
    let base = format!("https://{region}.pcloud.com");
    let endpoint = parse_url(&format!("{base}/showpublink?code={code}"))?;
    let h = headers(&[
        ("accept", "application/json, text/javascript, */*; q=0.01"),
        ("x-requested-with", "XMLHttpRequest"),
        ("accept-language", "en-us;q=0.7,en;q=0.3"),
    ])?;
    let data = cloud_result(json_request(session, &endpoint, &h, None)?)?;
    let item = &data["metadata"];
    if item["isfolder"] == true {
        return Err(Error::Unsupported);
    }
    let id = number(&item["fileid"]).ok_or(Error::Invalid)?;
    file.id = format!("pcloud://{code}_{id}");
    file.metadata(item["name"].as_str(), number(&item["size"]));
    let endpoint = parse_url(&format!(
        "{base}/getpublinkdownload?code={code}&forcedownload=1&fileid={id}"
    ))?;
    let data = cloud_result(json_page(&session.page(Method::Get, &endpoint)?)?)?;
    let host = string(&data["hosts"][0])?;
    let path = string(&data["path"])?;
    if !path.starts_with('/') || !rx!(r"^[a-z0-9.-]+$").is_match(host) {
        return Err(Error::Invalid);
    }
    file.target(&endpoint, &format!("https://{host}{path}"))
}
pub(super) fn transfer(session: &mut Web<'_>, link: &Link, file: &mut File) -> Result<(), Error> {
    session.seed_domain("wetransfer.com", "wt_tandc", "20240117%3A1");
    session.seed_domain("wetransfer.com", "wt_lang", "en");
    let landing = session.page(Method::Get, &link.url)?;
    if landing.status == 503 {
        return Err(Error::Missing);
    }
    status(landing.status, &landing.body)?;
    let page = &landing.url;
    let parts = rx!(r"^/downloads/([a-f0-9]{46})/(?:([a-f0-9]{46})/)?([a-f0-9]{4,12})/?$")
        .captures(page.path())
        .ok_or(Error::Missing)?;
    let folder = &parts[1];
    let mut payload = json!({"security_hash":&parts[3]});
    if let Some(recipient) = parts.get(2) {
        payload["recipient_id"] = json!(recipient.as_str());
    }
    let mut h = headers(&[
        ("accept", "application/json"),
        ("content-type", "application/json"),
        ("origin", "https://wetransfer.com"),
        ("referer", page.as_str()),
        ("x-requested-with", "XMLHttpRequest"),
    ])?;
    if let Some(token) = first(
        rx!(r#"name\s*=\s*"csrf-token"\s*content\s*=\s*"([^"]+)""#),
        &landing.body,
    ) {
        h.insert("x-csrf-token", token.parse().map_err(|_| Error::Invalid)?);
    }
    let endpoint = |action: &str| {
        page.join(&format!("/api/v4/transfers/{folder}/{action}"))
            .map_err(|_| Error::Invalid)
    };
    let data = json_request(
        session,
        &endpoint("prepare-download")?,
        &h,
        Some(payload.clone()),
    )?;
    if data["password_protected"] == true {
        return Err(Error::Password);
    }
    if data["state"] != "downloadable" {
        return Err(Error::Missing);
    }
    if data["downloader_email_verification"] == "tracking" {
        return Err(Error::Account);
    }
    let [item] = data["items"].as_array().ok_or(Error::Invalid)?.as_slice() else {
        return Err(Error::Unsupported);
    };
    let id = string(&item["id"])?;
    file.metadata(
        string(&item["name"])?.rsplit('/').next(),
        number(&item["size"]),
    );
    file.id = format!("http://wetransferdecrypted/{folder}/{}/{id}", &parts[3]);
    payload["intent"] = json!("single_file");
    payload["file_ids"] = json!([id]);
    if let Some(user) = first(
        rx!(r#"user\s*:\s*\{\s*"key"\s*:\s*"([^"]+)""#),
        &landing.body,
    ) {
        payload["domain_user_id"] = json!(user);
    }
    h.insert(
        "origin",
        page.origin()
            .ascii_serialization()
            .parse()
            .map_err(|_| Error::Invalid)?,
    );
    let result = json_request(session, &endpoint("download")?, &h, Some(payload))?;
    if result["error"] == "invalid_transfer" {
        return Err(Error::Missing);
    }
    file.target(page, string(&result["direct_link"])?)
}
