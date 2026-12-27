use super::{
    Api, CancelToken, Error, HeaderMap, HeaderValue, List, Method, Result, Url, Web, base64,
    checked, data, field, first, header, parse, parse_http_url, read_text, redirect,
    referer_headers, request, rows, rx, size,
};

pub(super) fn generic(
    site: &str,
    net: &dyn Api,
    cancel: &CancelToken,
    out: &mut List<'_>,
) -> Result<()> {
    let mut url = out.source.clone();
    if matches!(site, "m3u8" | "f4m")
        && let Some(raw) = first(rx!(r"[?&#]forced_referer=(.+)$"), url.as_str())
    {
        let referer = if raw.len().is_multiple_of(2) && raw.bytes().all(|b| b.is_ascii_hexdigit()) {
            let bytes = (0..raw.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&raw[i..i + 2], 16))
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|_| Error::InvalidUrl)?;
            String::from_utf8(bytes).ok()
        } else {
            base64(raw)
        };
        out.referer = parse(referer.as_deref().ok_or(Error::InvalidUrl)?)?;
        url = parse(&url.as_str()[..url.as_str().len() - raw.len() - 16])?;
    }
    let mut headers = HeaderMap::new();
    if out.referer != *out.source {
        headers = referer_headers(&out.referer);
    }
    headers.insert(
        header::ACCEPT_ENCODING,
        HeaderValue::from_static("identity"),
    );
    for _ in 0..=8 {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let response = net.get(&url, &headers, None).map_err(|_| Error::Network)?;
        if let Some(target) = redirect(response.status(), response.headers(), &url) {
            let mut target = parse(target?.as_str())?;
            if site == "hif.to" {
                out.add(target.as_str(), None);
                target
                    .set_host(Some("turbobit.net"))
                    .map_err(|_| Error::Protocol)?;
                out.add(target.as_str(), None);
                return Ok(());
            }
            if url.scheme() == "https" && target.scheme() != "https" {
                return Err(Error::Restricted);
            }
            url = target;
            continue;
        }
        let s = checked(response.status().as_u16(), read_text(response)?)?;
        return match site {
            "hif.to" => Err(Error::NotFound),
            "ram" => {
                out.matches(&s, rx!(r#"\b(https?://[^\s"'<>]+\.(?:rmvb|rm|ra))\b"#));
                Ok(())
            }
            "googlegroups.com" => {
                groups(out, &s);
                Ok(())
            }
            "kaltura.com" => kaltura(out, &s),
            "nzb" => nzb(out, &s),
            "f4m" if !s.contains("#EXTM3U") => {
                f4m(out, &s, &url);
                Ok(())
            }
            _ => hls(out, &s, &url),
        };
    }
    Err(Error::Protocol)
}
fn groups(out: &mut List<'_>, s: &str) {
    for c in rx!(r#"class="namecol".*?<a[^>]*href="([^"]+)">([^<]+)</a>.*?class="sizecol">([^<]*)"#)
        .captures_iter(s)
    {
        if let Some(e) = out.add(&c[1], Some(&c[2])) {
            e.size = size(&c[3], None);
        }
        if out.full() {
            break;
        }
    }
}
fn kaltura(out: &mut List<'_>, s: &str) -> Result<()> {
    let ids = rx!(r"/p/(\d+)/uiconf_id/\d+/entry_id/([a-z0-9_]+)")
        .captures(out.source.path())
        .ok_or(Error::InvalidUrl)?;
    let v = data(
        s.split_once("kalturaIframePackageData")
            .and_then(|(_, r)| r.split_once('='))
            .ok_or(Error::Protocol)?
            .1,
    )?;
    let entry = &v["entryResult"];
    let meta = &entry["meta"];
    out.title(meta["name"].as_str());
    let sp = first(rx!(r"sp/(\d+)"), field(&meta["dataUrl"])?).ok_or(Error::Protocol)?;
    for f in rows(&entry["contextData"]["flavorAssets"]) {
        if out.full() {
            break;
        }
        if ["size", "width", "height", "bitrate"]
            .iter()
            .any(|k| f[k].as_u64().unwrap_or_default() == 0)
        {
            continue;
        }
        let path = format!(
            "/p/{}/sp/{sp}/playManifest/entryId/{}/flavorId/{}/format/url/protocol/http/a.mp4",
            &ids[1],
            &ids[2],
            field(&f["id"])?
        );
        let name = format!(
            "{}_{}x{}.{}",
            field(&meta["name"])?,
            f["width"],
            f["height"],
            field(&f["fileExt"])?
        );
        if let Some(e) = out.add(&path, Some(&name)) {
            e.size = f["size"].as_u64().and_then(|n| n.checked_mul(1024));
        }
    }
    Ok(())
}
fn nzb(out: &mut List<'_>, s: &str) -> Result<()> {
    if !rx!(r"<nzb\b").is_match(s) {
        return Err(Error::Protocol);
    }
    let doc = scraper::Html::parse_fragment(s);
    let selector = |s: &str| scraper::Selector::parse(s).map_err(|_| Error::Protocol);
    let files = selector("nzb file[subject]")?;
    let segments = selector("segments segment[bytes][number]")?;
    let source_name = super::decoded(out.last());
    let password = first(rx!(r"^[^{]+\{\{(.+?)\}\}\.nzb$"), &source_name).map(str::to_owned);
    for file in doc.select(&files) {
        if out.full() {
            break;
        }
        let subject = file.attr("subject").ok_or(Error::Protocol)?;
        let name = first(rx!(r#""([^"]+)""#), subject)
            .or_else(|| first(rx!(r"^(.+?)\s*\(0*1/"), subject))
            .unwrap_or(subject);
        let date = file.attr("date").unwrap_or("0");
        let mut seen = std::collections::HashSet::new();
        let bytes = file
            .select(&segments)
            .filter(|e| e.text().any(|s| !s.trim().is_empty()) && seen.insert(e.attr("number")))
            .try_fold(0_u64, |a, e| a.checked_add(e.attr("bytes")?.parse().ok()?));
        if seen.is_empty() {
            continue;
        }
        let mut u = out.source.clone();
        u.set_fragment(Some(&format!("usenet={name}|{}|{date}", seen.len())));
        if let Some(e) = out.add(u.as_str(), Some(name)) {
            e.size = bytes;
            e.password.clone_from(&password);
        }
    }
    Ok(())
}
fn f4m(out: &mut List<'_>, s: &str, url: &Url) {
    use std::fmt::Write;
    let last = out.last().to_owned();
    let title = if last.eq_ignore_ascii_case("manifest.f4m") {
        "Unknown"
    } else {
        out.title(Some(&last));
        last.trim_end_matches(".f4m")
    };
    let id = first(rx!(r"<id>([^<]+)</id>"), s).filter(|s| s.contains('.'));
    for m in rx!(r"<media\b[^>]+>").find_iter(s) {
        if out.full() {
            break;
        }
        let tag = m.as_str();
        let Some(raw) = first(rx!(r#"\burl=["']([^"']+)"#), tag) else {
            continue;
        };
        let mut name = id.unwrap_or(title).to_owned();
        if let (Some(w), Some(h)) = (
            first(rx!(r#"width=["'](\d+)"#), tag),
            first(rx!(r#"height=["'](\d+)"#), tag),
        ) {
            let _ = write!(name, "_{w}x{h}");
        }
        if let Some(b) = first(rx!(r#"bitrate=["'](\d+)"#), tag) {
            let _ = write!(name, "_br{b}");
        }
        if id.is_none() {
            name.push_str(".mp4");
        }
        let mut manifest = url.clone();
        manifest.set_fragment(Some(&format!("hds={raw}")));
        if let Some(e) = out.add(manifest.as_str(), Some(&name)) {
            let duration = first(rx!(r"<duration>(\d+)\.(?:\d{3}|\d{6})</duration>"), s)
                .and_then(|d| d.parse::<u64>().ok());
            let bitrate =
                first(rx!(r#"bitrate=["'](\d+)"#), tag).and_then(|b| b.parse::<u64>().ok());
            e.size = duration
                .zip(bitrate)
                .and_then(|(t, b)| t.checked_mul(b)?.checked_mul(125))
                .filter(|n| *n > 0);
        }
    }
}
fn hls(out: &mut List<'_>, s: &str, url: &Url) -> Result<()> {
    if !s.contains("#EXTM3U") {
        return Err(Error::Protocol);
    }
    if out.title.is_none() {
        out.title(
            first(
                rx!(
                    r#"#EXT-X-SESSION-DATA:DATA-ID\s*=\s*"[^"]*title"[^\r\n]*VALUE\s*=\s*"([^"]+)""#
                ),
                s,
            )
            .or_else(|| {
                first(rx!(r"/([^/]+)\.m3u8$"), url.path())
                    .filter(|t| !t.eq_ignore_ascii_case("master"))
            }),
        );
    }
    let title = out.title.as_deref().unwrap_or("video").to_owned();
    if !s.contains("#EXT-X-STREAM-INF") {
        out.add(url.as_str(), Some(&format!("{title}.mp4")));
        return Ok(());
    }
    for (tag, u) in variants(s, url) {
        if out.full() {
            break;
        }
        let quality = first(rx!(r"RESOLUTION=(\d+x\d+)"), tag)
            .or_else(|| first(rx!(r"BANDWIDTH=(\d+)"), tag))
            .unwrap_or("stream");
        let audio = tracks(s, tag, "AUDIO");
        let mut subs = tracks(s, tag, "SUBTITLES");
        subs.push("");
        for a in audio.iter().copied().chain(audio.is_empty().then_some("")) {
            for sub in &subs {
                if out.full() {
                    return Ok(());
                }
                let mut link = u.clone();
                let mut parts = vec![title.as_str(), quality];
                let mut fragment = url::form_urlencoded::Serializer::new(String::new());
                for (k, v) in [("audio", a), ("sub", *sub)] {
                    if !v.is_empty() {
                        fragment.append_pair(k, v);
                        parts.push(v);
                    }
                }
                if parts.len() > 2 {
                    link.set_fragment(Some(&fragment.finish()));
                }
                out.add(link.as_str(), Some(&format!("{}.mp4", parts.join("_"))));
            }
        }
    }
    Ok(())
}
fn tracks<'a>(s: &'a str, tag: &str, kind: &str) -> Vec<&'a str> {
    let group = if kind == "AUDIO" {
        first(rx!(r#"\bAUDIO="([^"]+)""#), tag)
    } else {
        first(rx!(r#"\bSUBTITLES="([^"]+)""#), tag)
    };
    let Some(group) = group else { return vec![] };
    s.lines()
        .filter(|l| {
            l.starts_with("#EXT-X-MEDIA:")
                && first(rx!(r"TYPE=([A-Z]+)"), l) == Some(kind)
                && first(rx!(r#"GROUP-ID="([^"]+)""#), l) == Some(group)
        })
        .filter_map(|l| {
            first(rx!(r#"NAME="([^"]+)""#), l).or_else(|| first(rx!(r#"LANGUAGE="([^"]+)""#), l))
        })
        .collect()
}
fn variants<'a>(s: &'a str, url: &Url) -> Vec<(&'a str, Url)> {
    let mut result: Vec<(&str, Url)> = vec![];
    let mut index = std::collections::HashMap::new();
    let mut info = None;
    let rate = |tag: &str| {
        first(rx!(r"\bBANDWIDTH=(\d+)"), tag)
            .and_then(|b| b.parse::<u64>().ok())
            .unwrap_or_default()
    };
    for line in s.lines().map(str::trim) {
        if line.starts_with("#EXT-X-STREAM-INF:") {
            info = Some(line);
        } else if !line.is_empty()
            && !line.starts_with('#')
            && let Some(tag) = info.take()
            && let Some(u) = parse_http_url(line, Some(url))
        {
            let key = rx!(r"(?:AVERAGE-)?BANDWIDTH=\d+,?").replace_all(tag, "");
            let pos = *index.entry(key).or_insert(result.len());
            if let Some(previous) = result.get_mut(pos) {
                if rate(tag) > rate(previous.0) {
                    *previous = (tag, u);
                }
            } else {
                result.push((tag, u));
            }
        }
    }
    result.sort_by_cached_key(|(tag, _)| {
        std::cmp::Reverse(
            first(rx!(r"RESOLUTION=\d+x(\d+)"), tag)
                .and_then(|h| h.parse::<u32>().ok())
                .unwrap_or_default(),
        )
    });
    result
}
pub(super) fn gronkh(
    net: &dyn Api,
    cancel: &CancelToken,
    w: &mut Web<'_>,
    out: &mut List<'_>,
) -> Result<()> {
    let mut headers = HeaderMap::new();
    for key in [header::ORIGIN, header::REFERER] {
        headers.insert(key, HeaderValue::from_static("https://www.gronkh.tv"));
    }
    let mut api = |kind: &str| {
        data(&request(
            w,
            &format!(
                "https://api.gronkh.tv/v1/video/{kind}?episode={}",
                out.last()
            ),
            Method::Get,
            &headers,
        )?)
    };
    let info = api("info")?;
    let url = parse(field(&api("playlist")?["playlist_url"])?)?;
    out.title(Some(field(&info["title"])?));
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    let response = net.get(&url, &headers, None).map_err(|_| Error::Network)?;
    hls(
        out,
        &checked(response.status().as_u16(), read_text(response)?)?,
        &url,
    )
}
