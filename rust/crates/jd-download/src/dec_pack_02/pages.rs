use super::{
    Entry, Error, Result, State, Url, decode, first, join, leaf, matches, rx, site_host, size,
    title, url_name,
};

pub(super) fn extract(s: &mut State<'_>, url: &Url, b: &str) -> Result<()> {
    match s.site {
        "blog.jav4you.com" => jav(s, url, b),
        "burningseries.ac" => series(s, url, b),
        "cadooz.com" => voucher(s, b),
        "camvault.xyz" => vault(s, url, b),
        "chauthanh.info" => anime(s, url, b),
        "camhub.cc" => {
            let slug = leaf(url).replace('-', " ");
            let name = rx!(r" ?[a-f0-9]{16}$").replace_all(&slug, "");
            let link = first(
                rx!(r"(https?://(?:www\.)?(?:camhub\.world|zzpornozz\.xyz)/embed/\d+)"),
                b,
            )
            .map_or(url.as_str(), |v| v);
            s.add(link, Some(format!("{name}.mp4")))
        }
        "camshowdownload.com" => {
            if rx!(r"^/(dl|download)/").is_match(url.path()) {
                return Err(if b.contains("loc") {
                    Error::CaptchaRequired
                } else {
                    Error::NotFound
                });
            }
            s.title = title(b).or_else(|| Some(leaf(url).to_owned()));
            for path in matches(rx!(r#"["'](/(?:dl|download)/[^"']+)["']"#), b) {
                s.push(Entry::new(join(url, path)?));
                if s.full() {
                    break;
                }
            }
            Ok(())
        }
        "byte.to" => {
            s.title = title(b).map(|t| rx!(r"^byte\.to\s*-?\s*").replace_all(&t, "").into_owned());
            for hash in matches(rx!(r"/widgets/button\.php\?([a-z0-9_/+=%-]+)"), b) {
                let hash = percent_encoding::percent_decode_str(hash).decode_utf8_lossy();
                s.add(&format!("https://byte.to/go.php?hash={hash}"), None)?;
                if s.full() {
                    break;
                }
            }
            Ok(())
        }
        "classiccinemaonline.com" => {
            s.title = title(b);
            for re in [
                rx!(r#"<iframe[^>]+src=["']([^"']+)"#),
                rx!(
                    r#"<a[^>]+href\s*=\s*["']([^"']+)["'][^>]*>\s*<button[^>]+class=["'][^"']*btn-warning[^>]*>Download"#
                ),
            ] {
                if let Some(raw) = first(re, b) {
                    s.push(Entry::new(join(url, raw)?));
                }
            }
            Ok(())
        }
        "canna-power.to" => {
            if let Some(link) = first(rx!(r#"URL=(https?://[^"']+)"#), b) {
                s.add(link, None)?;
            } else {
                for link in matches(rx!(r#"<a target=["']_blank["'] href=["']([^"']+)"#), b) {
                    s.add(link, None)?;
                    if s.full() {
                        break;
                    }
                }
            }
            Ok(())
        }
        _ => Err(Error::Unsupported),
    }
}

fn jav(s: &mut State<'_>, url: &Url, b: &str) -> Result<()> {
    if rx!(r"<br />\s+</p>\s+<p></p>\s+<h3>Related Posts:").is_match(b) {
        return Err(Error::NotFound);
    }
    s.title = first(
        rx!(r"<title>([^<]*) (?:-|\|) JAV4You - Huge Japanese AV Place</title>"),
        b,
    )
    .map(decode);
    for raw in matches(rx!(r#"<br\s*/?>\s*<a href=["'](http[^"']+)["']"#), b) {
        let link = join(url, raw)?;
        if site_host(&link) == Some(s.site) {
            continue;
        }
        if matches!(link.host_str(), Some("l.jav4you.com" | "r.jav4you.com")) {
            s.fetch(link, None)?;
        } else {
            s.push(Entry::new(link));
        }
        if s.full() {
            break;
        }
    }
    Ok(())
}

fn series(s: &mut State<'_>, url: &Url, b: &str) -> Result<()> {
    if url.path().starts_with("/out/") {
        return Err(Error::CaptchaRequired);
    }
    if rx!(r"^/serie/[^/]+/\d+/[^/]+/[^/]+/[^/]+$").is_match(url.path()) {
        let raw = [
            rx!(r#"["'](https?[^<>"']+)["'] target=["']_blank["']><span class=["']icon link_go"#),
            rx!(r#"<iframe\s+[^>]*src\s*=\s*["']?([^"'\s>]+)"#),
            rx!(r#"["'](https?[^"']+)["'] target=["']_blank["'] class=["']hoster-player"#),
            rx!(r"(https?://[^/]+/out/\d+)"),
        ]
        .into_iter()
        .find_map(|re| first(re, b))
        .ok_or_else(|| {
            if b.contains("data-lid") {
                Error::CaptchaRequired
            } else {
                Error::Protocol
            }
        })?;
        let target = join(url, raw)?;
        if site_host(&target) == Some(s.site) && target.path().starts_with("/out/") {
            if s.fetch(target, None)?.is_some() {
                return Err(Error::CaptchaRequired);
            }
        } else {
            s.push(Entry::new(target));
        }
        return Ok(());
    }
    s.title = first(
        rx!(r"<title>([^<]+) - Burning Series: Serien online sehen</title>"),
        b,
    )
    .map(decode)
    .or_else(|| {
        let parts = rx!(r"/serie/([^/]+)/\d+/([^/]+)").captures(url.path())?;
        Some(format!(
            "{} - {}",
            parts.get(1)?.as_str().replace('-', ""),
            parts.get(2)?.as_str().replace('-', "")
        ))
    });
    let section = first(
        rx!(r#"<ul class="hoster-tabs top">(.*?)<ul class="hoster-tabs bottom">"#),
        b,
    )
    .or_else(|| first(rx!(r#"<table class="episodes">(.*?)</table>"#), b))
    .map_or(b, |v| v);
    for path in matches(
        rx!(r#"href=["']/?(serie/[^/]+/\d+/[^/]+/[a-z]{2,}/[^/"']+)["']"#),
        section,
    ) {
        s.push(Entry::new(join(url, &format!("/{path}"))?));
        if s.full() {
            break;
        }
    }
    Ok(())
}

fn voucher(s: &mut State<'_>, b: &str) -> Result<()> {
    let cards: Vec<_> = matches(rx!(r#"<div class="ecard[^"]+">(.*?)--></div>"#), b).collect();
    for card in &cards {
        let Some(raw) = first(
            rx!(r#""(https?://[^"]+)"[^<]+title="Hier PDF anzeigen"#),
            card,
        ) else {
            continue;
        };
        let shop = first(rx!(r#"class="ecard-header-title"[^>]*>([^<]+)</h3>"#), card)
            .map(decode)
            .ok_or(Error::Protocol)?;
        let value = first(rx!(r">\s*Wert:\s*</span>\s*(\d+,\d{2})"), card)
            .map_or("null", |v| v.trim_end_matches(",00"));
        let index = if cards.len() > 1 {
            format!("_{}", s.items.len() + 1)
        } else {
            String::new()
        };
        s.title = Some(shop.clone());
        s.add(raw, Some(format!("{shop}_{value}{index}.pdf")))?;
        if s.full() {
            break;
        }
    }
    if s.items.is_empty() {
        return Err(if b.contains("ecard-data-code lazy") {
            Error::Unsupported
        } else if b.len() < 300 {
            Error::NotFound
        } else {
            Error::Protocol
        });
    }
    Ok(())
}

fn vault(s: &mut State<'_>, url: &Url, b: &str) -> Result<()> {
    let tokens: Vec<_> =
        matches(rx!(r#"name=["']videoToken["'][^>]*value=["']([^"']+)"#), b).collect();
    if tokens.is_empty() {
        return Err(Error::Protocol);
    }
    if tokens.len() == 1 {
        let info =
            rx!(r#"class="fa fa-file-video-o"[^>]*></i>([^<]*) \(([\d.]+ [a-z]+)\)"#).captures(b);
        s.title = info
            .as_ref()
            .and_then(|c| c.get(1))
            .map(|m| decode(m.as_str()));
        let bytes = info.and_then(|c| size(c.get(2)?.as_str(), Some(true)));
        s.push(
            Entry::new(url.clone())
                .with_name(s.title.clone())
                .with_size(bytes),
        );
        if !b.contains("#megaDownloadModal") || s.full() {
            return Ok(());
        }
    }
    for token in tokens {
        let data = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("captcha", "")
            .append_pair("token", token)
            .finish();
        let page = s.post(join(url, "/gallery/megadownload")?, data)?;
        for link in matches(
            rx!(r#"download-link["']>\s*<a href=["'](https?[^"']+)"#),
            &page,
        ) {
            s.add(link, None)?;
            if s.full() {
                return Ok(());
            }
        }
    }
    Ok(())
}

fn anime(s: &mut State<'_>, url: &Url, b: &str) -> Result<()> {
    if url.path() == "/404" {
        return Err(Error::NotFound);
    }
    s.title = [
        rx!(r"<title>Download anime(.*?)- Download Anime"),
        rx!(r#"class="bold1">Download anime(.*?)</span>"#),
        rx!(r#"og:title["'][^>]*content=["']([^"']+)"#),
    ]
    .into_iter()
    .find_map(|re| first(re, b))
    .map(decode);
    let links = [
        rx!(r#"<tr><td><a href=["'](/.*?)["']"#),
        rx!(r#"["']([^"']*/download/\d+/.*?)["']"#),
        rx!(r#"(\.\./download/[^<>"']+)"#),
    ]
    .into_iter()
    .map(|re| matches(re, b).collect::<Vec<_>>())
    .find(|links| !links.is_empty())
    .ok_or_else(|| {
        if b.contains("<th>Size</th>") {
            Error::NotFound
        } else {
            Error::Protocol
        }
    })?;
    let sizes: Vec<_> = matches(
        rx!(r#"class=["']center["']>\d+</td>\s*<td>(\d+[^<]+)</td>"#),
        b,
    )
    .collect();
    for (i, raw) in links.iter().enumerate() {
        let mut link = join(url, raw)?;
        if !link.path().contains("/download/eri/") {
            link.set_path(&link.path().replace("/download/", "/download/eri/"));
        }
        let bytes = sizes
            .get(i)
            .filter(|_| sizes.len() == links.len())
            .and_then(|v| size(v, Some(true)));
        let name = url_name(leaf(&link)).map(|n| n.replace(".html", ""));
        s.push(Entry::new(link).with_name(name).with_size(bytes));
        if s.full() {
            break;
        }
    }
    Ok(())
}
