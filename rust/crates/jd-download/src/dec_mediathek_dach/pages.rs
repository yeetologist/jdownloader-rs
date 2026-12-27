use super::{List, Result, Value, Web, blocked, body, decode, field, first, parse, rows, rx};
use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD};

pub(super) fn media(out: &mut List<'_>, v: &Value) {
    out.title(field(
        v,
        &[
            "/widgets/0/title",
            "/data/attributes/metadata/title",
            "/playlist/title",
            "/title",
            "/name",
            "/headline",
            "/meta/title",
        ],
    ));
    visit(out, v, false);
}
fn visit(out: &mut List<'_>, v: &Value, stream: bool) {
    if out.full() {
        return;
    }
    if let Some(array) = v.as_array() {
        for item in array {
            visit(out, item, stream);
            if out.full() {
                break;
            }
        }
        return;
    }
    let Some(obj) = v.as_object() else { return };
    if blocked(v) {
        out.restricted = true;
        return;
    }

    let name = field(v, &["/fileName", "/filename"])
        .map(str::to_owned)
        .or_else(|| {
            v.get("contentUrl")?;
            Some(format!("{}.mp4", decode(v["name"].as_str()?)))
        });
    let size = v["fileSize"].as_u64().or_else(|| v["length"].as_u64());
    for (k, val) in obj {
        if out.full() {
            break;
        }
        match k.as_str() {
            "images" | "image" | "poster" | "thumbnail" | "teaserImage" | "tracking"
            | "advertising" | "links" | "logo" => {}
            "contentUrl" | "webvttUrl" | "downloadUrl" | "audioURL" | "videoURL"
            | "progressive" | "_stream" | "file" | "src" | "uri" | "url" | "href"
                if val.is_string() || val.is_array() =>
            {
                for s in val
                    .as_str()
                    .into_iter()
                    .chain(rows(val).filter_map(Value::as_str))
                {
                    if (stream
                        || !matches!(k.as_str(), "url" | "href" | "src" | "file" | "uri")
                        || rx!(r"(?i)\.(?:mp[34]|m4a|m3u8|mpd|vtt|srt|ttml|webm|aac)(?:[?#]|$)")
                            .is_match(s))
                        && (s.starts_with('/')
                            || s.starts_with("https://")
                            || s.starts_with("http://"))
                    {
                        out.add(&rx!(r"\{&[^}]+\}").replace_all(s, ""), name.clone(), size);
                    }
                }
            }
            _ => {
                let playable = matches!(
                    k.as_str(),
                    "streams"
                        | "videoStreams"
                        | "media"
                        | "sources"
                        | "tracks"
                        | "captions"
                        | "subtitles"
                        | "assets"
                        | "enclosures"
                        | "qualities"
                        | "downloads"
                        | "audioList"
                        | "subtitle"
                        | "enclosure"
                );
                visit(out, val, stream || playable);
            }
        }
    }
}
pub(super) fn title(html: &str) -> Option<&str> {
    first(
        rx!(r#"(?i)property=["']og:title["'][^>]*content=["']([^"']+)"#),
        html,
    )
    .or_else(|| first(rx!(r"(?i)<title[^>]*>([^<]+)"), html))
}
fn state(raw: &str) -> Option<Value> {
    serde_json::Deserializer::from_str(raw.trim_start())
        .into_iter()
        .next()?
        .ok()
}
pub(super) fn embedded(out: &mut List<'_>, html: &str) {
    out.title(title(html));
    if let Some(v) = state(html) {
        media(out, &v);
    }
    let pattern = rx!(
        r#"(?is)(?:data-(?:jsb|config|v|ctrl-player)=["'](.*?)["'](?:\s|>)|<script[^>]*>(.*?)</script>)"#
    );
    for cap in pattern.captures_iter(html) {
        let Some(raw) = cap.get(1).or_else(|| cap.get(2)) else {
            continue;
        };
        if let Some(v) = state(&decode(raw.as_str()).replace("&quot;", "\"")) {
            media(out, &v);
        }
    }
    let pattern = rx!(
        r#"(?i)(?:(?:var\s+)?(?:playlist|contentResource|flashPlayerOptions|gseaInlineMediaData\["[^"]+"\])\s*=|storeAndPlay\()\s*"#
    );
    for m in pattern.find_iter(html) {
        if let Some(v) = state(&html[m.end()..]) {
            if let Some(inner) = v
                .as_str()
                .and_then(|s| state(&decode(s).replace("&quot;", "\"")))
            {
                media(out, &inner);
            } else {
                media(out, &v);
            }
        }
    }
    let pattern = rx!(
        r#"(?i)(?:property=["']og:(?:audio|video)["'][^>]*content|<(?:source|track|video|audio)\b[^>]*?src|class="mediaplayer-download"[^>]*>\s*<a href)=["']([^"']+)"#
    );
    for c in pattern.captures_iter(html) {
        out.add(&c[1], None, None);
    }
    let audio_ids: std::collections::HashSet<_> = out
        .items
        .iter()
        .filter_map(|e| first(rx!(r"(\d+)\.?[A-Za-z]+\.mp3$"), e.url.path()).map(str::to_owned))
        .collect();
    if rx!(r#"data-cridid=["']crid://"#).find_iter(html).count() == audio_ids.len() {
        return;
    }
    for c in rx!(r#"data-cridid=["'](crid://[^"']+)"#).captures_iter(html) {
        if first(rx!(r"(\d+)$"), &c[1]).is_some_and(|id| audio_ids.contains(id)) {
            continue;
        }
        let id = STANDARD_NO_PAD.encode(&c[1]);
        out.add(
            &format!("https://www.ardmediathek.de/ard/player/{id}"),
            None,
            None,
        );
    }
}
pub(super) fn website(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let domain = super::site_host(out.source);
    if domain == Some("mdr.de")
        && let Some(id) = first(rx!(r"/((?:video|audio)-\d+)\.html$"), out.source.path())
    {
        return xml(
            web,
            out,
            &format!("https://www.mdr.de/mediathek/mdr-videos/d/{id}-avCustom.xml"),
        );
    }
    let html = body(web, out.source)?;
    if domain == Some("daserste.de") && html.contains("data-ctrl-player=") {
        return xml(
            web,
            out,
            &out.source.as_str().replace(".html", "~playerXml.xml"),
        );
    }
    if let Some(s) = first(
        rx!(r#"['"]((?:https?://|/)[^'"<>]+-avCustom\.xml)['"]"#),
        &html.replace(r"\/", "/"),
    ) {
        let u = out.source.join(s).map_err(|_| super::Error::Protocol)?;
        return xml(web, out, u.as_str());
    }
    embedded(out, &html);
    if domain == Some("ndr.de")
        && out.items.is_empty()
        && let Some(id) = first(rx!(r"([A-Za-z0-9]+\d+)-(?:ard)?player_"), &html)
    {
        media(
            out,
            &super::get(web, &format!("https://www.ndr.de/{id}-ardjson.json"))?,
        );
    }
    if domain == Some("sandmann.de") {
        for cap in rx!(r#"data-jsb='(\{.*?\})'"#)
            .captures_iter(&html)
            .take(out.options.max_pages)
        {
            if out.full() {
                break;
            }
            if let Some(v) = state(&cap[1])
                && let Some(url) = v["media"].as_str()
            {
                out.title(field(&v, &["/analytics/rbbtitle"]));
                media(out, &super::get(web, url)?);
            }
        }
    }
    if domain == Some("daserste.de") {
        for cap in rx!(r#"class="av-playerContainer notDownloadable">\s*<a href="(/[^"]+)""#)
            .captures_iter(&html)
        {
            out.add(&cap[1], None, None);
            if out.full() {
                break;
            }
        }
    }
    for c in rx!(r#"["']mediaObj["']\s*:\s*\{\s*["']url["']\s*:\s*["'](https?://[^"']+)"#)
        .captures_iter(&html)
        .take(out.options.max_pages)
    {
        if out.full() {
            break;
        }
        let js = body(web, &parse(&c[1])?)?;
        embedded(out, &js);
    }
    Ok(())
}
fn xml(web: &mut Web<'_>, out: &mut List<'_>, s: &str) -> Result<()> {
    let text = body(web, &parse(s)?)?
        .replace("<![CDATA[", "")
        .replace("]]>", "");
    out.title(first(
        rx!(r"<(?:shareTitle|headline|broadcastName)>([^<]+)"),
        &text,
    ));
    let media = rx!(
        r"<(?:progressiveDownloadUrl|fileName|adaptiveHttpStreamingRedirectorUrl|videoSubtitleUrl|webvttUrl)>\s*(https?://[^<]+)"
    );
    for c in media.captures_iter(&text) {
        out.add(&c[1], None, None);
        if out.full() {
            break;
        }
    }
    Ok(())
}
