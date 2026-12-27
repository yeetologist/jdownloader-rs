use super::{
    Error, HashSet, HeaderMap, HeaderValue, List, Method, Result, Url, Value, Web, api, checked,
    data, decode, field, first, get, header, id, is_container, json, param, parse, parse_http_url,
    rows, rx, site_host, state,
};
use std::fmt::Write as _;

fn titled(out: &mut List<'_>, v: &Value, separator: &str) {
    let title = field(v, &["/current/title", "/title", "/name", "/audio_title"]);
    if let (Some(a), Some(t)) = (
        field(
            v,
            &[
                "/artist",
                "/user/username",
                "/artist/name",
                "/user/dispname",
            ],
        ),
        title,
    ) {
        out.title(Some(&format!("{a}{separator}{t}")));
    } else {
        out.title(title);
    }
}
pub(super) fn bandcamp(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let mut u = out.source.clone();
    if let Some(n) = param(&u, "show").filter(|s| rx!(r"^\d+$").is_match(s)) {
        u = parse(&format!(
            "https://bandcamp.com/api/bcweekly/2/get?id={n}&lo=1&lo_action_url=https://bandcamp.com"
        ))?;
    } else if u.path() == "/" {
        u.set_path("/music");
    }
    let body = get(web, &u)?.body;
    if body.contains("that something isn") {
        return Err(Error::NotFound);
    }
    let attr = first(
        rx!(r#"data-(?:tralbum|client-items)\s*=\s*"([^"]+)""#),
        &body,
    )
    .or_else(|| first(rx!(r#"data-embed\s*=\s*"([^"]+)""#), &body));
    let raw = decode(attr.map_or(&body, |s| s)).replace("&quot;", "\"");
    let v = state(&raw).or_else(|| {
        first(rx!(r#""trackinfo"\s*:\s*(\[.*)"#), &raw)
            .and_then(state)
            .map(|tracks| json!({"trackinfo":tracks}))
    });
    if let Some(v) = v {
        titled(out, &v, " - ");
        if let Some(link) = field(&v, &["/linkback", "/audio_stream/mp3-128"]) {
            out.add(link, out.title.clone().as_deref());
        }
        for track in rows(&v["trackinfo"])
            .chain(rows(&v["tracks"]))
            .chain(rows(&v))
        {
            if let Some(link) = field(
                track,
                &["/title_link", "/track_url", "/page_url", "/file/mp3-128"],
            ) {
                out.add(link, field(track, &["/title"]));
            }
        }
    }
    if out.items.is_empty() {
        for m in rx!(r#"(/(?:album|track)/[\w-]+)"#).captures_iter(&body) {
            out.add(&m[1], None);
        }
    }
    Ok(())
}
pub(super) fn audiomack(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let raw = get(web, out.source)?.body;
    let raw = first(rx!(r#"id=["']__NEXT_DATA__["'][^>]*>(.*)"#), &raw).map_or(raw.as_str(), |s| s);
    let root = data(raw)?;
    let v = [
        "/results",
        "/props/pageProps/album",
        "/props/pageProps/playlist",
        "/props/pageProps/music",
    ]
    .iter()
    .find_map(|p| root.pointer(p))
    .map_or(&root, |v| v);
    if out.source.path().contains("/playlist/") {
        out.title(field(v, &["/title"]));
    } else {
        titled(out, v, "-");
    }
    for t in rows(&v["tracks"]) {
        if let (Some(user), Some(song)) = (
            field(t, &["/uploader_url_slug", "/uploader/url_slug"]),
            field(t, &["/url_slug"]),
        ) {
            out.add(
                &format!("https://audiomack.com/{user}/song/{song}"),
                field(t, &["/title"]),
            );
        }
    }
    Ok(())
}
fn sc_track(out: &mut List<'_>, v: &Value) {
    let t = v
        .get("track")
        .or_else(|| v.get("playlist"))
        .map_or(v, |t| t);
    let name = field(t, &["/title"]);
    if let Some(link) = field(t, &["/permalink_url"]) {
        out.add(link, name);
    } else if let Some(n) = id(&t["id"]) {
        out.add(&format!("https://api.soundcloud.com/tracks/{n}"), name);
    }
}
fn sc_page(out: &mut List<'_>, v: &Value) -> Result<Option<Url>> {
    if v["kind"] == "user" {
        out.title(field(v, &["/username"]));
        let n = id(&v["id"]).ok_or(Error::Protocol)?;
        let path = match out.source.path().trim_end_matches('/').rsplit('/').next() {
            Some("sets") => format!("users/{n}/playlists_without_albums"),
            Some("popular-tracks") => format!("users/{n}/toptracks"),
            Some(k @ ("tracks" | "albums" | "likes")) => format!("users/{n}/{k}"),
            Some("repost") => format!("stream/users/{n}/reposts"),
            _ => format!("stream/users/{n}"),
        };
        return parse(&format!(
            "https://api-v2.soundcloud.com/{path}?limit=200&linked_partitioning=1"
        ))
        .map(Some);
    }
    if out.title.is_none() {
        titled(out, v, " - ");
    }
    if v["kind"] == "track" {
        sc_track(out, v);
    }
    for t in rows(&v["tracks"]).chain(rows(&v["collection"])) {
        sc_track(out, t);
        if out.full() {
            break;
        }
    }
    field(v, &["/next_href"]).map(parse).transpose()
}
fn sc_client(web: &mut Web<'_>, body: &str) -> Result<Option<String>> {
    let pattern = rx!(r#"client_id["']?\s*:\s*["']([a-z0-9]+)["']"#);
    if let Some(key) = first(pattern, body) {
        return Ok(Some(key.to_owned()));
    }
    for asset in rx!(r#"https://[a-z0-9-]+\.sndcdn\.com/assets/[^"']+?\.js"#)
        .find_iter(body)
        .take(8)
    {
        let js = get(web, &parse(asset.as_str())?)?;
        if let Some(key) = first(pattern, &js.body) {
            return Ok(Some(key.to_owned()));
        }
    }
    Ok(None)
}
pub(super) fn soundcloud(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let u = out.source;
    if matches!(u.path(), "/you/likes" | "/you/sets") {
        return Err(Error::AccountRequired);
    }
    let page = get(web, u)?;
    if matches!(
        u.host_str(),
        Some("snd.sc" | "www.snd.sc" | "on.soundcloud.com")
    ) {
        if page.url == *u || !is_container(&page.url) {
            return Err(Error::NotFound);
        }
        out.add(page.url.as_str(), None);
        return Ok(());
    }
    let raw =
        first(rx!(r"__sc_hydration\s*=\s*(\[.*)"), &page.body).map_or(page.body.as_str(), |s| s);
    let mut client = None;
    let root = if raw.trim_start().starts_with(['[', '{']) {
        data(raw)?
    } else {
        client = sc_client(web, &page.body)?;
        let key = client.as_deref().ok_or(Error::Protocol)?;
        let mut resolve = parse("https://api-v2.soundcloud.com/resolve")?;
        resolve
            .query_pairs_mut()
            .append_pair("url", u.as_str())
            .append_pair("client_id", key);
        api(web, &resolve)?
    };
    let v = rows(&root)
        .find(|v| {
            matches!(
                v["hydratable"].as_str(),
                Some("sound" | "playlist" | "user")
            )
        })
        .map_or(&root, |v| &v["data"]);
    let mut next = sc_page(out, v)?;
    let mut seen = HashSet::new();
    for _ in 1..out.options.max_pages {
        let Some(mut link) = next else { break };
        if out.full() || !seen.insert(link.clone()) {
            break;
        }
        if link.host_str() == Some("api-v2.soundcloud.com") && param(&link, "client_id").is_none() {
            if client.is_none() {
                client = sc_client(web, &page.body)?;
            }
            if let Some(key) = client.as_deref() {
                link.query_pairs_mut().append_pair("client_id", key);
            }
        }
        next = sc_page(out, &api(web, &link)?)?;
    }
    Ok(())
}
pub(super) fn mixcloud(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let u = out.source;
    if let Some(feed) = param(u, "feed") {
        let link = parse_http_url(&feed, Some(u))
            .filter(|l| site_host(l) == Some("mixcloud.com"))
            .ok_or(Error::InvalidUrl)?;
        out.add(link.as_str(), None);
        return Ok(());
    }
    let path = u.path().trim_matches('/');
    if path.contains('/') {
        out.add(u.as_str(), None);
        return Ok(());
    }
    out.title(Some(path));
    let endpoint = parse("https://app.mixcloud.com/graphql")?;
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    let mut cursor = Value::Null;
    for _ in 0..out.options.max_pages {
        let request = json!({"query":"query UserUploadsQuery($lookup: UserLookup!, $cursor: String) { user: userLookup(lookup: $lookup) { uploads(first: 20, after: $cursor) { edges { cursor node { name slug url } } pageInfo { hasNextPage } } } }","variables":{"lookup":{"username":path},"cursor":cursor}});
        let page = checked(web.page_with_headers(
            Method::Post(request.to_string()),
            &endpoint,
            &headers,
        )?)?;
        let v = data(&page.body)?;
        let uploads = &v["data"]["user"]["uploads"];
        if v["data"]["user"].is_null() {
            return Err(Error::NotFound);
        }
        let prev = cursor.clone();
        for edge in rows(&uploads["edges"]) {
            let node = &edge["node"];
            let name = field(node, &["/name"]);
            if let Some(link) = field(node, &["/url", "/key"]) {
                out.add(link, name);
            } else if let Some(slug) = field(node, &["/slug"]) {
                out.add(&format!("/{path}/{slug}/"), name);
            }
            cursor = edge["cursor"].clone();
        }
        if out.full() || uploads["pageInfo"]["hasNextPage"] != true || cursor == prev {
            break;
        }
    }
    Ok(())
}
fn jam(web: &mut Web<'_>, path: &str) -> Result<Value> {
    let u = parse(&format!("https://www.jamendo.com/api/{path}"))?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| Error::Io)?
        .as_millis();
    let hash = sha1_smol::Sha1::from(format!("{}{stamp}", u.path())).digest();
    let mut headers = HeaderMap::new();
    headers.insert(
        "x-jam-call",
        HeaderValue::from_str(&format!("${hash}*{stamp}~")).map_err(|_| Error::Protocol)?,
    );
    data(&checked(web.page_with_headers(Method::Get, &u, &headers)?)?.body)
}
fn songs(out: &mut List<'_>, v: &Value) {
    for t in rows(v) {
        if let Some(n) = id(&t["id"]) {
            out.add(&format!("https://jamen.do/t/{n}"), field(t, &["/name"]));
        }
    }
}
pub(super) fn jamendo(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let path = out.source.path();
    let m = rx!(r"/(album|list|artist|playlist|user)/a?(\d+)")
        .captures(path)
        .ok_or(Error::InvalidUrl)?;
    let kind = if &m[1] == "list" { "album" } else { &m[1] };
    let n = &m[2];
    let root = jam(web, &format!("{kind}s?id%5B%5D={n}"))?;
    let v = root.get(0).ok_or(Error::NotFound)?;
    titled(out, v, " - ");
    if kind == "user" {
        out.title(field(v, &["/dispname"]));
        let fav = path.ends_with("/favorites");
        let (base, limit) = if fav {
            ("favorites/track?type=track&order=dateFavorite_desc", 20)
        } else {
            ("playlists?order=dateCreated_desc", 16)
        };
        for i in 0..out.options.max_pages {
            let mut query = format!("{base}&userId={n}&limit={limit}");
            if i > 0 {
                write!(query, "&offset={}", i * limit).map_err(|_| Error::Protocol)?;
            }
            let page = jam(web, &query)?;
            if fav {
                songs(out, &page);
            } else {
                for p in rows(&page) {
                    songs(out, &p["tracks"]);
                }
            }
            if out.full() || rows(&page).count() < limit {
                break;
            }
        }
    } else {
        for (key, group) in [("artistId", "artists"), ("userId", "users")] {
            if let Some(owner) = id(&v[key]) {
                let info = jam(web, &format!("{group}?id%5B%5D={owner}"))?;
                if let (Some(a), Some(t)) = (
                    field(&info, &["/0/name", "/0/dispname"]),
                    v["name"].as_str(),
                ) {
                    out.title(Some(&format!("{a} - {t}")));
                }
            }
        }
        for album in rows(&v["albums"]) {
            if let Some(n) = id(&album["id"]) {
                out.add(
                    &format!("https://www.jamendo.com/album/{n}"),
                    field(album, &["/name"]),
                );
            }
        }
        songs(out, &v["tracks"]);
        songs(out, &v["singles"]);
    }
    Ok(())
}
