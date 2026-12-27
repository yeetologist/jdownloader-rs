use super::{
    Entry, Error, HashSet, Result, State, Url, Value, absolute, decode, field, first, join, json,
    leaf, list, matches, rx, url_name,
};

fn id(v: &Value) -> Result<String> {
    match v {
        Value::Number(n) => Ok(n.to_string()),
        Value::String(s) if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) => Ok(s.clone()),
        _ => Err(Error::Protocol),
    }
}

pub(super) fn civitai(s: &mut State<'_>, url: &Url) -> Result<()> {
    let (kind, tail) = url
        .path()
        .trim_start_matches('/')
        .split_once('/')
        .ok_or(Error::InvalidUrl)?;
    let key = tail
        .split('/')
        .next()
        .filter(|v| !v.is_empty())
        .ok_or(Error::InvalidUrl)?;
    let base = "https://civitai.com/api/v1";
    if kind == "models" {
        let data = json(&s.get(absolute(&format!("{base}/models/{key}"))?)?)?;
        let wanted = url
            .query_pairs()
            .find(|(k, _)| k == "modelVersionId")
            .map(|(_, v)| v);
        let versions = data["modelVersions"].as_array().ok_or(Error::Protocol)?;
        let selected = versions
            .iter()
            .find(|v| wanted.is_some() && id(&v["id"]).ok().as_deref() == wanted.as_deref());
        for v in versions
            .iter()
            .filter(|v| selected.is_none_or(|one| std::ptr::eq(*v, one)))
        {
            s.title = Some(format!("{} - {}", field(&data, "name")?, field(v, "name")?));
            version(s, v)?;
            if s.full() {
                break;
            }
        }
        if selected.is_none() && versions.len() > 1 {
            s.title = Some(field(&data, "name")?.to_owned());
        }
        return Ok(());
    }
    let mut next = absolute(&format!("{base}/images"))?;
    let key = percent_encoding::percent_decode_str(key)
        .decode_utf8()
        .map_err(|_| Error::InvalidUrl)?;
    if kind == "user" {
        next.query_pairs_mut()
            .append_pair("username", &key)
            .append_pair("limit", "50");
    } else {
        next.query_pairs_mut().append_pair("postId", &key);
    }
    next.query_pairs_mut().append_pair("nsfw", "X");
    s.title = Some(key.into_owned());
    let mut visited = HashSet::new();
    while visited.insert(next.clone()) && s.pages < s.options.max_pages {
        let data = json(&s.get(next.clone())?)?;
        let before = s.items.len();
        for image in list(&data, "items") {
            let direct = absolute(field(image, "url")?)?;
            let iid = id(&image["id"])?;
            s.add(
                &format!("https://civitai.com/images/{iid}"),
                url_name(leaf(&direct)),
            )?;
            if s.full() {
                return Ok(());
            }
        }
        if s.items.is_empty() {
            return Err(Error::NotFound);
        }
        let Some(raw) = data["metadata"]["nextPage"].as_str() else {
            break;
        };
        if kind == "posts" || s.items.len() == before || s.pages >= s.options.max_pages {
            break;
        }
        next = join(&next, raw)?;
        if next.host_str() != Some("civitai.com") || next.path() != "/api/v1/images" {
            return Err(Error::Restricted);
        }
        s.api.pause(std::time::Duration::from_secs(1));
    }
    Ok(())
}

fn version(s: &mut State<'_>, v: &Value) -> Result<()> {
    for file in list(v, "files") {
        let url = absolute(field(file, "downloadUrl")?)?;
        let raw = field(file, "name")?;
        let mut name = raw.split_once("?token=").map_or(raw, |(n, _)| n).to_owned();
        let ext = match file["mimeType"].as_str() {
            Some("image/jpeg") => "jpg",
            Some("image/png") => "png",
            Some("image/webp") => "webp",
            Some("video/mp4") => "mp4",
            Some("application/zip") => "zip",
            _ => "",
        };
        if !ext.is_empty() && !name.to_ascii_lowercase().ends_with(&format!(".{ext}")) {
            name.push('.');
            name.push_str(ext);
        }
        let bytes = file["sizeKB"].as_number().and_then(|n| {
            n.to_string()
                .split('.')
                .next()?
                .parse::<u64>()
                .ok()?
                .checked_mul(1024)
        });
        s.push(
            Entry::new(url)
                .with_name(Some(name))
                .with_size(bytes)
                .with_subdir(s.title.clone()),
        );
        if s.full() {
            return Ok(());
        }
    }
    for image in list(v, "images") {
        let raw = field(image, "url")?;
        let direct = absolute(raw)?;
        let name = url_name(leaf(&direct));
        let url = if let Some(i) = first(rx!(r"(\d+)\.[a-z]+$"), raw) {
            absolute(&format!("https://civitai.com/images/{i}"))?
        } else {
            direct
        };
        s.push(Entry::new(url).with_name(name).with_subdir(s.title.clone()));
        if s.full() {
            break;
        }
    }
    Ok(())
}

pub(super) fn board(s: &mut State<'_>, url: &Url) -> Result<()> {
    let board = url
        .path()
        .trim_start_matches('/')
        .split('/')
        .next()
        .ok_or(Error::InvalidUrl)?;
    let base = "https://a.4cdn.org";
    if !url.path().contains("/thread/") {
        let body = s.get(absolute(&format!("{base}/{board}/threads.json"))?)?;
        if body.trim_start().starts_with('<') {
            for n in matches(rx!(r#"href=["']thread/(\d+)"#), &body) {
                s.add(&format!("thread/{n}"), None)?;
                if s.full() {
                    break;
                }
            }
            return Ok(());
        }
        let pages = json(&body)?;
        for page in pages.as_array().ok_or(Error::Protocol)?.iter().take(1) {
            for thread in list(page, "threads") {
                let n = id(&thread["no"])?;
                s.add(
                    &format!("https://boards.4channel.org/{board}/thread/{n}"),
                    None,
                )?;
                if s.full() {
                    break;
                }
            }
        }
        return Ok(());
    }
    let n = leaf(url);
    let mut long = board.to_owned();
    if s.options.max_pages > 1 {
        let boards = json(&s.get(absolute("https://a.4cdn.org/boards.json")?)?)?;
        if let Some(name) = list(&boards, "boards")
            .find(|v| v["board"] == board)
            .and_then(|v| v["title"].as_str())
        {
            name.clone_into(&mut long);
        }
    }
    s.title = Some(format!("4chan.org - {long} - {n}"));
    let body = s.get(absolute(&format!("{base}/{board}/thread/{n}.json"))?)?;
    if body.trim_start().starts_with('<') {
        for link in matches(
            rx!(
                r#"href=["']((?:https?:)?//(?:i\.4cdn\.org|is\d*\.4chan\.org|images\.4chan\.org)/\w+/(?:src/)?\d+\.(?:gif|jpg|png|webm))"#
            ),
            &body,
        ) {
            s.add(link, None)?;
            if s.full() {
                break;
            }
        }
        return Ok(());
    }
    for post in list(&json(&body)?, "posts").filter(|v| !v["md5"].is_null()) {
        let tim = id(&post["tim"])?;
        let ext = post["ext"].as_str().map_or("", |x| x);
        if !rx!(r"^(?:\.[a-z0-9]+)?$").is_match(ext) {
            return Err(Error::Protocol);
        }
        let name = post["filename"]
            .as_str()
            .filter(|n| !n.is_empty())
            .map_or(tim.as_str(), |x| x);
        let media = absolute(&format!("https://i.4cdn.org/{board}/{tim}{ext}"))?;
        s.push(
            Entry::new(media)
                .with_name(Some(format!("{name}{ext}")))
                .with_size(post["fsize"].as_u64()),
        );
        if s.full() {
            break;
        }
    }
    Ok(())
}

pub(super) fn blogger(s: &mut State<'_>, b: &str) -> Result<()> {
    let start = rx!(r"var\s+VIDEO_CONFIG\s*=\s*")
        .find(b)
        .ok_or(Error::Protocol)?
        .end();
    let cfg = serde_json::Deserializer::from_str(&b[start..])
        .into_iter::<Value>()
        .next()
        .ok_or(Error::Protocol)?
        .map_err(|_| Error::Protocol)?;
    let name = field(&cfg, "iframe_id")?;
    let streams = cfg["streams"].as_array().ok_or(Error::Protocol)?;
    for stream in streams {
        let suffix = if streams.len() == 1 {
            String::new()
        } else {
            format!("_{}", id(&stream["format_id"])?)
        };
        s.push(
            Entry::new(absolute(field(stream, "play_url")?)?)
                .with_name(Some(format!("{name}{suffix}.mp4"))),
        );
        if s.full() {
            break;
        }
    }
    Ok(())
}

pub(super) fn chip(s: &mut State<'_>, url: &Url, b: &str) -> Result<()> {
    let article = matches(
        rx!(r#"<script[^>]*type=["']application/ld\+json["'][^>]*>(.*?)</script>"#),
        b,
    )
    .filter_map(|v| json(v).ok())
    .find(|v| v["@type"] == "NewsArticle")
    .ok_or(Error::NotFound)?;
    let title = article["headline"]
        .as_str()
        .filter(|t| !t.is_empty())
        .map_or_else(
            || {
                leaf(url)
                    .rsplit_once('_')
                    .map_or_else(String::new, |(v, _)| v.to_owned())
            },
            |v| {
                decode(v)
                    .trim()
                    .trim_start_matches("Bildergalerie: ")
                    .to_owned()
            },
        );
    s.title = Some(title.clone());
    let mut seen = HashSet::new();
    let images = &article["image"];
    let entries = images
        .as_array()
        .map_or_else(|| std::slice::from_ref(images), Vec::as_slice);
    for image in entries {
        let Ok(raw) = field(image, "url") else {
            continue;
        };
        let base = raw.split_once('?').map_or(raw, |(v, _)| v);
        if !seen.insert(base) {
            continue;
        }
        let ext = first(rx!(r"(\.[a-z0-9]+)$"), base).map_or(".jpg", |v| v);
        s.add(raw, Some(format!("{title}_{:03}{ext}", seen.len())))?;
        if s.full() {
            break;
        }
    }
    Ok(())
}
