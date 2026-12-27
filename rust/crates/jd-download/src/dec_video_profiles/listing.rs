use super::{Crawler, Error, Method, Page, Url, decode, first, join, leaf, rx};
use std::collections::{HashSet, VecDeque};

fn block(root: &Url, index: usize) -> Result<Url, Error> {
    let (id, sort, key) = if root.path().starts_with("/models/") {
        ("custom_list_videos_common_videos", "post_date", "from")
    } else if root.path().ends_with('/')
        && root.host_str().is_some_and(|s| s.ends_with("porntrex.com"))
    {
        ("playlist_view_playlist_view_dev", "added2fav_date", "from1")
    } else {
        ("playlist_view_playlist_view", "added2fav_date", "from")
    };
    join(
        root,
        &format!("?mode=async&function=get_block&block_id={id}&sort_by={sort}&{key}={index}"),
    )
}

fn next_link(page: &Page, n: usize) -> Option<Url> {
    let body = &page.body;
    if let Some(path) = first(
        rx!(r#"page_next[^>]*>\s*<a[^>]*href\s*=\s*["']([^"']+)"#),
        body,
    ) {
        return super::parse_http_url(path, Some(&page.url));
    }
    for cap in rx!(r#"<(?:a|link)\s+([^>]+)>\s*([^<]*)"#).captures_iter(body) {
        let attrs = &cap[1];
        if (rx!(r#"(?:rel=["']next["']|class=["'][^"']*\bnext(?:-page)?\b)"#).is_match(attrs)
            || cap[2].trim().eq_ignore_ascii_case("NEXT")
            || cap[2].trim().parse::<usize>() == Ok(n)
            || first(rx!(r#"data-page=["'](\d+)"#), attrs).and_then(|x| x.parse().ok()) == Some(n))
            && let Some(path) = first(rx!(r#"href\s*=\s*["']([^"']+)"#), attrs)
        {
            return super::parse_http_url(path, Some(&page.url));
        }
    }
    None
}

impl Crawler<'_> {
    pub(super) fn listing(&mut self, mut root: Url) -> Result<(), Error> {
        let path = root.path().trim_end_matches('/');
        if self.host == "xhamster.com" && rx!("^/users/(?:profiles/)?[^/]+$").is_match(path) {
            root.set_path(&format!("{path}/videos"));
        }
        if self.host == "porntrex.com" && root.path().starts_with("/playlists/") {
            root = block(&root, 1)?;
        }
        let mut queue = VecDeque::from([(root, Method::Get, 1_usize)]);
        let mut seen = HashSet::new();
        let mut lazy = None;
        while let Some((url, method, index)) = queue.pop_front() {
            if self.done() {
                break;
            }
            if !seen.insert(url.clone()) {
                continue;
            }
            let page = match self.fetch(&url, method) {
                Err(Error::NotFound)
                    if index > 1
                        && matches!(
                            self.host,
                            "rule34video.com" | "rule34gen.com" | "pornhub.com"
                        ) =>
                {
                    continue;
                }
                result => result?,
            };
            let body = &page.body;
            if self.host == "motherless.xxx" && rx!("^/G[a-f0-9]+$").is_match(page.url.path()) {
                let id = leaf(&page.url).get(1..).ok_or(Error::Protocol)?;
                for sub in rx!(r#"(/G[IVG]([a-f0-9]+))["']"#).captures_iter(body) {
                    if &sub[2] == id {
                        queue.push_back((join(&url, &sub[1])?, Method::Get, 1));
                    }
                }
                if !queue.is_empty() {
                    continue;
                }
            }
            if self.host == "xhamster.com"
                && index == 1
                && let Some(next) = more_videos(&page)?
            {
                queue.push_back((next, Method::Get, 1));
                continue;
            }
            if self.package.is_none() {
                self.title(body);
            }
            let before = self.items.len();
            self.extract(&page)?;
            if self.done() {
                break;
            }
            if self.host == "pornhub.com" {
                if let Some(raw) = first(rx!(r#"lazyloadUrl\s*=\s*["'](/playlist/[^"']+)"#), body) {
                    lazy = Some(join(&page.url, raw)?);
                }
                if let Some(req) = self.pornhub_next(&page, index + 1, lazy.as_ref(), before)? {
                    queue.push_back((req.0, req.1, index + 1));
                    continue;
                }
            }
            if before == self.items.len() && index > 1 {
                continue;
            }
            if let Some(next) = self.next(&page, index + 1)?
                && next.origin() == page.url.origin()
            {
                queue.push_back((next, Method::Get, index + 1));
            }
        }
        Ok(())
    }

    fn next(&self, page: &Page, n: usize) -> Result<Option<Url>, Error> {
        let body = &page.body;
        let path = self.root.path();
        match self.host {
            "rule34video.com" | "rule34gen.com" | "porntrex.com"
                if !path.starts_with("/albums/") =>
            {
                if (path.starts_with("/models/") && !self.items.is_empty())
                    || rx!(r"from1?:0*(\d+)")
                        .captures_iter(body)
                        .any(|v| v[1].parse::<usize>() == Ok(n))
                {
                    return block(&self.root, n).map(Some);
                }
            }
            "voe.sx" if path.starts_with("/folder/") => {
                if body.contains(&format!("{path}?page={n}")) {
                    return join(&self.root, &format!("?page={n}")).map(Some);
                }
            }
            "xhamster.com" => {
                let stem = rx!(r"/\d+/?$").replace_all(page.url.path(), "");
                let path = format!("{}/{n}", stem.trim_end_matches('/'));
                if body.contains(&path)
                    || rx!(r#""(?:maxPages|maxVideoPages|lastPageNumber)"\s*:\s*(\d+)"#)
                        .captures_iter(body)
                        .any(|v| v[1].parse::<usize>().is_ok_and(|max| max >= n))
                {
                    return join(&page.url, &path).map(Some);
                }
            }
            "spankbang.com" if !path.contains("/playlist/") => return Ok(None),
            "missav.ws" | "filemoon.sx" | "voe.sx" | "pornflip.com" | "playvids.com" => {
                return Ok(None);
            }
            _ => (),
        }
        Ok(next_link(page, n))
    }

    fn pornhub_next(
        &self,
        page: &Page,
        n: usize,
        lazy: Option<&Url>,
        before: usize,
    ) -> Result<Option<(Url, Method)>, Error> {
        if self.items.len() == before {
            return Ok(None);
        }
        if let Some(url) = lazy {
            let mut next = url.clone();
            next.query_pairs_mut().append_pair("page", &n.to_string());
            return Ok(Some((next, Method::Get)));
        }
        if let Some(c) =
            rx!(r#"loadMoreData(Stream)?\(\s*['"]([^'"]+)['"],\s*['"]?(\d+)"#).captures(&page.body)
        {
            let mut next = join(&page.url, &c[2])?;
            if next.origin() != page.url.origin() {
                return Err(Error::Protocol);
            }
            if c.get(1).is_some() && c[3].parse::<usize>().is_ok_and(|max| n > max) {
                return Ok(None);
            }
            next.query_pairs_mut().append_pair("page", &n.to_string());
            let post = if c.get(1).is_some() {
                format!("o=best&page={n}")
            } else {
                String::new()
            };
            return Ok(Some((next, Method::Post(post))));
        }
        let path = self.root.path().trim_end_matches('/');
        if path.starts_with("/users/") || path.starts_with("/channels/") {
            if let Some(next) = next_link(page, n).filter(|url| url.origin() == page.url.origin()) {
                return Ok(Some((next, Method::Post(String::new()))));
            }
            if path.contains("/videos") || path.starts_with("/channels/") {
                let sort = self
                    .root
                    .query_pairs()
                    .find(|(k, _)| k == "o")
                    .map(|(_, v)| v.into_owned());
                let mut next = join(&self.root, &format!("{path}/ajax"))?;
                next.query_pairs_mut()
                    .append_pair("o", sort.as_deref().unwrap_or("mr"))
                    .append_pair("page", &n.to_string());
                return Ok(Some((next, Method::Post(String::new()))));
            }
        }
        if path.contains("/gifs/") && self.items.len() - before >= 50 {
            let next = join(&self.root, &format!("{path}/ajax?page={n}"))?;
            return Ok(Some((next, Method::Post(String::new()))));
        }
        Ok(None)
    }

    fn title(&mut self, body: &str) {
        let path = self.root.path().trim_end_matches('/');
        let last = leaf(&self.root);
        let user = path.split('/').nth(2).unwrap_or(last);
        let html=first(rx!(r#"class=["'](?:photoAlbumTitleV2|title_video)["'][^>]*>\s*([^<]+)"#),body)
            .or_else(||first(rx!(r#"<meta[^>]+(?:itemprop=["']name|property=["']og:title)["'][^>]+content=["']([^"']+)"#),body))
            .or_else(||first(rx!(r"<h1[^>]*>\s*([^<]+)"),body))
            .or_else(||first(rx!(r"<title[^>]*>\s*([^<]+)"),body));
        let title = match self.host {
            "spankbang.com" if !path.contains("/playlist/") => {
                first(rx!(r#""name"\s*:\s*"([^"]+)""#), body)
                    .unwrap_or_else(|| html.unwrap_or(last))
                    .to_owned()
            }
            "eporner.com" | "porntrex.com" => last.replace('-', " "),
            "rule34video.com" | "rule34gen.com" if path.starts_with("/models/") => last.to_owned(),
            "motherless.xxx" if path.starts_with("/f/") => {
                self.subdir = Some(format!("{user}/{last}"));
                format!("Favorites of {user} - {last}")
            }
            "motherless.xxx" => path.to_owned(),
            "pornhub.com" if path.starts_with("/album/") => {
                html.map_or_else(|| format!("pornhub.com album {last}"), str::to_owned)
            }
            "pornhub.com" if path.contains("/gifs/") => {
                if last == "public" {
                    format!("{user}'s GIFs")
                } else {
                    format!("GIFs From {user}'s Videos")
                }
            }
            "pornhub.com" if path.starts_with("/channels/") => format!("{user} - Channel Uploads"),
            "pornhub.com" if path.starts_with("/users/") => format!(
                "{user} - {}",
                if last == "public" {
                    "Public Videos"
                } else {
                    "Favorites"
                }
            ),
            "pornhub.com" if path.starts_with("/model/") || path.starts_with("/pornstar/") => {
                user.to_owned()
            }
            "xhamster.com" if path.starts_with("/photos/gallery/") => {
                gallery_title(last, html, body)
            }
            "xhamster.com" if path.starts_with("/playlists/") => {
                last.rsplit_once('-').map_or(last, |(s, _)| s).to_owned()
            }
            "xhamster.com" if path.contains("/favorites/") => format!("{user} - Favorites"),
            "xhamster.com" => path
                .rsplit('/')
                .find(|s| !matches!(*s, "photos" | "shorts" | "moments" | "videos"))
                .unwrap_or(last)
                .to_owned(),
            "xvideos.com" | "spankbang.com"
                if path.contains("/playlist/") || path.starts_with("/favorite/") =>
            {
                last.to_owned()
            }
            _ => html.unwrap_or(last).to_owned(),
        };
        self.package = Some(decode(title.trim()));
    }
}

fn gallery_title(last: &str, html: Option<&str>, body: &str) -> String {
    let (slug, id) = last.rsplit_once('-').unwrap_or((last, ""));
    let name = html.filter(|t| !t.contains(id)).map_or_else(
        || slug.replace('-', " "),
        |t| {
            rx!(r"\s*-\s*\d+\s*(pics|bilder).*")
                .replace_all(t, "")
                .into_owned()
        },
    );
    let title = format!("{name}_{id}");
    if let Some(user) = first(rx!(r#"/users/[^"]+"[^>]*class="link">([^<]+)"#), body)
        && !title.contains(user)
    {
        return format!("{user} - {title}");
    }
    title
}

fn more_videos(page: &Page) -> Result<Option<Url>, Error> {
    let Some(c) = rx!(r"/(creators|celebrities)/([^/]+)/?$").captures(page.url.path()) else {
        return Ok(None);
    };
    let mode = if &c[1] == "creators" {
        "newest"
    } else {
        "recommended"
    };
    let path = format!("/{}/{}/{mode}", &c[1], &c[2]);
    if page.body.contains(&path) {
        return join(&page.url, &path).map(Some);
    }
    Ok(None)
}
