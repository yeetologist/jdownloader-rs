use super::{
    Error, File, HeaderMap, HeaderValue, Method, Url, Value, Web, checked, first, header, join,
    json, param, rx,
};
use percent_encoding::percent_decode_str;

const BUILD: &str = "cloudweb-11674-72-8-0.202012151755";
impl File {
    pub(super) fn drive(&mut self, s: &mut Web<'_>) -> Result<(), Error> {
        if self.id.starts_with("https://") {
            let page = checked(s.page(Method::Get, &self.source)?)?;
            let link = super::links::parse(&page.url)
                .filter(|l| l.host == self.host && l.url.host_str() == Some(self.host))
                .ok_or(Error::Missing)?;
            self.source = link.url;
            self.id = link.id;
        }
        let item = self
            .id
            .strip_prefix("onedrive.live.com://")
            .ok_or(Error::Invalid)?;
        let cid = item
            .split_once('!')
            .ok_or(Error::Invalid)?
            .0
            .to_ascii_lowercase();
        let mut api = join(
            &self.source,
            &format!("https://api.onedrive.com/v1.0/drives/{cid}/items/{item}"),
        )?;
        if let Some(key) = param(&self.source, "authkey") {
            api.query_pairs_mut().append_pair("authkey", &key);
        }
        api.query_pairs_mut()
            .append_pair("select", "id,@content.downloadUrl,name,size");
        let mut headers = HeaderMap::new();
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://onedrive.live.com"),
        );
        headers.insert(
            header::REFERER,
            HeaderValue::from_static("https://onedrive.live.com/"),
        );
        let data = json(&checked(s.page_with_headers(
            Method::Get,
            &api,
            &headers,
        )?)?)?;
        if let Some(e) = data.get("error") {
            return Err(match e["code"].as_str() {
                Some("itemNotFound") => Error::Missing,
                Some("accessDenied" | "unauthenticated") => Error::AccountRequired,
                _ => Error::Request,
            });
        }
        if data["id"]
            .as_str()
            .is_some_and(|id| !id.eq_ignore_ascii_case(item))
        {
            return Err(Error::Invalid);
        }
        if data.get("folder").is_some() {
            return Err(Error::Unsupported);
        }
        let media = data["@content.downloadUrl"]
            .as_str()
            .or_else(|| data["@microsoft.graph.downloadUrl"].as_str())
            .ok_or(Error::Private)?;
        self.media = Url::parse(media).map_err(|_| Error::Invalid)?;
        self.validate(&self.media)?;
        let name = data["name"].as_str().or(Some(item)).map(str::to_owned);
        self.metadata(name.as_deref(), data["size"].as_u64());
        Ok(())
    }

    pub(super) fn mail(&mut self, s: &mut Web<'_>, download: bool) -> Result<(), Error> {
        let path = self
            .source
            .path()
            .trim_end_matches('/')
            .strip_prefix("/public/")
            .ok_or(Error::Invalid)?;
        let weblink = percent_decode_str(path)
            .decode_utf8()
            .map_err(|_| Error::Invalid)?
            .into_owned();
        let mut api = join(&self.source, "/api/v2/folder")?;
        api.query_pairs_mut()
            .append_pair("weblink", &weblink)
            .append_pair("sort", r#"{"type":"name","order":"asc"}"#)
            .append_pair("offset", "0")
            .append_pair("limit", "500")
            .append_pair("api", "2")
            .append_pair("build", BUILD);
        let data = json(&checked(s.page(Method::Get, &api)?)?)?;
        match data["status"].as_u64() {
            Some(400 | 404) => return Err(Error::Missing),
            Some(401 | 403) => return Err(Error::Private),
            Some(200) | None => {}
            _ => return Err(Error::Request),
        }
        let body = &data["body"];
        let file = if let Some(list) = body["list"].as_array() {
            list.iter()
                .find(|v| v["weblink"].as_str() == Some(&weblink))
                .ok_or(Error::Unsupported)?
        } else {
            body
        };
        if file["type"] == "folder" || file["kind"] == "folder" {
            return Err(Error::Unsupported);
        }
        self.metadata(file["name"].as_str(), file["size"].as_u64());
        if !download {
            return Ok(());
        }
        let page = checked(s.page(Method::Get, &self.source)?)?;
        let page_id = first(rx!(r#""(?:x-page-id|pageId)"\s*:\s*"([^"]+)""#), &page.body)
            .ok_or(Error::Invalid)?;
        let mut dispatcher = join(&self.source, "/api/v2/dispatcher")?;
        dispatcher
            .query_pairs_mut()
            .append_pair("api", "2")
            .append_pair("build", BUILD)
            .append_pair("x-page-id", page_id)
            .append_pair("email", "anonym")
            .append_pair("x-email", "anonym");
        let token_page = s.page(
            Method::Post(dispatcher.query().ok_or(Error::Invalid)?.to_owned()),
            &join(&self.source, "/api/v2/tokens/download")?,
        )?;
        let token = if token_page.status == 403 {
            None
        } else {
            let data = json(&checked(token_page)?)?;
            data.pointer("/body/token")
                .or_else(|| data.get("token"))
                .and_then(Value::as_str)
                .map(str::to_owned)
        };
        let servers = json(&checked(s.page(Method::Get, &dispatcher)?)?)?;
        let base = servers
            .pointer("/body/weblink_get/0/url")
            .and_then(Value::as_str)
            .ok_or(Error::Unavailable(300))?;
        self.media = Url::parse(&format!(
            "{}/{}",
            base.trim_end_matches('/'),
            self.source
                .path()
                .trim_end_matches('/')
                .trim_start_matches("/public/")
        ))
        .map_err(|_| Error::Invalid)?;
        if let Some(key) = token.filter(|v| !v.is_empty()) {
            self.media.query_pairs_mut().append_pair("key", &key);
        }
        Ok(())
    }
}
