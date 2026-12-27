use super::{
    Duration, Error, HeaderMap, HeaderValue, Url, Visit, first, header, rx, site_host, size, wait,
};

pub(super) fn errors(site: &str, url: &Url, s: &str, download: bool) -> Result<(), Error> {
    let offline = match site {
        "hshop.erista.me" => rx!(r#"Failed loading Title|class=["']err-container"#).is_match(s),
        "hdpussy.xxx" => rx!(r"This page not found").is_match(s),
        "girlshare.ro" => s.contains("Acest fisier nu exista"),
        "filetransfer.io" => {
            rx!(r"Data package deleted|data package cannot be downloaded anymore").is_match(s)
        }
        "directupload.eu" => rx!(r"hochgeladen am\s+\|").is_match(s),
        "dosya.tc" => rx!(r"Dosya bulunamad[ıiý]").is_match(s) || url.path() == "/",
        "hostuje.net" => rx!(
            r"Podany plik (?:nie został odnaleziony|został skasowany)|404 Nie odnaleziono pliku"
        )
        .is_match(s),
        "cnet.com" => {
            rx!(r"Whoops! You broke the Internet|clicked on a borked link|File not found")
                .is_match(s)
        }
        _ => false,
    };
    if offline {
        return Err(Error::NotFound);
    }
    if site == "cehennempass.pw" {
        if let Some(date) = first(rx!(r#"const expires\s*=\s*new Date\("([^"]+)"#), s)
            .and_then(|d| chrono::DateTime::parse_from_rfc3339(d).ok())
        {
            let delta = date
                .signed_duration_since(chrono::Utc::now())
                .to_std()
                .ok()
                .filter(|d| !d.is_zero())
                .unwrap_or(Duration::from_secs(10));
            return Err(Error::RateLimited(Some(delta)));
        }
        if let Some(min) = first(rx!(r"İndirme yapmıyorsanız ([0-9]+) dakika"), s)
            .and_then(|v| v.parse::<u64>().ok())
        {
            return Err(wait(min.saturating_mul(60)));
        }
        if s.contains("Lütfen biraz bekleyin") {
            return Err(Error::RateLimited(None));
        }
    }
    if rx!(r"account required|premium (?:only|required)|only for premium|login required")
        .is_match(s)
        || site == "filetransfer.io" && rx!(r"^/(premium|pricelist)").is_match(url.path())
    {
        return Err(Error::AccountRequired);
    }
    if download
        && rx!(r#"g-recaptcha|h-captcha|captcha_required|data-sitekey|cf-turnstile"#).is_match(s)
    {
        return Err(Error::CaptchaRequired);
    }
    if rx!(r"geo-blocked|access denied").is_match(s) {
        return Err(Error::Restricted);
    }
    if rx!(r"too many requests|download limit reached").is_match(s) {
        return Err(Error::RateLimited(None));
    }
    if s.contains("Please choose a server to download") {
        return Err(Error::Unsupported);
    }
    Ok(())
}

impl Visit<'_> {
    pub(super) fn resolve(&mut self) -> Result<Option<Url>, Error> {
        let site = self.link.site;
        if site == "anyhentai.com" {
            self.info.name.push_str(".mp4");
            return Ok(Some(self.link.url.clone()));
        }
        let mut headers = HeaderMap::new();
        if matches!(site, "4tube.com" | "fux.com") {
            headers.insert(
                header::ACCEPT_LANGUAGE,
                HeaderValue::from_static("en-AU,en;q=0.8"),
            );
        }
        let (url, s) = self.request(self.link.url.clone(), None, headers)?;
        if matches!(site, "cnet.com" | "fux.com" | "4tube.com")
            && site_host(url.as_str()) != Some(site)
            || site == "filetransfer.io" && !url.as_str().contains(&self.link.fid)
        {
            return Err(Error::NotFound);
        }
        self.link.url = url;
        match site {
            "hotscope.tv" | "hdpussy.xxx" | "fux.com" | "4tube.com" | "eltrecetv.com.ar"
            | "hqwo.cc" => self.video(&s),
            "girlshare.ro" | "hostuje.net" | "fstore.biz" | "cehennempass.pw" | "cnet.com" => {
                self.interactive(&s)
            }
            _ => self.simple(&s),
        }
    }
    pub(super) fn metadata(&mut self, name: Option<&str>, bytes: Option<&str>) {
        if let Some(n) = name.filter(|n| !n.trim().is_empty()) {
            self.info.name = n.trim().into();
        }
        self.info.size = bytes.and_then(|s| size(s, Some(true))).or(self.info.size);
    }
    fn simple(&mut self, s: &str) -> Result<Option<Url>, Error> {
        let fid = &self.link.fid;
        match self.link.site {
            "hshop.erista.me" => self.hshop(s),
            "zzup.com" => {
                self.info.name.push_str(".jpg");
                match first(rx!(r#"["'](/[^/"']+/showimage/[^"']+)["']"#), s) {
                    Some(v) => self.target(v),
                    None => self.blocked(Error::Protocol),
                }
            }
            "filetransfer.io" => {
                let name = first(rx!(r"<title>([^<]+) - FileTransfer\.io</title>"), s)
                    .unwrap_or(fid)
                    .trim();
                self.info.name = if !name.contains('.') || name.ends_with('.') {
                    format!("{name}.zip")
                } else {
                    name.into()
                };
                self.info.size = first(rx!(r#"data-bytes=["']([0-9]+)"#), s)
                    .and_then(|v| v.parse().ok())
                    .or_else(|| {
                        first(rx!(r"Size:\s*<span[^>]*>([^<]+)"), s)
                            .and_then(|v| size(v, Some(true)))
                    });
                self.target(&format!(
                    "https://filetransfer.io/data-package/{fid}/download"
                ))
            }
            "directupload.eu" => {
                self.info.name = first(rx!(r"/([^/]+)\.htm$"), self.link.url.path())
                    .ok_or(Error::Protocol)?
                    .replace('_', ".");
                self.metadata(
                    first(rx!(r#"id=["']ImgFrame["'][^>]*alt=["']([^"']+)"#), s).or_else(|| {
                        first(
                            rx!(r#"property=["']og:description["']\s+content=["']([^"']+)"#),
                            s,
                        )
                    }),
                    first(rx!(r"Dateigröße:\s*([^|<]+)\|"), s),
                );
                self.target(&self.link.url.path().replacen("/file/", "/down/", 1))
            }
            "dosya.tc" => {
                let name = first(
                    rx!(r"Dosya Ad[ıi](?:/File Name)?(?:</b></td>\s*<td><b>|\s*:\s*<span>)([^<]+)"),
                    s,
                )
                .ok_or(Error::Protocol)?;
                let bytes = first(
                    rx!(r"Dosya Boyutu(?:/File Size)?(?:</b></td>\s*<td><b>|\s*:\s*<span>)([^<]+)"),
                    s,
                )
                .ok_or(Error::Protocol)?;
                self.metadata(Some(name), Some(bytes));
                if !self.download {
                    return Ok(None);
                }
                self.target(
                    first(rx!(r#"window\.open\(["']([^"']+)"#), s)
                        .or_else(|| first(rx!(r#"href=["']([^"']+)["']\s+id=["']download"#), s))
                        .ok_or(Error::Protocol)?,
                )
            }
            _ => Err(Error::InvalidUrl),
        }
    }
    fn hshop(&mut self, s: &str) -> Result<Option<Url>, Error> {
        let fid = &self.link.fid;
        let title = first(
            rx!(r#"class\s*=\s*["']title-name["']\s*>\s*<h2[^>]*>\s*([^<]+)"#),
            s,
        );
        let id = first(rx!(r"Title\s*ID\s*:\s*<span[^>]*>\s*([^<]+)"), s);
        self.info.name = format!(
            "{}.cia",
            [id, title]
                .into_iter()
                .flatten()
                .map(str::trim)
                .collect::<Vec<_>>()
                .join(" ")
        );
        if title.is_none() {
            self.info.name = format!("{fid}.cia");
        }
        self.info.size =
            first(rx!(r"Size\s*:\s*<span[^>]*>([^<]+)"), s).and_then(|v| size(v, Some(true)));
        let Some(src) = first(
            rx!(
                r#"href\s*=\s*["'](https?://download[0-9]+\.erista\.me/content/[0-9]+\?token=[a-f0-9]+)["']\s*>\s*Direct Download"#
            ),
            s,
        ) else {
            return self.blocked(Error::Protocol);
        };
        if !src.contains(&format!("/content/{fid}?")) {
            return Err(Error::Protocol);
        }
        self.target(src)
    }
}
