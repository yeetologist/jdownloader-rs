use super::{
    Api, Error, HeaderMap, HeaderValue, Info, Link, Method, Page, Session, Url, extract::Player,
    first, header, rx,
};
use serde_json::Value;
use std::time::{SystemTime, UNIX_EPOCH};
type Web<'a> = Session<'a, dyn Api + 'a>;

pub(super) fn validate(page: &Page) -> Result<(), Error> {
    let body = &page.body;
    let limited = rx!(r"too many requests|please try again tomorrow|you have downloaded more than");
    let account = rx!(
        r"premium (?:only|required)|account required|members only|log ?in (?:required|to watch)|upgrade to pornhub premium|age verification|agegate-title|av-verification|buy on video player"
    );
    let private = rx!(
        r"private_video_text|privateLogin_password|video is (?:set to )?private|private video|password protected"
    );
    let geo = rx!(
        r"geo-?blocked|unavailable in your country|not available in your (?:location|country)|restricted based on the users location"
    );
    let offline = rx!(
        r"video(?: has been| was| is)? (?:removed|deleted|disabled|not found|no longer available)|video-not-found|watchRemoved|deletedfile|video-removed-div|video-deleted-info|page was deleted|file not found in the database|errorPage page404|title_404|404 Not Found|video has been flagged for verification"
    );
    let challenge =
        rx!(r"cf-chl-|cf-turnstile|g-recaptcha|h-captcha|challenge-platform|verify you are human");
    match page.status {
        404 | 410 => Err(Error::Missing),
        429 => Err(Error::Unavailable(300)),
        503 => Err(Error::Unavailable(600)),
        451 | 452 => Err(Error::GeoBlocked),
        _ if challenge.is_match(body) => Err(Error::Captcha),
        _ if page.url.path() == "/404"
            || page.url.path().contains("/video-disabled")
            || offline.is_match(body) =>
        {
            Err(Error::Missing)
        }
        _ if geo.is_match(body) => Err(Error::GeoBlocked),
        _ if page.url.path().contains("/private/") || private.is_match(body) => Err(Error::Private),
        _ if account.is_match(body) => Err(Error::Account),
        _ if limited.is_match(body) => Err(Error::Unavailable(3600)),
        401 | 402 => Err(Error::Account),
        403 | 423 => Err(Error::Private),
        200..=299 => Ok(()),
        _ => Err(Error::Request),
    }
}

fn get(session: &mut Web<'_>, url: &Url) -> Result<Page, Error> {
    let page = session.page(Method::Get, url)?;
    validate(&page)?;
    Ok(page)
}
fn join(base: &Url, path: &str) -> Result<Url, Error> {
    base.join(path).map_err(|_| Error::Invalid)
}

pub(super) fn load(link: &Link, session: &mut Web<'_>) -> Result<(Info, Url), Error> {
    let mut player = Player::default();
    match link.host {
        "bitchute.com" => bitchute(link, session, &mut player)?,
        "beeg.com" => beeg(link, session, &mut player)?,
        "turbo.cr" if link.url.path() == "/api/download.php" => {
            player.offer(&link.url, link.url.as_str(), 0, None);
        }
        _ => {
            if link.host == "xhamster.com" {
                session.seed_domain(link.host, "lang", "en");
                session.seed_domain(link.host, "playerVer", "old");
                session.seed_domain(link.host, "video_titles_translation", "0");
            }
            if matches!(link.host, "redtube.com" | "youporn.com") {
                session.seed_domain(link.host, "language", "en");
            }
            let page = get(session, &link.url)?;
            if link.host == "hanime.tv" && !page.url.path().contains(&link.id) {
                return Err(Error::Missing);
            }
            player.scan(&page.url, &page.body);
            if player.best.is_none() && player.definitions.is_empty() && !player.adaptive {
                follow(link, session, &page, &mut player)?;
            }
            for url in std::mem::take(&mut player.definitions).into_iter().take(8) {
                let next = get(session, &url)?;
                player.scan(&next.url, &next.body);
            }
        }
    }
    player.finish(link)
}

fn follow(
    link: &Link,
    session: &mut Web<'_>,
    page: &Page,
    player: &mut Player,
) -> Result<(), Error> {
    let body = &page.body;
    let path = match link.host {
        "turbo.cr" => format!("/api/sign?v={}", link.id),
        "yourupload.com" => first(rx!(r"(/download\?file=[0-9]+)"), body)
            .ok_or(Error::Invalid)?
            .to_owned(),
        "tube8.com" => format!("/embed/{}/", link.id),
        "spankbang.com" => return spankbang(session, page, player),
        "tnaflix.com" => {
            let id = first(rx!(r"/video/?([0-9]+)"), page.url.path()).unwrap_or(&link.id);
            format!("/ajax/video-player/{id}")
        }
        "eporner.com" => eporner(body)?,
        "pornhub.com" if page.url.path() == "/view_video.php" => format!("/embed/{}", link.id),
        "xhamster.com" => first(
            rx!(r#"<iframe[^>]*src=["'](https://xh\.video/[a-z]/[^"']+)"#),
            body,
        )
        .ok_or(Error::Invalid)?
        .to_owned(),
        _ => return Ok(()),
    };
    let next = get(session, &join(&page.url, &path)?)?;
    if link.host == "tnaflix.com"
        && let Ok(obj) = serde_json::from_str::<Value>(&next.body)
        && let Some(html) = obj.get("html").and_then(Value::as_str)
    {
        player.scan(&next.url, html);
    } else {
        player.scan(&next.url, &next.body);
    }
    Ok(())
}

fn bitchute(link: &Link, session: &mut Web<'_>, player: &mut Player) -> Result<(), Error> {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    headers.insert(
        header::ORIGIN,
        HeaderValue::from_static("https://www.bitchute.com"),
    );
    headers.insert(
        header::REFERER,
        HeaderValue::from_static("https://www.bitchute.com/"),
    );
    for endpoint in ["beta9/video", "beta/video/media"] {
        let url = join(
            &link.url,
            &format!("https://api.bitchute.com/api/{endpoint}"),
        )?;
        let page = session.page_with_headers(
            Method::Post(serde_json::json!({"video_id":link.id}).to_string()),
            &url,
            &headers,
        )?;
        validate(&page)?;
        player.scan(&page.url, &page.body);
    }
    Ok(())
}

fn beeg(link: &Link, session: &mut Web<'_>, player: &mut Player) -> Result<(), Error> {
    let mut url = join(
        &link.url,
        &format!("https://store.externulls.com/facts/file/{}", link.id),
    )?;
    if let Some((start, end)) = link
        .url
        .query()
        .and_then(|q| q.strip_prefix("t="))
        .and_then(|s| s.split_once('-'))
    {
        url.set_query(Some(&format!("fc_start={start}&fc_end={end}")));
    }
    let page = get(session, &url)?;
    let obj: Value = serde_json::from_str(&page.body).map_err(|_| Error::Invalid)?;
    let file = &obj["file"];
    if file.is_null() {
        return Err(Error::Missing);
    }
    player.title = file
        .pointer("/stuff/sf_name")
        .or_else(|| file.pointer("/data/0/cd_value"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let resources = obj["fc_facts"]
        .as_array()
        .and_then(|rows| {
            rows.iter()
                .filter_map(|v| v.get("resources"))
                .find(|r| r.as_object().is_some_and(|o| !o.is_empty()))
        })
        .unwrap_or_else(|| &file["resources"]);
    player.scan(
        &join(&link.url, "https://video.beeg.com/")?,
        &resources.to_string(),
    );
    player.adaptive = true;
    Ok(())
}

fn spankbang(session: &mut Web<'_>, page: &Page, player: &mut Player) -> Result<(), Error> {
    let key =
        first(rx!(r#"data-streamkey\s*=\s*["']([^"']+)"#), &page.body).ok_or(Error::Invalid)?;
    let url = join(&page.url, "/api/videos/stream")?;
    let cookie = session.cookies().header_for(&url);
    let csrf = cookie.as_ref().and_then(|v| v.to_str().ok()).and_then(|v| {
        v.split("; ")
            .find_map(|c| c.strip_prefix("sb_csrf_session="))
    });
    let mut headers = HeaderMap::new();
    headers.insert(
        "x-requested-with",
        HeaderValue::from_static("XMLHttpRequest"),
    );
    if let Some(token) = csrf {
        headers.insert(
            "x-csrftoken",
            HeaderValue::from_str(token).map_err(|_| Error::Invalid)?,
        );
    }
    let body = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("data", "0")
        .append_pair("id", key)
        .append_pair("sb_csrf_session", csrf.unwrap_or("null"))
        .finish();
    let reply = session.page_with_headers(Method::Post(body), &url, &headers)?;
    validate(&reply)?;
    player.scan(&reply.url, &reply.body);
    Ok(())
}

fn eporner(body: &str) -> Result<String, Error> {
    let id = first(
        rx!(r#"EP\.video\.player\.vid\s*=\s*['"]([a-z0-9_]+)"#),
        body,
    )
    .ok_or(Error::Invalid)?;
    let raw = first(
        rx!(r#"EP\.video\.player\.hash\s*=\s*['"]([a-f0-9]{32})['"]"#),
        body,
    )
    .ok_or(Error::Invalid)?;
    let mut hash = String::new();
    for part in raw.as_bytes().as_chunks::<8>().0 {
        let mut n = u32::from_str_radix(std::str::from_utf8(part).map_err(|_| Error::Invalid)?, 16)
            .map_err(|_| Error::Invalid)?;
        let mut chars = Vec::new();
        loop {
            chars.push(char::from_digit(n % 36, 36).ok_or(Error::Invalid)?);
            n /= 36;
            if n == 0 {
                break;
            }
        }
        hash.extend(chars.into_iter().rev());
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Error::Request)?
        .as_millis();
    Ok(format!(
        "/xhr/video/{id}?hash={hash}&domain=www.eporner.com&pixelRatio=1.0526315789473684&playerWidth=0&playerHeight=0&fallback=false&embed=false&supportedFormats=hls,dash,h265,vp9,av1,mp4&_={now}"
    ))
}
