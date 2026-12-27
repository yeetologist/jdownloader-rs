use super::{
    Entry, Error, Result, State, Url, Value, absolute, field, first, join, json, leaf, list,
    matches, on_domain, rx, title,
};

pub(super) fn cdvs(s: &mut State<'_>, url: &Url) -> Result<()> {
    let api = absolute(&format!(
        "https://emb.cd-vs.com/api/get-video?id={}&counter=0&prev_id=",
        leaf(url)
    ))?;
    let data = json(&s.get(api)?)?;
    if data["urls"].is_null() && data["url"].is_null() {
        return Err(Error::NotFound);
    }
    for link in list(&data, "urls")
        .filter_map(Value::as_str)
        .chain(data["url"].as_str())
    {
        let referer = link
            .to_ascii_lowercase()
            .contains(".m3u8")
            .then(|| url.clone());
        s.push(Entry::new(absolute(link)?).with_referer(referer));
        if s.full() {
            break;
        }
    }
    Ok(())
}

pub(super) fn noodle(s: &mut State<'_>, url: &Url, b: &str) -> Result<()> {
    s.title = title(b).map(|t| {
        t.split_once("— BIQLE")
            .map_or_else(|| t.clone(), |(v, _)| v.trim().to_owned())
    });
    let raw = first(
        rx!(r#"((?:https?:)?//[^/"'\s]+/(?:player|playlist|download)/[\w-]+\?m=[a-f0-9]+)"#),
        b,
    )
    .ok_or(Error::Protocol)?;
    let player = join(
        url,
        &raw.replace("/playlist/", "/player/")
            .replace("/download/", "/player/"),
    )?;
    let mut body = s.get(player.clone())?;
    if !body.trim_start().starts_with('{')
        && let Some(path) = first(rx!(r#"(/playlist/[^<>"']+)"#), &body)
    {
        body = s.get(join(&player, path)?)?;
    }
    let data =
        json(first(rx!(r"window\.playlist\s*=\s*(\{.*?\});"), &body).map_or(body.as_str(), |v| v))?;
    for source in list(&data, "sources").filter(|v| v["type"] == "mp4") {
        let file = field(source, "file")?;
        let resolution = first(rx!(r"(\d+)p\.mp4"), file)
            .or_else(|| first(rx!(r"(\d+)"), source["label"].as_str()?))
            .map_or("", |v| v);
        let name = s.title.as_ref().map(|t| format!("{t}_{resolution}.mp4"));
        s.push(
            Entry::new(join(&player, file)?)
                .with_name(name)
                .with_referer(Some(url.clone())),
        );
        if s.full() {
            break;
        }
    }
    if s.items.is_empty() {
        return Err(Error::NotFound);
    }
    Ok(())
}

pub(super) fn ceska(s: &mut State<'_>, url: &Url) -> Result<()> {
    let Some(idec) = first(rx!(r"/(\d{12,15})(?:-[^/]*)?/?$"), url.path()) else {
        let body = s.get(url.clone())?;
        for path in matches(
            rx!(r#"(/porady/[a-z0-9-]+/\d{12,15}(?:-[^"'<>\s/]+)?/?)"#),
            &body,
        ) {
            s.add(&format!("https://www.ceskatelevize.cz{path}"), None)?;
            if s.full() {
                break;
            }
        }
        return Ok(());
    };
    let api = absolute(&format!(
        "https://api.ceskatelevize.cz/video/v1/playlist-vod/v1/stream-data/media/external/{idec}?canPlayDrm=false&quality=web&streamType=hls&origin=ivysilani&client=ivysilaniweb&clientVersion=0.37.6"
    ))?;
    let data = json(&s.get(api)?)?;
    let Some(stream) = list(&data, "streams").next() else {
        return Err(
            if rx!(r"drm").is_match(&data["playabilityError"].to_string()) {
                Error::Unsupported
            } else {
                Error::Restricted
            },
        );
    };
    let title = field(&data, "title").map_or_else(
        |_| format!("ceskatelevize_{idec}"),
        |v| {
            v.replace(['\\', '/', ':', '*', '?', '"', '<', '>', '|'], "-")
                .trim()
                .to_owned()
        },
    );
    s.title = Some(title.clone());
    for sub in list(stream, "subtitles") {
        let lang = field(sub, "language").map_or("cs", |v| v);
        for file in list(sub, "files").filter(|v| v["format"] == "vtt") {
            if let Ok(raw) = field(file, "url") {
                s.add(raw, Some(format!("{title}.{lang}.vtt")))?;
            }
            if s.full() {
                return Ok(());
            }
        }
    }
    let raw = field(stream, "url")?;
    if raw.contains("drmOnly=true") || raw.contains("encryption=") {
        return Err(Error::Unsupported);
    }
    let master = absolute(raw)?;
    if !master
        .host_str()
        .is_some_and(|h| on_domain(h, "ceskatelevize.cz") || on_domain(h, "ivysilani.cz"))
    {
        s.push(Entry::new(master).with_referer(Some(url.clone())));
        return Ok(());
    }
    let body = s.get(master.clone())?;
    let mut variants = Vec::new();
    let mut bandwidth = None;
    for line in body.lines().map(str::trim) {
        if line.starts_with("#EXT-X-STREAM-INF:") {
            bandwidth =
                first(rx!(r"[:,]BANDWIDTH=(\d+)"), line).and_then(|v| v.parse::<u64>().ok());
        } else if !line.starts_with('#')
            && !line.is_empty()
            && let Some(rate) = bandwidth.take()
        {
            variants.push((rate, join(&master, line)?));
        }
    }
    variants.sort_by_key(|v| std::cmp::Reverse(v.0));
    if variants.is_empty() {
        return Err(Error::Protocol);
    }
    for (i, (rate, link)) in variants.into_iter().enumerate() {
        let height = match rate {
            5_000_000.. => 1080,
            3_000_000.. => 720,
            _ if i > 0 => break,
            1_800_000.. => 576,
            900_000.. => 404,
            _ => 288,
        };
        s.push(
            Entry::new(link)
                .with_name(Some(format!("{title}_hls_{height}p.mp4")))
                .with_referer(Some(url.clone())),
        );
        if s.full() {
            break;
        }
    }
    Ok(())
}

pub(super) fn montepinar(s: &mut State<'_>, url: &Url, b: &str) -> Result<()> {
    let (season, episode) = leaf(url).split_once('x').ok_or(Error::InvalidUrl)?;
    let title = format!("Comunidad Montepinar - La Que Se Avecina_S{season}E{episode}");
    s.title = Some(title.clone());
    for link in matches(
        rx!(
            r#"href=["'](https?://[^"']+)["']\s+target=["']_blank["']\s+rel=["']noreferrer noopener["']"#
        ),
        b,
    ) {
        s.add(link, None)?;
        if s.full() {
            return Ok(());
        }
    }
    if let Some(raw) = first(
        rx!(r"(https?://comunidadmontepinar\.es/m3u8/t\d+/[^/]+/nuevo\.html)"),
        b,
    ) {
        let frame = absolute(raw)?;
        let body = s.get(frame.clone())?;
        for (re, ext) in [
            (
                rx!(
                    r#"<source\s+src=["']([^"']+)["']\s+type=["']video/mp4["']\s+label=["'](\d+p)["']"#
                ),
                "mp4",
            ),
            (
                rx!(
                    r#"kind=["']captions["']\s+src=["']([^"']+\.vtt)["']\s+srclang=["']([^"']+)["']"#
                ),
                "vtt",
            ),
        ] {
            for c in re.captures_iter(&body) {
                let (_, [link, label]) = c.extract();
                s.push(
                    Entry::new(join(&frame, link)?)
                        .with_name(Some(format!("{title}_{label}.{ext}"))),
                );
                if s.full() {
                    return Ok(());
                }
            }
        }
    } else {
        let raw = first(
            rx!(r"(https?://comunidadmontepinar\.es/m3u8/t\d+/[^/]+/index\.html)"),
            b,
        )
        .ok_or(Error::Protocol)?;
        let token = json(&s.get(absolute("https://api2.comunidadmontepinar.es/token")?)?)?;
        let js = s.get(absolute(&raw.replace("index.html", "load.js"))?)?;
        let master = if let Some(path) = first(rx!(r#"\?u="\s*\+\s*"(https?://[^"]+\.m3u8)"#), &js)
        {
            absolute(&format!("{path}?{}", field(&token, "token")?))?
        } else {
            let frame = s.get(absolute(raw)?)?;
            absolute(first(rx!(r#""(https?://[^"]+\.m3u8)"#), &frame).ok_or(Error::Protocol)?)?
        };
        s.push(Entry::new(master).with_referer(Some(url.clone())));
    }
    Ok(())
}
