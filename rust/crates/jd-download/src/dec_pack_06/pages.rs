use super::{
    Error, HeaderMap, HeaderValue, List, Method, Result, Url, Web, base64, checked, data, decode,
    decoded, field, first, get, parse, parse_http_url, referer_headers, request, rx, site_host,
    size,
};

fn og(s: &str) -> Option<&str> {
    first(
        rx!(r#"(?:property|name)\s*=\s*["'](?:og:)?title["'][^>]*content\s*=\s*["']([^"']+)"#),
        s,
    )
}
fn title(s: &str) -> Option<&str> {
    first(rx!(r"<title>\s*([^<]+)"), s)
}
pub(super) fn crawl(site: &str, w: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    if site == "gta5-mods.com" {
        return gta(w, out);
    }
    if site == "hdporn92.com"
        && rx!(
            r"^/(?:actors|categories|contact-us|dmca|feed|tags|wp-content|wp-includes|wp-json)/?$"
        )
        .is_match(out.source.path())
    {
        return Err(Error::NotFound);
    }
    let s = get(w, out.source.as_str())?;
    if rx!(r#"class="missing"|/player/error\.jpg|>\s*404 Not Found\s*<|This video does not exist!|>\s*Video Not Found\s*<"#).is_match(&s){return Err(Error::NotFound)}
    match site {
        "warez-world.org" | "ddl-mdh.org" => {
            if out.source.path().starts_with("/link/") {
                return Err(Error::CaptchaRequired);
            }
            out.title(title(&s));
            let pass = first(
                rx!(r#"Passwor[td]:\s*(?:</div>\s*<div class="ui2">|</span>)\s*([^<]+)"#),
                &s,
            )
            .map(str::trim)
            .filter(|p| !p.eq_ignore_ascii_case("Kein Passwort"));
            out.matches(&s, rx!(r#"href\s*=\s*"(/link/\d+/\d+)""#));
            for e in &mut out.items {
                e.password = pass.map(decode);
            }
        }
        "girlswithmuscle.com" => {
            let raw =
                first(rx!(r#"<a href="([^"]+)">Link to full-size"#), &s).ok_or(Error::NotFound)?;
            let ext = first(rx!(r"(\.[a-z0-9]+)$"), raw).unwrap_or_default();
            let name = format!("{} {}{ext}", out.last(), title(&s).unwrap_or_default());
            out.add(raw, Some(&name));
        }
        "goldesel.bz" => return gold(w, out, &s),
        "gloria.tv" => gloria(out, &s),
        "draplay.info" => return gogo(w, out, &s),
        "hamburg1.de" => hamburg(out, &s),
        "hdporn92.com" => {
            out.title(og(&s));
            for re in [
                rx!(r#"<a\s+class="button"[^>]+href\s*=\s*"([^"]+)"[^>]*>[^<]*Server \d+"#),
                rx!(r#"<a[^>]+href="([^"]+)"[^>]+rel="noopener""#),
                rx!(r#"<iframe\s+src="(https?://[^"]+)""#),
            ] {
                out.matches(&s, re);
                if !out.items.is_empty() {
                    break;
                }
            }
            out.matches(&s, rx!(r#"itemprop="embedURL"[^>]+content="([^"]+)""#));
        }
        "hi-living.de" => return living(w, out, s),
        "highporn.net" | "javhub.net" => return high(w, out, &s, site == "javhub.net"),
        "hitbdsm.com" => {
            let html = first(rx!(r"q=([a-z0-9_/+=%-]+)"), &s)
                .and_then(base64)
                .ok_or(Error::Protocol)?;
            if let Some(c) =
                rx!(r#"src="(https?://[^"]+\.mp4)"[^>]*label="(\d+p)""#).captures(&decode(&html))
            {
                out.add(
                    &c[1],
                    Some(&format!("{}_{}.mp4", out.last().replace('-', " "), &c[2])),
                );
            }
        }
        "homemade-voyeur.com" => return homemade(w, out, &s),
        _ => return Err(Error::Unsupported),
    }
    Ok(())
}
fn gta(w: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    if matches!(
        out.last(),
        "day"
            | "tags"
            | "most-downloaded"
            | "week"
            | "highest-rated"
            | "month"
            | "most-liked"
            | "latest-uploads"
    ) {
        return Err(Error::NotFound);
    }
    let mut u = out.source.clone();
    let mut bytes = None;
    for _ in 0..2 {
        let p = w.page_with_headers(Method::Get, &u, &referer_headers(out.source))?;
        if let Some(c) = rx!(r"Due to a high number of requests .*?for (\d+) (minute|second|hour)")
            .captures(&p.body)
        {
            let unit = match &c[2] {
                "hour" => 3600,
                "minute" => 60,
                _ => 1,
            };
            return Err(Error::RateLimited(
                c[1].parse::<u64>()
                    .ok()
                    .map(|n| std::time::Duration::from_secs(n.saturating_mul(unit))),
            ));
        }
        let s = checked(p.status, p.body)?;
        bytes = bytes.or_else(|| {
            first(rx!(r#"class="file-size"[^>]*>,\s*([^<]+)"#), &s).and_then(|s| size(s, None))
        });
        let tag = rx!(r#"<a\s+[^>]*class\s*=\s*"btn btn-primary btn-download"[^>]*>"#)
            .find(&s)
            .ok_or(Error::NotFound)?;
        let raw = first(rx!(r#"href\s*=\s*"([^"]+)""#), tag.as_str()).ok_or(Error::Protocol)?;
        u = parse_http_url(raw, Some(&u)).ok_or(Error::Protocol)?;
        if u.host_str() == Some("files.gta5-mods.com") && u.path().starts_with("/uploads/") {
            let name = u
                .path()
                .rsplit('/')
                .next()
                .and_then(|s| s.split_once('-'))
                .map(|(_, s)| decoded(s));
            if let Some(e) = out.add(u.as_str(), name.as_deref()) {
                e.size = bytes;
            }
            return Ok(());
        }
        if site_host(&u) != Some("gta5-mods.com") {
            return Err(Error::Protocol);
        }
    }
    Err(Error::Protocol)
}
fn gold(w: &mut Web<'_>, out: &mut List<'_>, s: &str) -> Result<()> {
    out.title(first(rx!(r">\s*Release\s*:\s*([^<>]+)<"), s).or_else(|| title(s)));
    let mut h = HeaderMap::new();
    h.insert(
        "x-requested-with",
        HeaderValue::from_static("XMLHttpRequest"),
    );
    w.seed_domain(
        out.source.host_str().ok_or(Error::InvalidUrl)?,
        "__utmt",
        "1",
    );
    let target = out.source.join("/res/links").map_err(|_| Error::Protocol)?;
    for c in rx!(r#"\bdata\s*=\s*"([^"]+)""#)
        .captures_iter(s)
        .take(out.options.max_pages)
    {
        if out.full() {
            break;
        }
        let body = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("data", &c[1])
            .finish();
        let r = request(w, target.as_str(), Method::Post(body), &h)?;
        if r.contains("captchaWait") || r.contains("Sekunden</strong> warten") {
            return Err(Error::RateLimited(None));
        }
        out.matches(&r, rx!(r#"url\s*=\s*"(https?[^"]+)""#));
    }
    Ok(())
}
fn gogo(w: &mut Web<'_>, out: &mut List<'_>, s: &str) -> Result<()> {
    if out.source.path().starts_with("/videos/") {
        out.matches(
            s,
            rx!(r#"(https?://[^/"' <>]+/(?:play|streaming)\.php\?id=[^"' <>]+)"#),
        );
        return Ok(());
    }
    let query = |k: &str| {
        out.source
            .query_pairs()
            .find(|(key, _)| key == k)
            .map(|(_, v)| v.into_owned())
    };
    let id = query("id");
    out.title(
        query("title")
            .as_deref()
            .or_else(|| title(s))
            .or(id.as_deref()),
    );
    for c in rx!(r#"data-video="(https?://[^"]+)""#).captures_iter(s) {
        if !id
            .as_ref()
            .is_some_and(|i| c[1].contains(&format!("id={i}")))
        {
            out.add(&c[1], None);
        }
    }
    let download;
    let html = if out.source.path() != "/download" && id.is_some() && !out.full() {
        let mut u = out.source.clone();
        u.set_path("/download");
        download = get(w, u.as_str())?;
        &download
    } else {
        s
    };
    for c in rx!(r#"class="dowload"[^>]*>\s*<a\s*href="(https?://[^"]+)""#).captures_iter(html) {
        if out.full() {
            break;
        }
        let link = first(rx!(r"download\.php\?url=(.+)"), &c[1]).and_then(base64);
        out.add(link.as_deref().unwrap_or(&c[1]), None);
    }
    Ok(())
}
fn living(w: &mut Web<'_>, out: &mut List<'_>, mut s: String) -> Result<()> {
    out.title(title(&s).or_else(|| Some(out.source.path())));
    let mut counts = std::collections::HashMap::new();
    for c in rx!(r"wppa-album=(\d+)").captures_iter(&s) {
        *counts.entry(c[1].to_owned()).or_insert(0usize) += 1;
    }
    let album = counts.into_iter().max_by_key(|(_, n)| *n).map(|(a, _)| a);
    let post = first(rx!(r"wppa-fromp=(\d+)"), &s).map(str::to_owned);
    for page in 1..=out.options.max_pages {
        for c in rx!(r#"(https?://[^/]+/wp-content/uploads/wppa/(?:thumbs/)?\d+/[^'"<>]*\.jpg)"#)
            .captures_iter(&s)
        {
            out.add(&c[1].replace("/wppa/thumbs/", "/wppa/"), None);
            if out.full() {
                return Ok(());
            }
        }
        let (Some(album), Some(post)) = (&album, &post) else {
            break;
        };
        if page == out.options.max_pages || !s.contains(&format!("wppa-page={}", page + 1)) {
            break;
        }
        let path = format!(
            "/wp-admin/admin-ajax.php?action=wppa&wppa-action=render&wppa-size=640&wppa-moccur=1&wppa-fromp={post}&lang=de&cover=0&album={album}&occur=1&wppa-page={}&lang=de&resp=1",
            page + 1
        );
        s = get(
            w,
            out.source
                .join(&path)
                .map_err(|_| Error::Protocol)?
                .as_str(),
        )?;
    }
    Ok(())
}
fn gloria(out: &mut List<'_>, s: &str) {
    let title = og(s).or_else(|| title(s)).unwrap_or_default();
    out.title(Some(title));
    let html = decode(s).replace('\\', "");
    if let Some(c) = rx!(r"(mp3|m4a|src):'(https?://[^']+)'").captures(&html) {
        let ext = if &c[1] == "src" { "mp3" } else { &c[1] };
        out.add(
            &c[2].replace("/l&sum=", "%2fl&sum="),
            Some(&format!("{title}_{ext}_0.{ext}")),
        );
    }
    for re in [
        rx!(r#""(https?://[a-z0-9.-]+\.gloria\.tv/[a-z0-9-]+/mediafile[^"]+)""#),
        rx!(r#"type="video/mp4[^"]*" src="(https?://[^"]+)""#),
    ] {
        if !re.is_match(s) {
            continue;
        }
        for c in re.captures_iter(s) {
            if out.full() {
                break;
            }
            let res = ["686x432", "458x288", "228x144", "256x144"]
                .get(out.items.len())
                .copied()
                .unwrap_or("Unknown");
            out.add(&c[1], Some(&format!("{title}_mp4_{res}.mp4")));
        }
        break;
    }
}
fn hamburg(out: &mut List<'_>, s: &str) {
    let mut name = og(s).unwrap_or_default().to_owned();
    if let Some(date) = first(rx!(r#"class="text-right">[^<]*?(\d\d\.\d\d\.\d{4})"#), s)
        && let Ok(d) = chrono::NaiveDate::parse_from_str(date, "%d.%m.%Y")
    {
        name = format!("{d}_hamburg1_{name}");
    }
    out.title(Some(&name));
    for re in [
        rx!(r#"video\.show\("player"[^)]+"([^"]+)"\)"#),
        rx!(r"(https?://embed\.telvi\.de/\d+/clip/\d+)"),
        rx!(r"videoURL\s*=\s*'(https?://video\.telvi\.de/[^']+)'"),
    ] {
        for c in re.captures_iter(s) {
            if out.full() {
                return;
            }
            let raw = if c[1].starts_with("http") {
                c[1].to_owned()
            } else {
                format!("https://embed.telvi.de/{}", &c[1])
            };
            out.add(
                &raw,
                Some(&format!("{name}_{:02}.mp4", out.items.len() + 1)),
            );
        }
    }
}
fn homemade(w: &mut Web<'_>, out: &mut List<'_>, s: &str) -> Result<()> {
    let name = og(s)
        .or_else(|| first(rx!(r"<title>Your Voyeur (?:Videos|Pics) -\s*([^<]+)"), s))
        .or_else(|| first(rx!(r"<title>(.+?) - Voyeur (?:Videos|Pics) -"), s))
        .or_else(|| first(rx!(r#"class="titlerr"[^>]*>([^<]+)"#), s))
        .unwrap_or_else(|| out.last().trim_end_matches(".html"))
        .trim()
        .to_owned();
    if out.source.path().contains("/tube/gallery/") {
        out.title(Some(&name));
        for c in rx!(r"(https?://(?:www\.)?homemade-voyeur\.com/tube/images/galleries/\d+/\d+/[a-z0-9]{32}\.jpg)").captures_iter(s){
            if out.full(){break}
            out.add(&c[1],Some(&format!("{name} - {:04}.jpg",out.items.len()+1)));
        }
        return Ok(());
    }
    let playlist;
    let html = if let Some(api) = first(
        rx!(r"https?://(api\.slutdrive\.com/homemadevoyeur\.php\?id=\d+&type=v)"),
        s,
    ) {
        playlist = get(w, &format!("https://{api}"))?;
        &playlist
    } else {
        s
    };
    let raw=first(rx!(r#"(https?://(?:hosted\.yourvoyeurvideos\.com/videos/\d+\.flv|[a-z0-9]+\.yourvoyeurvideos\.com/mp4/\d+\.mp4))"#),html)
    .or_else(||first(rx!(r#"file=(https?[^&"']+)"#),html).filter(|s|!s.contains(".jpg")))
    .or_else(||first(rx!(r#"<source[^>]+src=["']([^"']+\.mp4[^"']*)"#),html))
    .or_else(||first(rx!(r#"var playlist\s*=\s*\[[^\]]*?(https?://[^'"}\]\s]+)"#),html)).ok_or(Error::NotFound)?;
    let ext = raw
        .split('?')
        .next()
        .and_then(|s| s.rsplit_once('.'))
        .map_or("mp4", |(_, e)| e);
    out.add(raw, Some(&format!("{name}.{ext}")));
    Ok(())
}
fn high(w: &mut Web<'_>, out: &mut List<'_>, s: &str, jav: bool) -> Result<()> {
    if w.last_url()
        .is_some_and(|u| u.path().contains("/error/video_missing"))
    {
        return Err(Error::NotFound);
    }
    let name = first(rx!(r"<title>\s*Watch Free Jav\s+(.*?)\s+from Javhub"), s)
        .or_else(|| og(s))
        .unwrap_or_else(|| out.last())
        .to_owned();
    out.title(Some(&name));
    if let Some(raw) = first(rx!(r#""file":\s*"(https?://[^"]+\.mp4[^"]*)"#), s) {
        out.add(raw, Some(&format!("{name}.mp4")));
        return Ok(());
    }
    let re = if jav {
        rx!(r#"<button[^>]*class="[^"]*playbtn[^"]*"[^>]*data-src="([^"]+)"[^>]*>(.*?)</button>"#)
    } else {
        rx!(r#"data-src\s*=\s*"([^"]+)""#)
    };
    let width = re.find_iter(s).count().to_string().len();
    for (i, c) in re.captures_iter(s).enumerate() {
        if out.full() {
            break;
        }
        let suffix = if jav {
            rx!(r"<[^>]+>")
                .replace_all(&c[2], " ")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        } else {
            format!("{:0width$}", i + 1)
        };
        let raw = if c[1].starts_with("http") {
            c[1].to_owned()
        } else {
            play(w, out.source, &c[1], jav)?
        };
        out.add(&raw, Some(&format!("{name}_{suffix}.mp4")));
    }
    Ok(())
}
fn play(w: &mut Web<'_>, source: &Url, key: &str, jav: bool) -> Result<String> {
    const RESPONSE: &str = "efghijkmnopqrstuvwxyz1789ABCDEFGHJKLNMPQRSTUVWX23456YZabcd";
    const REQUEST: &[u8] = b"JKLNMPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz123456789ABCDEFGH";
    let mut h = referer_headers(source);
    let (encoded, alphabet) = if jav {
        h.insert(
            "x-requested-with",
            HeaderValue::from_static("XMLHttpRequest"),
        );
        let param = key
            .chars()
            .map(|c| {
                RESPONSE
                    .find(c)
                    .and_then(|i| REQUEST.get(i))
                    .copied()
                    .map(char::from)
            })
            .collect::<Option<String>>()
            .ok_or(Error::Protocol)?;
        let v = data(&request(
            w,
            "https://javhub.net/playapi",
            Method::Post(format!("data={param}")),
            &h,
        )?)?;
        (field(&v["playurl"])?.to_owned(), RESPONSE)
    } else {
        let url = format!(
            "https://play.openhub.tv/playurl?random={}",
            chrono::Utc::now().timestamp()
        );
        let form = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("v", key)
            .append_pair("s", "highporn")
            .finish();
        (
            request(w, &url, Method::Post(form), &h)?,
            "789ABCDEFGHJKLNMPQRSTUVWX23456YZabcdefghijkmnopqrstuvwxyz1",
        )
    };
    if encoded.len() > 16384 {
        return Err(Error::Protocol);
    }
    let mut bytes = Vec::<u8>::new();
    for c in encoded.trim().chars() {
        let mut carry = alphabet.find(c).ok_or(Error::Protocol)?;
        for b in &mut bytes {
            carry += usize::from(*b) * alphabet.len();
            *b = carry.to_le_bytes()[0];
            carry >>= 8;
        }
        if carry != 0 {
            bytes.push(carry.to_le_bytes()[0]);
        }
    }
    bytes.reverse();
    Ok(parse(std::str::from_utf8(&bytes).map_err(|_| Error::Protocol)?)?.into())
}
