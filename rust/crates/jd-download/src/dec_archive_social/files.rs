use super::{
    Entry, Error, State, Url, Value, decode, extract_href_urls, first, join, leaf, number,
    parse_http_url, query, rx, site_host, string, url_name,
};

pub(super) fn crawl(s: &mut State<'_>, url: &Url, p: &[&str], site: &str) -> Result<(), Error> {
    match site {
        "nexusmods.com" => nexus(s, url, p),
        "moddb.com" => moddb(s, url, p),
        _ => sourceforge(s, url),
    }
}

fn sourceforge(s: &mut State<'_>, url: &Url) -> Result<(), Error> {
    let mut request = url.clone();
    if let (Some(project), Some(file)) = (query(url, "projectname"), query(url, "filename")) {
        request.set_query(None);
        request.set_path(&format!(
            "/projects/{project}/files/{}",
            file.trim_start_matches('/')
        ));
    }
    let mut page = s.get(&request)?;
    let listing = rx!(r"net\.sf\.files\s*=\s*(\{.*?\})\s*;");
    let mut target = None;
    if !listing.is_match(&page.body)
        && (page.url.path().ends_with("/download") || page.downloadable)
    {
        let mut file = request.clone();
        file.set_host(Some("sourceforgedecrypted.net"))
            .map_err(|_| Error::InvalidUrl)?;
        let name = page
            .url
            .path()
            .trim_end_matches("/download")
            .rsplit('/')
            .next()
            .and_then(url_name);
        s.add(Entry::new(file).with_name(name));
        return Ok(());
    }
    if !listing.is_match(&page.body) && !request.path().ends_with('/') && s.more() {
        target = leaf(&request);
        page = s.get(&join(&request, ".")?)?;
    }
    s.package = first(
        rx!(r"<title>[^<]*Browse\s*/\s*(.*?)\s*(?:at SourceForge.net)?\s*</title>"),
        &page.body,
    )
    .map(decode);
    let raw = first(listing, &page.body).ok_or(Error::Protocol)?;
    let data: Value = serde_json::from_str(raw).map_err(|_| Error::Protocol)?;
    let sizes = sourceforge_sizes(&page.body);
    for item in data.as_object().ok_or(Error::Protocol)?.values() {
        let name = string(&item["name"]);
        if target.is_some() && name != target {
            continue;
        }
        let download = item["downloadable"]
            .as_bool()
            .unwrap_or_else(|| item["download_url"].is_string());
        let raw = if download {
            item["download_url"].as_str()
        } else {
            None
        }
        .or_else(|| item["url"].as_str());
        let Some(mut link) = raw.and_then(|v| parse_http_url(v, Some(&page.url))) else {
            continue;
        };
        if download
            && matches!(
                link.host_str(),
                Some("www.sourceforge.net" | "sourceforge.net")
            )
        {
            link.set_host(Some("sourceforgedecrypted.net"))
                .map_err(|_| Error::Protocol)?;
        }
        let dir = page
            .url
            .path()
            .split_once("/files/")
            .map(|(_, v)| v.trim_matches('/').to_owned());
        let size = number(&item["size"]).or_else(|| sizes.get(name.as_ref()?).copied());
        s.add(
            Entry::new(link)
                .with_name(name)
                .with_size(size)
                .with_subdir(dir),
        );
        if s.full() {
            break;
        }
    }
    Ok(())
}

fn sourceforge_sizes(body: &str) -> std::collections::HashMap<String, u64> {
    let mut sizes = std::collections::HashMap::new();
    for row in rx!(r#"<tr\s+title=["']([^"']+)["'][^>]*>.*?</tr>"#).captures_iter(body) {
        if let Some(raw) = first(
            rx!(r#"<td\s+headers=["']files_size_h["'][^>]*>([^<]+)"#),
            &row[0],
        ) && let Some(bytes) = crate::hostweb::text::size(raw, Some(true))
        {
            sizes.insert(decode(&row[1]), bytes);
        }
    }
    sizes
}

fn moddb(s: &mut State<'_>, url: &Url, p: &[&str]) -> Result<(), Error> {
    let mut request = url.clone();
    if p.len() == 2 {
        request.set_path(&format!("/{}/{}/downloads", p[0], p[1]));
    }
    let page = s.get(&request)?;
    s.package = Some(p[1].replace('-', " "));
    if let [_, _, _, slug] = p {
        if matches!(*slug, "feed" | "add" | "page") {
            return Err(Error::NotFound);
        }
        if let Some(id) = first(
            rx!(r#"(?:id="downloads|siteareaid=|start/)(\d+)"#),
            &page.body,
        ) && s.more()
        {
            s.get(&join(url, &format!("/downloads/start/{id}/all"))?)?;
        }
        let mut file = url.clone();
        file.set_host(Some("moddbdecrypted.com"))
            .map_err(|_| Error::InvalidUrl)?;
        s.add(Entry::new(file));
        return Ok(());
    }
    if page.body.contains("No files were found") {
        return Err(Error::NotFound);
    }
    for link in extract_href_urls(&page.body, &page.url) {
        let path: Vec<_> = link.path().trim_matches('/').split('/').collect();
        if let [group, slug, "addons" | "downloads", item] = path.as_slice()
            && *group == p[0]
            && *slug == p[1]
            && !matches!(*item, "feed" | "page" | "add")
            && site_host(&link) == Some("moddb.com")
        {
            s.add(Entry::new(link));
        }
    }
    Ok(())
}

fn nexus(s: &mut State<'_>, url: &Url, p: &[&str]) -> Result<(), Error> {
    let page = s.get(url)?;
    if page.body.contains("This mod contains adult content") || page.url.path().contains("/login") {
        return Err(Error::AccountRequired);
    }
    let name = first(
        rx!(r#"property=["']og:title["']\s+content=["']([^"']+)"#),
        &page.body,
    )
    .map_or_else(|| "UNKNOWN".to_owned(), decode);
    let game = first(rx!(r"game_id\s*=\s*(\d+)"), &page.body).ok_or(Error::Protocol)?;
    let mut tab = url.clone();
    tab.set_query(Some("tab=files"));
    let files = if tab == *url || page.body.contains("<dd") && page.body.contains("data-id=") {
        None
    } else {
        Some(s.get(&tab)?)
    };
    let body = files.as_ref().map_or(page.body.as_str(), |f| &f.body);
    let selected = query(url, "file_id");
    let mut category = String::new();
    let mut sizes = std::collections::HashMap::new();
    for cap in rx!(r#"file-expander-header-(\d+)["'][^>]*data-size=["'](\d+)"#).captures_iter(body)
    {
        if let (Some(id), Ok(kb)) = (cap.get(1), cap[2].parse::<u64>()) {
            sizes.insert(id.as_str(), kb.saturating_mul(1024));
        }
    }
    for cap in rx!(
        r#"file-category-header["'][^>]*>\s*<h2>\s*([^<]+)|<dd\b[^>]*data-id=["'](\d+)["'].*?</dd>"#
    )
    .captures_iter(body)
    {
        if let Some(title) = cap.get(1) {
            category = decode(title.as_str().trim());
            continue;
        }
        let raw = &cap[0];
        let id = first(rx!(r"\?id=(\d+)"), raw).unwrap_or(&cap[2]);
        if selected.as_deref().is_some_and(|v| v != id) {
            continue;
        }
        let filename =
            first(rx!(r#"data-url=["']([^"']+)"#), raw).map(|v| format!("{id}_{}", decode(v)));
        let path = format!("{}/{name}/{category}", p[0]);
        let package = path.replace('/', " - ").trim_end_matches(" - ").to_owned();
        s.package.get_or_insert_with(|| package.clone());
        let link = join(
            url,
            &format!(
                "https://www.nexusmods.com/Core/Libs/Common/Widgets/DownloadPopUp?id={id}&nmm=0&game_id={game}&source=FileExpander"
            ),
        )?;
        s.add(
            Entry::new(link)
                .with_package(Some(package))
                .with_name(filename)
                .with_size(sizes.get(id).copied())
                .with_subdir(Some(path)),
        );
    }
    Ok(())
}
