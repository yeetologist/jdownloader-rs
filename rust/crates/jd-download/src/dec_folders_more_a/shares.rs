use super::{
    Entry, Error, Folder, HashSet, HeaderMap, HeaderValue, Method, Page, ResultOf, Value, Web,
    checked, field, file, first, get, header, id, join, json, leaf, list, number, on_domain, post,
    required, rx, url,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::json;
use std::collections::VecDeque;

fn header_value(raw: &str) -> ResultOf<HeaderValue> {
    HeaderValue::from_str(raw).map_err(|_| Error::Protocol)
}
fn graph(w: &mut Web<'_>, op: &str, query: &str, variables: &Value) -> ResultOf<Value> {
    let mut endpoint = url("https://www.luscious.net/graphql/nobatch/")?;
    endpoint
        .query_pairs_mut()
        .append_pair("operationName", op)
        .append_pair("query", query)
        .append_pair("variables", &variables.to_string());
    json(&get(w, &endpoint)?.body)
}
fn original(item: &Value) -> Option<&str> {
    field(item, "url_to_video")
        .or_else(|| field(item, "url_to_original"))
        .or_else(|| {
            let thumb = item["thumbnails"]
                .as_array()?
                .iter()
                .max_by_key(|v| (v["size"] == "xMax", number(&v["height"])))?;
            field(thumb, "url")
        })
}
impl Folder<'_> {
    pub(super) fn album(&mut self, w: &mut Web<'_>) -> ResultOf {
        let p = get(w, &self.url)?;
        if p.url.path().contains("accounts/login") {
            return Err(Error::AccountRequired);
        }
        let (slug, key) = leaf(&p.url).rsplit_once('_').ok_or(Error::NotFound)?;
        self.package = Some(slug.replace('-', " "));
        let mut path = first(rx!(r#"["'](/download/r/\d+/\d+/?)["']"#), &p.body).map(str::to_owned);
        if path.is_none() {
            let data = graph(
                w,
                "AlbumListRelated",
                "query AlbumListRelated($id:ID!){album{list_related(id:$id){items_created_by_this_user{download_url}}}}",
                &json!({"id":key}),
            )?;
            path = field(
                &data["data"]["album"]["list_related"]["items_created_by_this_user"][0],
                "download_url",
            )
            .and_then(|s| first(rx!(r"/download/r/(\d+)"), s))
            .map(|user| format!("/download/r/{user}/{key}/"));
        }
        let base = url("https://www.luscious.net")?;
        if let Some(path) = path {
            let endpoint = join(&base, &path)?;
            w.check()?;
            let response = w
                .api
                .get(
                    &endpoint,
                    &crate::crawl::referer_headers(&p.url),
                    w.cookies().header_for(&endpoint),
                )
                .map_err(|_| Error::Network)?;
            if let Some(next) =
                crate::hostweb::redirect(response.status(), response.headers(), &endpoint)
            {
                let u = url(next?.as_str())?;
                let name = self
                    .package
                    .as_ref()
                    .filter(|_| u.host_str().is_some_and(|h| on_domain(h, "9cloud.us")))
                    .map(|s| format!("{s}.zip"));
                self.add(file(u, name.as_deref(), None));
            }
        }
        let mut ids = HashSet::new();
        for page in 1..=self.options.max_pages {
            if self.full() {
                break;
            }
            let variables = json!({"input":{"filters":[{"name":"album_id","value":key}],"display":"rating_all_time","items_per_page":50,"page":page}});
            let data = graph(
                w,
                "PictureListInsideAlbum",
                "query PictureListInsideAlbum($input:PictureListInput!){picture{list(input:$input){info{has_next_page} items{id url_to_video url_to_original thumbnails{size height url}}}}}",
                &variables,
            )?;
            let listing = &data["data"]["picture"]["list"];
            let before = ids.len();
            for item in list(&listing["items"])? {
                if !ids.insert(id(&item["id"])?) {
                    continue;
                }
                let u = join(&base, original(item).ok_or(Error::Protocol)?)?;
                self.add(Entry::new(u));
                if self.full() {
                    break;
                }
            }
            if before == ids.len() || listing["info"]["has_next_page"] != true {
                break;
            }
        }
        Ok(())
    }
    pub(super) fn smash(&mut self, w: &mut Web<'_>) -> ResultOf {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::ACCEPT,
            HeaderValue::from_static("application/json, text/plain, */*"),
        );
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        let origin = header_value(&self.url.origin().ascii_serialization())?;
        headers.insert(header::ORIGIN, origin.clone());
        headers.insert(header::REFERER, origin);
        let account = url("https://iam.eu-central-1.fromsmash.co/account")?;
        let token = json(
            &checked(w.page_with_headers(Method::Post("{}".to_owned()), &account, &headers)?)?.body,
        )?;
        let bearer = required(&token["account"]["token"], "token")?;
        headers.insert(
            header::AUTHORIZATION,
            header_value(&format!("Bearer {bearer}"))?,
        );
        let target = url(&format!(
            "https://link.fromsmash.co/target/{}%2F{}?version=10-2019",
            self.url.host_str().ok_or(Error::InvalidUrl)?,
            leaf(&self.url)
        ))?;
        let data = json(&checked(w.page_with_headers(Method::Get, &target, &headers)?)?.body)?;
        let key = field(&data["target"], "target")
            .unwrap_or_else(|| leaf(&self.url))
            .to_owned();
        let region = url(required(&data["target"], "url")?)?;
        let preview = join(&region, &format!("/transfer/{key}/preview?version=07-2020"))?;
        let mut p = w.page_with_headers(Method::Get, &preview, &headers)?;
        let mut password = None;
        if p.status == 403 {
            password = Some(self.password()?.to_owned());
            headers.insert(
                "smash-authorization",
                header_value(&STANDARD.encode(self.password()?))?,
            );
            p = w.page_with_headers(Method::Get, &preview, &headers)?;
            if p.status == 403 {
                return Err(Error::PasswordRequired);
            }
        }
        let data = json(&checked(p)?.body)?;
        let transfer = &data["transfer"];
        if !required(transfer, "status")?.eq_ignore_ascii_case("Uploaded") {
            return Err(Error::NotFound);
        }
        self.package = Some(field(transfer, "title").unwrap_or(&key).to_owned());
        let endpoint = join(
            &region,
            &format!("/transfer/{key}/files/preview?version=07-2020&limit=9"),
        )?;
        let mut next = endpoint.clone();
        let mut seen = HashSet::new();
        for _ in 0..self.options.max_pages {
            let data = json(&checked(w.page_with_headers(Method::Get, &next, &headers)?)?.body)?;
            for item in list(&data["files"])? {
                let path = required(item, "name")?;
                let (dir, name) = path
                    .rsplit_once('/')
                    .map_or((None, path), |(d, n)| (Some(d.to_owned()), n));
                self.add(
                    file(
                        url(required(item, "download")?)?,
                        Some(name),
                        number(&item["size"]),
                    )
                    .with_subdir(dir)
                    .with_password(password.clone()),
                );
                if self.full() {
                    return Ok(());
                }
            }
            let Some(cursor) = field(&data, "next") else {
                break;
            };
            if !seen.insert(cursor.to_owned()) {
                break;
            }
            next = endpoint.clone();
            next.query_pairs_mut().append_pair("start", cursor);
        }
        Ok(())
    }
    fn idrive_file(&mut self, base: &reqwest::Url, item: &Value, path: &str) {
        let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
        let mut u = base.clone();
        u.set_path("/evs/downloadFile");
        u.query_pairs_mut()
            .append_pair("version", "0")
            .append_pair("p", path);
        let entry = file(u, field(item, "name").or(Some(name)), number(&item["size"]))
            .with_subdir(Some(dir.to_owned()))
            .with_password(self.options.password.clone());
        self.package.get_or_insert_with(|| dir.to_owned());
        self.add(entry);
    }
    pub(super) fn idrive(&mut self, w: &mut Web<'_>, p: &Page) -> ResultOf {
        let pre = json(
            first(rx!(r"var\s*share_Response\s*=\s*(\{.*?\});"), &p.body).ok_or(Error::Protocol)?,
        )?;
        let endpoint = join(&p.url, "/idrive/home/shareProperties")?;
        let data = json(&post(w, &endpoint, &[("shareid", required(&pre, "shareid")?)])?.body)?;
        let endpoint = url(&format!(
            "https://{}/evs/browseFolder",
            required(&data, "serverAddress")?
        ))?;
        if !endpoint
            .host_str()
            .is_some_and(|h| on_domain(h, "idrive.com"))
            || endpoint.port().is_some()
        {
            return Err(Error::Restricted);
        }
        let mut queue = VecDeque::new();
        for item in list(&data["contents"])? {
            let path = required(item, "resourcePath")?;
            if number(&item["resourceType"]) == Some(0) {
                queue.push_back(path.to_owned());
            } else {
                self.idrive_file(&endpoint, item, path);
            }
            if self.full() {
                return Ok(());
            }
        }
        if queue.is_empty() {
            return Ok(());
        }
        if let Some(raw) = first(rx!(r#"var\s*evsTokenUrl\s*=\s*["']([^"']+)"#), &p.body) {
            get(w, &join(&p.url, raw)?)?;
        }
        if let Some(sub) = first(rx!(r"/idrive/sh/sh/[^/]+/(.+)"), self.url.path()) {
            let root = queue.pop_front().ok_or(Error::Protocol)?;
            queue.clear();
            let sub = percent_encoding::percent_decode_str(sub).decode_utf8_lossy();
            queue.push_back(format!(
                "{}/{}/",
                root.trim_end_matches('/'),
                sub.trim_matches('/')
            ));
        }
        let mut seen = HashSet::new();
        for _ in 0..self.options.max_pages {
            let Some(path) = queue.pop_front() else { break };
            if !seen.insert(path.clone()) {
                continue;
            }
            let listing = json(
                &post(
                    w,
                    &endpoint,
                    &[("p", &path), ("json", "yes"), ("device_id", "")],
                )?
                .body,
            )?;
            if listing["message"] != "SUCCESS" {
                return Err(Error::Protocol);
            }
            let dir = required(&listing, "path")?.trim_end_matches('/');
            for item in list(&listing["contents"])? {
                let path = format!("{dir}/{}", required(item, "name")?);
                if item["is_dir"] == true {
                    queue.push_front(path);
                } else {
                    self.idrive_file(&endpoint, item, &path);
                }
                if self.full() {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
}
