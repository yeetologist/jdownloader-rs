use super::{
    Error, Page, State, Url, Value, decode, first, parse, parse_http_url, query, rx, site_host,
    title,
};
use scraper::{Html, Selector};
use serde_json::json;

pub(super) fn crawl(state: &mut State<'_>, source: &Url, site: &str) -> Result<(), Error> {
    let path = source.path().trim_matches('/');
    if (site == "instagram.com" && (path.starts_with("stories/") || path.contains("/saved")))
        || (site == "x.com" && matches!(path, "i/history" | "i/history/likes" | "i/bookmarks"))
        || (site == "tumblr.com" && path == "likes")
    {
        return Err(Error::AccountRequired);
    }
    if site == "vk.ru" && path == "away.php" {
        let url = query(source, "to")
            .and_then(|s| parse_http_url(&s, None))
            .ok_or(Error::InvalidUrl)?;
        state.add(url, None, None);
        return Ok(());
    }
    let mut next = Some(source.clone());
    let mut board = None;
    while state.more() {
        let Some(url) = next.take().filter(|u| !state.pages.contains(u)) else {
            break;
        };
        let page = state.get(&url)?;
        let body = &page.body;
        if state.package.is_none() {
            state.package = first(
                rx!(r#"class=["'](?:album-info_name textWrap|channel-panel_n ellip)["']>([^<]+)"#),
                body,
            )
            .map(decode)
            .or_else(|| title(body));
        }
        let before = state.items.len();
        for data in payloads(body)? {
            if state.package.is_none() {
                state.package = label(&data);
            }
            if site == "pinterest.com" {
                next = pin_next(source, &data, &mut board).or(next);
            }
            if next.is_none() {
                next = continuation(&page.url, &data, site);
            }
            walk(state, site, selected(&data, source, site), None)?;
            if state.items.len() >= state.options.max_items {
                break;
            }
        }
        let links = html(state, &page, site, before)?;
        next = next.or(links);
        if next.is_none() && state.items.is_empty() && url == *source {
            next = fallback(source, site);
        }
    }
    Ok(())
}

fn selected<'a>(data: &'a Value, source: &Url, site: &str) -> &'a Value {
    let paths: &[&str] = match site {
        "x.com" => &[
            "/data/tweetResult/result",
            "/data/tweetResultByRestId/result",
        ],
        "instagram.com" => &[
            "/graphql/shortcode_media",
            "/data/xdt_shortcode_media",
            "/entry_data/PostPage/0/graphql/shortcode_media",
        ],
        "pinterest.com" if source.path().starts_with("/pin/") => &[
            "/initialReduxState/resources/PinResource/0/data",
            "/resource_response/data",
        ],
        "pinterest.com" => &[
            "/initialReduxState/resources/BoardSectionPinsResource/0/data",
            "/initialReduxState/resources/BoardFeedResource/0/data",
            "/resource_response/data",
        ],
        _ => &[],
    };
    paths
        .iter()
        .find_map(|path| data.pointer(path))
        .unwrap_or(data)
}

fn fallback(source: &Url, site: &str) -> Option<Url> {
    let p = source.path().trim_matches('/');
    match site {
        "x.com" => {
            let id = first(rx!(r"(?:status|videos/tweet|cards/tfw/v1)/(\d+)"), p)?;
            parse(&format!(
                "https://cdn.syndication.twimg.com/tweet-result?id={id}&lang=en"
            ))
            .ok()
        }
        "instagram.com" => {
            let id = first(rx!(r"(?:^|/)(?:p|tv|reels?)/([\w-]+)"), p)?;
            parse(&format!("https://www.instagram.com/p/{id}/embed/")).ok()
        }
        "tumblr.com" => {
            let sub = source
                .host_str()?
                .strip_suffix(".tumblr.com")
                .filter(|v| *v != "www");
            let mut parts = p.trim_start_matches("blog/view/").split('/');
            let blog = match sub {
                Some(v) => v,
                None => parts.next()?,
            };
            if !rx!(r"^[\w-]+$").is_match(blog) {
                return None;
            }
            let id = parts.find(|s| rx!(r"^\d+$").is_match(s));
            let path = id.map_or_else(
                || format!("{blog}.tumblr.com/posts"),
                |id| format!("{blog}/posts/{id}"),
            );
            parse(&format!("https://www.tumblr.com/api/v2/blog/{path}")).ok()
        }
        "pinterest.com" => {
            let id = first(rx!(r"^pin/(\d+)$"), p)?;
            let mut endpoint = parse("https://www.pinterest.com/resource/PinResource/get/").ok()?;
            let data = json!({"options":{"field_set_key":"detailed","id":id},"context":{}});
            endpoint
                .query_pairs_mut()
                .append_pair("source_url", source.path())
                .append_pair("data", &data.to_string());
            Some(endpoint)
        }
        _ => None,
    }
}

fn pin_next(source: &Url, data: &Value, board: &mut Option<String>) -> Option<Url> {
    let resources = &data["initialReduxState"]["resources"];
    let first_resource = |key: &str| resources[key].as_array()?.first();
    if let Some(info) = first_resource("BoardResource") {
        *board = info["data"]["id"].as_str().map(str::to_owned);
    }
    let api = &data["resource_response"];
    let feed =
        first_resource("BoardFeedResource").or_else(|| first_resource("BoardSectionPinsResource"));
    let bookmark = feed
        .and_then(|f| f["nextBookmark"].as_str())
        .or_else(|| api["bookmark"].as_str())
        .or_else(|| data.pointer("/resource/options/bookmarks/0")?.as_str())?;
    if bookmark.is_empty() || bookmark == "-end-" {
        return None;
    }
    let mut options = feed
        .and_then(|v| v.get("options"))
        .or_else(|| data.pointer("/resource/options"))
        .cloned()
        .filter(Value::is_object)
        .unwrap_or_else(
            || json!({"field_set_key":"react_grid_pin","page_size":15,"board_id":board}),
        );
    options["bookmarks"] = json!([bookmark]);
    let resource = if options.get("section_id").is_some()
        || first_resource("BoardSectionPinsResource").is_some()
    {
        "BoardSectionPinsResource"
    } else {
        "BoardFeedResource"
    };
    let mut url = source.join(&format!("/resource/{resource}/get/")).ok()?;
    url.query_pairs_mut()
        .append_pair("source_url", source.path())
        .append_pair("data", &json!({"options":options,"context":{}}).to_string());
    Some(url)
}

fn continuation(base: &Url, data: &Value, site: &str) -> Option<Url> {
    let raw = field(
        data,
        &[
            "/response/_links/next/href",
            "/paging/next",
            "/next_url",
            "/next",
            "/pagination/next_url",
        ],
    )?;
    if site == "tumblr.com" && raw.starts_with("/v2/") {
        return parse(&format!("https://www.tumblr.com/api{raw}")).ok();
    }
    parse_http_url(raw, Some(base)).filter(|v| v.origin() == base.origin())
}

fn payloads(body: &str) -> Result<Vec<Value>, Error> {
    let raw = body.trim_start().trim_start_matches("for (;;);");
    if raw.starts_with(['{', '[']) {
        return serde_json::from_str(raw)
            .map(|v| vec![v])
            .map_err(|_| Error::Protocol);
    }
    let mut result = Vec::new();
    for cap in rx!(r"<script\b[^>]*>(.*?)</script>").captures_iter(body) {
        let script = cap[1].trim();
        let start = script.find(['{', '[']);
        if let Some(i) = start
            && let Some(Ok(data)) = serde_json::Deserializer::from_str(&script[i..])
                .into_iter::<Value>()
                .next()
        {
            result.push(data);
        }
    }
    for cap in rx!(r#"data-(?:options|audio|store|video)=["']([^"']+)["']"#).captures_iter(body) {
        if let Ok(data) = serde_json::from_str(&decode(&cap[1])) {
            result.push(data);
        }
    }
    Ok(result)
}

fn field<'a>(data: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|k| data.pointer(k)?.as_str().filter(|v| !v.is_empty()))
}

fn label(data: &Value) -> Option<String> {
    if let Some(blog) = field(data, &["/response/blog_name", "/response/blogName"])
        && let Some(slug) = field(data, &["/response/slug"])
    {
        return Some(format!("{blog} - {}", slug.replace('-', " ")));
    }
    field(
        data,
        &[
            "/initialReduxState/resources/BoardResource/0/data/name",
            "/response/blog/title",
            "/response/blog_name",
            "/graphql/shortcode_media/owner/username",
            "/user/screen_name",
            "/album/title",
            "/title",
            "/name",
            "/username",
        ],
    )
    .map(decode)
}

fn walk(state: &mut State<'_>, site: &str, data: &Value, dir: Option<&str>) -> Result<(), Error> {
    if state.items.len() >= state.options.max_items {
        return Ok(());
    }
    if let Some(rows) = data.as_array() {
        for row in rows {
            if state.items.len() >= state.options.max_items {
                break;
            }
            walk(state, site, row, dir)?;
        }
    }
    let Some(obj) = data.as_object() else {
        return Ok(());
    };
    if data["isPagePaywalled"] == true {
        return Err(Error::Restricted);
    }
    if site == "ok.ru"
        && data["provider"] == "USER_YOUTUBE"
        && let Some(id) = field(data, &["/movie/contentId"])
    {
        state.add(
            parse(&format!("https://www.youtube.com/watch?v={id}"))?,
            None,
            None,
        );
        return Ok(());
    }
    let dir = field(
        data,
        &["/board_section/title", "/section/title", "/album/title"],
    )
    .or(dir);
    if let Some(raw) = media(data, site)
        && let Some(url) = parse_http_url(raw, None)
    {
        let name = field(data, &["/filename", "/file_name"])
            .map(decode)
            .or_else(|| filename(data, &url));
        state.add(
            url,
            name,
            dir.map(str::to_owned).or_else(|| state.package.clone()),
        );
        return Ok(());
    }
    for (key, value) in obj {
        if matches!(
            key.as_str(),
            "avatar"
                | "profile_image"
                | "thumbnail"
                | "preferred_thumbnail"
                | "related"
                | "recommendations"
                | "poster"
                | "quoted_status"
                | "suggested_users"
        ) {
            continue;
        }
        if key == "entities" && obj.contains_key("extended_entities") {
            continue;
        }
        if key == "metadata"
            && site == "ok.ru"
            && let Some(raw) = value.as_str()
            && let Ok(nested) = serde_json::from_str::<Value>(raw)
        {
            walk(state, site, &nested, dir)?;
        } else if value.is_object() || value.is_array() {
            walk(state, site, value, dir)?;
        }
    }
    Ok(())
}

fn filename(data: &Value, url: &Url) -> Option<String> {
    let title = field(data, &["/title", "/slug"])?;
    let ext = url.path().rsplit_once('.')?.1;
    if !rx!(r"^(jpg|jpeg|png|webp|mp4|mp3|gif)$").is_match(ext) {
        return None;
    }
    Some(match data["artist"].as_str() {
        Some(artist) => format!("{artist} - {title}.{ext}"),
        None => format!("{title}.{ext}"),
    })
}

fn best(items: &Value) -> Option<&str> {
    let candidates: Box<dyn Iterator<Item = &Value> + '_> = match items {
        Value::Array(v) => Box::new(v.iter()),
        Value::Object(v) => Box::new(v.values()),
        _ => return None,
    };
    candidates
        .filter_map(|v| {
            let url = field(v, &["/url", "/src"])?;
            if url.contains(".m3u8") {
                return None;
            }
            let rank = v["bitrate"]
                .as_u64()
                .or_else(|| v["width"].as_u64())
                .or_else(|| v["data_size"].as_u64())
                .unwrap_or_default();
            Some((rank, url))
        })
        .max_by_key(|v| v.0)
        .map(|v| v.1)
}

fn media<'a>(v: &'a Value, site: &str) -> Option<&'a str> {
    match site {
        "instagram.com"
            if v.get("carousel_media").is_some_and(Value::is_array)
                || v.pointer("/edge_sidecar_to_children/edges").is_some() =>
        {
            None
        }
        "instagram.com" => best(&v["video_versions"])
            .or_else(|| field(v, &["/video_url", "/videoUrl"]))
            .or_else(|| best(&v["image_versions2"]["candidates"]))
            .or_else(|| field(v, &["/display_url", "/displayUrl"])),
        "x.com" => best(&v["video_info"]["variants"])
            .or_else(|| best(&v["variants"]))
            .or_else(|| field(v, &["/media_url_https", "/media_url", "/video_url"])),
        "tumblr.com" => best(&v["media"])
            .or_else(|| {
                field(
                    v,
                    &[
                        "/media/url",
                        "/original_size/url",
                        "/video_url",
                        "/audio_url",
                    ],
                )
            })
            .or_else(|| {
                matches!(v["type"].as_str(), Some("image" | "video" | "audio"))
                    .then(|| v["url"].as_str())
                    .flatten()
            }),
        "pinterest.com" => best(&v["videos"]["video_list"])
            .or_else(|| {
                field(
                    v,
                    &["/images/orig/url", "/images/736x/url", "/image_large_url"],
                )
            })
            .or_else(|| best(&v["images"])),
        "facebook.com" => field(
            v,
            &[
                "/playable_url_quality_hd",
                "/browser_native_hd_url",
                "/playable_url",
                "/browser_native_sd_url",
                "/image/uri",
            ],
        ),
        "vk.ru" => vk(v),
        "ok.ru" => v["videos"]
            .as_array()
            .and_then(|rows| {
                rows.iter().max_by_key(|row| {
                    [
                        "mobile", "lowest", "low", "sd", "hd", "full", "quad", "ultra",
                    ]
                    .iter()
                    .position(|q| row["name"] == *q)
                })?["url"]
                    .as_str()
            })
            .or_else(|| field(v, &["/video_url", "/photo_url"])),
        _ => None,
    }
}

fn vk(v: &Value) -> Option<&str> {
    for height in [2160, 1440, 1080, 720, 480, 360, 240, 144] {
        for prefix in ["cache", "url"] {
            if let Some(raw) = v.get(format!("{prefix}{height}")).and_then(Value::as_str) {
                return Some(raw);
            }
        }
    }
    field(
        v,
        &[
            "/orig_photo/url",
            "/photo_2560",
            "/photo_1280",
            "/photo_807",
            "/photo_604",
            "/mp3",
        ],
    )
    .or_else(|| best(&v["sizes"]))
    .or_else(|| v.get("artist").and_then(|_| v["url"].as_str()))
}

fn html(
    state: &mut State<'_>,
    page: &Page,
    site: &str,
    before: usize,
) -> Result<Option<Url>, Error> {
    let body = &page.body;
    let base = &page.url;
    if !body.contains('<') {
        return Ok(None);
    }
    let doc = Html::parse_document(body);
    let tags = "a[href], link[rel=next], meta[property], video[src], source[src], audio[src], img[data-original]";
    let selector = Selector::parse(tags).map_err(|_| Error::Protocol)?;
    let mut next = None;
    let mut preview = None;
    let album = base.path().contains("/video/c") || base.path().contains("/album/");
    for node in doc.select(&selector) {
        if state.items.len() >= state.options.max_items {
            break;
        }
        if let Some(url) = node
            .attr("href")
            .and_then(|s| parse_http_url(s, Some(base)))
        {
            if node.attr("rel") == Some("next") && url.origin() == base.origin() {
                next = Some(url);
            } else if site == "ok.ru"
                && album
                && site_host(&url) == Some(site)
                && let Some(id) = first(rx!(r"^/video/(\d+)$"), url.path())
            {
                let name = format!("{}.mp4", node.attr("title").map_or(id, str::trim));
                state.add(url, Some(name), state.package.clone());
            } else if site == "vk.ru"
                && site_host(&url) == Some(site)
                && rx!(r"^/(?:video|clip|photo|audio|album)-?\d+_\d+$").is_match(url.path())
                && url != *base
            {
                state.add(url, None, state.package.clone());
            }
        } else if let Some(src) = node.attr("src").or_else(|| node.attr("data-original"))
            && let Some(url) = parse_http_url(src, Some(base))
        {
            state.add(url, None, state.package.clone());
        } else if let Some(raw) = node.attr("content") {
            match node.attr("property") {
                Some("og:video" | "og:video:url" | "og:video:secure_url" | "og:audio") => {
                    preview = Some(raw);
                }
                Some("og:image") if preview.is_none() => preview = Some(raw),
                _ => (),
            }
        }
    }
    if site == "ok.ru"
        && !album
        && state.items.len() == before
        && let Some(id) = first(rx!(r"(?:coubID=|coub\.com%2Fview%2F)([a-z0-9]+)"), body)
    {
        state.add(parse(&format!("https://coub.com/view/{id}"))?, None, None);
    }
    if site == "vk.ru" {
        for cap in rx!(r#"(?:showPhoto\(['"]|data-photo-id=["'])(-?\d+_\d+)"#).captures_iter(body) {
            let file = base
                .join(&format!("/photo{}", &cap[1]))
                .map_err(|_| Error::Protocol)?;
            if file != *base {
                state.add(
                    file,
                    Some(format!("{}.jpg", &cap[1])),
                    state.package.clone(),
                );
            }
        }
    }
    if state.items.len() == before
        && let Some(url) = preview.and_then(|s| parse_http_url(s, Some(base)))
    {
        state.add(url, None, state.package.clone());
    }
    Ok(next)
}
