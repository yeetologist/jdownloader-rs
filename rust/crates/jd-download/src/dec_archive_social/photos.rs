use super::{
    Entry, Error, State, Url, extract_href_urls, first, join, number, parse_http_url, query, rows,
    rx, site_host, string,
};

pub(super) fn flickr(s: &mut State<'_>, url: &Url, p: &[&str]) -> Result<(), Error> {
    let user = p.get(1).ok_or(Error::InvalidUrl)?;
    let page = s.get(url)?;
    if p[0] == "gp" || p.get(2).is_some_and(|id| id.parse::<u64>().is_ok()) {
        s.add(Entry::new(page.url));
        return Ok(());
    }
    let key = first(
        rx!(r#"(?:api\.site_key\s*=|["']api_key["']\s*:)\s*["']([^"']+)"#),
        &page.body,
    );
    let Some(key) = key else {
        for link in extract_href_urls(&page.body, &page.url) {
            if site_host(&link) == Some("flickr.com")
                && rx!(r"^/photos/[^/]+/\d+").is_match(link.path())
            {
                s.add(Entry::new(link));
            }
        }
        return Ok(());
    };
    let mut api = join(
        url,
        "https://api.flickr.com/services/rest?format=json&per_page=500&hermes=1&hermesClient=1&nojsoncallback=1&csrf=&extras=path_alias,owner_name,media,url_o",
    )?;
    api.query_pairs_mut().append_pair("api_key", key);
    let nsid = first(
        rx!(r#"["'](?:nsid|owner_nsid)["']\s*:\s*["']([^"']+)"#),
        &page.body,
    )
    .unwrap_or(user);
    let (method, param, id) = match p {
        ["photos", _, "albums" | "sets", id, ..] => ("photosets.getPhotos", "photoset_id", *id),
        ["photos", _, "galleries", id, ..] => ("galleries.getPhotos", "gallery_id", *id),
        ["photos", _, "albums" | "sets"] => ("photosets.getList", "user_id", nsid),
        ["photos", _, "favorites", ..] => ("favorites.getList", "user_id", nsid),
        ["groups", ..] => ("groups.pools.getPhotos", "group_id", nsid),
        _ => ("people.getPublicPhotos", "user_id", nsid),
    };
    api.query_pairs_mut().append_pair(param, id);
    s.package = Some((*user).to_owned());
    if param == "photoset_id" {
        let mut info = api.clone();
        info.query_pairs_mut()
            .append_pair("method", "flickr.photosets.getInfo");
        let data = s.json(&info)?;
        s.package = string(&data["photoset"]["title"]["_content"]).or_else(|| s.package.take());
    }
    api.query_pairs_mut()
        .append_pair("method", &format!("flickr.{method}"));
    flickr_pages(s, url, &api, user, param, id)
}

fn flickr_pages(
    s: &mut State<'_>,
    url: &Url,
    api: &Url,
    user: &str,
    param: &str,
    id: &str,
) -> Result<(), Error> {
    for n in 1..=s.options.max_pages {
        if !s.more() {
            break;
        }
        let mut next = api.clone();
        if param == "gallery_id" && n == 1 {
            next.query_pairs_mut().append_pair("get_gallery_info", "1");
        }
        next.query_pairs_mut().append_pair("page", &n.to_string());
        let data = s.json(&next)?;
        if data["stat"] == "fail" {
            return Err(Error::Protocol);
        }
        if let Some(title) = string(&data["gallery"]["title"]["_content"]) {
            s.package = Some(title);
        }
        let group = data
            .get("photoset")
            .or_else(|| data.get("photosets"))
            .unwrap_or_else(|| &data["photos"]);
        for set in rows(&group["photoset"]) {
            if let Some(album) = string(&set["id"]) {
                s.link(url, &format!("/photos/{user}/sets/{album}/"));
            }
        }
        for photo in rows(&group["photo"]) {
            let Some(fid) = string(&photo["id"]) else {
                continue;
            };
            let owner = photo["pathalias"]
                .as_str()
                .or_else(|| photo["owner"].as_str())
                .unwrap_or(user);
            let suffix = match param {
                "photoset_id" => format!("/in/album-{id}/"),
                "gallery_id" => format!("/in/gallery-{user}-{id}"),
                _ => String::new(),
            };
            let target = join(
                url,
                &format!("https://www.flickr.com/photos/{owner}/{fid}{suffix}"),
            )?;
            s.add(
                Entry::new(target)
                    .with_name(string(&photo["title"]))
                    .with_size(number(&photo["size"])),
            );
        }
        if number(&group["pages"]).is_none_or(|pages| pages <= n as u64) {
            break;
        }
    }
    Ok(())
}

pub(super) fn px(s: &mut State<'_>, url: &Url, p: &[&str]) -> Result<(), Error> {
    let name = p.get(1).ok_or(Error::InvalidUrl)?;
    let root = join(url, "https://api.500px.com/v1/")?;
    let users = s.json(&join(&root, &format!("users/search?term={name}"))?)?;
    let user = rows(&users["users"])
        .iter()
        .find(|u| {
            u["username"]
                .as_str()
                .is_some_and(|v| v.eq_ignore_ascii_case(name))
        })
        .ok_or(Error::NotFound)?;
    let username = user["username"].as_str().ok_or(Error::Protocol)?;
    let id = string(&user["id"]).ok_or(Error::Protocol)?;
    s.package = Some(username.to_owned());
    let galleries = format!("users/{id}/galleries");
    let mut api = if let [_, _, "galleries", slug, ..] = p {
        let info = s.json(&join(
            &root,
            &format!("{galleries}/{slug}?include_user=true&include_cover=1&cover_size=2048"),
        )?)?;
        let gallery = info.get("gallery").unwrap_or(&info);
        let gid = string(&gallery["id"]).ok_or(Error::Protocol)?;
        if let Some(title) = string(&gallery["name"]) {
            s.package = Some(format!("{username}_{title}"));
        }
        join(
            &root,
            &format!(
                "{galleries}/{gid}/items?rpp=50&formats=jpeg,lytro&sort=position&sort_direction=asc"
            ),
        )?
    } else if query(url, "view").as_deref() == Some("galleries") {
        join(&root, &format!("{galleries}?rpp=50"))?
    } else {
        join(
            &root,
            &format!(
                "photos?feature=user&stream=photos&username={name}&include_states=true&rpp=50"
            ),
        )?
    };
    if !api.path().ends_with("/galleries") {
        for size in [
            "1", "2", "32", "31", "33", "34", "35", "36", "2048", "4", "14",
        ] {
            api.query_pairs_mut().append_pair("image_size[]", size);
        }
        api.query_pairs_mut()
            .append_pair("include_licensing", "true");
    }
    for n in 1..=s.options.max_pages {
        if !s.more() {
            break;
        }
        let mut next = api.clone();
        next.query_pairs_mut().append_pair("page", &n.to_string());
        let data = s.json(&next)?;
        for gallery in rows(&data["galleries"]) {
            if let Some(slug) = gallery["custom_path"].as_str() {
                s.link(url, &format!("/p/{name}/galleries/{slug}"));
            }
        }
        for photo in rows(&data["photos"]) {
            let Some(fid) = string(&photo["id"]) else {
                continue;
            };
            let raw = string(&photo["url"]).unwrap_or_else(|| format!("/photo/{fid}"));
            let title = string(&photo["name"])
                .filter(|v| !v.is_empty())
                .map_or_else(String::new, |v| format!(" - {v}"));
            if let Some(link) = parse_http_url(&raw, Some(url)) {
                s.add(Entry::new(link).with_name(Some(format!("{username}{title} - {fid}.jpg"))));
            }
        }
        if number(&data["total_pages"]).is_none_or(|pages| pages <= n as u64) {
            break;
        }
    }
    Ok(())
}
