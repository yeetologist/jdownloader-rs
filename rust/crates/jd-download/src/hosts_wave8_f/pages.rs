use super::{Error, HeaderMap, Url, Visit, first, header, parse_json, rx, size, string, wait};
pub(super) fn errors(s: &str) -> Result<(), Error> {
    let missing = [
        rx!(r"^Invalid page|This video has been removed|Sorry, we couldn't find|blankpage\.jpg"),
        rx!(r"No such file|No such user exist|File not found|DMCA notice|/images/error\."),
        rx!(
            r"Ten plik nie jest publicznie dostępny|Ten plik został usunięty|Użytkownik nie posiada takiego pliku|<title>404 error"
        ),
        rx!(
            r"很抱歉，文件不存在|该文件提取码不存在|视听类文件暂时不支持分享|/resource\?r=404|<title>115网盘\|网盘"
        ),
        rx!(r"<title>共享资料</title>|5秒钟后跳转到首页|近期共享资料正在配合有关部门|无法查看！"),
    ];
    if missing.iter().any(|re| re.is_match(s)) {
        return Err(Error::NotFound);
    }
    let account = rx!(
        r"To watch this video please|premium only|account required|/img/kokomade\.jpg|exceeded your image viewing limits|no_auth|wymaga opłacenia kosztów transferu"
    );
    if account.is_match(s) {
        return Err(Error::AccountRequired);
    }
    if rx!(
        r"g-recaptcha|captcha\.png|Przez roboty internetowe|captcha required|h-captcha|cf-turnstile"
    )
    .is_match(s)
    {
        return Err(Error::CaptchaRequired);
    }
    let restricted = rx!(
        r"disabled for public access|private file|CONTENT NOT AVAILABLE|not available in your location|access denied"
    );
    if restricted.is_match(s) {
        return Err(Error::Restricted);
    }
    if let Some(c) =
        rx!(r"have to wait\s*(?:<b>)?(\d+)(?:</b>)?\s*(hour|minute|second)").captures(s)
    {
        let n = c[1].parse::<u64>().map_err(|_| Error::Protocol)?;
        return Err(wait(n.saturating_mul(match c[2].to_lowercase().as_str() {
            "hour" => 3600,
            "minute" => 60,
            _ => 1,
        })));
    }
    let limited = rx!(
        r"download-limit|Wykorzystałeś limit|temporarily banned for excessive pageloads|Ten plik jest chwilowo niedos"
    );
    if limited.is_match(s) {
        return Err(wait(300));
    }
    Ok(())
}
impl Visit<'_> {
    pub(super) fn resolve(&mut self) -> Result<Option<Url>, Error> {
        match self.link.site {
            "shahid.mbc.net" => Err(Error::Unsupported),
            "flimmit.com" | "uloz.to" => Err(Error::AccountRequired),
            "put.io" => self.put(),
            "viz.com" => self.viz(),
            "veoh.com" => self.veoh(),
            "icerbox.com" => self.icer(),
            "freedisc.pl" => self.disc(),
            "hulkshare.com" => self.hulk(),
            "e-hentai.org" => self.image(),
            "digitalcomicmuseum.com" | "u.115.com" | "ishare.iask.sina.com.cn" => self.registered(),
            "file2btc.com" => self.btc(),
            _ => self.video(),
        }
    }
    fn registered(&mut self) -> Result<Option<Url>, Error> {
        let url = if self.link.site == "digitalcomicmuseum.com" {
            self.join(&format!(
                "https://digitalcomicmuseum.com/index.php?dlid={}",
                self.link.fid
            ))?
        } else {
            self.link.url.clone()
        };
        let (resolved, s) = self.page(url)?;
        if resolved.path() == "/lb/" {
            return Err(Error::NotFound);
        }
        errors(&s)?;
        let (name, bytes) = match self.link.site {
            "digitalcomicmuseum.com" => {
                let name = first(rx!(r#"<a href=['"]index\.php\?dlid=\d+['"]>([^<]+)"#), &s);
                let bytes = first(rx!(r"Filesize:</td>\s*<td[^>]*>([^<]+)"), &s);
                (name, bytes)
            }
            "u.115.com" => {
                let name = first(rx!(r"<title>([^<]+) · 互联我"), &s)
                    .or_else(|| first(rx!(r#"id="Download"></a><a id="Download([^"]+)"#), &s))
                    .or_else(|| first(rx!(r"file_name:\s*'([^']+)'"), &s));
                let bytes = first(rx!(r"(?:文件大小：|file_size:\s*')([^'<]+)"), &s);
                (name, bytes)
            }
            _ => {
                let hidden = rx!(
                    r#"(?:name="(?:hiddenfile_title|file_title|title)"[^>]*value|<h2 title)="([^"]+)""#
                );
                let name = first(rx!(r"<title>(.*?) - 免费高速下载 - 共享资料"), &s)
                    .or_else(|| first(hidden, &s))
                    .or_else(|| first(rx!(r#"<h1 class="f14"[^>]*>([^<]+)"#), &s));
                let bytes = first(rx!(r"0分<br>([^<]+)"), &s);
                (name, bytes)
            }
        };
        if let Some(n) = name {
            n.clone_into(&mut self.info.name);
        }
        self.info.size = bytes.and_then(|v| size(&v.replace(',', ""), None));
        if self.link.site == "u.115.com" && (name.is_none() || self.info.size.is_none()) {
            return Err(Error::Protocol);
        }
        if self.download {
            return Err(Error::AccountRequired);
        }
        Ok(None)
    }
    fn icer(&mut self) -> Result<Option<Url>, Error> {
        let (_, s) = self.page(self.join(&format!(
            "https://icerbox.com/api/v1/files?ids={}",
            self.link.fid
        ))?)?;
        let data = parse_json(&s)?;
        match data["status_code"].as_u64() {
            Some(404) => return Err(Error::NotFound),
            Some(422 | 429) => return Err(Error::CaptchaRequired),
            Some(401) => return Err(Error::AccountRequired),
            Some(200) | None => {}
            _ => return Err(Error::RateLimited(None)),
        }
        let file = data["data"]
            .as_array()
            .ok_or(Error::Protocol)?
            .iter()
            .find(|f| f["id"] == self.link.fid)
            .ok_or(Error::NotFound)?;
        if !string(&file["status"])?.eq_ignore_ascii_case("active") {
            return Err(Error::NotFound);
        }
        self.info.name = file["name"].as_str().unwrap_or(&self.link.fid).to_owned();
        self.info.size = file["size"].as_u64();
        if !self.download {
            return Ok(None);
        }
        if file["free_available"] != true {
            return Err(Error::AccountRequired);
        }
        if !file["password"].is_null() {
            return Err(Error::Restricted);
        }
        Err(Error::CaptchaRequired)
    }
    fn put(&mut self) -> Result<Option<Url>, Error> {
        if !self.link.url.path().starts_with("/zipstream/") {
            return Err(Error::AccountRequired);
        }
        if self.link.url.scheme() != "https" {
            return Err(Error::Restricted);
        }
        let (_, r) = self.request(self.link.url.clone(), None, HeaderMap::new())?;
        let h = r.headers();
        if h.get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.contains("html") || v.contains("json"))
        {
            return Err(Error::NotFound);
        }
        self.info.size = h
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok()?.parse().ok());
        self.info.name = h
            .get(header::CONTENT_DISPOSITION)
            .and_then(|v| first(rx!(r#"filename="?([^";]+)"#), v.to_str().ok()?))
            .map_or_else(|| format!("{}.zip", self.link.fid), str::to_owned);
        Ok(Some(self.link.url.clone()))
    }
}
