use super::{
    Error, Item, Link, Method, Url, Web, checked, decode, delay, first, get, join, rx, size, video,
};

pub(super) fn read(link: &Link, web: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    let id = &link.fid;
    let site = link.site;
    let mut url = link.url.clone();
    match site {
        "rtbf.be" => return Err(Error::NotFound),
        "gettr.com" => return video::gettr(web, id),
        "otaku-attitude.net" => {
            web.set_last_url(Some(join(&url, "https://otaku-attitude.net/")?));
            return Ok(Item::new(format!("{id}.mp4"), None, Some(url.as_str())));
        }
        "wallhaven.cc" if url.path().starts_with("/full/") => {
            return Ok(Item::new(format!("{id}.jpg"), None, Some(url.as_str())));
        }
        "imgsrc.ru" => {
            for (k, v) in [("lang", "en"), ("per_page", "48")] {
                web.seed_domain(site, k, v);
            }
        }
        "yuvutu.com" => {
            web.seed_domain(site, "lang", "english");
            url = join(
                &url,
                &format!("https://www.yuvutu.com/modules.php?name=Video&op=view&video_id={id}"),
            )?;
        }
        "drtuber.com" => web.seed_domain(site, "lang", "en"),
        _ => (),
    }
    let page = get(web, &url)?;
    let b = &page.body;
    let result = match site {
        "lulacloud.com" => {
            let name = first(rx!(r#"class=["']fn-name["']>\s*<h1>([^<]+)"#), b).unwrap_or(id);
            let bytes = first(rx!(r#"class=["']fi-basic-value["'][^>]*>([^<]+)"#), b)
                .and_then(|v| size(v, None));
            Item::new(decode(name), bytes, Some(page.url.as_str()))
        }
        "dbree.org" => {
            if !page.url.as_str().contains(id) {
                return Err(Error::NotFound);
            }
            let name = first(rx!(r"<li>Name\s*:\s*([^<]+)"), b).unwrap_or(id);
            let bytes = first(rx!(r"<li>Size\s*:\s*([^<]+)"), b).and_then(|v| size(v, None));
            Item::new(decode(name), bytes, first(rx!(r#"["'](/d/[^<>"']+)"#), b))
        }
        "imgsrc.ru" => return image(id, b),
        "wallhaven.cc" => {
            let media = first(rx!(r#"(https?://[^/"']+/full/[^"'<>\s]+)"#), b);
            let ext = media
                .and_then(|v| first(rx!(r"\.(jpg|jpeg|png|webp)(?:\?|$)"), v))
                .unwrap_or("jpg");
            let bytes =
                first(rx!(r"<dt>\s*Size\s*</dt>\s*<dd>([^<]+)"), b).and_then(|v| size(v, None));
            Item::new(format!("{id}.{ext}"), bytes, media)
        }
        "thotporn.tv" => {
            if url.path().contains("/video/") {
                return Err(Error::Unsupported);
            }
            let number = url.path().rsplit('/').next().ok_or(Error::InvalidUrl)?;
            let media = first(
                rx!(r#"class=["']actor-detail-image["'][^>]*>\s*<img\s+src=["']([^"']+)"#),
                b,
            );
            Item::new(format!("{id}_{number}.webp"), None, media)
        }
        "flyfiles.net" => return fly(web, id, b, download),
        "swiftload.io" => return swift(id, b),
        _ => return video::read(link, web, &page, download),
    };
    Ok(result)
}
fn image(id: &str, b: &str) -> Result<Item, Error> {
    if rx!(r"over18|Proceed at your own risk|Continue to album").is_match(b)
        && !b.contains("big-pic-")
    {
        return Err(Error::Restricted);
    }
    let media = first(rx!(r#"big-pic-webp["']\)\.srcset=["']([^'"]+\.gif)"#), b)
        .or_else(|| first(rx!(r#"id=["']big-pic-jpeg["']\s+srcset=["']([^"']+)"#), b))
        .or_else(|| first(rx!(r#"id=["']big-pic-webp["']\s+srcset=["']([^"']+)"#), b))
        .ok_or(Error::Protocol)?;
    let ext = first(rx!(r"\.(gif|webp)(?:\?|$)"), media).unwrap_or("jpeg");
    let name = first(rx!(r#"fetchpriority=["']high["']\s+alt=["']([^"']+)"#), b)
        .map_or_else(|| id.to_owned(), |v| format!("{id}_{}", decode(v)));
    let stem = rx!(r"\.(jpe?g|gif|webp|png)$").replace_all(&name, "");
    Ok(Item::new(format!("{stem}.{ext}"), None, Some(media)))
}
fn swift(id: &str, b: &str) -> Result<Item, Error> {
    if let Some(error) = first(rx!(r#"let\s+error\s*=\s*['"]([^'"]+)"#), b) {
        return Err(if error.eq_ignore_ascii_case("not_found") {
            Error::NotFound
        } else {
            Error::Restricted
        });
    }
    let name = first(
        rx!(r#"File Name:\s*</div>\s*<input[^>]*value=["']([^'"]+)"#),
        b,
    )
    .map_or_else(|| format!("{id}.mp4"), decode);
    let bytes = first(rx!(r#"id=""[^>]*value="([0-9]+)"#), b).and_then(|v| v.parse().ok());
    let media = first(rx!(r#"id=["']downloadNow["'][^>]*href=["']([^"']+)"#), b);
    Ok(Item::new(name, bytes, media))
}
fn fly(web: &mut Web<'_>, id: &str, b: &str, download: bool) -> Result<Item, Error> {
    let caps = rx!(r#"id=["']file_det["'][^>]*>\s*([^<]+) - ([\d.]+ [KMGT]B)<br"#).captures(b);
    let name = caps
        .as_ref()
        .and_then(|c| c.get(1))
        .map_or_else(|| id.to_owned(), |v| decode(v.as_str()));
    let bytes = caps.as_ref().and_then(|c| size(c.get(2)?.as_str(), None));
    if !download {
        return Ok(Item::new(name, bytes, None));
    }
    if let Some(wait) = first(rx!(r"timeWait\s*=\s*(\d+)"), b)
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|v| *v > 0)
    {
        return Err(Error::RateLimited(Some(std::time::Duration::from_millis(
            wait.saturating_mul(1001),
        ))));
    }
    if rx!(r#"/captcha/|(?:Re|Hu?)CaptchaDownload"#).is_match(b) {
        return Err(Error::CaptchaRequired);
    }
    let post = Url::parse("https://flyfiles.net/").map_err(|_| Error::Protocol)?;
    let reply = checked(web.page(Method::Post(format!("getDownLink={id}&human=1")), &post)?)?;
    if reply.body.contains("#downlink|#") {
        return Err(delay(600));
    }
    if reply.body.contains("#downlinkCaptcha|0") {
        return Err(Error::CaptchaRequired);
    }
    let media =
        first(rx!(r#"(https?://[^\s<>"']+)"#), &reply.body).ok_or(Error::AccountRequired)?;
    Ok(Item::new(name, bytes, Some(media)))
}
