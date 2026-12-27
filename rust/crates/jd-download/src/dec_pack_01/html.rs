use super::{
    Error, HeaderMap, List, Page, Result, Url, Web, first, get, media, param, parse_http_url,
    routes, rx, site_host, social,
};
use crate::crawl::extract_href_urls;

pub(super) fn redirect(web: &Web<'_>, out: &mut List<'_>) -> Result<()> {
    let mut url = out.source.clone();
    for _ in 0..out.options.max_pages.min(6) {
        web.check()?;
        let r = web
            .api
            .get(&url, &HeaderMap::new(), None)
            .map_err(|_| Error::Network)?;
        if let Some(next) = crate::hostweb::redirect(r.status(), r.headers(), &url) {
            let dest = next?;
            if site_host(out.source) == Some("amateurgalore.net")
                && dest.path() == "/"
                && dest.host_str() == Some("www.amateurgalore.net")
            {
                return Err(Error::NotFound);
            }
            if site_host(&dest) != site_host(out.source) {
                out.add(dest.as_str(), None);
                return Ok(());
            }
            if dest.scheme() != "https" {
                return Err(Error::Restricted);
            }
            url = dest;
            continue;
        }
        match r.status().as_u16() {
            404 | 410 => return Err(Error::NotFound),
            429 => return Err(Error::RateLimited(None)),
            401 => return Err(Error::AccountRequired),
            _ => {}
        }
        let s = crate::hostweb::read_text(r)?;
        if site_host(out.source) == Some("amateurgalore.net") {
            amateur(&s, out);
            return Ok(());
        }
        if s.contains("user/login") {
            return Err(Error::AccountRequired);
        }
        if let Some(link) = first(rx!(r#"attr\("href","(https?://[^"]+)"#), &s) {
            out.add(link, None);
            return Ok(());
        }
        return Err(Error::CaptchaRequired);
    }
    Err(Error::Protocol)
}
pub(super) fn extract(site: &str, web: &mut Web<'_>, out: &mut List<'_>, p: &Page) -> Result<()> {
    let s = &p.body;
    match site {
        "abc.net.au" => media::abc(s, out)?,
        "abdl.st" => return Err(Error::CaptchaRequired),
        "adultdb.io" => return Err(Error::Protocol),
        "ak.sv" => {
            akwam(p, out);
            if out.items.is_empty() {
                return Err(Error::NotFound);
            }
        }
        "alphatv.gr" => media::alpha(web, out, p)?,

        "anilinkz.com" => ani(web, out, p)?,
        "animefrenzy.cc" => media::frenzy(web, out, p)?,
        "anime-ultime.net" => {
            out.title(first(rx!(r"(?is)<title>(.*?)</title>"), s));
            for link in rx!(r"info-0-1/[0-9]+/[\w-]+").find_iter(s) {
                if let Some((_, slug)) = link.as_str().rsplit_once('/') {
                    out.add(
                        &format!("/{}", link.as_str()),
                        Some(&format!("{}.mp4", slug.replace('-', " "))),
                    );
                }
            }
        }
        "archivebate.com" => {
            if s.contains("This video has been deleted") {
                return Err(Error::NotFound);
            }
            let player = first(rx!(r#"<iframe src="(https?://[^"]+)"#), s)
                .and_then(|s| parse_http_url(s, None))
                .filter(|u| site_host(u) != Some("archivebate.com"));
            let download = first(
                rx!(r#"href="(https?://[^"]+)" class="btn download-btn""#),
                s,
            )
            .or_else(|| first(rx!(r#"name="fid"[^>]*value="([^"]+)"#), s));
            out.add(
                player
                    .as_ref()
                    .map(Url::as_str)
                    .or(download)
                    .unwrap_or(out.source.as_str()),
                None,
            );
        }
        "areena.yle.fi" => media::areena(web, out, s)?,
        "audionow.de" => media::podcast(web, out, p)?,
        "av-th.co" => {
            out.title(Some(&p.url.path().trim_matches('/').replace('-', " ")));
            out.matches(
                s,
                rx!(r"(https?://(?:www\.)?(?:av-th\.xyz|loadx\.ws)/video/[a-f0-9]{32})"),
            );
            for item in &mut out.items {
                item.referer = Some(p.url.clone());
            }
        }
        "aventertainments.com" => av(s, out),
        "avxhome.st" => avax(p, out),
        "bang.com" | "bangbrosold.com" => social::bang(p, out)?,
        "bato.to" => social::bato(p, out)?,

        _ => return Err(Error::Unsupported),
    }
    Ok(())
}
fn akwam(p: &Page, out: &mut List<'_>) {
    let s = &p.body;
    if let Some(t) = first(rx!(r"<title>([^<]+)"), s) {
        out.title(Some(t.trim_end_matches(" | اكوام")));
    }
    if !p.url.path().starts_with("/movie/")
        && let Some(block) = first(rx!(r#"(?is)id="(?:series|show)-episodes"(.+)widget-4"#), s)
    {
        for u in extract_href_urls(block, &p.url) {
            if u.host_str() == p.url.host_str() {
                out.add(u.as_str(), None);
            }
        }
    } else {
        out.matches(
            s,
            rx!(r#"<a href="([^"]+)"[^>]+(?:link-download|download-link)"#),
        );
        if out.items.is_empty() {
            for u in extract_href_urls(s, &p.url) {
                if routes::allowed(u.host_str().unwrap_or_default())
                    && rx!(r"^/(?:download|link)/[0-9]+").is_match(u.path())
                {
                    out.add(u.as_str(), None);
                }
            }
        }
    }
}
fn avax(p: &Page, out: &mut List<'_>) {
    let s = &p.body;
    let overview = p.url.path().starts_with("/m/");
    if !overview {
        if let Some(t) = first(rx!(r"(?is)<title>(.*?)\s*[|/]\s*AvaxHome"), s)
            .or_else(|| first(rx!(r"<h1>(.*?)</h1>"), s))
        {
            let label =
                first(rx!(r#"class="label label-success"[^>]*>([^<]+)"#), s).unwrap_or_default();
            out.title(Some(&format!("{t} {label}")));
        }
        out.matches(s,rx!(r#"<a href="(https?://[^"]+)"(?:\s+[^>]*target="_blank" rel="nofollow|>Download from)"#));
        out.matches(s, rx!(r#"(https?://[^\s"<>]+)<br\s*/\s*>"#));
        out.matches(
            s,
            rx!(r#""((?:https?:)?//(?:pi?xhst|pixhost)\.(?:com|co|icu)/[^"]+)""#),
        );
    }
    for u in extract_href_urls(s, &p.url) {
        if site_host(&u) == Some("avxhome.st")
            && !u.path().starts_with("/m/")
            && overview != u.path().starts_with("/go/")
        {
            out.add(u.as_str(), None);
        }
    }
}
fn av(s: &str, out: &mut List<'_>) {
    let title =
        first(rx!(r"<title>([^<]+)"), s).map(|t| t.split(" | AVEntertainment").next().unwrap_or(t));
    out.title(title);
    if let (Some(id), Some(name)) = (
        first(rx!(r#"class="top-title">Item #:([^<]+)"#), s),
        first(rx!(r"<h2>([^<]+)"), s),
    ) {
        out.title(Some(&format!(
            "{} - {}",
            id.trim(),
            name.trim_end_matches("&nbsp;")
        )));
    }
    let images = rx!(
        r#"(?i)(https?://imgs\d*\.aventertainments\.com/(?:[a-z0-9]+/)?(?:vodimages/(?:screenshot|gallery)/large|bigcover)/[^<>"']+\.(?:jpg|webp))"#
    );
    for m in images.find_iter(s) {
        let url = m.as_str();
        let leaf = url.rsplit('/').next().unwrap_or_default();
        let name = if url.contains("/bigcover/") {
            format!("cover_{leaf}")
        } else if url.contains("/gallery/") {
            format!("gallery_{leaf}")
        } else if let Some(id) = first(rx!(r"/large/([^/]+)/"), url) {
            format!("screenshot_{id}_{leaf}")
        } else {
            format!("screenshot_{leaf}")
        };
        out.add(url, Some(&name));
    }
    if let Some(cover) = first(
        rx!(r#"imgs\.aventertainments\.com/new/bigcover/([\w-]+\.jpg)""#),
        s,
    ) {
        out.add(
            &format!("http://imgs.aventertainments.com/new/screen_shot/{cover}"),
            Some(&format!("screenshot_{cover}")),
        );
    }
    out.matches(
        s,
        rx!(r#"(https?://(?:www\.)?aventertainments\.com/newdlsample\.aspx[^<>"']+\.mp4)"#),
    );
    out.matches(s, rx!(r#"src\s*[:=]\s*"(https?://[^"]+\.m3u8[^"]*)"#));
}
fn amateur(s: &str, out: &mut List<'_>) {
    for (re, base, end) in [
        (
            rx!(r"videobam\.com/widget/([^/]+)/custom"),
            "http://videobam.com/videos/download/",
            "",
        ),
        (
            rx!(r"movie_id=(\d+)"),
            "http://www.pornrabbit.com/",
            "/bla.html",
        ),
        (
            rx!(r"(?:id_video=|xvideos\.com/embedframe/)(\d+)"),
            "http://www.xvideos.com/video",
            "",
        ),
        (
            rx!(r#"redtube\.com/player/[^>]*>?[^<]*?(?:<param [^>]+)?id=(\d+)"#),
            "http://www.redtube.com/",
            "",
        ),
    ] {
        if let Some(id) = first(re, s) {
            out.add(&format!("{base}{id}{end}"), None);
            return;
        }
    }
    out.matches(s, rx!(r#"<(?:iframe|source) src="([^"]+)""#));
}
fn sources(s: &str, out: &mut List<'_>) {
    for part in rx!(r"escapeall\('([^']+)'").captures_iter(s) {
        if let Some(raw) = part.get(1) {
            let decoded = percent_encoding::percent_decode_str(raw.as_str()).decode_utf8_lossy();
            out.matches(
                &decoded,
                rx!(r#"(?:src|href|url|file)="?((?:https?:)?//[^<>"\s]+)"#),
            );
        }
    }
}
fn ani(web: &mut Web<'_>, out: &mut List<'_>, p: &Page) -> Result<()> {
    if p.url.path().starts_with("/series/") {
        let mut next;
        let mut s = p.body.as_str();
        for n in 1..=out.options.max_pages {
            out.matches(s, rx!(r#"href="(/[^"]+)">\s*<span class="img""#));
            let pages = first(rx!(r"pages:\s*(\d+)"), s)
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or_default();
            if n >= pages
                || n >= out.options.max_pages
                || out.full()
                || param(&p.url, "page").is_some()
            {
                break;
            }
            let prefix =
                first(rx!(r"hrefTextPrefix: '(/series/[^?]+\?page=)"), s).ok_or(Error::Protocol)?;
            next = get(
                web,
                &p.url
                    .join(&format!("{prefix}{}", n + 1))
                    .map_err(|_| Error::Protocol)?,
            )?;
            s = &next.body;
        }
    } else {
        out.title(first(rx!(r"<h2[^>]*>(.*?)</h2>"), &p.body));
        sources(&p.body, out);
        if param(&p.url, "src").is_none() {
            for c in rx!(r#"title="[^"]+ Source" href="(/[^"]+\?src=\d+)""#)
                .captures_iter(&p.body)
                .take(out.options.max_pages)
            {
                if out.full() {
                    break;
                }
                if let Some(m) = c.get(1) {
                    let url = p.url.join(m.as_str()).map_err(|_| Error::Protocol)?;
                    sources(&get(web, &url)?.body, out);
                }
            }
        }
    }
    Ok(())
}
