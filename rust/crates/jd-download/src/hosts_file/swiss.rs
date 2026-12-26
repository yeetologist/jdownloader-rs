use super::{
    Api, Error, File, HeaderMap, HeaderValue, Link, Method, Session, Url, Value,
    api::{field, json},
    first, header, join, rx,
    web::checked,
};
use chrono::{DateTime, NaiveDateTime, Utc};

fn expired(raw: &str) -> bool {
    DateTime::parse_from_rfc3339(raw)
        .map(|t| t.timestamp())
        .or_else(|_| {
            NaiveDateTime::parse_from_str(raw, "%Y-%m-%d %H:%M:%S").map(|t| t.and_utc().timestamp())
        })
        .is_ok_and(|t| t < Utc::now().timestamp())
}

fn identifier<'a>(d: &'a Value, key: &str) -> Result<&'a str, Error> {
    field(d, key)
        .ok()
        .filter(|s| rx!(r"^[a-z0-9-]+$").is_match(s))
        .ok_or(Error::Invalid)
}

impl File {
    pub(super) fn swiss(
        &mut self,
        s: &mut Session<'_, impl Api>,
        link: &Link,
        download: bool,
    ) -> Result<(), Error> {
        let base = Url::parse("https://www.swisstransfer.com/").map_err(|_| Error::Invalid)?;
        let id = &link.id;
        if link.url.path().starts_with("/dl/") {
            let p = checked(s.page(Method::Get, &join(&base, &format!("/dl/{id}"))?)?)?;
            let page = json(
                first(rx!(r#"data-page="app"[^>]*>(.*?)</script>"#), &p.body).unwrap_or(&p.body),
            )?;
            if page["component"]
                .as_str()
                .is_some_and(|c| c.starts_with("errors/"))
            {
                return Err(Error::Missing);
            }
            let transfer = &page["props"]["transfer"];
            if transfer.is_null() {
                return Err(Error::Password);
            }
            if transfer["expires_at"]
                .as_i64()
                .is_some_and(|t| t > 0 && t < Utc::now().timestamp())
            {
                return Err(Error::Missing);
            }
            let files = transfer["files"].as_array().ok_or(Error::Invalid)?;
            if files.is_empty() {
                return Err(Error::Missing);
            }
            let [file] = files.as_slice() else {
                return Err(Error::Unsupported);
            };
            let fid = identifier(file, "id")?;
            self.id = format!(
                "{}/container/{}/file/{fid}",
                self.id,
                identifier(transfer, "id")?
            );
            self.metadata(file["path"].as_str(), file["size"].as_u64());
            if download {
                let api = join(&base, &format!("/api/1/links/{id}/files/{fid}"))?;
                let mut h = HeaderMap::new();
                h.insert(header::ACCEPT, HeaderValue::from_static("application/json"));
                s.set_last_url(None);
                let result = s.page_with_headers(Method::Get, &api, &h)?;
                if result
                    .body
                    .to_ascii_lowercase()
                    .contains("download number exceeded")
                {
                    return Err(Error::Missing);
                }
                let response = json(&checked(result)?.body)?;
                if response["result"] != "success" {
                    return Err(Error::Unavailable(300));
                }
                self.media = join(&base, field(&response["data"], "url")?)?;
            }
        } else {
            let p = checked(s.page(Method::Get, &join(&base, &format!("/api/links/{id}"))?)?)?;
            self.legacy(&json(&p.body)?["data"], id)?;
        }
        Ok(())
    }

    fn legacy(&mut self, data: &Value, id: &str) -> Result<(), Error> {
        match data["type"].as_str() {
            Some("need_password" | "wrong_password") => return Err(Error::Password),
            Some("expired") => return Err(Error::Missing),
            _ => (),
        }
        if !data["deletedDate"].is_null()
            || data["downloadCounterCredit"]
                .as_i64()
                .is_some_and(|c| c <= 0)
            || data["expiredDate"].as_str().is_some_and(expired)
        {
            return Err(Error::Missing);
        }
        let container = &data["container"];
        let cid = identifier(data, "containerUUID")?;
        let files = container["files"].as_array().ok_or(Error::Invalid)?;
        let host = field(data, "downloadHost")?;
        if !rx!(r"^[a-z0-9.-]+$").is_match(host) {
            return Err(Error::Invalid);
        }
        let mut media = format!("https://{host}/api/download/{id}");
        match files.as_slice() {
            [] => return Err(Error::Missing),
            [file] => {
                let fid = identifier(file, "UUID")?;
                self.id = format!("{}/container/{cid}/file/{fid}", self.id);
                media.push('/');
                media.push_str(fid);
                self.metadata(
                    Some(field(file, "fileName")?),
                    file["fileSizeInBytes"]
                        .as_u64()
                        .or_else(|| file["receivedSizeInBytes"].as_u64()),
                );
            }
            _ => {
                self.zip = true;
                self.metadata(
                    Some(&format!("swisstransfer_{cid}.zip")),
                    container["sizeUploaded"].as_u64(),
                );
            }
        }
        self.media = Url::parse(&media).map_err(|_| Error::Invalid)?;
        Ok(())
    }
}
