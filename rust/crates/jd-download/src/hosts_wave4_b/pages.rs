use super::{
    Error, Item, Link, Method, Page, Url, Value, Web, delay, first, forms, is_file, join, links,
    rx, size, url_name, video,
};

pub(super) fn errors(site: &str, b: &str) -> Result<(), Error> {
    let missing=match site {
        "ok.ru"=>rx!(r#"error-page"|Видеоролик (?:заблокирован|не найден)|The video is blocked|Video hasn(?:'|&#39;)t been found|Video has not been found|The author of this video has not been found|Video has been blocked due to author|Group, where this video was posted, has not been found"#).is_match(b),
        "sexu.com"=>rx!(r"container page404|This video was deleted").is_match(b),
        "116pan.xyz"=>b.contains("文件不存在或已删除"),
        "emload.com"=>rx!(r"file you are trying to download is no longer available|The file has been removed because").is_match(b),
        "hotpic.cc"=>rx!(r"File Not Found\s*</h1>").is_match(b),
        "moguwp.com"=>rx!(r"PHPDisk 403|document\.location\.href\s*=\s*'\./'").is_match(b),
        "toplik.pl"=>b.contains("Plik nie istnieje"),
        _=>false
    };
    if missing {
        return Err(Error::NotFound);
    }
    if rx!(r"access to (?:this|the) video (?:is|has been) restricted|not available in your region|キーワードが正しくありません|入力されたキーワード|content-password|password required").is_match(b) {
        return Err(Error::Restricted);
    }
    if rx!(r#"lock_16|class="fierr"|premium[ -]only|only for premium|account required|Max Filesize Limit Reached|don't have sufficient funds|"premium_only_files"\s*:\s*(?:true|1|"[^"]+")"#).is_match(b) {
        return Err(Error::AccountRequired);
    }
    if rx!(r"maximum Bandwidth Limit|bandwidth quota exceeded|游客每日下载次数已达上限").is_match(b)
    {
        return Err(Error::RateLimited(None));
    }
    if site == "otr-files.de" {
        if rx!(r"Anzahl Download Links pro Stunde|Versuche es in einer Stunde|Limit erreicht")
            .is_match(b)
        {
            return Err(delay(3600));
        }
        if rx!(r"Server ausgelastet|versuche es in ein paar Minuten|Server voll").is_match(b) {
            return Err(delay(300));
        }
    }
    if rx!(r"cf-chl-|challenge-platform|Captcha authentication failed|captcha required").is_match(b)
    {
        return Err(Error::CaptchaRequired);
    }
    Ok(())
}

pub(super) fn checked(site: &str, page: Page) -> Result<Page, Error> {
    match page.status {
        404 | 410 => return Err(Error::NotFound),
        500 if site == "vids.myspace.com" => return Err(Error::NotFound),
        403 if site == "axfc.net" => return Err(Error::NotFound),
        403 if site == "upfiles.com" => return Err(Error::RateLimited(None)),
        429 | 503 => return Err(Error::RateLimited(None)),
        _ => {}
    }
    errors(site, &page.body)?;
    match page.status {
        401 => Err(Error::AccountRequired),
        403 => Err(Error::Restricted),
        200..=299 => Ok(page),
        _ => Err(Error::Network),
    }
}

pub(super) fn json(raw: &str) -> Result<Value, Error> {
    serde_json::from_str(raw).map_err(|_| Error::Protocol)
}

pub(super) fn attr<'a>(v: &'a Value, key: &str) -> Result<&'a str, Error> {
    v[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or(Error::Protocol)
}

pub(super) fn inspect(
    link: &Link,
    web: &mut Web<'_>,
    download: bool,
    answer: Option<&str>,
) -> Result<Item, Error> {
    let site = link.site;
    if site == "upfiles.com" && !link.fid.bytes().any(|b| b.is_ascii_uppercase()) {
        return Err(Error::NotFound);
    }
    if matches!(site, "goonbox.cr" | "putmega.com") {
        return image(link, web);
    }
    if site == "giphy.com" {
        return giphy(link, web);
    }
    let mut page = web.page(Method::Get, &link.url)?;
    if site == "116pan.xyz" && page.status == 403 {
        page = web.page(Method::Get, &link.url)?;
    }
    let page = checked(site, page)?;
    if page.url.path() == "/404/"
        || site == "vids.myspace.com" && page.url.path().starts_with("/error")
        || site == "sexu.com" && !is_file(page.url.as_str())
    {
        return Err(Error::NotFound);
    }
    let b = &page.body;
    let item = match site {
        "ok.ru" | "hog.tv" | "sexu.com" | "vids.myspace.com" => video::extract(link, web, &page)?,
        s if links::is_cake(s) => video::extract(link, web, &page)?,
        "hotpic.cc" => hotpic(link, b),
        "otr-files.de" => otr(link, web, &page)?,
        "116pan.xyz" => forms::pan(link, web, &page, download, answer)?,
        "axfc.net" | "toplik.pl" | "upfiles.com" => {
            forms::file(link, web, &page, download, answer)?
        }
        _ => simple(link, b),
    };
    if item.direct.is_none() {
        if rx!(r"\.m3u8|\.mpd|hlsStreamUrl|hlsManifestUrl|ondemandHls").is_match(b) {
            return Err(Error::Unsupported);
        }
        if download && rx!(r"cf-turnstile|g-recaptcha|h-captcha|/u/captcha.pl").is_match(b) {
            return Err(Error::CaptchaRequired);
        }
    }
    Ok(item)
}

fn image(link: &Link, web: &mut Web<'_>) -> Result<Item, Error> {
    let fid = if link.original.host_str() == Some("goonbox.cr") {
        first(rx!(r"^([a-z0-9]+)"), &link.fid)
    } else {
        None
    }
    .or_else(|| link.fid.rsplit('.').next())
    .filter(|s| !s.is_empty())
    .ok_or(Error::InvalidUrl)?;
    let url = Url::parse(&format!("https://goonbox.cr/api/images/{fid}"))
        .map_err(|_| Error::InvalidUrl)?;
    let page = checked(link.site, web.page(Method::Get, &url)?)?;
    let mut data = json(&page.body)?;
    if let Some(next) = data["redirect"].as_str() {
        data = json(&checked(link.site, web.page(Method::Get, &join(&page.url, next)?)?)?.body)?;
    }
    let image = &data["image"];
    if data["is_deleted"] == true || !image["deleted_at"].is_null() {
        return Err(Error::NotFound);
    }
    Ok(Item {
        name: attr(image, "original_filename")?.to_owned(),
        size: image["size_bytes"].as_u64(),
        direct: Some(attr(image, "original_url")?.to_owned()),
        ..Item::default()
    })
}

fn giphy(link: &Link, web: &mut Web<'_>) -> Result<Item, Error> {
    let target = if link.original.path().starts_with("/media/") {
        let page = checked(link.site, web.page(Method::Get, &link.url)?)?;
        if !links::parse(page.url.as_str()).is_ok_and(|v| v.fid == link.fid) {
            return Err(Error::NotFound);
        }
        page.url
    } else {
        link.url.clone()
    };
    let mut url = join(&link.url, "https://giphy.com/services/oembed")?;
    url.query_pairs_mut().append_pair("url", target.as_str());
    let data = json(&checked(link.site, web.page(Method::Get, &url)?)?.body)?;
    let title = attr(&data, "title")
        .unwrap_or(&link.fid)
        .split(" - Find & Share on GIPHY")
        .next()
        .unwrap_or(&link.fid);
    Ok(Item {
        name: format!("{}.gif", title.trim_end_matches(".gif")),
        direct: Some(attr(&data, "url")?.to_owned()),
        ..Item::default()
    })
}

fn hotpic(link: &Link, b: &str) -> Item {
    let direct = first(
        rx!(r#"id=["']download-button["'][^>]*data-media=["']([^"']+)"#),
        b,
    )
    .or_else(|| first(rx!(r#"id=["']main-image["'][^>]*src=["']([^"']+)"#), b))
    .or_else(|| first(rx!(r#""contentUrl"\s*:\s*"([^"]+)"#), b));
    let leaf = direct.and_then(|s| s.split('?').next()?.rsplit('/').next());
    let ext = leaf
        .and_then(|s| s.rsplit_once('.'))
        .map_or("jpg", |(_, ext)| ext);
    let title = first(
        rx!(r#"property=["']og:title["']\s+content=["']([^"']+)"#),
        b,
    )
    .or_else(|| first(rx!(r"<title>([^<]+)"), b));
    let name = title.map_or_else(
        || leaf.unwrap_or(&link.fid).to_owned(),
        |t| {
            let suffix = format!(".{ext}");
            format!("{}{suffix}", t.trim_end_matches(&suffix))
        },
    );
    Item {
        name,
        direct: direct.map(str::to_owned),
        ..Item::default()
    }
}

fn otr(link: &Link, web: &mut Web<'_>, page: &Page) -> Result<Item, Error> {
    let options = first(
        rx!(
            r#"["']((?:https?://(?:www\.)?otr-files\.de|\.)?/index\.php\?option=com_content[^"']+)"#
        ),
        &page.body,
    );
    let next = options
        .map(|s| {
            web.page(Method::Get, &join(&page.url, s)?)
                .map_err(Error::from)
                .and_then(|p| checked(link.site, p))
        })
        .transpose()?;
    let body = next.as_ref().unwrap_or(page).body.as_str();
    let direct = first(
        rx!(
            r#"["'](https?://otr-files\.(?:de|net)/dl-slot/[0-9]+/[a-z0-9]+/[^"']+\.(?:otrkey|otr2))["']"#
        ),
        body,
    );
    if direct.is_none() && !rx!(r"Verf(?:&uuml;|ü)gbare Formate auf otr-files").is_match(body) {
        return Err(Error::NotFound);
    }
    Ok(Item {
        name: url_name(&link.fid).ok_or(Error::Protocol)?,
        direct: direct.map(str::to_owned),
        ..Item::default()
    })
}

fn simple(link: &Link, b: &str) -> Item {
    let (name, bytes, direct) = match link.site {
        "moguwp.com" => (
            first(rx!(r#"id=["']filename["'][^>]*>([^<]+)"#), b),
            first(rx!(r"文件大小</span>\s*([^<]+)"), b),
            first(rx!(r#"comm_link\s*:\s*['"]([^'"]+)"#), b).map(str::to_owned),
        ),
        "emload.com" => {
            let srv = first(rx!(r#"(?:freeaccess|data-srv)=["']([^"']+)"#), b);
            let token = first(rx!(r#"(?:freetoken|data-dl)=["']([^"']+)"#), b);
            (
                first(rx!(r#"filename wordwrap["'][^>]*>([^<]+)"#), b),
                first(rx!(r#"filesize["'][^>]*>([^<]+)"#), b),
                srv.zip(token)
                    .map(|(s, t)| format!("{s}download.php?accesstoken={t}")),
            )
        }
        _ => (
            first(rx!(r#"You are about to download\s*"([^"]+)""#), b),
            None,
            first(rx!(r#"window\.location\s*=\s*"([^"]+)"#), b).map(str::to_owned),
        ),
    };
    let fallback = link
        .url
        .path()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .and_then(url_name);
    Item {
        name: name
            .map(str::to_owned)
            .or(fallback)
            .unwrap_or_else(|| link.fid.clone()),
        size: bytes.and_then(|s| {
            if link.site == "moguwp.com" && rx!(r"[gkm]$").is_match(s.trim()) {
                size(&format!("{}B", s.trim()), Some(true))
            } else {
                size(s, Some(true))
            }
        }),
        direct,
        ..Item::default()
    }
}
