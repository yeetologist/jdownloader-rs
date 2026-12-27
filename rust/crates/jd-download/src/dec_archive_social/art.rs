use super::{
    Entry, Error, State, Url, decode, extract_href_urls, first, join, leaf, number, parse_http_url,
    rows, rx, site_host, string,
};

pub(super) fn station(s: &mut State<'_>, url: &Url, p: &[&str]) -> Result<(), Error> {
    match p {
        ["artwork", id] => project(s, url, id),
        [""] => {
            for target in [url.clone(), join(url, "/projects")?] {
                if !s.more() {
                    break;
                }
                let page = s.get(&target)?;
                for cap in rx!(r"/projects/([a-z0-9]+)").captures_iter(&page.body) {
                    s.link(
                        url,
                        &format!("https://www.artstation.com/artwork/{}", &cap[1]),
                    );
                }
            }
            Ok(())
        }
        ["marketplace", ..] => {
            let page = s.get(url)?;
            s.package = first(rx!(r"<h1[^>]*>([^<]+)"), &page.body).map(decode);
            for cap in
                rx!(r#"<img[^>]+img-fluid[^>]+data-src=["']([^"']+)"#).captures_iter(&page.body)
            {
                s.link(url, &cap[1]);
            }
            Ok(())
        }
        _ => artist(s, url, p),
    }
}

fn project(s: &mut State<'_>, url: &Url, id: &str) -> Result<(), Error> {
    let data = s.json(&join(
        url,
        &format!("https://www.artstation.com/projects/{id}.json"),
    )?)?;
    let author = string(&data["user"]["full_name"]);
    let title = string(&data["title"]);
    let owner = author.as_deref().unwrap_or(id);
    s.package = Some(
        title
            .as_ref()
            .map_or_else(|| owner.to_owned(), |v| format!("{owner}-{v}")),
    );
    for asset in rows(&data["assets"]) {
        if let Some(html) = asset["player_embedded"].as_str() {
            for link in extract_href_urls(html, url) {
                s.add(Entry::new(link));
            }
        }
        if asset["has_image"] == false || asset["asset_type"] == "video_clip" {
            continue;
        }
        let Some(raw) = asset["image_url"].as_str() else {
            continue;
        };
        let mut target = raw.to_owned();
        if number(&asset["width"]).is_some_and(|w| w > 1920) && !raw.contains("/assets/images/") {
            target = raw.replacen("/large/", "/4k/", 1);
        }
        let Some(link) = parse_http_url(&target, Some(url)) else {
            continue;
        };
        let name = string(&asset["id"])
            .map(|fid| {
                let ext = link.path().rsplit_once('.').map_or("jpg", |(_, e)| e);
                let parts = [
                    author.clone(),
                    string(&asset["title"])
                        .filter(|t| !t.is_empty())
                        .or_else(|| title.clone()),
                    Some(fid),
                ];
                format!(
                    "{}.{ext}",
                    parts.into_iter().flatten().collect::<Vec<_>>().join("_")
                )
            })
            .or_else(|| leaf(&link));
        s.add(
            Entry::new(link)
                .with_name(name)
                .with_size(number(&asset["size"])),
        );
        if s.full() {
            break;
        }
    }
    Ok(())
}

fn artist(s: &mut State<'_>, url: &Url, p: &[&str]) -> Result<(), Error> {
    let username = if p.len() > 1 && p[0] == "artist" {
        p[1]
    } else {
        p[0]
    };
    let root = format!("https://www.artstation.com/users/{username}");
    let info = s.json(&join(url, &format!("{root}.json"))?)?;
    let author = string(&info["full_name"]).unwrap_or_else(|| username.to_owned());
    s.package =
        Some(string(&info["title"]).map_or_else(|| author.clone(), |t| format!("{author} {t}")));
    let kind = if p.last() == Some(&"likes") {
        "likes"
    } else {
        "projects"
    };
    for page in 1..=s.options.max_pages {
        if !s.more() {
            break;
        }
        let api = join(
            url,
            &format!("{root}/{kind}.json?randomize=false&page={page}"),
        )?;
        let data = s.json(&api)?;
        let before = s.items.len();
        for item in rows(&data["data"]) {
            let Some(id) = item["hash_id"].as_str() else {
                continue;
            };
            let owner = item["user"]["full_name"].as_str().unwrap_or(&author);
            let title = string(&item["title"]).map_or_else(String::new, |t| format!("_{t}"));
            let link = join(url, &format!("https://artstation.com/artwork/{id}"))?;
            s.add(Entry::new(link).with_name(Some(format!("{owner}_{id}{title}.jpg"))));
        }
        if before == s.items.len()
            || number(&data["total_count"]).is_none_or(|n| s.items.len() as u64 >= n)
        {
            break;
        }
    }
    Ok(())
}

pub(super) fn deviant(s: &mut State<'_>, url: &Url, p: &[&str]) -> Result<(), Error> {
    if site_host(url) == Some("fav.me") {
        let destination = s.location(url, "deviantart.com")?;
        s.add(Entry::new(destination));
        return Ok(());
    }
    let page = s.get(url)?;
    if p.contains(&"art") {
        s.package = first(
            rx!(r#"property=["']og:title["']\s+content=["']([^"']+)"#),
            &page.body,
        )
        .map(decode);
        let raw = first(
            rx!(r#"property=["']og:(?:video|image)["']\s+content=["']([^"']+)"#),
            &page.body,
        );
        if let Some(raw) = raw {
            s.link(url, raw);
        } else {
            s.add(Entry::new(page.url));
        }
        return Ok(());
    }
    let user = p[0];
    let fav = p.get(1) == Some(&"favourites");
    s.package = Some(match (fav, p.get(3)) {
        (true, Some(slug)) => format!("{user} - Favourites - {}", slug.replace('-', " ")),
        (true, None) => format!("{user} - Favorites"),
        (_, Some(slug)) => format!("{user} - {}", slug.replace('-', " ")),
        _ => user.to_owned(),
    });
    let token = first(
        rx!(r#"(?:window\.__CSRF_TOKEN__\s*=|csrfToken\s*:)\s*["']([^"']+)"#),
        &page.body,
    );
    let Some(token) = token else {
        for link in extract_href_urls(&page.body, &page.url) {
            if link.path().contains("/art/") && site_host(&link) == Some("deviantart.com") {
                s.add(Entry::new(link));
            }
        }
        return Ok(());
    };
    let mut api = join(url, "/_puppy/dashared/gallection/contents")?;
    let (key, value) = match p.get(2).copied() {
        Some("scraps") => ("scraps_folder", "true"),
        None | Some("all") => ("all_folder", "true"),
        Some(id) => ("folderid", id),
    };
    api.query_pairs_mut()
        .append_pair("type", if fav { "collection" } else { "gallery" })
        .append_pair("username", user)
        .append_pair(key, value)
        .append_pair("limit", "24")
        .append_pair("csrf_token", token);
    let mut offset = 0;
    while s.more() {
        let mut next = api.clone();
        next.query_pairs_mut()
            .append_pair("offset", &offset.to_string());
        let data = s.json(&next)?;
        for row in rows(&data["results"]) {
            let art = row.get("deviation").unwrap_or(row);
            if let Some(raw) = art["url"].as_str()
                && let Some(link) = parse_http_url(raw, Some(url))
            {
                s.add(
                    Entry::new(link)
                        .with_name(string(&art["title"]))
                        .with_size(number(&art["filesize"])),
                );
            }
        }
        let Some(n) =
            number(&data["nextOffset"]).filter(|&v| v > offset && data["hasMore"] == true)
        else {
            break;
        };
        offset = n;
    }
    Ok(())
}
