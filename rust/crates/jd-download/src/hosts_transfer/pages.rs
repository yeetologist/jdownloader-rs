use super::{
    Error, HeaderMap, HeaderValue, Item, Link, Method, Page, Url, Web, check_media, decode, first,
    rest, rx, size, url_name, validate,
};

pub(super) fn read(
    link: &Link,
    web: &mut Web<'_>,
    download: bool,
    token: Option<&str>,
) -> Result<Item, Error> {
    match link.host {
        "upload.ee" => web.seed_domain(link.host, "lng", "eng"),
        "dropmefiles.com" => web.seed_domain(link.host, "language", "en"),
        "files.fm" => validate(&web.page(
            Method::Get,
            &link.url.join("/").map_err(|_| Error::Invalid)?,
        )?)?,
        _ => {}
    }
    let page = web.page(Method::Get, &link.url)?;
    validate(&page)?;
    let body = &page.body;
    if rx!(r">\s*File not found|There is no such file\.|File does not exist|File was deleted (?:by user|automatically)|does not exist on disk|File no longer available|permanently removed|File unreachable|This file has probably been removed|due to (?:ending of the share period|exceeding the limit)|Files were<br ?/?>deleted|fileCount.>0<").is_match(body){return Err(Error::Missing)}
    if download {
        if rx!(r"Premium Access Only|only paid users can download|\| Password Protected|Invalid file password").is_match(body){return Err(Error::Private)}
        if token.is_none_or(str::is_empty)
            && rx!(r"g-recaptcha|data-sitekey|recaptcha/api\.js\?render=[a-z0-9_-]+").is_match(body)
        {
            return Err(Error::Captcha);
        }
    }
    if rx!(r"too many requests|download limit reached").is_match(body) {
        return Err(Error::Unavailable(300));
    }
    match link.host {
        "ufile.io" | "easyupload.io" => form(link, &page, web, download, token),
        "gigafile.nu" => giga(link, &page, web),
        "files.fm" => files(link, body, web),
        "fileditchfiles.st" => ditch(link, body, download),
        "upload.ee" => upload(link, body, download),
        "jumpshare.com" => jump(link, body, download),
        "dropmefiles.com" => drop_files(link, body, download),
        "modsfire.com" => mods(link, &page),
        _ => Err(Error::Invalid),
    }
}

fn metadata(name: Option<&str>, raw: Option<&str>, fallback: &str) -> Item {
    Item::new(
        &decode(name.unwrap_or(fallback)),
        raw.and_then(|v| size(v, None)),
    )
}

fn upload(link: &Link, b: &str, download: bool) -> Result<Item, Error> {
    let name=first(rx!(r"(?:File|Файл):\s*<b>(.*?)</b>"),b).or_else(||first(rx!(r"<title>UPLOAD\.EE\s+-\s+(?:Download|Закачать)?\s*(.*?)\s*-\s*(?:Download|Закачать)\s*</title>"),b));
    let raw = first(rx!(r"(?:Size|Размер):\s*([^<]+)"), b).map(|v| v.replace(',', ""));
    let mut item = metadata(
        name,
        raw.as_deref(),
        &url_name(&link.extra).unwrap_or_else(|| link.fid.clone()),
    );
    if download {
        let path = format!("/download/{}/", link.fid);
        let url = rx!(r#"["'](https://[\w.-]+/download/[0-9]+/\w+/[^"' >]+)"#)
            .captures_iter(b)
            .filter_map(|c| c.get(1))
            .find(|m| m.as_str().contains(&path))
            .ok_or(Error::Invalid)?;
        item.direct(&decode(url.as_str()))?;
    }
    Ok(item)
}

fn ditch(link: &Link, b: &str, download: bool) -> Result<Item, Error> {
    let name = url_name(&link.extra).unwrap_or_else(|| link.fid.clone());
    let mut item = Item::new(
        &name,
        first(rx!(r#"class="size">([^<]+)"#), b).and_then(|v| size(v, Some(true))),
    );
    if download {
        let array =
            first(rx!(r#"var\s+u\s*=\s*(\[.*?\])\.join\(""\)"#), b).ok_or(Error::Invalid)?;
        let parts: Vec<String> = serde_json::from_str(array).map_err(|_| Error::Invalid)?;
        item.direct(&parts.concat())?;
    }
    Ok(item)
}

fn jump(link: &Link, b: &str, download: bool) -> Result<Item, Error> {
    let row = rx!(r"<li\b[^>]*>")
        .find_iter(b)
        .map(|m| m.as_str())
        .find(|s| first(rx!(r#"data-id="([^"]+)""#), s) == Some(&link.fid))
        .unwrap_or("");
    let mut item = metadata(
        first(rx!(r#"data-gridname="([^"]+)""#), row),
        first(rx!(r#"data-size="([0-9]+)""#), row),
        &link.fid,
    );
    if download {
        item.direct(&decode(
            first(
                rx!(r#"["'](https://[^/"]+\.jumpshare\.com/download/[^"']+)"#),
                b,
            )
            .ok_or(Error::Invalid)?,
        ))?;
    }
    Ok(item)
}

fn drop_files(link: &Link, b: &str, download: bool) -> Result<Item, Error> {
    if rx!(r"<form\b.*?</form>").find_iter(b).any(|m| {
        m.as_str().contains("name=\"password\"") && !m.as_str().contains("name=\"username\"")
    }) {
        return Err(Error::Private);
    }
    let source = first(
        rx!(r#"download_btn dragout start_dl_btn[^>]*data-downloadurl="([^"]+)"#),
        b,
    )
    .unwrap_or("");
    let mut parts = source.splitn(3, ':');
    parts.next();
    let mut item = metadata(
        parts.next(),
        first(rx!(r#"class="fileSize">([^<]+)"#), b),
        &link.fid,
    );
    if let Some(url) = parts.next() {
        item.direct(&decode(url))?;
    } else if download && b.contains("download when uploaded") {
        return Err(Error::Unavailable(60));
    }
    Ok(item)
}

fn mods(link: &Link, page: &Page) -> Result<Item, Error> {
    let b = &page.body;
    if !b.contains(&format!("/download/{}", link.fid)) {
        return Err(Error::Missing);
    }
    let row = rx!(r#"class="name-file">([^<]+) - ([\d.]+ [a-z]+)</div>"#).captures(b);
    let name = first(
        rx!(r"<title>Download file ([^<]+) - First Step - ModsFire\.com</title>"),
        b,
    )
    .or_else(|| row.as_ref()?.get(1).map(|v| v.as_str()));
    let mut item = metadata(
        name,
        row.as_ref().and_then(|r| r.get(2)).map(|v| v.as_str()),
        &link.fid,
    );
    item.media = page.url.join(&format!("/d/{}", link.fid)).ok();
    Ok(item)
}

fn files(link: &Link, b: &str, web: &mut Web<'_>) -> Result<Item, Error> {
    let fallback = first(rx!(r#"arrNames\s*=\s*\["([^"]+)"\]"#), b)
        .or(Some(&link.extra))
        .and_then(|s| url_name(&s.replace('+', " ")));
    let name = first(rx!(r#"arrDisplayNames\s*=\s*\["([^"]+)"\]"#), b)
        .or(fallback.as_deref())
        .unwrap_or(&link.fid);
    let bytes = first(rx!(r"arrSizesInBytes\s*=\s*\[([0-9]+)\]"), b).and_then(|v| v.parse().ok());
    let mut item = Item::new(name, bytes);
    item.direct(&format!("https://files.fm/down.php?i={}", link.fid))?;
    let torrent = rx!(r"new WebTorrentDownloadForm\(\s*'[a-z0-9]+'").is_match(b);
    if name != link.fid && bytes.is_some() && !torrent {
        return Ok(item);
    }
    let mut headers = HeaderMap::new();
    headers.insert(http::header::RANGE, HeaderValue::from_static("bytes=0-0"));
    let mut probe = web.page_with_headers(
        Method::Get,
        item.media.as_ref().ok_or(Error::Invalid)?,
        &headers,
    )?;
    if probe.url.path().contains("/private") {
        item.direct(&format!(
            "https://files.fm/thumb_show.php?i={}&refresh1",
            link.fid
        ))?;
        probe = web.page_with_headers(
            Method::Get,
            item.media.as_ref().ok_or(Error::Invalid)?,
            &headers,
        )?;
    }
    if !probe.downloadable {
        if !torrent {
            validate(&probe)?;
            return Err(Error::Missing);
        }
        if let Some(params) =
            first(rx!(r"objMainShareParams\s*=\s*(\{.*?\});"), b).and_then(|s| rest::parse(s).ok())
            && let Some(original) = params["one_file"]["item_info"]["file_name"].as_str()
        {
            original.clone_into(&mut item.name);
        }
        item.name.push_str(".torrent");
        item.size = None;
        item.direct(&format!(
            "https://files.fm/torrent/get_torrent.php?file_hash={}",
            link.fid
        ))?;
    }
    Ok(item)
}

fn giga(link: &Link, page: &Page, web: &mut Web<'_>) -> Result<Item, Error> {
    if !super::is_file(&page.url) {
        return Err(Error::Missing);
    }
    let b = &page.body;
    let list = first(rx!(r"var files\s*=\s*(\[.*?\]);"), b)
        .map(rest::parse)
        .transpose()?;
    let files = list
        .as_ref()
        .and_then(serde_json::Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let id = first(rx!(r#"var file\s*=\s*"([a-z0-9_-]+)""#), b)
        .or_else(|| files.first()?["file"].as_str())
        .ok_or(Error::Missing)?;
    if !rx!(r"^[a-z0-9_-]+$").is_match(id) {
        return Err(Error::Invalid);
    }
    let zip = b.contains(&format!("download_zip('{id}"));
    if files.len() > 1 && !zip {
        return Err(Error::Unsupported);
    }
    let mut name = first(rx!(r#"matomete_zip_filename"[^>]*>\s*([^<]+)"#), b)
        .or_else(|| zip.then_some("archive.zip"))
        .or_else(|| first(rx!(r#"class="matomete_file_name[^"]*"[^>]*>\s*([^<]+)"#), b))
        .or_else(|| first(rx!(r"download\('[^>]+>\s*([^<]+)"), b))
        .filter(|s| !s.contains("ファイル名が置換されました"))
        .map(decode);
    if name.is_none() && !zip {
        let host = first(rx!(r#"var dl_ajax_server = "([^"]+)""#), b)
            .or_else(|| page.url.host_str())
            .ok_or(Error::Invalid)?;
        let now = chrono::Utc::now().timestamp_millis();
        let url = Url::parse(&format!(
            "https://{host}/get_uploaded_file_name_jx.php?file={id}&_={now}"
        ))
        .map_err(|_| Error::Invalid)?;
        let reply = web.page(Method::Get, &url)?;
        validate(&reply)?;
        let data = rest::parse(&reply.body)?;
        if data["status"] == 0 || data["status"] == "0" {
            name = data["filename"].as_str().map(str::to_owned);
        }
    }
    let bytes = (!files.is_empty())
        .then(|| {
            files
                .iter()
                .try_fold(0u64, |n, f| n.checked_add(f["size"].as_u64()?))
        })
        .flatten();
    let mut item = Item::new(name.as_deref().unwrap_or(id), bytes);
    let route = if zip { "dl_zip" } else { "download" };
    item.media = page.url.join(&format!("/{route}.php?file={id}")).ok();
    item.id = Some(format!("{}://{id}", link.host));
    Ok(item)
}

fn form(
    link: &Link,
    page: &Page,
    web: &mut Web<'_>,
    download: bool,
    token: Option<&str>,
) -> Result<Item, Error> {
    let b = &page.body;
    let ufile = link.host == "ufile.io";
    let (name, raw, marker) = if ufile {
        (
            first(rx!(r#"class="file-name">([^<]+)"#), b),
            first(rx!(r"File Size\s*:\s*([^<]+)"), b),
            "class=\"download\"",
        )
    } else {
        (
            first(rx!(r"<h4[^>]*>([^<]+)</h4>"), b),
            first(rx!(r"Size:\s*([\d.]+ [a-z]+)"), b),
            "class=\"upload\"",
        )
    };
    if name.is_none() && raw.is_none() && !b.contains(marker) {
        return Err(Error::Missing);
    }
    let mut item = metadata(name, raw, &link.fid);
    if !download {
        return Ok(item);
    }
    let mut headers = HeaderMap::new();
    let mut fields = url::form_urlencoded::Serializer::new(String::new());
    let action = if ufile {
        let token = token.filter(|v| !v.is_empty()).ok_or(Error::Captcha)?;
        let cookies = web.cookies().header_for(&page.url);
        let csrf = first(rx!(r#"name="csrf_test_name"\s+value="([a-f0-9]+)""#), b)
            .or_else(|| {
                first(
                    rx!(r"(?:^|; )csrf_cookie_name=([^;]+)"),
                    cookies.as_ref()?.to_str().ok()?,
                )
            })
            .ok_or(Error::Invalid)?;
        fields
            .append_pair("csrf_test_name", csrf)
            .append_pair("slug", &link.fid)
            .append_pair("token", token);
        headers.insert(
            "x-requested-with",
            HeaderValue::from_static("XMLHttpRequest"),
        );
        page.url
            .join("/ajax/generate_download/")
            .map_err(|_| Error::Invalid)?
    } else {
        let action =
            first(rx!(r#"url\s*:\s*"(https://[^"]+action\.php)""#), b).ok_or(Error::Invalid)?;
        let mut random = [0u8; 32];
        getrandom::fill(&mut random).map_err(|_| Error::Request)?;
        let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
        let fallback: String = random
            .iter()
            .map(|x| char::from(alphabet[usize::from(*x) % alphabet.len()]))
            .collect();
        fields
            .append_pair("type", "download-token")
            .append_pair("url", &link.fid)
            .append_pair("value", "")
            .append_pair("method", "regular")
            .append_pair("captchatoken", token.unwrap_or(&fallback));
        Url::parse(action).map_err(|_| Error::Invalid)?
    };
    check_media(link.host, &action)?;
    let reply = web.page_with_headers(Method::Post(fields.finish()), &action, &headers)?;
    validate(&reply)?;
    if reply.body.contains("Invalid file password") {
        return Err(Error::Private);
    }
    let value = rest::parse(&reply.body)?;
    item.direct(rest::string(if ufile {
        &value
    } else {
        &value["download_link"]
    })?)?;
    Ok(item)
}
