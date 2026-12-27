use super::{
    Entry, Error, HashSet, Page, Payload, Result, STANDARD, State, Url, Value, aes,
    extract_plaintext_urls, first, join, json, pages, param, parse_http_url, redirect, rx,
    site_host,
};
use base64::Engine as _;
use scraper::{Html, Selector};

fn flag(v: &Value) -> bool {
    v == true || v == "true" || v == 1
}
fn protected(state: &mut State<'_>, page: &Page, path: &str, data: Value) -> Result<Value> {
    let result = state
        .fetch(
            join(&page.url, path)?,
            Some(page.url.clone()),
            Some(Payload::Json(data)),
        )?
        .ok_or(Error::Protocol)?;
    let v = json(&result.body)?;
    if flag(&v["passwordFail"]) {
        return Err(Error::PasswordRequired);
    }
    if flag(&v["captchaFail"]) || flag(&v["security"]["useCaptcha"]) {
        return Err(Error::CaptchaRequired);
    }
    if ["message", "messsage"].iter().any(|key| {
        v[key]
            .as_str()
            .is_some_and(|s| s.to_ascii_lowercase().contains("not found"))
    }) {
        return Err(Error::NotFound);
    }
    Ok(v)
}

pub(super) fn safe(state: &mut State<'_>, page: &Page) -> Result<()> {
    let uid = page.url.path().rsplit('/').next().ok_or(Error::Protocol)?;
    let mut response = protected(
        state,
        page,
        "/v1/protected",
        serde_json::json!({"hash":uid}),
    )?;
    if flag(&response["security"]["usePassword"]) {
        let data = serde_json::json!({"hash":uid,"password":state.password(&page.url)?});
        response = protected(state, page, "/v1/captcha", data)?;
    }
    for row in response["links"].as_array().ok_or(Error::Protocol)? {
        if let Some(url) = row["url"].as_str().and_then(|s| parse_http_url(s, None)) {
            state.add(url);
        }
    }
    Ok(())
}

fn identifier(v: &Value) -> Result<String> {
    v.as_str()
        .map(str::to_owned)
        .or_else(|| v.as_u64().map(|n| n.to_string()))
        .filter(|s| rx!(r"^[a-z0-9_-]+$").is_match(s))
        .ok_or(Error::Protocol)
}
fn file(id: &Value) -> Result<Url> {
    Url::parse(&format!(
        "https://www.linkbox.to/f-detail/{}",
        identifier(id)?
    ))
    .map_err(|_| Error::Protocol)
}

fn linkbox_entry(folder: &Url, row: &Value, path: Option<&str>) -> Result<Entry> {
    let name = row["name"].as_str().map(str::trim);
    if row["type"] == "dir" {
        let mut child = folder.clone();
        child.set_query(None);
        let pid = identifier(&row["id"])?;
        if !pid.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Error::Protocol);
        }
        child.query_pairs_mut().append_pair("pid", &pid);
        let dir = name.map(|n| path.map_or_else(|| n.to_owned(), |p| format!("{p}/{n}")));
        return Ok(Entry::new(child).with_subdir(dir));
    }
    let filename = name.map(|n| {
        if let Some(ext) = row["sub_type"].as_str().filter(|s| !s.is_empty()) {
            let suffix = format!(".{}", ext.trim_start_matches('.'));
            if !n
                .to_ascii_lowercase()
                .ends_with(&suffix.to_ascii_lowercase())
            {
                return format!("{n}{suffix}");
            }
        }
        n.to_owned()
    });
    Ok(Entry::new(file(&row["item_id"])?)
        .with_name(filename)
        .with_size(row["size"].as_u64())
        .with_subdir(path.map(str::to_owned)))
}

pub(super) fn linkbox(state: &mut State<'_>, mut folder: Url) -> Result<()> {
    if folder.path().starts_with("/f/") {
        let response = state.request(&folder, None, None)?;
        folder =
            redirect(response.status(), response.headers(), &folder).ok_or(Error::NotFound)??;
        if site_host(&folder) != Some("linkbox.to") {
            return Err(Error::NotFound);
        }
    }
    let (kind, token) = folder
        .path()
        .strip_prefix("/a/")
        .and_then(|p| p.split_once('/'))
        .ok_or(Error::NotFound)?;
    let scene = match kind {
        "d" => "comList",
        "f" => "singleItem",
        _ => "singleGroup",
    };
    let pid = param(&folder, "pid");
    let base = Url::parse("https://www.linkbox.to/").map_err(|_| Error::Protocol)?;
    let stable = join(&base, folder.path())?;
    for number in 1..=state.options.max_pages {
        let mut api = join(
            &base,
            "/api/file/share_out_list/?platform=web&pf=web&lan=en&sortField=name&sortAsc=1&pageSize=50",
        )?;
        api.query_pairs_mut()
            .append_pair("shareToken", token)
            .append_pair("needTpInfo", "1")
            .append_pair("scene", scene)
            .append_pair("pid", pid.as_deref().map_or("0", |v| v))
            .append_pair("pageNo", &number.to_string());
        let Some(page) = state.fetch(api, None, None)? else {
            return Ok(());
        };
        let root = json(&page.body)?;
        let data = root.get("data").ok_or(Error::Protocol)?;
        if data.is_null() {
            return Err(Error::NotFound);
        }
        if data["shareType"] == "singleItem" {
            state.add(file(&data["itemId"])?);
            break;
        }
        if number == 1 {
            state.title = data["dirName"].as_str().map(str::to_owned);
        }
        let rows = data["list"].as_array().ok_or(Error::Protocol)?;
        let before = state.items.len();
        for row in rows {
            let entry = linkbox_entry(&stable, row, state.title.as_deref())?;
            state.push(entry);
            if state.full() {
                return Ok(());
            }
        }
        if state.items.len() - before < 50 {
            break;
        }
    }
    Ok(())
}

fn cnl_fields(body: &str) -> Option<(String, String)> {
    if let Some(c) =
        rx!(r#"(?:CNLPOP|cnlform)\s*\(\s*'[^']*'\s*,\s*'([a-f0-9]{32})'\s*,\s*'([^']+)'"#)
            .captures(body)
    {
        return Some((c.get(1)?.as_str().to_owned(), c.get(2)?.as_str().to_owned()));
    }
    let doc = Html::parse_document(body);
    let selector = Selector::parse("input[name][value]").ok()?;
    let mut key = None;
    let mut crypted = None;
    for el in doc.select(&selector) {
        let raw = el.attr("value")?;
        let value = percent_encoding::percent_decode_str(raw)
            .decode_utf8()
            .ok()?;
        match el.attr("name")? {
            "jk" | "k" => {
                key = first(
                    rx!(r#"^(?:function\s+f\s*\(\s*\)\s*\{\s*return\s*['"])?([a-f0-9]{32})(?:['"]\s*;?\s*\})?$"#),
                    value.trim(),
                )
                .map(str::to_owned);
            }
            "crypted" => crypted = Some(value.into_owned()),
            _ => {}
        }
    }
    Some((key?, crypted?))
}

fn cnl(body: &str) -> Result<Vec<Url>> {
    let (hex, encoded) = cnl_fields(body).ok_or(Error::Unsupported)?;
    let mut key = [0; 16];
    for (i, b) in key.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).map_err(|_| Error::Protocol)?;
    }
    let mut data = STANDARD
        .decode(encoded.trim().replace(' ', "+"))
        .map_err(|_| Error::Protocol)?;
    aes::decrypt(&key, &mut data, Some(key))?;
    let text = std::str::from_utf8(&data).map_err(|_| Error::Protocol)?;
    Ok(extract_plaintext_urls(
        text.trim_end_matches(char::is_control),
        None,
    ))
}

fn link(state: &mut State<'_>, base: &Url, id: &str) -> Result<()> {
    let mut target = join(base, &format!("/Link/{id}.html"))?;
    for _ in 0..4 {
        let Some(page) = state.fetch(target, Some(base.clone()), None)? else {
            return Ok(());
        };
        if rx!(r"friendlyduck\.com/|/usenet\.html|powerusenet\.xyz").is_match(&page.body) {
            return Ok(());
        }
        let raw = first(
            rx!(r#"["'](https?://[^/]+/(?:index\.php\?Action=Go|Go/)[^'"]+)"#),
            &page.body,
        )
        .ok_or(Error::Unsupported)?;
        target = join(&page.url, raw)?;
        if !state.internal(&target) {
            state.add(target);
            return Ok(());
        }
    }
    Err(Error::Protocol)
}

fn mirror(state: &mut State<'_>, page: &Page) -> Result<()> {
    let body = &page.body;
    if body.contains("window container offline") {
        return Err(Error::NotFound);
    }
    if param(&page.url, "mirror").as_deref() == Some("666") && body.contains("usenet") {
        return Ok(());
    }
    if let Ok(urls) = cnl(body)
        && !urls.is_empty()
    {
        for url in urls {
            state.add(url);
        }
        return Ok(());
    }
    let dlc = first(
        rx!(r#"(?:DownloadDLC\w*|dlcdownload[^>]*onclick=[^(]*)\(\s*['"]([a-z0-9_-]+)['"]"#),
        body,
    )
    .or_else(|| {
        first(
            rx!(r#"onclick="DownloadDLC[^"]+"[^>]*data-\w+="([a-z0-9_-]+)"#),
            body,
        )
    })
    .or_else(|| first(rx!(r#"/DLC/([a-z0-9_-]+)\.dlc"#), body));
    let mut seen = HashSet::new();
    for cap in
        rx!(r#"(?:<button[^>]*\sdata-[a-z0-9]{5,}=['"]|href=['"]/Link/)([a-z0-9]+)(?:\.html)?['"]"#)
            .captures_iter(body)
    {
        let id = cap.get(1).ok_or(Error::Protocol)?.as_str();
        if seen.insert(id) {
            link(state, &page.url, id)?;
        }
        if state.full() {
            return Ok(());
        }
    }
    if seen.is_empty() {
        if let Some(id) = dlc {
            state.add(join(&page.url, &format!("/DLC/{id}.dlc"))?);
        } else if rx!(r"CNLPOP|cnlform|crypted").is_match(body) {
            return Err(Error::Unsupported);
        }
    }
    Ok(())
}

pub(super) fn filecrypt(state: &mut State<'_>, page: &Page) -> Result<()> {
    let mut seen = HashSet::new();
    let current = param(&page.url, "mirror");
    let mut error = match mirror(state, page) {
        Ok(()) => None,
        Err(e @ (Error::NotFound | Error::Unsupported)) => Some(e),
        Err(e) => return Err(e),
    };
    let landing_only = state.items.is_empty() && error.is_none();
    for cap in
        rx!(r#"['"]([^'"]*/Container/[a-z0-9]+\.html\?mirror=\d+)['"]"#).captures_iter(&page.body)
    {
        if state.full() {
            break;
        }
        let url = join(&page.url, cap.get(1).ok_or(Error::Protocol)?.as_str())?;
        let id = param(&url, "mirror").ok_or(Error::Protocol)?;
        if url.origin() != page.url.origin()
            || url.path() != page.url.path()
            || !seen.insert(id.clone())
            || current.as_ref() == Some(&id)
            || (current.is_none() && seen.len() == 1 && !landing_only)
        {
            continue;
        }
        if let Some(next) = state.fetch(url, Some(page.url.clone()), None)?
            && let Some(open) = pages::unlock(state, next)?
            && let Err(e) = mirror(state, &open)
        {
            if !matches!(e, Error::NotFound | Error::Unsupported) {
                return Err(e);
            }
            error = Some(e);
        }
    }
    match error {
        Some(Error::NotFound) if !state.items.is_empty() => Ok(()),
        Some(e) => Err(e),
        None => Ok(()),
    }
}
