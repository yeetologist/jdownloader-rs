use super::{
    Entry, Error, HeaderMap, Pattern, Url, Web, absolute, decode, extract_plaintext_urls, first,
    helpers::b64, leaf, on_domain, parse_http_url, rx, size,
};

fn matches<'a>(re: &'static Pattern, s: &'a str) -> impl Iterator<Item = &'a str> {
    re.captures_iter(s)
        .filter_map(|c| c.get(1).map(|m| m.as_str()))
}
fn pick<'a>(s: &'a str, patterns: &[&Pattern]) -> Option<&'a str> {
    patterns.iter().find_map(|p| first(p, s))
}
fn links(w: &mut Web<'_>, s: &str, u: &Url, patterns: &[&'static Pattern]) {
    for re in patterns {
        for v in matches(re, s) {
            w.link(v, u);
            if w.full() {
                return;
            }
        }
        if !w.items.is_empty() {
            break;
        }
    }
}
pub(super) fn crawl(w: &mut Web<'_>, start: &Url, site: &str) -> Result<(), Error> {
    if site == "asianctv.site" && !start.path().to_ascii_lowercase().ends_with(".html") {
        return Err(Error::NotFound);
    }
    let out = site == "downmagaz.net" && start.path() == "/out.php";
    let page = w.request(
        start,
        None,
        HeaderMap::new(),
        !out && !matches!(site, "douyin.com" | "corenews.me"),
    )?;
    let u = &page.url;
    let s = page.html.as_str();
    if out {
        let url = page
            .location
            .or_else(|| {
                first(rx!(r#"window\.location\.replace\('(http[^<>"']+)'\)"#), s)
                    .and_then(|v| parse_http_url(v, None))
            })
            .ok_or(Error::Protocol)?;
        w.add(Entry::new(url));
        return Ok(());
    }
    match site {
        "douyin.com" => {
            let target = page
                .location
                .filter(|url| {
                    rx!(r"^https?://(?:www\.)?(?:ies)?douyin\.com/(?:share/)?video/\d+")
                        .is_match(url.as_str())
                })
                .ok_or(Error::NotFound)?;
            w.add(Entry::new(target));
        }
        "devideosrc.co" => {
            return Err(if s.contains("data-sitekey=") {
                Error::CaptchaRequired
            } else {
                Error::Protocol
            });
        }
        "corenews.me" | "crackhub.site" | "cracked.com" | "deluxemusic.de" | "couchtuner.show" => {
            article(w, u, s, site)?;
        }
        "cybersansar.com" => cyber(w, u, s)?,
        "datpiff.com" => tracks(w, u, s)?,
        "doci.pl" => doci(w, u, s),
        "dancehallarena.com" => return dance(w, u, s),
        "downmagaz.net" => return magazine(w, u, s),
        "asianctv.site" | "dramacool9.com.ro" | "kisskh.com.ro" => return drama(w, u, s),
        _ => return Err(Error::Unsupported),
    }
    if w.items.is_empty() {
        return Err(Error::NotFound);
    }
    Ok(())
}

fn cyber(w: &mut Web<'_>, u: &Url, s: &str) -> Result<(), Error> {
    let base = absolute("https://cybersansar.com/")?;
    if u.path() == "/wallpaper_download.php" {
        w.package = u
            .query()
            .and_then(|q| q.strip_prefix("wid="))
            .map(|id| format!("Wallpapers_{id}"));
        links(
            w,
            s,
            &base,
            &[rx!(r#""(graphics/wallpaper/model/[^"]+\.jpg)""#)],
        );
        if let Some(thumb) = first(
            rx!(r#""(product_thumb\.php\?img=[^"]+\.jpg&amp;w=\d+&amp;h=\d+)""#),
            s,
        ) {
            let url = parse_http_url(thumb, Some(&base)).ok_or(Error::Protocol)?;
            w.add(Entry::new(url).with_name(first(rx!(r"(\d+\.jpg)"), thumb).map(str::to_owned)));
        }
    } else if u.path() == "/video_download.php" {
        if let Some(yt) = first(rx!(r#"(youtube\.com/embed/[^"<>/]+)""#), s) {
            w.link(&format!("http://{yt}"), u);
        } else {
            links(w, s, &base, &[rx!(r#""(videos/[^"/<>]+)">Download Now"#)]);
        }
    } else {
        let label = if u.path().starts_with("/ev_") {
            decode(first(rx!(r#"class="title-event">([^<]+)"#), s).ok_or(Error::Protocol)?)
        } else {
            let c=rx!(r#">Gallery </span><span class="model-title-grey">(\d+)</span>.*?of</span> <span class="model-title-grey">([^<]+)"#).captures(s).ok_or(Error::Protocol)?;
            format!("{}_{}", decode(&c[2]), &c[1])
        };
        for (i, path) in matches(
            rx!(r#"class="photolink"><img src="(graphics/[^"]+\.jpg)""#),
            s,
        )
        .enumerate()
        {
            let url = parse_http_url(&path.replace("/thumb/", "/"), Some(&base))
                .ok_or(Error::Protocol)?;
            w.add(Entry::new(url).with_name(Some(format!("{label}_{:04}.jpg", i + 1))));
            if w.full() {
                break;
            }
        }
    }
    Ok(())
}

fn tracks(w: &mut Web<'_>, u: &Url, s: &str) -> Result<(), Error> {
    let artist = first(rx!(r#"<li class="artist">([^<]+)"#), s);
    let list = first(rx!(r#"<ul class="tracklist">(.*?)</ul>"#), s).ok_or(Error::Protocol)?;
    let mut total = 0_u64;
    for row in list.split("</li>") {
        let (Some(id), Some(title), true) = (
            first(rx!(r"openTrackDownload\(\s*'(\d+)"), row),
            first(rx!(r#"title="([^"]+)""#), row),
            rx!(r#"class="tracknumber">\d+\.<"#).is_match(row),
        ) else {
            continue;
        };
        let album = first(rx!(r#"content="([^"]+)" itemprop="inAlbum""#), row);
        let filename = [artist, album, Some(title)]
            .into_iter()
            .flatten()
            .map(|t| decode(t.trim()))
            .collect::<Vec<_>>()
            .join(" - ");
        let bytes = rx!(r#"content="PT(\d+)M(\d+)S" itemprop="duration""#)
            .captures(row)
            .and_then(|c| {
                c[1].parse::<u64>()
                    .ok()?
                    .checked_mul(60)?
                    .checked_add(c[2].parse().ok()?)?
                    .checked_mul(20480)
            });
        if let Some(n) = bytes {
            total = total.saturating_add(n);
        }
        let target = absolute(&format!(
            "https://www.datpiff.com/pop-download-track.php?id={id}"
        ))?;
        w.add(
            Entry::new(target)
                .with_package(album.map(decode))
                .with_name(Some(format!("{filename}.mp3")))
                .with_size(bytes),
        );
        if w.full() {
            return Ok(());
        }
    }
    let title = leaf(u)
        .split_once("-mixtape.")
        .ok_or(Error::Protocol)?
        .0
        .replace('-', " ");
    w.add(
        Entry::new(u.clone())
            .with_name(Some(format!("{title}.zip")))
            .with_size(Some(total)),
    );
    Ok(())
}

fn doci(w: &mut Web<'_>, u: &Url, s: &str) {
    if rx!(r#"id="file-download"[^<>]*data-file-id=["']?\d+|stream\.[^/]+/pdf/\d+"#).is_match(s) {
        let name = first(rx!(r#"class="content"\s*><section><h1>([^<]+)"#), s).map(decode);
        let bytes = first(rx!(r"<td>\s*Rozmiar\s*:\s*</td>\s*<td>\s*([^<]+)"), s)
            .and_then(|v| size(v, Some(true)));
        w.add(Entry::new(u.clone()).with_name(name).with_size(bytes));
        return;
    }
    w.package = Some(first(rx!(r"<title>([^<]+)</title>"), s).map_or_else(
        || u.path().to_owned(),
        |v| decode(&rx!(r" - doci\.pl$").replace_all(v.trim(), "")),
    ));
    links(
        w,
        s,
        u,
        &[rx!(
            r#"<article\s*class\s*=\s*"elem"\s*>\s*<header>\s*<img[^<>]*dir[^<>]*>\s*<p[^<>]*>\s*<a href="(/[^"]+)""#
        )],
    );
    let files = rx!(
        r#"class="text-ellipsis elipsis-file"[^>]*><a href="(/[^"]+)"\s*>\s*([^<]+)<.*?Rozmiar\s*:\s*([0-9.]+\s*[GKM]*B)"#
    );
    for c in files.captures_iter(s) {
        let mut name = decode(c[2].trim());
        if !name.to_ascii_lowercase().ends_with(".pdf") {
            name.push_str(".pdf");
        }
        if let Some(url) = parse_http_url(&c[1], Some(u)) {
            w.add(
                Entry::new(url)
                    .with_name(Some(name))
                    .with_size(size(&c[3], Some(true))),
            );
        }
        if w.full() {
            break;
        }
    }
}

fn dance(w: &mut Web<'_>, u: &Url, s: &str) -> Result<(), Error> {
    if s.contains("<h2>No posts") {
        return Err(Error::NotFound);
    }
    if u.path().contains("/category/") {
        links(w, s, u, &[rx!(r"(https?://dancehallarena\.com/[\w-]+/)")]);
        if w.items.is_empty() {
            return Err(Error::Protocol);
        }
        return Ok(());
    }
    for re in [
        rx!(r#"xurl=(%3A%2F%2F[^"]+)" target="#),
        rx!(r#"<iframe[^>]* src=["']([^"']+)"#),
        rx!(r#"href="(https?://[^"]+)" target="_blank""#),
    ] {
        for raw in matches(re, s) {
            let link = if raw.starts_with('%') {
                percent_encoding::percent_decode_str(raw)
                    .decode_utf8_lossy()
                    .into_owned()
            } else {
                raw.to_owned()
            };
            let link = if link.starts_with("://") {
                format!("{}{link}", u.scheme())
            } else {
                link
            };
            if let Some(target) = parse_http_url(&link, Some(u))
                && !target.host_str().is_some_and(|h| {
                    ["facebook.com", "twitter.com", "x.com", "youtube.com"]
                        .iter()
                        .any(|d| on_domain(h, d))
                })
            {
                w.add(Entry::new(target));
            }
        }
    }
    Ok(())
}
fn magazine(w: &mut Web<'_>, u: &Url, s: &str) -> Result<(), Error> {
    w.package = Some(
        first(rx!(r#"id="news-title"><a[^>]*>([^<]+)"#), s)
            .map_or_else(|| u.path().to_owned(), decode),
    );
    let number = |re| {
        first(re, s)
            .and_then(|v| v.parse::<u64>().ok())
            .ok_or(Error::Protocol)
    };
    for field in matches(
        rx!(r#"href[^>]* data-field="([a-z0-9]+)" data-down="\d+""#),
        s,
    ) {
        let down = number(rx!(r#"data-down="(\d+)""#))?
            .checked_mul(number(rx!(r"&down='\+\(down\*(\d+)\)"))?)
            .ok_or(Error::Protocol)?;
        w.link(&format!("/out.php?f={field}&down={down}"), u);
    }
    let mut encoded = false;
    for raw in matches(rx!(r"url=([a-z0-9_/+=%-]+)"), s) {
        encoded = true;
        if let Ok(v) = b64(raw)
            && let Some(target) = parse_http_url(&v, None)
        {
            w.add(Entry::new(target));
        }
    }
    if !encoded {
        let block =
            first(rx!(r">\s*Download Links:\s*</div><br/>(.*?)<br/></div>"), s).map_or(s, |v| v);
        for link in matches(rx!(r#"<a href="(https?://[^"]+)" target="?_blank"#), block) {
            w.link(link, u);
        }
    }
    if w.items.is_empty() {
        return Err(Error::Protocol);
    }
    Ok(())
}
fn drama(w: &mut Web<'_>, u: &Url, s: &str) -> Result<(), Error> {
    if rx!(r"<title>403 Forbidden</title>|>\s*404 Not Found").is_match(s) {
        return Err(Error::NotFound);
    }
    w.package = Some(first(rx!(r"<title>Watch\s+([^<]+)\s+\|"), s).map_or_else(
        || u.path().trim_start_matches('/').replace('-', " "),
        decode,
    ));
    for id in matches(rx!(r"/streaming\.php\?id=([a-z0-9]{8,})"), s) {
        w.link(&format!("https://vidbasic.top/embed/{id}"), u);
    }
    for v in matches(rx!(r#"data-video="(http[^"]+)"\s*>"#), s) {
        w.link(v, u);
    }
    if w.items.is_empty() {
        links(
            w,
            s,
            u,
            &[
                rx!(r#"data-src="(https?[^"]+)""#),
                rx!(r#"<li>\s*<a href="([^"]+)" class="img">\s*<span class="type"#),
            ],
        );
        for v in matches(rx!(r#"<iframe[^<]*src="(https?://[^"]+)""#), s) {
            w.link(v, u);
        }
        if w.items.is_empty() {
            links(
                w,
                s,
                u,
                &[rx!(r#"property="og:image" content="(https?://[^"]+)""#)],
            );
        }
    }
    if w.items.is_empty() {
        return Err(
            if s.is_empty()
                || s.starts_with('{')
                || s.contains("<title>Index of")
                || u.path().starts_with("/wp-")
            {
                Error::NotFound
            } else {
                Error::Protocol
            },
        );
    }
    Ok(())
}

fn article(w: &mut Web<'_>, u: &Url, s: &str, site: &str) -> Result<(), Error> {
    match site {
        "corenews.me" => {
            if s.contains("Es existiert kein Eintrag mit der ID") {
                return Err(Error::NotFound);
            }
            let section = first(
                rx!(r#"<div class="contenttext"(.*?)<p><strong>Tracklist:</strong>"#),
                s,
            )
            .ok_or(Error::Protocol)?;
            for link in matches(rx!(r#"<a href="(https?://[^"]+)"#), section) {
                if !link.contains("http://bit.ly/uploadedpr") && !link.contains("corenews.me") {
                    w.link(link, u);
                }
            }
        }
        "couchtuner.show" => {
            w.package=pick(s,&[
rx!(r#"og:title["'][^>]*content=["']([^"']+)"#),
rx!(r#"(?:title|description)["'][^>]*content=["'](?:\s*Watch\s*Couchtuner\s*)?([^"']+)\s+(?:online\s+for\s+free|\|)"#),
rx!(r#"<h2[^>]+class\s*=\s*"[^"]*title[^"]*"[^>]*>\s*([^<]+)"#),
]).map(decode);
            links(
                w,
                s,
                u,
                &[
                    rx!(r#"Watch[^"]*it[^"]*here[^|]*?<a[^>]+href\s*=\s*["']([^"']+)"#),
                    rx!(r#"<iframe[^>]+src=["']([^"']+)"#),
                    rx!(r#"<a[^>]+href="([^"]+)"[^>]*rel="bookmark""#),
                ],
            );
        }
        "crackhub.site" => {
            w.package = first(rx!(r"<title>\s*([^<]+)\s+&#8211;\s+crackhub213"), s).map(decode);
            let section = first(
                rx!(r#"<h2[^>]*>Downloads</h2>(.*?)<footer[^>]+class\s*=\s*"entry-meta"#),
                s,
            )
            .ok_or(Error::Protocol)?;
            for link in extract_plaintext_urls(section, None) {
                w.add(Entry::new(link));
            }
        }
        "cracked.com" => {
            if let Some(embed) = first(
                rx!(
                    r#"(?:id=youtubePlayer|<iframe[^>]*)\s+src="(?:(?:https?:)?//(?:www\.)?)?(youtube\.com/embed/[^<>"]+)"#
                ),
                s,
            ) {
                w.link(&format!("http://www.{embed}"), u);
            } else {
                w.add(Entry::new(u.clone()));
            }
        }
        "deluxemusic.de" => {
            for re in [
                rx!(r#"dataId\s*:\s*"([a-f0-9-]+)""#),
                rx!(r#"id="player3q" data-id="([a-f0-9-]+)"#),
            ] {
                for id in matches(re, s) {
                    w.add(
                        Entry::new(absolute(&format!(
                            "https://playout.3qsdn.com/config/{id}?key=0&timestamp=0"
                        ))?)
                        .with_referer(Some(u.clone())),
                    );
                }
                if !w.items.is_empty() {
                    break;
                }
            }
        }
        _ => return Err(Error::Unsupported),
    }
    Ok(())
}
