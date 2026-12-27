use super::{
    Error, Item, Link, MAX_CHUNKS, Url, Value, Web, decode, first, get, join, number, rx, size,
};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD},
};

fn context(b: &str) -> Option<Value> {
    let text = first(
        rx!(r#"<script id="vike_pageContext"[^>]*>(.*?)</script>"#),
        b,
    )?;
    let page: Value = serde_json::from_str(text).ok()?;
    serde_json::from_str(page["islandsCompressed"].as_str()?).ok()
}

fn indexed<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    let list = v.as_array()?;
    list.iter()
        .find_map(|o| list.get(usize::try_from(o[key].as_u64()?).ok()?))
}

fn delivery(b: &str) -> Result<Url, Error> {
    let mut found = None;
    let html = b.replace("\\/", "/");
    for m in rx!(r"aHR0[A-Za-z0-9+/=_-]{40,}").find_iter(&html) {
        let Some(bytes) = [STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD]
            .iter()
            .find_map(|e| e.decode(m.as_str()).ok())
        else {
            continue;
        };
        let Ok(raw) = String::from_utf8(bytes) else {
            continue;
        };
        let decoded = percent_encoding::percent_decode_str(&raw).decode_utf8_lossy();
        let Ok(wrapper) = Url::parse(&decoded) else {
            continue;
        };
        if wrapper.host_str() != Some("x.chip.de") || wrapper.path() != "/intern/dl/" {
            continue;
        }
        for (k, v) in wrapper.query_pairs() {
            if k == "a017" && !v.eq_ignore_ascii_case("chip") {
                return Err(Error::Unsupported);
            }
            if k == "url"
                && let Ok(u) = Url::parse(&v)
                && matches!(u.host_str(), Some("chip.de" | "www.chip.de"))
                && u.path().starts_with("/downloads/getfile/")
                && u.query_pairs().any(|(k, v)| k == "deliver" && v == "web")
            {
                found = Some(u);
            }
        }
    }
    found.ok_or(Error::Invalid)
}

pub(super) fn read(l: &Link, w: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    let p = get(w, &l.url)?;
    let b = &p.body;
    let title = first(rx!(r#"property="og:title"\s+content="([^"]+)""#), b);
    let fallback = l
        .url
        .path()
        .rsplit('/')
        .next()
        .unwrap_or(&l.id)
        .trim_end_matches(".html");
    if l.host == "chip.de" && !l.url.path().starts_with("/download") {
        let mut it = Item::new(&format!("{}.mp4", decode(title.unwrap_or(fallback))), None);
        it.chunks = MAX_CHUNKS;
        let src = first(rx!(r#""contentUrl"\s*:\s*"([^"]+)""#), b).ok_or(Error::Invalid)?;
        it.direct(&p.url, &src.replace("\\/", "/"))?;
        return Ok(it);
    }
    let eu = l.host == "chip.eu";
    if eu && !b.contains("downloadnow_button") {
        return Err(Error::Missing);
    }
    let ctx = context(b).unwrap_or_default();
    let orig = indexed(&ctx, "originalName").and_then(Value::as_str);
    let name = first(rx!(r#""downloadName"\s*:\s*"([^"]+)""#), b)
        .or(title)
        .map_or_else(|| fallback.to_owned(), |t| format!("{t}_{}", l.id));
    let bytes = file_size(b, &ctx);
    let mut it = Item::new(&decode(orig.unwrap_or(&name)), bytes);
    it.resume = !eu;
    if !download {
        return Ok(it);
    }
    if eu {
        let path = first(rx!(r#""(/../download_getfile_[^"]+)""#), b)
            .or_else(|| first(rx!(r#"href="([^"]+)" rel="nofollow" class="dwnld""#), b))
            .ok_or(Error::Invalid)?;
        let next = get(w, &join(&p.url, path)?)?;
        let src = first(rx!(r#"If not, please click <a href="([^"]+)""#), &next.body)
            .ok_or(Error::Invalid)?;
        it.direct(&next.url, src)?;
    } else {
        let next = get(w, &delivery(b)?)?;
        let html = decode(&next.body)
            .replace("&quot;", "\"")
            .replace("\\/", "/");
        let src = first(
            rx!(r#""downloadUrl"\s*:\s*"(https://[^"]*securedl[^"]*)""#),
            &html,
        )
        .ok_or(Error::Invalid)?;
        it.direct(&next.url, src)?;
    }
    Ok(it)
}

fn file_size(body: &str, context: &Value) -> Option<u64> {
    let displayed = rx!(
        r"(?:Datei-Größe|Dateigröße|File size):\s*(?:<br />)?</(?:dt|th)>\s*<(?:dd|td)>([^<]+)"
    );
    first(rx!(r#"itemprop="fileSize" content="([0-9]+)"#), body)
        .and_then(|n| n.parse().ok())
        .or_else(|| indexed(context, "sizeBytes").and_then(number))
        .or_else(|| {
            first(rx!(r#""downloadFileSize"\s*:\s*"?([0-9]+)"#), body)?
                .parse::<u64>()
                .ok()?
                .checked_mul(1_048_576)
        })
        .or_else(|| first(displayed, body).and_then(|v| size(v, Some(true))))
}
