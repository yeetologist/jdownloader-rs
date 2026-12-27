use super::{
    Entry, Error, Folder, Page, ResultOf, Web, decode, extract_href_urls, field, file, first, get,
    join, json, leaf, list, number, on_domain, post, required, rx, size, url, url_name,
};
use std::collections::HashMap;
impl Folder<'_> {
    pub(super) fn offsets(&mut self, w: &mut Web<'_>, mut p: Page) -> ResultOf {
        let giga = self.site == "gigapeta.com";
        let (pattern, title) = if giga {
            (rx!(r"\?p=(\d+)"), rx!(r#"id="content"><h1>([^<]+)"#))
        } else {
            (
                rx!(r"&(?:amp;)?s=(\d+)"),
                rx!(r"Folder title:\s*</td>\s*<td>([^<]+)"),
            )
        };
        if self.package.is_none() {
            self.package = first(title, &p.body).map(|s| decode(s.trim()));
        }
        let max = pattern
            .captures_iter(&p.body)
            .filter_map(|c| c[1].parse::<usize>().ok())
            .max()
            .unwrap_or_default();
        let pages = if giga {
            max.max(1)
        } else {
            1 + max.div_ceil(50)
        };
        let base = p.url.clone();
        for page in 1..=pages.min(self.options.max_pages) {
            let before = self.items.len();
            if page > 1 {
                let mut u = base.clone();
                if giga {
                    u.set_query(Some(&format!("p={page}")));
                } else {
                    u.query_pairs_mut()
                        .append_pair("s", &((page - 1) * 50).to_string());
                }
                p = get(w, &u)?;
            }
            if giga {
                for m in rx!(r"/dl/[a-f0-9]{10,}").find_iter(&p.body) {
                    self.add(
                        Entry::new(join(&base, m.as_str())?)
                            .with_password(self.options.password.clone()),
                    );
                }
            } else {
                for u in extract_href_urls(&p.body, &base) {
                    if !u.host_str().is_some_and(|h| on_domain(h, self.site)) {
                        continue;
                    }
                    if u.path() == "/download.php" {
                        self.add(Entry::new(u));
                    } else if u.path() == "/folders.php"
                        && let Some((_, key)) = u.query_pairs().find(|v| v.0 == "fid")
                        && !base.query_pairs().any(|v| v.1 == key)
                    {
                        let name = key.into_owned();
                        self.child(u, &name);
                    }
                }
            }
            if self.full() || self.items.len() == before {
                break;
            }
        }
        Ok(())
    }
    pub(super) fn fly(&mut self, w: &mut Web<'_>, p: &Page) -> ResultOf {
        self.package = Some(
            first(rx!(r"Folder\s*:\s*<strong>([^<]+)"), &p.body)
                .map_or_else(|| leaf(&p.url).to_owned(), decode),
        );
        let values: HashMap<_, _> = rx!(r"(\w+):\s*'([^']+)'")
            .captures_iter(&p.body)
            .map(|c| (c[1].to_owned(), c[2].to_owned()))
            .collect();
        let value = |k: &str| values.get(k).map(String::as_str);
        let total = value("total")
            .and_then(|v| v.parse().ok())
            .unwrap_or(usize::MAX);
        let count = value("perpage").and_then(|v| v.parse().ok()).unwrap_or(50);
        let mut body = p.body.clone();
        for page in 1..=self.options.max_pages {
            if page > 1 {
                let (Some(op), Some(fid), Some(token), Some(rand)) = (
                    value("op"),
                    value("fld_id"),
                    value("token"),
                    value("fld_rand"),
                ) else {
                    break;
                };
                body = post(
                    w,
                    &join(&p.url, "/")?,
                    &[
                        ("op", op),
                        ("load_files_list", "1"),
                        ("page", &page.to_string()),
                        ("fld_id", fid),
                        ("token", token),
                        ("fld_rand", rand),
                    ],
                )?
                .body;
            }
            let before = self.items.len();
            let mut info = rx!(r#"<div class="info">(.*?)</div>"#).captures_iter(&body);
            for c in rx!(r#"(/[a-z0-9]{12})""#).captures_iter(&body) {
                let u = join(&p.url, &c[1])?;
                if self.seen.contains(&u) {
                    continue;
                }
                let block = info.next();
                let raw = block.as_ref().map_or("", |v| &v[1]);
                let name = first(rx!(r">([^<]+)</a>"), raw);
                let n =
                    first(rx!(r"Uploaded [^|]+\|\s*(\d+[^<]+)"), raw).and_then(|s| size(s, None));
                self.add(file(u, name, n));
                if self.full() {
                    return Ok(());
                }
            }
            if self.items.len() >= total || self.items.len() - before < count.max(1) {
                break;
            }
        }
        Ok(())
    }
    pub(super) fn fire(&mut self, w: &mut Web<'_>, p: &Page) -> ResultOf {
        let key = p.url.path().split('/').nth(2).ok_or(Error::NotFound)?;
        if !self.url.path().contains(key) {
            return Err(Error::NotFound);
        }
        let node = first(rx!(r"nodeId'\)\.val\('(\d+)'\)"), &p.body).ok_or(Error::Protocol)?;
        self.package = first(rx!(r"<h2>\s*Folder '([^']+)'"), &p.body)
            .map(decode)
            .or_else(|| url_name(leaf(&p.url)));
        let endpoint = join(&p.url, "/ajax/_view_folder_v2_file_listing.ajax.php")?;
        for page in 0..self.options.max_pages {
            let before = self.items.len();
            let body = post(
                w,
                &endpoint,
                &[
                    ("url_hash", key),
                    ("nodeId", node),
                    ("filterText", ""),
                    ("filterOrderBy", "order_by_filename_asc"),
                    ("perPage", "100"),
                    ("pageStart", &page.to_string()),
                ],
            )?
            .body;
            for m in rx!(r"<li\b.*?</li>").find_iter(&body) {
                let raw = m.as_str();
                let Some(target) = first(rx!(r#"dtfullurl\s*=\s*"([^"]+)""#), raw) else {
                    continue;
                };
                let name = first(rx!(r#"dtfilename\s*=\s*"([^"]+)""#), raw);
                let bytes =
                    first(rx!(r#"dtsizeraw\s*=\s*"(\d+)""#), raw).and_then(|s| s.parse().ok());
                self.add(file(url(target)?, name, bytes).with_subdir(self.package.clone()));
                if self.full() {
                    return Ok(());
                }
            }
            for row in rx!(r"/folder/([a-z0-9]{32,})").captures_iter(&body) {
                if &row[1] != key {
                    self.child(join(&p.url, &format!("/folder/{}/", &row[1]))?, &row[1]);
                }
            }
            if self.full() || self.items.len() - before < 100 {
                break;
            }
        }
        Ok(())
    }
    pub(super) fn shared(&mut self, w: &mut Web<'_>) -> ResultOf {
        let key = self.url.path().split('/').nth(2).ok_or(Error::InvalidUrl)?;
        let endpoint = url("https://www.4shared.com/web/accountActions/changeDir")?;
        let data = json(&post(w, &endpoint, &[("dirId", key)])?.body)?;
        self.package = field(&data, "curdirName").map(decode);
        for (kind, group) in [("file", "files"), ("folder", "dirs")] {
            for item in list(&data["info"][group])? {
                let Some(key) = field(item, "id") else {
                    continue;
                };
                let name = required(item, "name")?;
                let mut u = join(&endpoint, &format!("/{kind}/{key}"))?;
                u.path_segments_mut()
                    .map_err(|()| Error::Protocol)?
                    .push(&format!("{name}.html"));
                if group == "dirs" {
                    self.child(u, &decode(name));
                } else {
                    self.add(
                        file(u, Some(name), number(&item["size"]).filter(|n| *n > 0))
                            .with_subdir(self.package.clone()),
                    );
                }
                if self.full() {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
    pub(super) fn hulk(&mut self, w: &mut Web<'_>) -> ResultOf {
        let invalid = rx!(
            r"^/(static|browse|images|terms|contact|audible|search|people|upload|featured|mobile|group|explore|sitemaps)"
        );
        if invalid.is_match(self.url.path()) {
            return Err(Error::NotFound);
        }
        if let Some(key) = first(rx!(r"^/(?:dl/)?([a-z0-9]{12})$"), self.url.path()) {
            self.add(Entry::new(url(&format!(
                "https://hulksharedecrypted.com/{key}"
            ))?));
            return Ok(());
        }
        w.seed_domain(self.site, "lang", "english");
        let mut p = get(w, &self.url)?;
        if let Some(key) = first(
            rx!(r#"longLink\s*=\s*['"]https?://(?:www\.)?hulkshare\.com/([a-z0-9]{12})"#),
            &p.body,
        ) {
            self.add(Entry::new(url(&format!(
                "https://hulksharedecrypted.com/{key}"
            ))?));
            return Ok(());
        }
        if !self.url.path().starts_with("/playlist/")
            && let Some((user, _)) = self.url.path().trim_start_matches('/').split_once('/')
        {
            p = get(w, &join(&self.url, &format!("/{user}"))?)?;
        }
        if p.body.contains("download-limit") {
            return Err(Error::RateLimited(None));
        }
        let offline = rx!(
            r"bigDownloadBtn|doesn't allow downloading|>Page not found|DMCA notice|<h2>Error</h2>|page is not accessible|>Error<|Sign up for Hulkshare<|Discover Artists - Hulkshare"
        );
        if p.url.path() == "/404.php" || offline.is_match(&p.body) {
            return Err(Error::NotFound);
        }
        if self.url.path().starts_with("/playlist/") {
            self.package = Some(
                first(rx!(r#"property="og:title" content="([^"]+)"#), &p.body).map_or_else(
                    || format!("hulkshare.com playlist - {}", leaf(&self.url)),
                    decode,
                ),
            );
            let ids = first(rx!(r#"class="newPlayer"[^>]+rel="([^"]+)"#), &p.body)
                .ok_or(Error::Protocol)?;
            for key in ids.split(',').take(self.options.max_items) {
                self.add(Entry::new(url(&format!(
                    "https://hulksharedecrypted.com/playlistsong/{key}"
                ))?));
            }
            return Ok(());
        }
        self.tracks(w, &p)
    }
    fn tracks(&mut self, w: &mut Web<'_>, p: &Page) -> ResultOf {
        self.package = Some(p.url.path().trim_start_matches('/').to_owned());
        let uid = first(rx!(r"\?uid=(\d+)"), &p.body).ok_or(Error::Protocol)?;
        let count = first(rx!(r">All Music <i>(\d+)"), &p.body)
            .and_then(|n| n.parse::<usize>().ok())
            .unwrap_or(1);
        let mut body = p.body.clone();
        for page in 1..=self.options.max_pages.min(count.div_ceil(25)) {
            if page > 1 {
                let response = post(
                    w,
                    &url("https://www.hulkshare.com/userPublic.php")?,
                    &[
                        ("ajax_pagination", "1"),
                        ("uid", uid),
                        ("page", &page.to_string()),
                        ("fav", "0"),
                        ("isvid", "0"),
                        ("fld_id", "0"),
                        ("per_page", "25"),
                        ("up", "0"),
                        ("is_following", "1"),
                        ("type", "music"),
                        ("last_create_from_previous_list", ""),
                    ],
                )?;
                required(&json(&response.body)?, "html")?.clone_into(&mut body);
            }
            for row in body.split("nhsBrowseBlock") {
                if let Some(code) = first(rx!(r"filecode-([a-z0-9]{12})"), row) {
                    let name = first(rx!(r#"nhsTrackTitle nhsClear"[^>]*>([^<]+)"#), row)
                        .map(|s| format!("{}.mp3", s.trim()));
                    self.add(file(
                        url(&format!("https://hulksharedecrypted.com/{code}"))?,
                        name.as_deref(),
                        None,
                    ));
                    if self.full() {
                        return Ok(());
                    }
                }
            }
        }
        Ok(())
    }
}
