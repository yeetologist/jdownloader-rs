use super::{
    Error, HashSet, HeaderMap, HeaderValue, List, Method, Page, Result, Session, Value, Web, api,
    checked, data, first, get, header, param, parse, rows, rx,
};

pub(super) fn frame(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let id = out
        .source
        .path()
        .split('/')
        .nth(2)
        .ok_or(Error::InvalidUrl)?;
    let v = api(
        web,
        &format!("https://api.frame.io/v2/review_links/{id}/items/shared"),
    )?;
    let asset = v.pointer("/0/asset").ok_or(Error::NotFound)?;
    let name = asset["name"].as_str().ok_or(Error::Protocol)?;
    for q in [
        "original",
        "h264_360",
        "h264_540",
        "h264_720",
        "h264_1080_best",
        "h264_2160",
    ] {
        let Some(url) = asset[q].as_str() else {
            continue;
        };
        let status = &asset["transcode_statuses"][q];
        let size = if q == "original" {
            &asset["filesize"]
        } else if status["encode_status"] == "success" {
            &status["filesize"]
        } else {
            continue;
        };
        let filename = name.rsplit_once('.').map_or_else(
            || name.to_owned(),
            |(stem, ext)| format!("{stem}_{q}.{ext}"),
        );
        out.sized(url, &filename, size.as_u64());
    }
    if out.items.len() > 1 {
        out.title(Some(name));
    }
    Ok(())
}
pub(super) fn frenzy(web: &mut Web<'_>, out: &mut List<'_>, p: &Page) -> Result<()> {
    let (slug, id) = out
        .source
        .path()
        .rsplit('/')
        .next()
        .and_then(|v| v.rsplit_once('-'))
        .ok_or(Error::InvalidUrl)?;
    let title = slug.replace('-', " ");
    out.title(Some(
        first(
            rx!(r"<title>(?:Watch\s+)?([^<]+)\s+(?:- Watch Anime Online|English\s+[SD]ub\s+)"),
            &p.body,
        )
        .unwrap_or(&title),
    ));
    let ep = param(&p.url, "ep");
    let endpoint = if let Some(n) = &ep {
        let num = n.parse::<u64>().map_err(|_| Error::Protocol)?;
        format!("https://nine.mewcdn.online/ajax/episode/servers?episodeId={num}")
    } else {
        format!("https://hianime.to/ajax/v2/episode/list/{id}")
    };
    let v = api(web, &endpoint)?;
    if v["status"] != true {
        return Err(Error::Protocol);
    }
    let s = v["html"].as_str().ok_or(Error::Protocol)?;
    if ep.is_some() {
        if let Some(episode) = first(rx!(r"(Episode \d+)"), s) {
            out.title(Some(&format!("{title} - {episode}")));
        }
        for c in rx!(r#"data-id="(\d+)"#)
            .captures_iter(s)
            .take(out.options.max_pages)
        {
            if out.full() {
                break;
            }
            let mirror = c.get(1).ok_or(Error::Protocol)?.as_str();
            let r = api(
                web,
                &format!("https://nine.mewcdn.online/ajax/episode/sources?id={mirror}"),
            )?;
            out.add(r["link"].as_str().ok_or(Error::Protocol)?, None);
        }
    } else {
        for link in rx!(r"/watch/[a-zA-Z0-9-]+\?ep=\d+").find_iter(s) {
            if link.as_str().contains(&format!("{id}?ep=")) {
                out.add(link.as_str(), None);
            }
        }
    }
    Ok(())
}
pub(super) fn alpha(web: &mut Web<'_>, out: &mut List<'_>, p: &Page) -> Result<()> {
    let name = p.url.path().split('/').nth(2).ok_or(Error::Protocol)?;
    out.title(Some(name));
    let show =
        first(rx!(r"window\.Episodes\.ShowId\s*=\s*(\d+)"), &p.body).ok_or(Error::Protocol)?;
    let mut years = HashSet::new();
    let mut left = out.options.max_pages;
    for c in rx!(r#""CategoryId":(\d+)"#).captures_iter(&p.body) {
        let year = c.get(1).ok_or(Error::Protocol)?.as_str();
        if !years.insert(year) {
            continue;
        }
        let remaining = left;
        for n in 1..=remaining {
            if out.full() {
                return Ok(());
            }
            left -= 1;
            let url = parse(&format!(
                "https://www.alphatv.gr/ajax/Isobar.AlphaTv.Components.Shows.Show.episodeslist?Key={year}&Page={n}&PageSize=50&ShowId={show}"
            ))?;
            let page = get(web, &url)?;
            let mut count = 0;
            for item in page.body.split("episodeItem flexClm4").skip(1) {
                count += 1;
                let Some(id) = first(
                    rx!(r"(?:episodesContext\(\),\{\s*id\s*:|WebTvVideoId&quot;:)(\d+)"),
                    item,
                ) else {
                    continue;
                };
                let info = first(rx!(r#"class="openVideoPopUp"[^>]*>([^<]+)"#), item)
                    .unwrap_or_default()
                    .trim();
                let path = out.source.path();
                out.add(&format!("https://www.alphatv.gr{path}?vtype=episodes&vid={id}&year={year}&showId={show}"),Some(&format!("{name}{info}.mp4")));
            }
            if count < 50 {
                break;
            }
        }
    }
    Ok(())
}
pub(super) fn areena(web: &mut Web<'_>, out: &mut List<'_>, s: &str) -> Result<()> {
    let name = first(rx!(r#"itemprop\s*=\s*"name"\s*content\s*=\s*"([^"]+)"#), s)
        .or_else(|| out.source.path().rsplit('-').next())
        .ok_or(Error::Protocol)?;
    out.title(Some(name));
    if let Some(link) = first(
        rx!(r#"class\s*=\s*"[^"]*icon-download[^"]*"\s*href\s*=\s*"([^"]+)"#),
        s,
    )
    .or_else(|| {
        first(
            rx!(r#"itemprop\s*=\s*"contentUrl"\s*href\s*=\s*"([^"]+)"#),
            s,
        )
    }) {
        out.add(link, Some(&format!("{name}_download.mp4")));
    }
    if !out.full()
        && let Some(player) = first(
            rx!(r#"property\s*=\s*"og:video:url"\s*content\s*=\s*"([^"]+)"#),
            s,
        )
    {
        let p = get(web, &parse(player)?)?;
        if let Some(data) = first(rx!(r#""dataUrl"\s*:\s*"([^"]+)"#), &p.body) {
            let ids = rx!(r#"(?s)"containerFormat"\s*:\s*"isom",.*?"id"\s*:\s*"([^"]+)"#)
                .captures_iter(&p.body)
                .filter_map(|c| c.get(1).map(|v| v.as_str()))
                .collect::<Vec<_>>()
                .join(",");
            if out.items.is_empty() {
                out.add(
                    &data.replace('\\', ""),
                    Some(&format!("{name}_download.mp4")),
                );
            }
            let mut m = data.replace('\\', "").replace("/url/", "/applehttp/");
            if !ids.is_empty() {
                m = m.replace("/format/", &format!("/flavorIds/{ids}/format/"));
            }
            out.add(&format!("{m}/a.m3u8"), Some(&format!("{name}.mp4")));
        }
    }
    Ok(())
}
pub(super) fn abc(s: &str, out: &mut List<'_>) -> Result<()> {
    let mut seen = HashSet::new();
    if let Some(raw) = first(rx!(r#"(?s)id="__NEXT_DATA__"[^>]*>(.*?)</script>"#), s) {
        let v = data(raw)?;
        let mut pending = vec![&v];
        while let Some(node) = pending.pop() {
            if out.full() {
                break;
            }
            match node {
                Value::Object(m) => pending.extend(m.values().rev()),
                Value::Array(a) => pending.extend(a.iter().rev()),
                _ => continue,
            }
            let audio = node["docType"].as_str().is_some_and(|v| {
                matches!(
                    v.to_ascii_lowercase().as_str(),
                    "audioepisode" | "audiosegment"
                )
            }) && node.get("duration").is_some();
            let doc = if audio {
                node
            } else if node["type"] == "embed" && node["key"] == "video" {
                &node["props"]["document"]
            } else {
                continue;
            };
            if !seen.insert(doc["id"].to_string()) {
                continue;
            }
            let title = doc["title"].as_str().ok_or(Error::Protocol)?.trim();
            out.title(Some(title));
            if audio {
                let files = &doc["renditions"];
                for item in rows(files) {
                    let Some(url) = item["url"].as_str() else {
                        continue;
                    };
                    let ext = match item["MIMEType"].as_str() {
                        Some("audio/mp4") => "m4a",
                        Some("audio/aac") => "aac",
                        Some("audio/ogg") => "ogg",
                        _ => "mp3",
                    };
                    let suffix = if rows(files).count() > 1 {
                        format!("{}b", item["bitrate"])
                    } else {
                        String::new()
                    };
                    out.sized(
                        url,
                        &format!("{title}{suffix}.{ext}"),
                        item["fileSize"].as_u64(),
                    );
                }
            } else {
                abc_video(out, title, &doc["media"]["video"]["renditions"]["files"]);
            }
        }
    }
    for c in
        rx!(r#"(?s)<div class="inline-content (?:interactive )?(?:full|left|right)">(.*?)</div>"#)
            .captures_iter(s)
    {
        if let Some(block) = c.get(1) {
            out.matches(block.as_str(), rx!(r#"(https?://[^"'<>\s]+)"#));
        }
    }
    if seen.len() != 1 {
        out.title = None;
        out.title(first(rx!(r"<h1>(.*?)</h1>"), s));
    }
    Ok(())
}
fn abc_video(out: &mut List<'_>, title: &str, files: &Value) {
    let videos = rows(files)
        .filter(|v| v["MIMEType"] == "video/mp4")
        .filter_map(|v| Some((v["url"].as_str()?, v)))
        .collect::<Vec<_>>();
    let re = rx!(r"(\d+)k\.mp4");
    let mut best = None;
    if let Some((pattern, _)) = videos.iter().find(|(u, _)| re.is_match(u)) {
        for k in ["1000", "512", "256"] {
            if let Some(v) = videos.iter().find(|(u, _)| first(re, u) == Some(k)) {
                best = best.or(Some(v));
            } else {
                out.add(&re.replace_all(pattern, &format!("{k}k.mp4")), None);
            }
        }
        if best.is_none() {
            return;
        }
    }
    for (url, v) in best.map_or(videos.as_slice(), std::slice::from_ref) {
        out.sized(
            url,
            &format!("{title}{}p.mp4", v["height"]),
            v["size"].as_u64(),
        );
    }
}
pub(super) fn podcast(web: &mut Web<'_>, out: &mut List<'_>, p: &Page) -> Result<()> {
    let id = first(rx!(r"/podcast/[a-z0-9-]+-([a-z0-9]+)(?:/|$)"), p.url.path())
        .ok_or(Error::NotFound)?;
    let script = get(web, &parse("https://plus.rtl.de/main.5bd47519b4daf53f.js")?)?;
    let secret =
        first(rx!(r#"client_secret\s*:\s*"([a-f0-9-]+)"#), &script.body).ok_or(Error::Protocol)?;
    let body =
        format!("grant_type=client_credentials&client_id=anonymous-user&client_secret={secret}");
    let auth = parse("https://auth.rtl.de/auth/realms/rtlplus/protocol/openid-connect/token")?;

    web.check()?;
    let auth_page = checked(web.page(Method::Post(body), &auth)?)?;
    let token = data(&auth_page.body)?;
    let bearer = token["access_token"].as_str().ok_or(Error::Protocol)?;
    let mut headers = HeaderMap::new();
    headers.insert(
        header::AUTHORIZATION,
        HeaderValue::from_str(&format!("Bearer {bearer}")).map_err(|_| Error::Protocol)?,
    );
    headers.insert(
        header::REFERER,
        HeaderValue::from_static("https://plus.rtl.de/"),
    );
    headers.insert(
        "rtlplus-client-id",
        HeaderValue::from_static("rci:rtlplus:web"),
    );
    headers.insert(
        "rtlplus-client-version",
        HeaderValue::from_static("2024.8.5.0"),
    );
    let hash = "efc69a7094e1c4d7195afd7d9e2597a052d45a2c134304e01a386a089be93334";
    let mut offset = 0;
    for _ in 0..out.options.max_pages {
        web.check()?;
        let u = parse(&format!(
            "https://cdn.gateway.now-plus-prod.aws-cbc.cloud/graphql?operationName=PodcastDetail&variables=%7B%22offset%22:{offset},%22id%22:%22{id}%22,%22take%22:20,%22sort%22:%7B%22direction%22:%22DEFAULT%22%7D%7D&extensions=%7B%22persistedQuery%22:%7B%22version%22:1,%22sha256Hash%22:%22{hash}%22%7D%7D"
        ))?;
        let mut gateway = Session::new(web.api, None, |h| {
            h == "cdn.gateway.now-plus-prod.aws-cbc.cloud"
        });
        let response = checked(gateway.page_with_headers(Method::Get, &u, &headers)?)?;
        let result = data(&response.body)?;
        let podcast = &result["data"]["podcast"];
        out.title(podcast["title"].as_str());
        let items = podcast["episodes"]["items"]
            .as_array()
            .ok_or(Error::Protocol)?;
        for ep in items {
            let name = ep["title"].as_str().ok_or(Error::Protocol)?;
            out.add(
                ep["url"].as_str().ok_or(Error::Protocol)?,
                Some(&format!("{name}.mp3")),
            );
        }
        offset += items.len();
        if out.full()
            || items.is_empty()
            || podcast["numberOfEpisodes"]
                .as_u64()
                .is_none_or(|n| offset as u64 >= n)
        {
            break;
        }
    }
    Ok(())
}
