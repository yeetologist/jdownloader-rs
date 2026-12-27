use super::{Error, HeaderMap, Url, Value, Visit, header, header_value, number, string, wait};

fn json(body: &str) -> Result<Value, Error> {
    serde_json::from_str(body).map_err(|_| Error::Protocol)
}
impl Visit<'_> {
    pub(super) fn uplodash(&mut self) -> Result<Option<Url>, Error> {
        let fid = &self.link.fid;
        let token_url = Url::parse(&format!("https://uplodash.com/token/{fid}"))
            .map_err(|_| Error::InvalidUrl)?;
        let (base, body) = self.page(token_url)?;
        let entry = json(&body)?;
        if !entry["message"].is_null() {
            return Err(Error::NotFound);
        }
        let mut url = base
            .join(&format!("/d/{}", self.link.fid))
            .map_err(|_| Error::Protocol)?;
        url.query_pairs_mut()
            .append_pair("token", string(&entry["token"])?);
        let mut headers = HeaderMap::new();
        headers.insert(
            header::REFERER,
            header_value("https://smartfeecalculator.com/")?,
        );
        let (_, body) = self.request(url, None, headers)?;
        let entry = json(&body)?;
        string(&entry["name"])?.clone_into(&mut self.info.name);
        self.info.size = number(&entry["size"]);
        if !self.download {
            return Ok(None);
        }
        let token = string(&entry["directToken"])?;
        self.target(&format!("https://dl1.uplodash.com/download/{token}"))
    }

    pub(super) fn oboom(&mut self) -> Result<Option<Url>, Error> {
        let url = Url::parse("https://oboom.io/api/2.0/apiGetFileInfo/")
            .map_err(|_| Error::InvalidUrl)?;
        let headers = HeaderMap::new();
        let (_, body) = self.request(url, Some(format!("id={}", self.link.fid)), headers)?;
        let entry = json(&body).map_err(|_| wait(60))?;
        if let Some(e) = entry["error"].as_str() {
            return Err(match e.to_ascii_lowercase().as_str() {
                "filenotfound" => Error::NotFound,
                "usernotfound" => Error::AccountRequired,
                _ => wait(60),
            });
        }
        string(&entry["fileName"])?.clone_into(&mut self.info.name);
        self.info.size = number(&entry["fileSize"]);
        self.blocked(Error::AccountRequired)
    }

    pub(super) fn frame(&mut self) -> Result<Option<Url>, Error> {
        let url = Url::parse(&format!(
            "https://api.frame.io/v2/review_links/{}/items/shared",
            self.link.fid
        ))
        .map_err(|_| Error::InvalidUrl)?;
        let (_, body) = self.page(url)?;
        let data = json(&body)?;
        let asset = &data[0]["asset"];
        if asset.is_null() {
            return Err(Error::NotFound);
        }
        let name = string(&asset["name"])?;
        for q in [
            "original",
            "h264_2160",
            "h264_1080_best",
            "h264_720",
            "h264_540",
            "h264_360",
        ] {
            let status = &asset["transcode_statuses"][q];
            if q != "original" && status["encode_status"] != "success" {
                continue;
            }
            let Ok(src) = string(&asset[q]) else { continue };
            self.info.size = number(if q == "original" {
                &asset["filesize"]
            } else {
                &status["filesize"]
            });
            self.info.name = name.rsplit_once('.').map_or_else(
                || name.to_owned(),
                |(stem, ext)| format!("{stem}_{q}.{ext}"),
            );
            self.info.id = format!("app.frame.io://{}/{q}", self.link.fid);
            return self.target(src);
        }
        Err(Error::NotFound)
    }
}
