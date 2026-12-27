use super::{
    Entry, Error, HashSet, List, Method, Page, Result, Url, Value, Web, checked, decode, field,
    first, get, join, json, mirrors, required, rows, rx, values,
};

pub(super) fn fur(w: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let u = out.source;
    let mut parts = u.path().trim_matches('/').split('/');
    let kind = parts.next().ok_or(Error::Protocol)?;
    let user = parts.next().ok_or(Error::Protocol)?;
    if kind == "user" {
        for section in ["gallery", "scraps"] {
            out.add(u, &format!("https://www.furaffinity.net/{section}/{user}"))?;
        }
        return Ok(());
    }
    let folder = parts
        .next_back()
        .map_or_else(String::new, |s| format!(" - {s}"));
    out.title = Some(format!("{user} - {kind}{folder}"));
    let mut next = join(u, &format!("{}/1", u.path()))?;
    for page in 1..=out.options.max_pages {
        let p = get(w, &next)?;
        if rx!(r">\s*System Message").is_match(&p.body) {
            return Err(Error::NotFound);
        }
        let data = json(required(
            rx!(r#"id=["']js-submissionData["'][^>]*>\s*(\{.*?\})\s*</script>"#),
            &p.body,
        )?)?;
        let count = out.items.len();
        for (id, row) in data.as_object().ok_or(Error::Protocol)? {
            if !id.bytes().all(|c| c.is_ascii_digit()) || id.is_empty() {
                return Err(Error::Protocol);
            }
            let name = row["title"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map_or(id.as_str(), str::trim);
            let url = join(u, &format!("https://www.furaffinity.net/view/{id}"))?;
            out.push(Entry::new(url).with_name(Some(format!("{}.jpg", decode(name)))));
            if out.full() {
                return Ok(());
            }
        }
        let base = p
            .url
            .path()
            .trim_end_matches('/')
            .rsplit_once('/')
            .ok_or(Error::Protocol)?
            .0;
        let path = format!("{base}/{}", page + 1);
        if count == out.items.len() || !p.body.contains(&path) {
            break;
        }
        next = join(&p.url, &path)?;
    }
    Ok(())
}

pub(super) fn gamestar(w: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let p = get(w, out.source)?;
    out.title = Some(
        first(rx!(r#"og:title["']\s*content=["']([^"']+)"#), &p.body)
            .map_or_else(|| p.url.path().to_owned(), decode),
    );
    let mut seen = HashSet::new();
    let re = if p.body.contains("'/videos/media") {
        rx!(r"'(/videos/media[^']*)'")
    } else {
        rx!(r#""(/videos/media[^"]*)""#)
    };
    for path in values(re, &p.body)
        .filter(|s| seen.insert(*s))
        .take(out.options.max_pages)
    {
        w.api.pause(std::time::Duration::from_millis(250));
        let (location, b) = mirrors::single(w, &join(&p.url, path)?)?;
        if let Some(url) = location {
            out.push(Entry::new(url));
        } else if let Some(url) = first(
            rx!(r#"content url=["'](https?://[^"']+)["']\s*type=["']video"#),
            &b,
        ) {
            out.add(&p.url, url)?;
        }
        if out.full() {
            return Ok(());
        }
    }
    for id in values(rx!(r#""dmId"\s*:\s*"(\w+)"#), &p.body) {
        out.add(&p.url, &format!("https://www.dailymotion.com/video/{id}"))?;
        if out.full() {
            break;
        }
    }
    Ok(())
}

pub(super) fn page(w: &mut Web<'_>, out: &mut List<'_>, site: &str) -> Result<()> {
    let p = get(w, out.source)?;
    let b = &p.body;
    match site {
        "filmpalast.to" => {
            out.title = first(
                rx!(r"<title>(?:Serie|Film)\s*([^<]+?)\s*kostenlos online in HD anschauen"),
                b,
            )
            .map(decode);
            out.links(&p, rx!(r#"data-player-url=["']([^"']+)"#))?;
            out.links(&p,rx!(r#"class=["']button rb iconPlay["']\s*target=["']_blank["']\s*href=["']([^"']+)"#))
        }
        "gaskrank.tv" => {
            out.title = first(rx!(r"<title>([^<]+)"), b).map(decode);
            out.links(
                &p,
                rx!(r#"class\s*=\s*["']gkVidPu\d+["']\s*href\s*=\s*["'](/[^"']+\.htm)["']"#),
            )?;
            if out.items.is_empty() {
                return Err(Error::Protocol);
            }
            Ok(())
        }
        "fkbae.to" => embed(w, out, &p),
        "freemoviesfull.cc" => episode(w, out, &p),
        "fuskator.com" => gallery(w, out, &p),
        _ => {
            let title = out
                .source
                .path()
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .ok_or(Error::Protocol)?
                .replace('-', " ");
            if let Some(link) = first(rx!(r#"["'](https?://[^"']+\.mp4)["']"#), b) {
                out.push(
                    Entry::new(join(&p.url, link)?)
                        .with_name(Some(format!("{title}.mp4")))
                        .with_referer(Some(p.url.clone())),
                );
            } else {
                for link in values(
                    rx!(
                        r#"class=["']e-gallery-item elementor-gallery-item elementor-animated-content["']\s+href=["'](https?://[^"']+)"#
                    ),
                    b,
                ) {
                    out.push(Entry::new(join(&p.url, link)?).with_referer(Some(p.url.clone())));
                    if out.full() {
                        break;
                    }
                }
                if out.items.is_empty() && !b.contains("elementor-post__text") {
                    return Err(Error::Protocol);
                }
            }
            out.title = Some(title);
            Ok(())
        }
    }
}

fn embed(w: &mut Web<'_>, out: &mut List<'_>, p: &Page) -> Result<()> {
    let title = first(
        rx!(r#"class=["']fl-heading-text["'][^>]*>([^<]+)"#),
        &p.body,
    )
    .map(decode);
    let frame;
    let source = if out.source.query().is_some() {
        p
    } else {
        let path = required(rx!(r"(/snstr(?:hls)?\.php\?fileid=[a-z0-9]+)"), &p.body)?;
        frame = get(w, &join(&p.url, path)?)?;
        &frame
    };
    let link = required(
        rx!(r#"(?:file:\s*|source\s*src\s*=\s*)["'](https?://[^"']+)"#),
        &source.body,
    )?;
    let mut e = Entry::new(join(&source.url, link)?);
    if link.contains(".m3u8") {
        e = e.with_referer(Some(out.source.clone())).with_name(title);
    } else if link.contains(".mp4") {
        e = e.with_name(title.map(|s| format!("{}.mp4", s.trim())));
    }
    out.push(e);
    Ok(())
}

fn episode(w: &mut Web<'_>, out: &mut List<'_>, p: &Page) -> Result<()> {
    let id = required(rx!(r#"data-episode=["'](\d+)"#), &p.body)?;
    let servers = get(w, &join(&p.url, &format!("/ajax/episode/servers/{id}"))?)?;
    let mut seen = HashSet::new();
    for mirror in values(rx!(r#"data-id=["'](\d+)"#), &servers.body)
        .filter(|s| seen.insert(*s))
        .take(out.options.max_pages)
    {
        let page = get(
            w,
            &join(&servers.url, &format!("/ajax/episode/sources/{mirror}"))?,
        )?;
        let data = json(&page.body)?;
        if data["type"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case("error"))
        {
            continue;
        }
        if out.title.is_none() {
            out.title = Some(field(&data["title"])?.to_owned());
        }
        out.push(
            Entry::new(join(&page.url, field(&data["link"])?)?).with_referer(Some(p.url.clone())),
        );
        if out.full() {
            break;
        }
    }
    if seen.is_empty() {
        return Err(Error::Protocol);
    }
    if out.items.is_empty() {
        return Err(Error::NotFound);
    }
    Ok(())
}

fn gallery(w: &mut Web<'_>, out: &mut List<'_>, p: &Page) -> Result<()> {
    let hash = out.source.path().split('/').nth(2).ok_or(Error::Protocol)?;
    out.title = Some(
        first(rx!(r"<title>([^<]+)"), &p.body)
            .map_or_else(|| format!("fuskator gallery {hash}"), decode),
    );
    let auth = checked(w.page(
        Method::Post(String::new()),
        &join(&p.url, "https://fuskator.com/ajax/auth.aspx")?,
    )?)?;
    if auth.body.is_empty() {
        return Err(Error::Protocol);
    }
    let mut u = join(&auth.url, "/ajax/gal.aspx")?;
    u.query_pairs_mut()
        .append_pair("X-Auth", &auth.body)
        .append_pair("hash", hash);
    let data = json(&get(w, &u)?.body)?;
    for image in rows(&data["images"]) {
        if let Some(raw) = image["imageUrl"].as_str() {
            out.add(&p.url, raw)?;
        }
        if out.full() {
            break;
        }
    }
    if out.items.is_empty() {
        return Err(Error::Protocol);
    }
    Ok(())
}

fn identifier(v: &Value) -> Option<String> {
    v.as_str()
        .map(str::to_owned)
        .or_else(|| v.as_u64().map(|n| n.to_string()))
}

fn languages<'a>(v: &'a Value, season: &str, episode: &str, slug: &str) -> Result<&'a Value> {
    let s = rows(&v["seasons"])
        .find(|s| identifier(&s["seasonId"]).as_deref() == Some(season))
        .ok_or(Error::Protocol)?;
    let ep = rows(&s["episodes"])
        .find(|e| identifier(&e["episodeId"]).as_deref() == Some(episode) && e["slug"] == slug)
        .ok_or(Error::Protocol)?;
    Ok(&ep["languages"])
}
fn experience(w: &mut Web<'_>, u: &Url, path: &str) -> Result<Value> {
    w.api.pause(std::time::Duration::from_millis(100));
    let page = get(w, &join(u, path)?)?;
    let body = decode(&page.body);
    if body.contains("Sorry, but the page you're looking for doesn't exist.")
        || body.contains("\"errors\"")
        || body.contains("Invalid")
    {
        return Err(Error::NotFound);
    }
    json(&body)
}

pub(super) fn funimation(w: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let u = out.source;
    let p = w.page(Method::Get, u)?;
    if p.status == 403 {
        return Err(Error::NotFound);
    }
    let b = checked(p)?.body;
    let id = required(rx!(r"\bid:\s*'(\d+)'"), &b)?;
    let season = required(rx!(r"seasonNum:\s*(\d+)"), &b)?;
    let episode = required(rx!(r"episodeNum:\s*(\d+)"), &b)?;
    let alpha = required(rx!(r#"alpha:\s*"(\w+)""#), &b)?;
    let show = required(rx!(r"/shows/([\w-]+)/"), u.path())?;
    let slug = required(rx!(r"/shows/[\w-]+/([\w-]+)"), u.path())?;
    let title = format!("{show}-{episode}-{slug}");
    out.title = Some(title.clone());
    let data = experience(w, u, &format!("/api/experience/{id}"))?;
    let langs = languages(&data, season, episode, slug)?
        .as_object()
        .ok_or(Error::Protocol)?;
    for (lang, v) in langs.iter().take(out.options.max_pages) {
        let exp = identifier(&v["alpha"][alpha]["experienceId"]).ok_or(Error::Protocol)?;
        let nonce = getrandom::u32().map_err(|_| Error::Io)?;
        let files = experience(
            w,
            u,
            &format!("/api/showexperience/{exp}/?pinst_id={nonce:08x}"),
        )?;
        for row in rows(&files["items"]) {
            let src = field(&row["src"])?;
            let name = src
                .contains(".mp4")
                .then(|| format!("{title}-{lang}-mobile.mp4"));
            out.push(Entry::new(join(u, src)?).with_name(name));
            if out.full() {
                return Ok(());
            }
        }
        let subs = experience(w, u, &format!("/api/experience/{exp}"))?;
        let tracks = &languages(&subs, season, episode, slug)?[lang]["alpha"][alpha]["sources"][0]
            ["textTracks"];
        for track in rows(tracks) {
            if let Some(src) = track["src"].as_str().filter(|s| s.contains(".srt")) {
                out.push(Entry::new(join(u, src)?).with_name(Some(format!("{title}-{lang}.srt"))));
                if out.full() {
                    return Ok(());
                }
            }
        }
    }
    Ok(())
}
