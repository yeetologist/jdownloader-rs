use super::{
    Error, HashSet, HeaderMap, HeaderValue, List, Method, Result, Url, Value, Web, api, checked,
    data, field, first, get, header, id, is_container, json, on_domain, param, parse,
    parse_http_url, rows, rx, state,
};
use std::fmt::Write as _;

pub(super) fn coub(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let user = out.source.path().trim_matches('/');
    out.title(Some(user));
    for page in 1..=out.options.max_pages {
        let mut u = parse(&format!("https://coub.com/api/v2/timeline/channel/{user}"))?;
        u.query_pairs_mut()
            .append_pair("per_page", "500")
            .append_pair("permalink", user)
            .append_pair("order_by", "newest")
            .append_pair("page", &page.to_string());
        let v = api(web, &u)?;
        for t in rows(&v["coubs"]) {
            if t["type"] == "Coub::Simple"
                && let Some(slug) = t["permalink"].as_str()
            {
                let mut name = field(t, &["/raw_video_title", "/title"])
                    .map_or(slug, |s| s)
                    .to_owned();
                if !name.to_ascii_lowercase().ends_with(".mp4") {
                    name.push_str(".mp4");
                }
                out.add(&format!("https://coub.com/view/{slug}"), Some(&name));
            }
        }
        if out.full() || v["total_pages"].as_u64().is_none_or(|n| page as u64 >= n) {
            break;
        }
    }
    Ok(())
}
pub(super) fn nico(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let raw = get(web, out.source)?.body.replace(r"\/", "/");
    if raw.contains("This My List is set as private") {
        return Err(Error::AccountRequired);
    }
    out.title(first(
        rx!(r#"MylistGroup\.preloadSingle\(\d+,\s*\{.*?name:\s*"([^"]+)""#),
        &raw,
    ));
    for m in rx!(r"(?:nicovideo\.jp/watch/|/watch/)((?:[a-z]{2})?\d+)").captures_iter(&raw) {
        out.add(
            &format!("https://www.nicovideo.jp/watch/{}", &m[1]),
            Some(&m[1]),
        );
    }
    Ok(())
}
pub(super) fn bilibili(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let body = get(web, out.source)?.body;
    let v =
        data(first(rx!(r"__INITIAL_STATE__\s*=\s*(\{.*)"), &body).map_or(body.as_str(), |s| s))?;
    out.title(field(
        &v,
        &[
            "/videoData/title",
            "/mediaInfo/chn_name",
            "/mediaInfo/title",
        ],
    ));
    let selected = param(out.source, "p");
    for page in rows(&v["videoData"]["pages"]) {
        let n = id(&page["page"]).ok_or(Error::Protocol)?;
        if selected.as_ref().is_some_and(|s| s != &n) {
            continue;
        }
        let mut u = out.source.clone();
        u.set_query(None);
        u.query_pairs_mut().append_pair("p", &n);
        out.add(u.as_str(), page["part"].as_str());
    }
    if out.source.path().contains("/play/") && v["epInfo"].is_object() {
        out.add(
            out.source.as_str(),
            field(&v, &["/epInfo/index_title", "/epInfo/long_title"]),
        );
    } else {
        for ep in rows(&v["mediaInfo"]["episodes"]).chain(rows(&v["epList"])) {
            let name = field(ep, &["/index_title", "/longTitle", "/title"]);
            if let Some(link) = ep["link"].as_str() {
                out.add(link, name);
            } else if let Some(n) = id(&ep["ep_id"]).or_else(|| id(&ep["id"])) {
                out.add(&format!("/bangumi/play/ep{n}"), name);
            }
        }
    }
    Ok(())
}
fn red(web: &mut Web<'_>, headers: &HeaderMap, path: &str) -> Result<Value> {
    let u = parse(&format!("https://api.redgifs.com/v2/{path}"))?;
    data(&checked(web.page_with_headers(Method::Get, &u, headers)?)?.body)
}
pub(super) fn redgifs(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let mut headers = HeaderMap::new();
    let auth = red(web, &headers, "auth/temporary")?;
    let token = auth["token"].as_str().ok_or(Error::Protocol)?;
    let mut bearer =
        HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| Error::Protocol)?;
    bearer.set_sensitive(true);
    headers.insert(header::AUTHORIZATION, bearer);
    let path = out.source.path().trim_matches('/');
    let slug = path.rsplit('/').next().ok_or(Error::InvalidUrl)?;
    out.title(Some(slug));
    let mut order = String::from("new");
    let base = if path.starts_with("users/") {
        format!("{path}/search")
    } else if path.starts_with("niches/") {
        out.title(Some(&format!("Niches ~ {slug}")));
        if let Some(s) = param(out.source, "order").filter(|s| rx!(r"^[\w-]+$").is_match(s)) {
            order = s;
        }
        format!("{path}/gifs")
    } else {
        let v = red(
            web,
            &headers,
            &format!("gifs/{slug}?views=yes&users=yes&niches=yes"),
        )?;
        if v["gif"].is_null() {
            return Err(Error::NotFound);
        }
        if let Some(g) = id(&v["gif"]["gallery"]).filter(|s| !s.is_empty()) {
            format!("gallery/{g}")
        } else {
            out.add(&format!("https://www.redgifs.com/watch/{slug}"), None);
            return Ok(());
        }
    };
    for page in 1..=out.options.max_pages {
        let mut query = base.clone();
        if !base.starts_with("gallery/") {
            write!(query, "?order={order}&count=40").map_err(|_| Error::Protocol)?;
            if page > 1 {
                write!(query, "&page={page}").map_err(|_| Error::Protocol)?;
            }
        }
        let v = red(web, &headers, &query)?;
        for gif in rows(&v["gifs"]) {
            if let Some(n) = gif["id"].as_str() {
                out.add(
                    &format!("https://www.redgifs.com/watch/{n}"),
                    gif["title"].as_str(),
                );
            }
        }
        if out.full() || v["pages"].as_u64().is_none_or(|n| page as u64 >= n) {
            break;
        }
    }
    Ok(())
}
pub(super) fn twitch(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let u = out.source;
    let Some(user) = first(rx!(r"^/([^/]+)/videos/?$"), u.path()) else {
        out.add(u.as_str(), None);
        return Ok(());
    };
    out.title(Some(user));
    let mut users = parse("https://api.twitch.tv/kraken/users")?;
    users.query_pairs_mut().append_pair("login", user);
    let v = api(web, &users)?;
    let n = id(&v["users"][0]["_id"]).ok_or(Error::NotFound)?;
    let start = param(u, "page")
        .and_then(|p| p.parse::<u32>().ok())
        .map_or(0, |n| n.saturating_sub(1) as usize);
    for i in 0..out.options.max_pages {
        let offset = (start + i) * 100;
        let url = parse(&format!(
            "https://api.twitch.tv/kraken/channels/{n}/videos?limit=100&offset={offset}&on_site=1"
        ))?;
        let page = api(web, &url)?;
        for t in rows(&page["videos"]) {
            if let Some(n) = field(t, &["/_id", "/id"])
                .or_else(|| first(rx!(r"/videos/(\d+)"), t["url"].as_str()?))
            {
                out.add(
                    &format!("https://twitch.tv/videos/{}", n.trim_start_matches('v')),
                    t["title"].as_str(),
                );
            }
        }
        if out.full()
            || page["_total"]
                .as_u64()
                .is_none_or(|n| n <= (offset + 100) as u64)
        {
            break;
        }
    }
    Ok(())
}
fn vimeo_page(out: &mut List<'_>, raw: &str) -> Option<String> {
    let raw = first(rx!(r#"id=["']app-data["'][^>]*>(.*)"#), raw).map_or(raw, |s| s);
    let v = state(raw)?;
    out.title(field(&v, &["/title", "/name", "/album/name"]));
    for t in rows(&v["clips"]).chain(rows(&v["data"])) {
        let name = field(t, &["/name", "/title"]);
        if let Some(link) = field(t, &["/config", "/link", "/url"]) {
            out.add(link, name);
        } else if let Some(n) = id(&t["id"]) {
            out.add(&format!("https://vimeo.com/{n}"), name);
        }
    }
    field(&v, &["/paging/next"]).map(str::to_owned)
}
fn portfolio(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let u = out.source;
    let mut next = u.clone();
    let mut portfolio = None;
    for i in 1..=out.options.max_pages {
        let raw = get(web, &next)?.body;
        if raw.contains("{VIMEO_URL}/log_in") {
            return Err(Error::AccountRequired);
        }
        if i == 1 {
            out.title(first(rx!(r"<title>([^<]+)"), &raw));
            portfolio = first(rx!(r"portfolio_id\s*=\s*(\d+)"), &raw).map(str::to_owned);
        }
        let before = out.items.len();
        if u.path().contains("/video/") {
            let frame = first(
                rx!(r#"((?:https:)?//player\.vimeo\.com/video/\d+[^"'<> ]*)"#),
                &raw,
            )
            .ok_or(Error::NotFound)?;
            let mut link = parse_http_url(frame, Some(u)).ok_or(Error::Protocol)?;
            if let Some(n) = portfolio.as_deref()
                && param(&link, "portfolio_id").is_none()
            {
                link.query_pairs_mut().append_pair("portfolio_id", n);
            }
            out.add(link.as_str(), None);
            break;
        }
        for m in rx!(r#"/[^/"' ]+/[^/"' ]+/video/(\d+)"#).captures_iter(&raw) {
            let mut link = parse(&format!("https://player.vimeo.com/video/{}", &m[1]))?;
            if let Some(n) = portfolio.as_deref() {
                link.query_pairs_mut().append_pair("portfolio_id", n);
            }
            out.add(link.as_str(), None);
        }
        if out.full() || before == out.items.len() {
            break;
        }
        next.set_path(&format!(
            "{}/page/{}",
            u.path().trim_end_matches('/'),
            i + 1
        ));
    }
    Ok(())
}
pub(super) fn vimeo(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let u = out.source;
    let p = u.path().trim_end_matches('/');
    if u.host_str() == Some("vimeopro.com") {
        return portfolio(web, out);
    }
    if p.starts_with("/shortest/") {
        let page = get(web, u)?;
        if page.url == *u {
            return Err(Error::NotFound);
        }
        out.add(page.url.as_str(), None);
        return Ok(());
    }
    if !rx!(r"^/(?:[\w-]+/videos|groups/[\w-]+|showcase/\d+(?:/embed)?|ondemand/[\w-]+)$")
        .is_match(p)
    {
        out.add(u.as_str(), None);
        return Ok(());
    }
    if let Some(user) = first(rx!(r"^/([^/]+)/videos$"), p) {
        out.title(Some(&format!("Videos of vimeo.com user {user}")));
    }
    let mut next = u.clone();
    let mut last = 1;
    let mut seen = HashSet::new();
    for i in 1..=out.options.max_pages {
        if !seen.insert(next.clone()) {
            break;
        }
        let raw = get(web, &next)?.body;
        if out.title.is_none() {
            out.title(first(rx!(r"<title>([^<]+)"), &raw));
        }
        let paging = vimeo_page(out, &raw);
        for m in rx!(r#"id=["']clip_(\d+)|/[^/"' ]+/[^/"' ]+/video/(\d+)"#).captures_iter(&raw) {
            if let Some(n) = m.get(1).or_else(|| m.get(2)) {
                out.add(&format!("https://vimeo.com/{}", n.as_str()), None);
            }
        }
        for m in rx!(r#"((?:https:)?//player\.vimeo\.com/video/\d+[^"'<> ]*)"#).captures_iter(&raw)
        {
            out.add(&m[1], None);
        }
        if out.full() {
            break;
        }
        if let Some(link) = paging {
            next = parse_http_url(&link, Some(&parse("https://api.vimeo.com")?))
                .ok_or(Error::Protocol)?;
            continue;
        }
        for m in rx!(r"/page[:/](\d+)").captures_iter(&raw) {
            if let Ok(n) = m[1].parse() {
                last = last.max(n);
            }
        }
        if i >= last {
            break;
        }
        let page = i + 1;
        next.set_path(&format!("{p}/page:{page}/sort:date/format:detail"));
    }
    Ok(())
}
fn daily_collection(
    web: &mut Web<'_>,
    out: &mut List<'_>,
    slug: &str,
    page: usize,
) -> Result<bool> {
    let url = parse("https://graphql.api.dailymotion.com/")?;
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    let req = json!({"operationName":"DESKTOP_COLLECTION_VIDEO_QUERY","variables":{"xid":slug,"pageCV":page,"allowExplicit":false},"query":"query DESKTOP_COLLECTION_VIDEO_QUERY($xid: String!, $pageCV: Int!, $allowExplicit: Boolean) { collection(xid: $xid) { name channel { name } videos(first: 15, page: $pageCV, allowExplicit: $allowExplicit) { pageInfo { hasNextPage } edges { node { xid title } } } } }"});
    let v = data(
        &checked(web.page_with_headers(Method::Post(req.to_string()), &url, &headers)?)?.body,
    )?;
    let c = &v["data"]["collection"];
    if c.is_null() {
        return Err(Error::NotFound);
    }
    if let (Some(user), Some(name)) = (c["channel"]["name"].as_str(), c["name"].as_str()) {
        out.title(Some(&format!("{user} - {name}")));
    } else {
        out.title(c["name"].as_str());
    }
    for edge in rows(&c["videos"]["edges"]) {
        let t = &edge["node"];
        if let Some(n) = t["xid"].as_str() {
            out.add(
                &format!("https://www.dailymotion.com/video/{n}"),
                t["title"].as_str(),
            );
        }
    }
    Ok(c["videos"]["pageInfo"]["hasNextPage"] == true)
}
fn daily_video(web: &mut Web<'_>, out: &mut List<'_>, n: &str) -> Result<()> {
    let v = api(
        web,
        &parse(&format!(
            "https://www.dailymotion.com/player/metadata/video/{n}?integration=inline&GK_PV5_NEON=1"
        ))?,
    )?;
    let title = v["title"].as_str();
    out.title(title);
    if let Some(qualities) = v["qualities"].as_object() {
        for (q, variants) in qualities {
            if let Some(url) = rows(variants).find_map(|t| t["url"].as_str()) {
                let name = title.map(|s| format!("{s} - {q}"));
                out.add(url, name.as_deref());
            }
        }
    }
    if out.items.is_empty() {
        out.add(&format!("https://www.dailymotion.com/video/{n}"), title);
    }
    if let Some(image) = field(
        &v,
        &[
            "/posters/1080",
            "/posters/720",
            "/poster_url",
            "/thumbnail_url",
        ],
    ) {
        out.add(image, Some("thumbnail.jpg"));
    }
    Ok(())
}
pub(super) fn daily(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let mut u = out.source.clone();
    if u.host_str().is_some_and(|h| on_domain(h, "dai.ly")) {
        u = get(web, &u)?.url;
    }
    let path = u.path().trim_end_matches('/');
    if let Some(n) = first(
        rx!(r"^/(?:embed/video|video|swf(?:/video)?)/([a-z0-9]+)"),
        path,
    )
    .map(str::to_owned)
    .or_else(|| param(&u, "video"))
    .filter(|n| rx!(r"^[a-z0-9]+$").is_match(n))
    {
        return daily_video(web, out, &n);
    }
    let playlist = path.starts_with("/playlist/");
    let slug = first(
        rx!(r"^/(?:playlist/|user/)?([\w-]+)(?:/videos|/\d+)?$"),
        path,
    )
    .ok_or(Error::Unsupported)?;
    out.title(Some(slug));
    let start = first(rx!(r"^/(?:playlist|user)/[^/]+/(\d+)$"), path)
        .and_then(|s| s.parse::<u32>().ok())
        .map_or(1, |n| n as usize);
    for i in 0..out.options.max_pages {
        let page = start + i;
        let more = if playlist {
            daily_collection(web, out, slug, page)?
        } else {
            let v = api(
                web,
                &parse(&format!(
                    "https://api.dailymotion.com/user/{slug}/videos?limit=100&page={page}"
                ))?,
            )?;
            for t in rows(&v["list"]) {
                if let Some(n) = t["id"].as_str() {
                    out.add(
                        &format!("https://www.dailymotion.com/video/{n}"),
                        t["title"].as_str(),
                    );
                }
            }
            v["has_more"] == true
        };
        if out.full() || !more {
            break;
        }
    }
    Ok(())
}
fn tiktok_item(out: &mut List<'_>, t: &Value) {
    let t = t.get("item").map_or(t, |s| s);
    let author = field(t, &["/author/uniqueId", "/author/unique_id", "/author"])
        .or_else(|| first(rx!(r"^/@([^/]+)"), out.source.path()));
    let n = id(&t["id"]).or_else(|| id(&t["aweme_id"]));
    if let (Some(a), Some(n)) = (author, n) {
        let kind = if t["imagePost"].is_object() || t["image_post_info"].is_object() {
            "photo"
        } else {
            "video"
        };
        out.add(
            &format!("https://www.tiktok.com/@{a}/{kind}/{n}"),
            t["desc"].as_str(),
        );
    }
}
fn tiktok_page(out: &mut List<'_>, current: &Url, raw: &str) -> Result<Option<Url>> {
    let raw=first(rx!(r#"(?:id=["'](?:SIGI_STATE|__UNIVERSAL_DATA_FOR_REHYDRATION__)["'][^>]*>|window\[['"]SIGI_STATE['"]\]\s*=\s*)(\{.*)"#),raw).map_or(raw,|s|s);
    if !raw.trim_start().starts_with('{') {
        for m in rx!(r"(/@[\w.-]+/(?:video|photo)/\d+)").captures_iter(raw) {
            out.add(&m[1], None);
        }
        return Ok(None);
    }
    let v = data(raw)?;
    let scope = &v["__DEFAULT_SCOPE__"];
    let detail = &scope["webapp.video-detail"];
    if detail["statusCode"] == 10216 || detail["statusCode"] == 10222 {
        return Err(Error::AccountRequired);
    }
    if detail["statusCode"] == 10204 {
        return Err(Error::NotFound);
    }
    tiktok_item(out, &detail["itemInfo"]["itemStruct"]);
    if let Some(items) = v["ItemModule"].as_object() {
        for t in items.values() {
            tiktok_item(out, t);
        }
    }
    for t in rows(&v["aweme_list"])
        .chain(rows(&v["itemList"]))
        .chain(rows(&v["data"]))
        .chain(rows(&scope["webapp.user-detail"]["itemList"]))
    {
        tiktok_item(out, t);
    }
    if let Some(link) = field(&v, &["/next", "/next_href"]) {
        return parse_http_url(link, Some(out.source))
            .ok_or(Error::Protocol)
            .map(Some);
    }
    if v["hasMore"] == true || v["has_more"] == 1 {
        let cursor = id(&v["cursor"])
            .or_else(|| id(&v["max_cursor"]))
            .ok_or(Error::Protocol)?;
        let mut u = current.clone();
        let key = if u.path().contains("/aweme/post/") {
            "max_cursor"
        } else {
            "cursor"
        };
        let pairs: Vec<_> = current.query_pairs().filter(|(k, _)| k != key).collect();
        u.query_pairs_mut()
            .clear()
            .extend_pairs(pairs)
            .append_pair(key, &cursor);
        return Ok(Some(u));
    }
    Ok(None)
}
fn tik_api(path: &str, key: &str, n: &str) -> Result<Url> {
    let host = super::routes::TIKTOK_API;
    let mut url = parse(&format!("https://{host}/aweme/v1/{path}/"))?;
    url.query_pairs_mut().append_pair(key, n);
    if key == "user_id" {
        url.query_pairs_mut()
            .append_pair("count", "21")
            .append_pair("max_cursor", "0")
            .append_pair("min_cursor", "0");
    } else {
        url.query_pairs_mut()
            .append_pair("cursor", "0")
            .append_pair("count", "20")
            .append_pair("type", "5");
    }
    Ok(url)
}
pub(super) fn tiktok(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let u = out.source;
    let p = u.path();
    if matches!(u.host_str(), Some("vm.tiktok.com" | "vt.tiktok.com")) || p.starts_with("/t/") {
        let page = get(web, u)?;
        if page.url == *u || !is_container(&page.url) {
            return Err(Error::NotFound);
        }
        out.add(page.url.as_str(), None);
        return Ok(());
    }
    if let Some(n) = first(rx!(r"^/(?:embed/(?:v2/)?|v/)(\d+)"), p) {
        out.add(&format!("https://www.tiktok.com/video/{n}"), None);
        return Ok(());
    }
    if let Some(tag) = first(rx!(r"^/tag/([^/]+)"), p) {
        out.title(Some(&format!("tag - {tag}")));
    } else if let Some(music) = first(rx!(r"^/music/(.+)-\d+"), p) {
        out.title(Some(&format!("music - {music}")));
    } else {
        out.title(first(rx!(r"^/@([^/]+)"), p));
    }
    let mut next = if let Some(n) = first(rx!(r"^/music/.+-(\d+)"), p) {
        tik_api("music/aweme", "music_id", n)?
    } else if let Some(n) = first(rx!(r"^/share/user/(\d+)"), p) {
        tik_api("aweme/post", "user_id", n)?
    } else {
        u.clone()
    };
    let mut seen = HashSet::new();
    for _ in 0..out.options.max_pages {
        if !seen.insert(next.clone()) {
            break;
        }
        let raw = get(web, &next)?.body;
        if next == *u
            && let Some(n) = first(rx!(r"snssdk\d+://challenge/detail/(\d+)"), &raw)
        {
            next = tik_api("challenge/aweme", "ch_id", n)?;
            continue;
        }
        let Some(link) = tiktok_page(out, &next, &raw)? else {
            break;
        };
        if out.full() {
            break;
        }
        next = link;
    }
    Ok(())
}
