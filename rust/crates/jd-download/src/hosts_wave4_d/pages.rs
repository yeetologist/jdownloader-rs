use super::{
    Error, HeaderMap, HeaderValue, Item, Link, Method, Page, Url, Value, Web, decode, delay, first,
    forms, header, join, rx, size, status,
};
use md5::{Digest, Md5};

pub(super) fn checked(p: Page) -> Result<Page, Error> {
    let b = &p.body;
    if matches!(p.status, 404 | 410) {
        return Err(Error::NotFound);
    }
    if rx!(r#"cf-chl-|cf-turnstile|challenge-platform|g-recaptcha|h-captcha|securimage_show\.php|captcha required|"captcha"\s*:\s*(?:1|true)"#).is_match(b){return Err(Error::CaptchaRequired)}
    if rx!(r"premium (?:members )?only|account required|login required|you do not have the required privileges|>\s*(?:No access|Access denied)").is_match(b){return Err(Error::AccountRequired)}
    if !(200..300).contains(&p.status) {
        return Err(status(p.status));
    }
    if rx!(r"This video (?:was deleted|is no longer available|does not exist or has been removed|is not available)|>\s*(?:video|photo|album) not found|The (?:video|photo) could not be found|Video processing failed|<title>\s*(?:EroProfile|IMDb Video Player:|FastShare\.[a-z]+)\s*</title>|Error with fetching video|Soubor byl smazán|file (?:has been deleted|not found)").is_match(b){return Err(Error::NotFound)}
    if rx!(r"Please, call later|100% FREE slotů|Využijte PROFI|too many requests").is_match(b) {
        return Err(delay(300));
    }
    if rx!(r"FREE (?:můžete|muzete) stahovat jen jeden|/free-stahovani").is_match(b) {
        return Err(delay(60));
    }
    if let Some(s) = first(rx!(r"please wait\s+([0-9]+)\s*sec"), b).and_then(|n| n.parse().ok()) {
        return Err(delay(s));
    }
    if rx!(r"private (?:file|video)|downloads are not allowed|password required").is_match(b) {
        return Err(Error::Restricted);
    }
    Ok(p)
}
pub(super) fn get(web: &mut Web<'_>, url: &Url) -> Result<Page, Error> {
    checked(web.page(Method::Get, url)?)
}
fn json(b: &str) -> Result<Value, Error> {
    serde_json::from_str(b).map_err(|_| Error::Protocol)
}
fn embedded(b: &str, key: &str) -> Result<Value, Error> {
    let (_, tail) = b.split_once(key).ok_or(Error::Protocol)?;
    let start = tail.find('{').ok_or(Error::Protocol)?;
    serde_json::Deserializer::from_str(&tail[start..])
        .into_iter::<Value>()
        .next()
        .ok_or(Error::Protocol)?
        .map_err(|_| Error::Protocol)
}
fn title(b: &str) -> Option<&str> {
    first(rx!(r"<title>([^<]+)</title>"), b)
}
fn og(b: &str) -> Option<&str> {
    first(
        rx!(r#"property=["']og:title["']\s+content=["']([^"']+)"#),
        b,
    )
}
fn ext(name: &str, suffix: &str) -> String {
    let name = name.trim();
    if name.to_ascii_lowercase().ends_with(suffix) {
        name.to_owned()
    } else {
        format!("{name}{suffix}")
    }
}
fn media_name(name: &str, u: &Url, default: &str) -> String {
    let suffix = first(
        rx!(r"(\.(?:jpe?g|png|webp|gif|mp4|m4v|webm|mov))$"),
        u.path(),
    )
    .unwrap_or(default);
    ext(name, suffix)
}

pub(super) fn load(l: &Link, web: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    web.check()?;
    match l.site {
        "fantasymassage.com" => return Err(Error::AccountRequired),
        "eroprofile.com" => web.seed_domain(l.site, "lang", "en"),
        "download.ru" => return russian(l, web, download),
        "akirabox.com" if !download => {
            let mut u = join(&l.url, "https://akirabox.com/api/files")?;
            u.query_pairs_mut().append_pair("url", l.url.as_str());
            let data = json(&get(web, &u)?.body)?;
            return Ok(Item {
                name: data["name"].as_str().ok_or(Error::Protocol)?.into(),
                size: data["size"].as_str().and_then(|s| size(s, Some(true))),
                ..Item::default()
            });
        }
        _ => {}
    }
    let p = match get(web, &l.url) {
        Err(Error::Restricted) if l.site == "eroprofile.com" => return Err(Error::AccountRequired),
        r => r?,
    };
    let mut item = Item {
        name: l.id.clone(),
        ..Item::default()
    };
    let b = &p.body;
    match l.site {
        "streamflash.sx" => forms::stream(l, web, &p, download, &mut item)?,
        "eroprofile.com" => ero(l, &p, &mut item)?,
        "f2h.io" => forms::f2h(web, &p, download, &mut item)?,
        "fyptt.to" => {
            item.name = slug(l);
            let embed = first(rx!(r#"data-src-no-ap\s*=\s*["']([^"']*fileid=[^"']+)"#), b)
                .ok_or(Error::Protocol)?;
            let player = get(web, &join(&p.url, embed)?)?;
            item.direct(&player.url, source(&player.body).ok_or(Error::Protocol)?)?;
        }
        "loadvid.com" => {
            item.name = og(b).map_or_else(|| ext(&l.id, ".mp4"), str::to_owned);
            if download {
                let raw =
                    first(rx!(r#"const\s+newUrl\s*=\s*['"]([^'"]+)"#), b).ok_or(Error::Protocol)?;
                if !rx!(r"\.mp4(?:$|\?)").is_match(raw) {
                    return Err(Error::Unsupported);
                }
                item.direct(&p.url, raw)?;
            }
        }
        "imdb.com" => imdb(l, &p, &mut item)?,
        "definebabe.com" | "definefetish.com" => define(l, web, &p, &mut item)?,
        "uploadg.com" => upload(b, download, &mut item)?,
        "vids.st" => vids(l, &p, &mut item)?,
        "megaup.cc" => mega(web, &p, download, &mut item)?,
        "fastshare.cloud" => forms::fast(web, &p, download, &mut item)?,
        _ => forms::generate(l, web, &p, download, &mut item)?,
    }
    Ok(item)
}

fn slug(l: &Link) -> String {
    ext(
        &l.url
            .path()
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or(&l.id)
            .replace('-', " "),
        ".mp4",
    )
}
fn source(b: &str) -> Option<&str> {
    first(rx!(r#"(?:<source\s+src\s*=|\bfile\s*:)\s*['"]([^'"]+)"#), b)
}
fn ero(l: &Link, p: &Page, item: &mut Item) -> Result<(), Error> {
    let b = &p.body;
    let name = first(rx!(r"Title:\s*</th>\s*<td>([^<]+)"), b)
        .or_else(|| title(b))
        .unwrap_or(&l.id)
        .trim()
        .trim_start_matches("EroProfile - ")
        .trim_end_matches(" - EroProfile");
    let photo = l.url.path().contains("/photos/");
    let raw = if photo {
        first(
            rx!(r#"(?:viewPhotoContainer|photo-container)["']>\s*<a\s+href=["']([^'"]+)"#),
            b,
        )
        .or_else(|| first(rx!(r#"photoPlayer["']\s+src=["']([^'"]+)"#), b))
    } else {
        source(b)
    };
    if raw.is_none() && b.contains("boxCnt message-text-box") {
        return Err(Error::Restricted);
    }
    let u = join(&p.url, raw.ok_or(Error::Protocol)?)?;
    item.name = media_name(name, &u, if photo { ".jpg" } else { ".m4v" });
    item.media = Some(u);
    Ok(())
}

fn russian(l: &Link, web: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    web.seed_domain(l.site, "locale", "en");
    let u = join(&l.url, &format!("https://download.ru/files/{}.json", l.id))?;
    let mut headers = HeaderMap::new();
    headers.insert(
        header::ACCEPT,
        HeaderValue::from_static("application/json, text/plain, */*"),
    );
    web.set_last_url(Some(l.url.clone()));
    let p = web.page_with_headers(Method::Get, &u, &headers)?;
    if p.status == 403 {
        return Err(Error::AccountRequired);
    }
    let data = json(&checked(p)?.body)?;
    let obj = data.get("object").ok_or(Error::Protocol)?;
    if obj["is_dir"] == true {
        return Err(Error::NotFound);
    }
    let mut item = Item {
        name: obj["name"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or(&l.id)
            .to_owned(),
        size: obj["size"]
            .as_u64()
            .or_else(|| obj["size"].as_str()?.parse().ok())
            .filter(|n| *n > 0),
        ..Item::default()
    };
    if download {
        let mut media = join(&u, obj["secure_url"].as_str().ok_or(Error::Protocol)?)?;
        media.query_pairs_mut().append_pair(
            "inline",
            if obj["inline"] == true {
                "true"
            } else {
                "false"
            },
        );
        item.media = Some(media);
    }
    Ok(item)
}

fn picture<'a>(v: &'a Value, id: &str) -> Option<&'a Value> {
    match v {
        Value::Object(m)
            if m.get("id")
                .and_then(Value::as_str)
                .is_some_and(|s| s.eq_ignore_ascii_case(id)) =>
        {
            Some(v)
        }
        Value::Object(m) => m.values().find_map(|val| picture(val, id)),
        Value::Array(a) => a.iter().find_map(|val| picture(val, id)),
        _ => None,
    }
}
fn imdb(l: &Link, p: &Page, item: &mut Item) -> Result<(), Error> {
    let b = &p.body;
    let data = embedded(b, "__NEXT_DATA__")?;
    if l.url.path().starts_with("/video/") {
        let list = data
            .pointer("/props/pageProps/videoPlaybackData/video/playbackURLs")
            .and_then(Value::as_array)
            .ok_or(Error::Protocol)?;
        let raw = list
            .iter()
            .find_map(|v| {
                let kind = v["mimeType"]
                    .as_str()
                    .or_else(|| v["videoMimeType"].as_str())?;
                if !rx!(r"^(?:video/)?mp4$").is_match(kind) {
                    return None;
                }
                v["url"].as_str().filter(|s| !s.is_empty())
            })
            .ok_or(Error::Unsupported)?;
        item.direct(&p.url, raw)?;
        item.name = ext(
            &title(b).map_or_else(|| l.id.clone(), |t| format!("{}_{}", l.id, t)),
            ".mp4",
        );
    } else {
        let obj = picture(&data, &format!("rm{}", l.id)).ok_or(Error::NotFound)?;
        let name = obj
            .pointer("/titles/0/titleText/text")
            .and_then(Value::as_str)
            .unwrap_or(&l.id);
        let artist = first(rx!(r#"itemprop=['"]url['"]>([^<]+)"#), b)
            .map_or_else(String::new, |s| format!("{s}_"));
        let u = join(&p.url, obj["url"].as_str().ok_or(Error::Protocol)?)?;
        item.name = media_name(&format!("{artist}{}_{name}", l.id), &u, ".jpg");
        item.media = Some(u);
    }
    Ok(())
}

fn define(l: &Link, web: &mut Web<'_>, p: &Page, item: &mut Item) -> Result<(), Error> {
    let b = &p.body;
    item.name = first(rx!(r#"<div id=["']sp["']>\s*<b>([^<]+)"#), b)
        .or_else(|| og(b))
        .or_else(|| title(b))
        .map_or_else(|| slug(l), |s| ext(s, ".mp4"));
    if let Some(raw) = first(rx!(r"(/player/get_video\.php\?q=[0-9]+p)"), b) {
        return item.direct(&p.url, raw);
    }
    let id = first(
        rx!(r#"(?:video_id=|comment_object_id['"]\s+value=["']|['"]video_id['"]\s*:\s*)([0-9]+)"#),
        b,
    )
    .ok_or(Error::Protocol)?;
    let cfg = get(web, &join(&p.url, &format!("/player/config.php?id={id}"))?)?;
    let data = json(&cfg.body)?;
    let raw = data["video_alt_url"]
        .as_str()
        .filter(|s| !s.is_empty())
        .or_else(|| data["video_url"].as_str())
        .ok_or(Error::Protocol)?;
    item.direct(&p.url, raw)
}
fn upload(b: &str, download: bool, item: &mut Item) -> Result<(), Error> {
    let data = embedded(b, "window.bootstrapData")?;
    let link = data
        .pointer("/loaders/shareableLinkPage/link")
        .ok_or(Error::Protocol)?;
    let entry = &link["entry"];
    if !entry["deleted_at"].is_null() {
        return Err(Error::NotFound);
    }
    item.name = entry["name"].as_str().ok_or(Error::Protocol)?.into();
    item.size = entry["file_size"].as_u64();
    if download {
        if entry["is_paid"] == true || link["is_paid"] == true {
            return Err(Error::AccountRequired);
        }
        return Err(Error::CaptchaRequired);
    }
    Ok(())
}
fn vids(l: &Link, p: &Page, item: &mut Item) -> Result<(), Error> {
    let b = &p.body;
    let config = embedded(b, "playerConfig").unwrap_or_default();
    item.name = config["videoName"]
        .as_str()
        .or_else(|| first(rx!(r"<h1[^>]*>([^<]+)"), b))
        .map_or_else(|| ext(&l.id, ".mp4"), str::to_owned);
    item.size = first(rx!(r"\|\s*([\d.]+\s*\w+)\s*\|"), b).and_then(|s| size(s, Some(true)));
    if let Some(raw) = first(rx!(r#"download-video-btn["'][^<]*href=["']([^"']+)"#), b)
        .or_else(|| config["videoUrl"].as_str())
    {
        item.direct(&p.url, raw)?;
    }
    Ok(())
}
fn mega(web: &mut Web<'_>, p: &Page, download: bool, item: &mut Item) -> Result<(), Error> {
    let b = &p.body;
    if let Some(name) = first(rx!(r"Filename:\s*<span>([^<]+)"), b).or_else(|| title(b)) {
        item.name = decode(name.trim());
        if rx!(r"Duration:\s*<span>\s*00:02:50").is_match(b)
            && u128::from_be_bytes(Md5::digest(item.name.as_bytes()).into())
                == 0x28c1_6e29_44c2_b8e6_16cf_3f8d_0477_30ce
        {
            return Err(Error::NotFound);
        }
    }
    let tokens: Vec<_> = rx!(r#"data-url=["']([^"']+)"#)
        .captures_iter(b)
        .filter_map(|c| c.get(1))
        .collect();
    let mut best = None;
    let mut count = 0;
    for c in rx!(r"Filesize:\s*<span>([^<]+)").captures_iter(b) {
        let n = c.get(1).and_then(|m| size(m.as_str(), Some(true)));
        if n > item.size {
            item.size = n;
            best = tokens.get(count);
        }
        count += 1;
    }
    if download {
        if tokens.len() != count {
            return Err(Error::Protocol);
        }
        let token = best.ok_or(Error::Protocol)?.as_str();
        let base = join(&p.url, &format!("https://m3g.megaup.cc/dl/{token}/"))?;
        get(web, &join(&base, "check")?)?;
        item.direct(&base, "download")?;
    }
    Ok(())
}
