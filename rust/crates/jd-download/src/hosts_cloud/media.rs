use super::{
    Error, File, Link, Method, Site, Web, decode, detection, first, rx, size, status, url_name, web,
};

pub(super) fn resolve(
    session: &mut Web<'_>,
    link: &Link,
    file: &mut File,
    download: bool,
) -> Result<(), Error> {
    if link.site == Site::Sync {
        session.seed_domain("4sync.com", "4langcookie", "en");
    }
    let mut page = session.page(Method::Get, &link.url)?;
    if link.site == Site::Mix && page.status == 404 && link.url.host_str() != Some(link.site.host())
    {
        let mut fallback = link.url.clone();
        fallback
            .set_host(Some(link.site.host()))
            .map_err(|_| Error::Invalid)?;
        page = session.page(Method::Get, &fallback)?;
    }
    let body = &page.body;
    if link.site == Site::Stream && page.status == 500 {
        return Err(Error::Missing);
    }
    if page.url.as_str().contains("errorMaxSessions=MAX_IP") {
        return Err(Error::Unavailable(300));
    }
    status(page.status, body)?;
    if detection::detect_embedded_captcha(None, body).is_some() && link.site != Site::Mix {
        return Err(Error::Captcha);
    }
    file.referer = Some(page.url.clone());
    let target = match link.site {
        Site::Sound => sound(body, file)?,
        Site::Stream => stream(body, file, &link.key)?,
        Site::Mix => mix(session, body, file, download)?,
        Site::Pix => pix(body, file, &link.key)?,
        Site::Sync => sync(body, file)?,
        Site::Send => send(body, file)?,
        _ => return Err(Error::Invalid),
    };
    let Some(raw) = target else {
        return if download {
            Err(Error::Invalid)
        } else {
            Ok(())
        };
    };
    file.target(&page.url, &decode(&raw))?;
    if link.site == Site::Pix {
        file.cookies = session.cookies();
        file.probe(session.api)?;
    }
    Ok(())
}
fn sound(body: &str, file: &mut File) -> Result<Option<String>, Error> {
    if rx!(r"Page Not Found").is_match(body) {
        return Err(Error::Missing);
    }
    let title = first(rx!(r#""title"\s*>\s*([^<]+)"#), body).ok_or(Error::Missing)?;
    let user = first(rx!(r#"soundgasm\.net/u/[^"]*"\s*>\s*([^<]+)"#), body).unwrap_or("null");
    let target = first(
        rx!(r"(https?://media\.soundgasm\.net/sounds/[a-f0-9]+\.(?:ogg|mp3|m4a))"),
        body,
    );
    let ext = target
        .and_then(|v| v.rfind('.').map(|i| &v[i..]))
        .unwrap_or_default();
    file.metadata(
        Some(&format!("{} by {}{ext}", title.trim(), user.trim())),
        None,
    );
    Ok(target.map(str::to_owned))
}
fn extension(name: &str, ext: &str) -> String {
    if name.to_ascii_lowercase().ends_with(&format!(".{ext}")) {
        name.to_owned()
    } else {
        format!("{name}.{ext}")
    }
}
fn robot_link(body: &str) -> Option<String> {
    let expression = first(
        rx!(r#"document\.getElementById\(\s*['"]robotlink['"]\s*\)\.innerHTML\s*=\s*([^;<]+)"#),
        body,
    )?;
    let pieces = rx!(r#"^\s*\(?\s*['"]([^'"]*)['"]\s*\)?((?:\.substring\([0-9]+\))*)\s*$"#);
    let mut result = String::new();
    for piece in expression.split('+').take(16) {
        let captures = pieces.captures(piece)?;
        let mut text = &captures[1];
        for cut in rx!(r"substring\(([0-9]+)\)").captures_iter(&captures[2]) {
            text = text.get(cut[1].parse::<usize>().ok()?..)?;
        }
        result.push_str(text);
    }
    result.contains("get_video?id=").then_some(result)
}

fn stream(body: &str, file: &mut File, key: &str) -> Result<Option<String>, Error> {
    if rx!(r">\s*Video not found").is_match(body) {
        return Err(Error::Missing);
    }
    let title = first(rx!(r#""showtitle"\s*:\s*("(?:\\.|[^"\\])*")"#), body)
        .and_then(|raw| serde_json::from_str::<String>(raw).ok());
    let name = title
        .as_deref()
        .or_else(|| first(rx!(r#"name="og:title"\s+content="([^"]+)""#), body))
        .unwrap_or(key);
    let bytes = first(rx!(r#"<p class="subheading">([^<]+)"#), body)
        .and_then(|s| size(&s.replace(',', ""), None));
    file.metadata(Some(&extension(name.trim(), "mp4")), bytes);
    let body = decode(body);
    let robot = robot_link(&body);
    let Some(query) = first(
        rx!(r#"(id=[^"'&<]*&expires=[0-9]+&ip=[^"'&<]*&token=[^"'&<]*)"#),
        robot.as_deref().unwrap_or(&body),
    ) else {
        return Ok(None);
    };
    let mut url = super::parse_url(&format!("https://streamtape.com/get_video?{query}"))?;
    if robot.is_none()
        && let Some(token) = first(
            rx!(r"document\.getElementById[^<]*&token=([a-z0-9_-]+)"),
            &body,
        )
    {
        url.set_query(Some(query.split_once("&token=").ok_or(Error::Invalid)?.0));
        url.query_pairs_mut().append_pair("token", token);
    }
    url.query_pairs_mut().append_pair("stream", "1");
    Ok(Some(url.into()))
}
fn pix(body: &str, file: &mut File, key: &str) -> Result<Option<String>, Error> {
    if body.contains("Picture doesn't exist") {
        return Err(Error::Missing);
    }
    if body.contains("Regional Access Notice") || body.contains("Pixhost is unavailable in") {
        return Err(Error::Refused);
    }
    let leaf = key.split_once('/').ok_or(Error::Invalid)?.1;
    let target = rx!(r"\{[^{}]+\}")
        .find_iter(body)
        .map(|v| v.as_str())
        .filter(|s| s.contains(leaf))
        .find_map(|s| first(rx!(r#"src\s*:\s*['"](https?://[^"']+)"#), s))
        .or_else(|| first(rx!(r#"(https?://[^/"']+/images/[^<>"']+)"#), body));
    let ext = target
        .and_then(|s| s.split('?').next()?.rsplit_once('.').map(|p| p.1))
        .filter(|v| rx!(r"^[a-z0-9]{2,5}$").is_match(v))
        .unwrap_or("jpg");
    let title = first(rx!(r#"title\s*:\s*'([^'<>"\n]+)'"#), body)
        .or_else(|| first(rx!(r#"fa fa-picture-o"[^>]*>\s*</i>\s*([^<]+)"#), body));
    let fallback = url_name(leaf).ok_or(Error::Invalid)?;
    let name = title
        .filter(|_| !rx!(r"show-(?:toolbar-)?gallery").is_match(body))
        .unwrap_or(&fallback);
    file.metadata(Some(&extension(name.trim(), ext)), None);
    Ok(target.map(str::to_owned))
}
fn sync(body: &str, file: &mut File) -> Result<Option<String>, Error> {
    if body.contains("4Sync - Page not found")
        || body.contains("The webpage you've requested wasn't found")
    {
        return Err(Error::Missing);
    }
    let name = first(rx!(r#"id="fileNameTextSpan">([^<]+)"#), body)
        .or_else(|| first(rx!(r#"property="og:title" content="([^"]+)"#), body))
        .or_else(|| {
            first(
                rx!(r#"alt="([^"]+)"/><br><br> Click here to download"#),
                body,
            )
        })
        .or_else(|| first(rx!(r#"class="img"/><b>([^<]+)"#), body));
    let bytes = first(rx!(r#"title="Size: ([^"]+)"#), body)
        .or_else(|| first(rx!(r"</b> \(([^)]+)\) <table"), body))
        .or_else(|| first(rx!(r#"class="fileInfoBlock">\s*<span>([^<]+)"#), body))
        .and_then(|s| size(&s.replace(',', ""), None));
    file.metadata(name, bytes);
    Ok(first(
        rx!(r#""(https?://[a-z0-9]+\.4sync\.com/download/[^<>"]+)""#),
        body,
    )
    .map(str::to_owned))
}
fn send(body: &str, file: &mut File) -> Result<Option<String>, Error> {
    web::send_errors(body)?;
    let pair = [
        rx!(r"<b>Name:</b>([^<]+)<br><b>Size:</b>([^<]+)"),
        rx!(r"Download: <strong>([^<]+)</strong> \(([^)]+)\)"),
        rx!(r"Download <b>([^<]+)<.*?File Size: ([^<]+)<"),
    ]
    .iter()
    .find_map(|r| r.captures(body));
    let name = pair
        .as_ref()
        .map(|p| &p[1])
        .or_else(|| first(rx!(r"<title>Download (.*?) from Sendspace\.com"), body))
        .or_else(|| first(rx!(r#"<h2 class="bgray"><b>([^<]+)"#), body))
        .or_else(|| first(rx!(r#"title="download ([^"]+)">Click here to start"#), body))
        .ok_or(Error::Missing)?;
    let bytes = pair
        .as_ref()
        .map(|p| &p[2])
        .or_else(|| first(rx!(r"<b>File Size:</b>\s*([^<]+)"), body));
    file.metadata(Some(name), bytes.and_then(|s| size(s, None)));
    Ok(first(
        rx!(r#"id="download_button"\s+href="(https?://[^"]+)""#),
        body,
    )
    .or_else(|| {
        first(
            rx!(r#""(https?://fs[0-9]+n[0-9]+\.sendspace\.com/dl/[^"]+)""#),
            body,
        )
    })
    .map(str::to_owned))
}
fn mix(
    session: &mut Web<'_>,
    body: &str,
    file: &mut File,
    download: bool,
) -> Result<Option<String>, Error> {
    if body.contains("/imgs/illustration-notfound.png") {
        return Err(Error::Missing);
    }
    let info = rx!(r#"imgs/icon-file\.png"[^>]*/>\s*<span title="([^"]+)">[^<]*</span>([^<]+)"#)
        .captures(body);
    let title = info
        .as_ref()
        .map(|c| &c[1])
        .or_else(|| first(rx!(r#"(?:title|og:title)" content="([^"]+)"#), body));
    file.metadata(title, info.as_ref().and_then(|c| size(&c[2], None)));
    if !download {
        return Ok(None);
    }
    let next = if body.contains("?download") {
        let target = file.direct.join("?download").map_err(|_| Error::Invalid)?;
        let page = session.page(Method::Get, &target)?;
        status(page.status, &page.body)?;
        file.referer = Some(page.url);
        Some(page.body)
    } else {
        None
    };
    let page = next.as_deref().unwrap_or(body);
    if detection::detect_embedded_captcha(None, page).is_some()
        || page.contains("data-cf-key")
        || page.contains("grecaptcha.execute")
    {
        return Err(Error::Captcha);
    }
    let unpacked = unpack(page);
    let url = first(
        rx!(r#"(?:wurl|vsource|file)\s*[:=]\s*["']((?:https?:)?//[^'"]+)"#),
        unpacked.as_deref().unwrap_or(page),
    )
    .ok_or(Error::Captcha)?;
    Ok(Some(url.to_owned()))
}
fn unpack(body: &str) -> Option<String> {
    let caps =
        rx!(r#"\}\s*\(\s*'([^']*)'\s*,\s*([0-9]+)\s*,\s*[0-9]+\s*,\s*'([^']*)'\.split\('\|'\)"#)
            .captures(body)?;
    let radix = caps[2]
        .parse::<usize>()
        .ok()
        .filter(|r| (2..=62).contains(r))?;
    let words = caps[3].split('|').take(65536).collect::<Vec<_>>();
    let packed = &caps[1];
    let mut output = String::new();
    let mut end = 0;
    for token in rx!(r"\b[a-z0-9]+\b").find_iter(packed) {
        let index = token.as_str().bytes().try_fold(0usize, |v, b| {
            let digit = b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ"
                .iter()
                .position(|x| *x == b)?;
            if digit >= radix {
                return None;
            }
            v.checked_mul(radix)?.checked_add(digit)
        });
        let word = index
            .and_then(|i| words.get(i))
            .filter(|v| !v.is_empty())
            .copied()
            .unwrap_or_else(|| token.as_str());
        output.push_str(&packed[end..token.start()]);
        if output.len() + word.len() > 4 << 20 {
            return None;
        }
        output.push_str(word);
        end = token.end();
    }
    output.push_str(&packed[end..]);
    Some(output)
}
