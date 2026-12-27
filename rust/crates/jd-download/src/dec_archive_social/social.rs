use super::{
    Entry, Error, State, Url, Value, extract_href_urls, first, join, leaf, number, on_domain,
    parse_http_url, query, rows, rx, string,
};
use crate::crawl::extract_plaintext_urls;

pub(super) fn creator(s: &mut State<'_>, url: &Url, p: &[&str]) -> Result<(), Error> {
    let profile = p.len() == 3;
    let mut offset = query(url, "o")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or_default();
    let mut api = join(url, &format!("/api/v1/{}", p.join("/")))?;
    if profile {
        api.set_path(&format!("{}/posts", api.path()));
        for key in ["q", "tag"] {
            if let Some(value) = query(url, key) {
                api.query_pairs_mut().append_pair(key, &value);
            }
        }
        s.package = Some(format!("{} - {}", p[0], p[2]));
    }
    while s.more() {
        let mut request = api.clone();
        if profile {
            request
                .query_pairs_mut()
                .append_pair("o", &offset.to_string());
        }
        let data = s.json(&request)?;
        if !profile {
            return post(s, url, p, data.get("post").unwrap_or(&data));
        }
        let posts = rows(data.get("posts").unwrap_or(&data));
        for item in posts {
            post(s, url, p, item)?;
            if s.full() {
                break;
            }
        }
        if posts.len() < 50 || query(url, "o").is_some() {
            break;
        }
        offset = offset.saturating_add(posts.len());
    }
    Ok(())
}

fn post(s: &mut State<'_>, url: &Url, p: &[&str], item: &Value) -> Result<(), Error> {
    let id = string(&item["id"])
        .or_else(|| p.get(4).map(|i| (*i).to_owned()))
        .ok_or(Error::Protocol)?;
    let mut title = format!("{} - {} - {id}", p[0], p[2]);
    if let Some(name) = string(&item["title"]).filter(|v| !v.is_empty()) {
        title.push_str(" - ");
        title.push_str(&name);
    }
    if p.len() > 3 {
        s.package = Some(title.clone());
    }
    for file in std::iter::once(&item["file"]).chain(rows(&item["attachments"])) {
        let Some(path) = file["path"].as_str() else {
            continue;
        };
        let root = if file["preview_only"] == true || file["has_full"] == false {
            format!(
                "https://img.{}/thumbnail/data",
                url.host_str().ok_or(Error::InvalidUrl)?
            )
        } else if url.host_str() == Some("pawchive.pw") {
            "https://file.pawchive.pw/data".to_owned()
        } else {
            "/data".to_owned()
        };
        let raw = if path.starts_with("https://") {
            path.to_owned()
        } else {
            format!("{root}/{}", path.trim_start_matches('/'))
        };
        if let Some(link) = parse_http_url(&raw, Some(url)) {
            let name = string(&file["name"]).or_else(|| leaf(&link));
            s.add(
                Entry::new(link)
                    .with_name(name)
                    .with_size(number(&file["size"]))
                    .with_package(Some(title.clone())),
            );
        }
    }
    if let Some(embed) = item["embed"]["url"].as_str() {
        s.link(url, embed);
    }
    Ok(())
}

pub(super) fn reddit(s: &mut State<'_>, url: &Url, p: &[&str]) -> Result<(), Error> {
    if p[0] == "mediaembed" {
        let page = s.get(url)?;
        let raw = first(rx!(r#"<iframe[^>]+src=["']([^"']+)"#), &page.body)
            .or_else(|| first(rx!(r#"data-seek-preview-url=["']([^"']+)"#), &page.body))
            .or_else(|| first(rx!(r#"data-hls-url=["']([^"']+)"#), &page.body));
        if let Some(raw) = raw {
            s.link(url, raw);
        } else {
            for link in extract_href_urls(&page.body, url) {
                s.add(Entry::new(link));
            }
        }
        return Ok(());
    }
    let root = join(url, "https://www.reddit.com/")?;
    let path = if url.host_str() == Some("v.redd.it") {
        s.location(&join(&root, &format!("video/{}", p[0]))?, "reddit.com")?
    } else {
        url.clone()
    };
    let mut base = if let Some(id) = first(rx!(r"/(?:comments|gallery)/([a-z0-9]+)"), path.path()) {
        join(&root, &format!("comments/{id}/.json"))?
    } else {
        let name = p.get(1).ok_or(Error::NotFound)?;
        let sub = p[0] == "r";
        if !sub && p.get(2) == Some(&"saved") {
            return Err(Error::AccountRequired);
        }
        let mut api = if sub {
            s.package = Some(format!("/r/{name}"));
            join(&root, &format!("r/{name}.json"))?
        } else {
            s.package = Some(format!("/u/{name}"));
            join(&root, &format!("user/{name}/submitted.json"))?
        };
        api.query_pairs_mut()
            .append_pair("limit", "100")
            .append_pair("raw_json", "1")
            .append_pair("sr_detail", "1");
        if sub {
            api.query_pairs_mut()
                .append_pair("sort", p.get(2).copied().unwrap_or("new"));
        }
        for key in ["t", "sort"] {
            if let Some(value) = query(url, key) {
                api.query_pairs_mut().append_pair(key, &value);
            }
        }
        api
    };
    let original = base.clone();
    while s.more() {
        let data = s.json(&base)?;
        let listing = &data.get(0).unwrap_or(&data)["data"];
        for child in rows(&listing["children"]) {
            let post = &child["data"];
            if s.package.is_none() {
                s.package = string(&post["title"]);
            }
            reddit_media(s, url, post);
            if s.full() {
                break;
            }
        }
        let Some(after) = listing["after"].as_str().filter(|a| !a.is_empty()) else {
            break;
        };
        base = original.clone();
        base.query_pairs_mut().append_pair("after", after);
        if s.pages.contains(&base) {
            break;
        }
    }
    Ok(())
}

fn reddit_media(s: &mut State<'_>, url: &Url, post: &Value) {
    let gallery = rows(&post["gallery_data"]["items"]);
    for item in gallery {
        let Some(id) = item["media_id"].as_str() else {
            continue;
        };
        let media = &post["media_metadata"][id];
        if media["status"].as_str().is_some_and(|v| v != "valid") {
            continue;
        }
        let ext = match media["m"].as_str() {
            Some("image/png") => "png",
            Some("image/gif") => "gif",
            Some("image/webp") => "webp",
            _ => "jpeg",
        };
        s.link(url, &format!("https://i.redd.it/{id}.{ext}"));
        if let Some(raw) = item["outbound_url"].as_str() {
            s.link(url, raw);
        }
    }
    if gallery.is_empty() {
        let raw = post["url_overridden_by_dest"]
            .as_str()
            .or_else(|| post["url"].as_str())
            .or_else(|| {
                post.pointer("/secure_media/reddit_video/fallback_url")?
                    .as_str()
            })
            .or_else(|| post.pointer("/media/reddit_video/fallback_url")?.as_str());
        if let Some(link) = raw.and_then(|v| parse_http_url(v, Some(url)))
            && !link.host_str().is_some_and(|h| on_domain(h, "reddit.com"))
        {
            s.add(Entry::new(link));
        }
    }
    if let Some(text) = post["selftext"].as_str() {
        for link in extract_plaintext_urls(text, None) {
            s.add(Entry::new(link));
        }
    }
}
