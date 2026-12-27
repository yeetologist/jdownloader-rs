use super::{
    Entry, Error, Folder, Method, Page, ResultOf, Web, checked, decode, extract_href_urls, file,
    first, get, join, json, leaf, number, on_domain, parse_http_url, required, routes, rx,
    selected, site_host, size, url, url_name,
};
use jd_form::{DocumentParser, FormPart, form_data};

fn errors(site: &str, body: &str) -> ResultOf {
    if site == "file-upload.net" && rx!(r"\(0 (Dateien|Files)\)").is_match(body) {
        return Err(Error::Empty);
    }
    let offline = match site {
        "easyupload.io" => rx!(r">\s*file not found"),
        "filesfly.cc" => rx!(r">\s*no such folder"),
        "gigapeta.com" => rx!(r">\s*folder not found"),
        "emload.com" => {
            rx!(r"file-remove-|is empty\.\.\.<|this could be due to the following reasons")
        }
        "jumploads.com" | "kshared.com" => rx!(
            r"this could be due to the following reasons|the file you are trying to download is no longer"
        ),
        "fileconvoy.com" => {
            rx!(r"file set you are looking for is no longer available|invalid retrieval request")
        }
        "files.fm" => rx!(
            r"deleted_wrapper|these files are deleted|expiry date of these files is over|this link does not contain any files"
        ),
        "4share.vn" => rx!(r"file suspended:|ErrorWeb: Not found folder"),
        "4shared.com" => rx!(
            r"this folder was deleted|this folder is no longer available|file link that you requested is not valid"
        ),
        "meocloud.pt" => rx!(r"error type404|no_link_available"),
        _ => return Ok(()),
    };
    if offline.is_match(body) {
        return Err(Error::NotFound);
    }
    if rx!(
        r"only for premium|sufficient funds|need owner's permission|list_private_upload_msg|content you have requested is private"
    ).is_match(body) {
        return Err(Error::AccountRequired);
    }
    if rx!(
        r"empty-dir|emptyFolderPlaceholder|ist_no_files_message|>\s*Empty folder|Pasta Vazia|\(0 (Dateien|Files)\)|Contains files\s*:\s*0|haven&#96;t uploaded any file"
    ).is_match(body) {
        return Err(Error::Empty);
    }
    if rx!(r#"name=['"](?:upl_passw|passwd)['"]"#).is_match(body) {
        return Err(Error::PasswordRequired);
    }
    Ok(())
}
fn unlock(
    w: &mut Web<'_>,
    p: &Page,
    field_name: &str,
    marker: &str,
    password: &str,
    dir: &str,
) -> ResultOf<Page> {
    let forms = DocumentParser::new()
        .map_err(|_| Error::Protocol)?
        .forms(&p.body)
        .map_err(|_| Error::Protocol)?;
    let mut target = p.url.clone();
    let mut body = url::form_urlencoded::Serializer::new(String::new());
    if let Some(form) = forms.iter().find(|f| {
        f.html.contains(marker)
            || f.html.contains(field_name)
            || field_name == "ppfPassword" && f.html.contains("theForm")
    }) {
        if let Some(action) = form.action.as_deref().filter(|s| !s.is_empty()) {
            target = join(&p.url, action)?;
            if target.origin() != p.url.origin() {
                return Err(Error::Restricted);
            }
        }
        for part in form_data(&form.fields, None) {
            if let FormPart::Variable { key, value } = part
                && key != field_name
                && key != "dirId"
            {
                body.append_pair(&key, value.as_deref().unwrap_or_default());
            }
        }
    }
    if field_name == "ppfPassword" {
        body.append_pair("dirId", dir);
    }
    body.append_pair(field_name, password);
    let result = w.page(Method::Post(body.finish()), &target)?;
    if matches!(result.status, 401 | 403) || result.body.contains(marker) {
        return Err(Error::PasswordRequired);
    }
    checked(result)
}
fn title(raw: &str) -> String {
    decode(raw.trim())
}
fn bytes(raw: &str) -> Option<u64> {
    size(raw, None)
}
impl Folder<'_> {
    pub(super) fn html(&mut self, w: &mut Web<'_>) -> ResultOf {
        let mut target = self.url.clone();
        match self.site {
            "gigapeta.com" => w.seed_domain(self.site, "lang", "en"),
            "filesfly.cc" => w.seed_domain(self.site, "lang", "english"),
            "4shared.com" => w.seed_domain(self.site, "4langcookie", "en"),
            "files.fm" => {
                target = url(&format!(
                    "https://files.fm/u/{}?view=gallery&items_only=true&index=0&count=10000",
                    leaf(&self.url)
                ))?;
            }
            _ => {}
        }
        let mut p = get(w, &target)?;
        errors(self.site, &p.body)?;
        let protection = match self.site {
            "gigapeta.com" => Some(("dirpass", "dirpass")),
            "4shared.com" => Some(("ppfPassword", "jsCheckAndStoreFolderPassword")),
            "idrive.com" => Some(("password", "share_pass_form")),
            _ => None,
        };
        if let Some((key, marker)) = protection
            && p.body.contains(marker)
        {
            if self.site == "gigapeta.com" {
                self.package = first(rx!(r#"id="content"><h1>([^<]+)"#), &p.body).map(title);
            }
            p = unlock(
                w,
                &p,
                key,
                marker,
                self.password()?,
                self.url.path().split('/').nth(2).unwrap_or_default(),
            )?;
            errors(self.site, &p.body)?;
        }
        match self.site {
            "files.fm" => self.files_fm(&p),
            "easyupload.io" => self.easy(&p),
            "emload.com" | "jumploads.com" | "kshared.com" => self.cards(&p),
            "file-upload.net" | "fileconvoy.com" => self.gallery(&p),
            "4share.vn" => self.vietnam(&p),
            "meocloud.pt" => self.meo(&p),
            "filesmonster.com" | "gigapeta.com" => self.offsets(w, p),
            "filesfly.cc" => self.fly(w, &p),
            "fireload.com" => self.fire(w, &p),
            "4shared.com" => self.shared(w),
            "idrive.com" => self.idrive(w, &p),
            _ => Err(Error::Unsupported),
        }
    }
    fn easy(&mut self, p: &Page) -> ResultOf {
        let b = &p.body;
        let ids: Vec<_> = rx!(r#"data-url=["']([a-z0-9]+)"#)
            .captures_iter(b)
            .collect();
        if ids.is_empty() {
            let name = first(rx!(r"<h4[^>]*>([^<]+)"), b);
            let n = first(rx!(r#"Size:\s*(\d+(?:\.\d+)?\s*\w+)"#), b).and_then(bytes);
            if name.is_none() && n.is_none() && !b.contains("class=\"upload\"") {
                return Err(Error::NotFound);
            }
            self.add(file(selected(p.url.clone(), "1"), name, n));
        }
        let names: Vec<_> = rx!(r#"class="col s\d+ left-align valign-wrapper"><p>([^<]+)"#)
            .captures_iter(b)
            .collect();
        let mut sizes: Vec<_> = rx!(r#"class="col s3 left-align valign-wrapper"><p>([^<]+)"#)
            .captures_iter(b)
            .collect();
        if sizes.is_empty() {
            sizes = rx!(r#"class="turbo"[^>]*>\(([^<]+)\)"#)
                .captures_iter(b)
                .collect();
        }
        for (i, c) in ids.iter().take(self.options.max_items).enumerate() {
            let name = (names.len() == ids.len()).then(|| &names[i][1]);
            let n = (sizes.len() == ids.len())
                .then(|| bytes(&sizes[i][1]))
                .flatten();
            self.add(file(
                selected(join(&p.url, &format!("/{}", &c[1]))?, "1"),
                name,
                n,
            ));
        }
        Ok(())
    }
    fn cards(&mut self, p: &Page) -> ResultOf {
        let b = &p.body;
        self.package = first(rx!(r"<h2>Folder\s*:([^<]+): \d+ Files"), b)
            .or_else(|| first(rx!(r#"<h2 class="name[^"]*"[^>]*>([^<]+)"#), b))
            .map(title)
            .or_else(|| {
                url_name(leaf(&p.url)).map(|s| {
                    if self.site == "kshared.com" {
                        s.replace('-', " ")
                    } else {
                        s
                    }
                })
            });
        for row in rx!(r#"<a\b[^>]*href\s*=\s*["']([^"']+)["'][^>]*>(.*?)</a>"#).captures_iter(b) {
            let Some(u) = parse_http_url(&row[1], Some(&p.url)) else {
                continue;
            };
            if u.host_str().and_then(routes::family) != Some(self.site) {
                continue;
            }
            let name = first(rx!(r#"file-name-[a-z0-9]+"[^>]*>([^<]+)"#), &row[2]);
            let n = first(
                rx!(r#"file-name-[a-z0-9]+"[^>]*>[^<]+</h2>\s*<h2[^>]*>([^<]+)"#),
                &row[2],
            )
            .and_then(bytes);
            if u.path().starts_with("/folder/") && self.site == "jumploads.com" {
                let label = name.map_or_else(|| leaf(&u).to_owned(), title);
                self.child(u, &label);
            } else if rx!(r"^/(?:v2/)?file/.+").is_match(u.path()) {
                self.add(file(u, name, n));
            }
            if self.full() {
                return Ok(());
            }
        }
        if self.site == "emload.com" {
            for c in rx!(r#"(https?://[^/"'\s]+/(?:v2/)?file/[^"'<\s]+)"#).captures_iter(b) {
                let u = url(&c[1])?;
                if u.host_str().and_then(routes::family) == Some(self.site) {
                    self.add(Entry::new(u));
                }
            }
        }
        if self.items.is_empty()
            && self.site == "kshared.com"
            && (!b.contains("folder-view") || b.contains("0 files"))
        {
            return Err(Error::NotFound);
        }
        Ok(())
    }
    fn gallery(&mut self, p: &Page) -> ResultOf {
        if self.site == "file-upload.net" {
            self.package = first(rx!(r"<title>File-Upload\.net - Ordner ([^<]+)"), &p.body)
                .map(title)
                .or_else(|| p.url.path().split('/').nth(1).map(|v| v.replace('-', " ")));
            for u in extract_href_urls(&p.body, &p.url) {
                if u.host_str().is_some_and(|h| on_domain(h, self.site))
                    && rx!(r"^/(?:member/)?download-\d+/.+\.html$").is_match(u.path())
                {
                    self.add(Entry::new(u));
                }
            }
        } else {
            for row in rx!(
                r#"(/gf\.php\?id=[^/"'<> ]+)["'](?:[^>]*>([^<]+)</a></td>\s*<td>([^<]+)</td>)?"#
            )
            .captures_iter(&p.body)
            {
                self.add(file(
                    join(&p.url, &row[1])?,
                    row.get(2).map(|v| v.as_str()),
                    row.get(3).and_then(|v| bytes(v.as_str())),
                ));
            }
        }
        Ok(())
    }
    fn files_fm(&mut self, p: &Page) -> ResultOf {
        self.package = first(rx!(r"<title>([^<]+)"), &p.body)
            .map(|s| title(&rx!(r" \| files\.fm\.?$").replace_all(s, "")))
            .or_else(|| Some(p.url.path().to_owned()));
        for row in rx!(r"files\.fm/u/([a-z0-9]+)").captures_iter(&p.body) {
            if &row[1] != leaf(&self.url) {
                self.child(join(&p.url, &format!("/u/{}", &row[1]))?, &row[1]);
            }
        }
        if let Some(raw) = first(rx!(r"var\s+objFilesData\s*=\s*(\{.*?\});"), &p.body) {
            let data = json(raw)?;
            for item in data.as_object().ok_or(Error::Protocol)?.values() {
                let mut u = join(&p.url, "/down.php")?;
                let name = title(required(item, "display_name")?);
                u.query_pairs_mut()
                    .append_pair("i", required(item, "hash")?)
                    .append_pair("n", &name);
                self.add(file(u, Some(&name), number(&item["size"])));
                if self.full() {
                    break;
                }
            }
        } else if p.url.path().starts_with("/down.php") || p.url.path().starts_with("/f/") {
            self.add(Entry::new(p.url.clone()));
        }
        Ok(())
    }
    fn vietnam(&mut self, p: &Page) -> ResultOf {
        if p.body.contains("Error: Not valid ID") && !p.body.contains("up.4share.vn/f/") {
            return Err(Error::NotFound);
        }
        self.package = Some(
            first(
                rx!(r#"(?:<h1[^>]*>\s*Folder:\s*|<b>\s*Thư mục:\s*|<h2 class=""[^>]*>)([^<]+)"#),
                &p.body,
            )
            .map_or_else(|| leaf(&self.url).to_owned(), title),
        );
        for row in rx!(r"(/d/[a-f0-9]{16})").captures_iter(&p.body) {
            if !row[1].contains(leaf(&self.url)) {
                self.add(Entry::new(join(&p.url, &row[1])?).with_subdir(self.package.clone()));
            }
        }
        let rows = rx!(
            r#"(?:>([^<]+)</td>\s*<td><a href=["'](?:https?://[^/]+)?)?(/f/[a-f0-9]{16}(?:/[^<>"']+)?)(?:["']>\s*<[^>]*></i>([^<]+)</a>)?"#
        );
        for row in rows.captures_iter(&p.body) {
            self.add(
                file(
                    join(&p.url, &row[2])?,
                    row.get(3).map(|m| m.as_str()),
                    row.get(1).and_then(|m| bytes(m.as_str())),
                )
                .with_subdir(self.package.clone()),
            );
        }
        Ok(())
    }
    fn meo(&mut self, p: &Page) -> ResultOf {
        let root = self.url.path().trim_end_matches('/').to_owned();
        let path = root.splitn(4, '/').nth(3).ok_or(Error::InvalidUrl)?;
        self.package = Some(
            percent_encoding::percent_decode_str(path)
                .decode_utf8_lossy()
                .into_owned(),
        );
        let mut sizes = rx!(r#"class="file_size">([^<]+)"#).captures_iter(&p.body);
        for c in rx!(r#"data-url-download="(https?://[^"]+)"#).captures_iter(&p.body) {
            self.add(
                file(url(&c[1])?, None, sizes.next().and_then(|s| bytes(&s[1])))
                    .with_subdir(self.package.clone()),
            );
        }
        if self.items.is_empty()
            && let Some(raw) = first(
                rx!(r#"(https?://[^/"]+/dl/download/[^"]+\?download=true)"#),
                &p.body,
            )
        {
            self.add(Entry::new(url(raw)?));
            return Ok(());
        }
        for u in extract_href_urls(&p.body, &p.url) {
            if site_host(&u) == Some(self.site)
                && u.query().is_none()
                && u.path().starts_with(&format!("{root}/"))
                && !matches!(leaf(&u), "prev" | "next" | "0")
            {
                let name = url_name(leaf(&u)).ok_or(Error::Protocol)?;
                self.child(u, &name);
            }
        }
        Ok(())
    }
}
