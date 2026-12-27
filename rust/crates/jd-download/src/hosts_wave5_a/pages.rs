use super::{
    Duration, Error, HeaderMap, HeaderValue, Url, Visit,
    api::{encode, unescape},
    decode, first, header, is_file, rx, size, wait,
};

impl Visit<'_> {
    fn landing(&mut self) -> Result<String, Error> {
        let id = &self.link.fid;
        let url = match self.link.site {
            "opensubtitles.org" => {
                let root = self.join("/")?;
                self.page(root.clone())?;
                let mut h = HeaderMap::new();
                h.insert(
                    header::SET_COOKIE,
                    HeaderValue::from_static("weblang=en; Domain=opensubtitles.org; Path=/"),
                );
                self.cookies.absorb(&root, &h);
                self.join(
                    self.link
                        .original
                        .path()
                        .get(3..)
                        .ok_or(Error::InvalidUrl)?,
                )?
            }
            "emuparadise.me" if !self.link.key.contains("/file/") => self.join(&format!(
                "https://www.emuparadise.me/roms/roms.php?gid={id}"
            ))?,
            _ => self.link.url.clone(),
        };
        let (url, s) = self.page(url)?;
        match self.link.site {
            "tf1.fr" if !is_file(url.as_str()) => return Err(Error::NotFound),
            "filehippo.com" if url.path() == "/" => return Err(Error::NotFound),
            "opensubtitles.org" if !url.path().contains(&self.link.fid) => {
                return Err(Error::NotFound);
            }
            _ => {}
        }
        self.link.url = url;
        Ok(s)
    }
    pub(super) fn html(&mut self) -> Result<Option<Url>, Error> {
        let s = self.landing()?;
        self.metadata(&s)?;
        if !self.download {
            return Ok(None);
        }
        let source = match self.link.site {
            "bestfile.io" | "zippyshare.day" => return self.best(&s),
            "edisk.cz" | "vexfile.com" => return Err(Error::CaptchaRequired),
            "n-tv.de" => {
                let src = first(rx!(r#"(?:progressive|"web-prog")\s*:\s*"([^"]+)""#), &s)
                    .ok_or(Error::Unsupported)?;
                let src = unescape(src);
                return self.target(src.split("?filter=").next().ok_or(Error::Protocol)?);
            }
            "dropnshare.me" => first(
                rx!(r#"href="(https?://[^"]+)"[^>]*>\s*DOWNLOAD\s*</a>"#),
                &s,
            ),
            "gxplayer.xyz" => return Err(Error::Unsupported),
            "tf1.fr" => return self.tf1(&s),
            "emuparadise.me" => return self.emu(&s),
            "old-games.com" => return self.old(),
            "opensubtitles.org" => {
                return self.target(&format!(
                    "https://dl.opensubtitles.org/en/download/sub/{}",
                    self.link.fid
                ));
            }
            "filehippo.com" => return self.hippo(s),
            "recu.me" => return self.recu(&s),
            _ => return Err(Error::InvalidUrl),
        };
        self.target(source.ok_or(Error::Protocol)?)
    }
    fn metadata(&mut self, s: &str) -> Result<(), Error> {
        let id = &self.link.fid;
        let (name, bytes) = match self.link.site {
            "bestfile.io" | "zippyshare.day" => (
                first(rx!(r#"class="filebox-title mb-1">([^<]+)"#), s),
                first(rx!(r"File size\s*:?\s*</strong>([^<]+)"), s),
            ),
            "edisk.cz" => {
                let c = rx!(r"<h1>([^<]+) \(([0-9][^<]+)\)</h1>")
                    .captures(s)
                    .ok_or(Error::Protocol)?;
                (c.get(1).map(|m| m.as_str()), c.get(2).map(|m| m.as_str()))
            }
            "dropnshare.me" => (
                first(rx!(r"Dateiname\s*<br\s*/?>\s*<strong[^>]*>([^<]+)"), s)
                    .or_else(|| first(rx!(r#"/free/([^/"]+)"#), s)),
                first(rx!(r"Dateigröße:?\s*<br\s*/?>\s*([0-9]+)"), s),
            ),
            "vexfile.com" => (
                first(rx!(r#"class="card-dt"[^>]*>\s*<h4>([^<]+)"#), s)
                    .or_else(|| first(rx!(r"title:\s*'([^']+)"), s)),
                first(rx!(r#"class="file-size"[^>]*>\s*<[^>]*>\s*</i>([^<]+)"#), s),
            ),
            "old-games.com" => {
                let title = first(rx!(r"<title>([^<]+)</title>"), s).ok_or(Error::Protocol)?;
                let n = first(rx!(r"([0-9.]+ ?[KMG]B)"), s);
                let title = title.split(" (Download,").next().unwrap_or(title);
                self.info.name = format!(
                    "{id}_{}",
                    title.replace(&format!(", {}", n.unwrap_or_default()), "")
                );
                (None, n)
            }
            "opensubtitles.org" => {
                let name = first(
                    rx!(r#"/[a-z]{2}/download/sub/\d+"><span itemprop="name">([^<]+)"#),
                    s,
                );
                self.info.name = name.map_or_else(
                    || format!("{id}.zip"),
                    |n| format!("{id}_{}.zip", decode(n.trim()).replace('"', "'")),
                );
                (None, first(rx!(r"(\d+)\s*Bytes"), s))
            }
            "filehippo.com" => {
                let name = first(rx!(r"Filename\s*</dt>\s*<dd[^>]*>([^<]+)"), s).unwrap_or(id);
                let version =
                    first(rx!(r#"data-qa="program-version"[^>]*>([^<]+)"#), s).unwrap_or_default();
                format!("{name} {version}")
                    .trim()
                    .clone_into(&mut self.info.name);
                let bytes = first(rx!(r"\(([0-9,]+ bytes)\)"), s).or_else(|| {
                    first(
                        rx!(r#"Download This Version\s+<span class="normal">\(([^<]+)\)"#),
                        s,
                    )
                });
                self.info.size = bytes.and_then(|b| size(&b.replace(',', ""), None));
                return Ok(());
            }
            "emuparadise.me" => {
                self.rom_info(s);
                return Ok(());
            }
            _ => return self.video(s),
        };
        if let Some(n) = name {
            n.trim().clone_into(&mut self.info.name);
        }
        self.info.size = bytes.and_then(|b| size(b, None));
        Ok(())
    }
    fn rom_info(&mut self, s: &str) {
        let slug = self
            .link
            .original
            .path()
            .split('/')
            .nth(2)
            .unwrap_or(&self.link.fid);
        let name = first(rx!(r">\s*Download\s*([^<]+)</a><font"), s)
            .or_else(|| first(rx!(r"Download:\s*<a[^>]*>([^<]+)"), s))
            .unwrap_or(slug)
            .trim();
        self.info.name = if name.to_lowercase().ends_with(".zip") {
            name.to_owned()
        } else {
            format!("{name}.zip")
        };
        let bytes = first(rx!(r"(?:Size:\s*|\()([0-9.]+\s*[KMG])B?"), s);
        self.info.size = bytes.and_then(|b| size(&format!("{b}B"), None));
    }
    fn video(&mut self, s: &str) -> Result<(), Error> {
        let id = &self.link.fid;
        self.info.name = match self.link.site {
            "gxplayer.xyz" => first(rx!(r"<title>([^<]+)</title>"), s)
                .map_or_else(|| format!("{id}.mp4"), str::to_owned),
            "tf1.fr" => {
                let title = first(rx!(r#"name="name" content="([^"]+)"#), s)
                    .or_else(|| first(rx!(r"'premium:([^']+)'"), s))
                    .or_else(|| first(rx!(r#"property="og:title" content="([^"]+)"#), s))
                    .or_else(|| first(rx!(r"<title[^>]*>\s*([^<]+)</title>"), s))
                    .ok_or(Error::NotFound)?;
                format!(
                    "{}.mp4",
                    title
                        .trim()
                        .trim_end_matches("| TF1")
                        .trim()
                        .trim_end_matches(" -")
                )
            }
            "recu.me" => {
                let performer = first(rx!(r#"class="performer"[^<]*href="/performer/([^"/]+)"#), s)
                    .or_else(|| first(rx!(r#"href="/performer/([^/"]+)/similar""#), s))
                    .or_else(|| first(rx!(r"^/([\w-]+)/video/"), self.link.original.path()));
                let date = first(rx!(r"show (?:recorded at|on) (\d{4}-\d{2}-\d{2})"), s);
                match (performer, date) {
                    (Some(p), Some(d)) => format!("{d}_{p}_{id}.mp4"),
                    (Some(p), _) => format!("{p}_{id}.mp4"),
                    _ => format!("{id}.mp4"),
                }
            }
            "n-tv.de" => {
                if s.contains("sec-mediathek_sendungen_tvnow")
                    && !rx!(r"progressive|web-prog|videoM3u8|web-hls").is_match(s)
                {
                    return Err(Error::NotFound);
                }
                let date = first(rx!(r#"publishedDateAsUnixTimeStamp:\s*"(\d+)""#), s)
                    .and_then(|n| chrono::DateTime::from_timestamp(n.parse().ok()?, 0))
                    .map(|d| {
                        d.with_timezone(&chrono::Local)
                            .format("%Y-%m-%d")
                            .to_string()
                    })
                    .or_else(|| {
                        first(rx!(r#""publishedAt"\s*:\s*"(\d{4}-\d{2}-\d{2})"#), s)
                            .map(str::to_owned)
                    })
                    .map(|d| format!("{d}_"))
                    .unwrap_or_default();
                first(rx!(r#"headline"?\s*:\s*"((?:\\.|[^"\\])+)"#), s).map_or_else(
                    || format!("{id}.mp4"),
                    |t| format!("{date}_n-tv_{}.mp4", unescape(t).trim()),
                )
            }
            _ => return Err(Error::InvalidUrl),
        };
        Ok(())
    }
    fn old(&mut self) -> Result<Option<Url>, Error> {
        let (url, s) = self.page(self.join(&format!("/getfree/{}", self.link.fid))?)?;
        self.link.url = url;
        let src = first(rx!(r#""(https?://[a-z0-9-]+\.old-games\.com/[^"]+)""#), &s)
            .or_else(|| first(rx!(r#""(https?://[^"]+)">DOWNLOAD"#), &s))
            .ok_or(Error::Protocol)?;
        let target = self.target(src)?;
        if let Some(n) = first(rx!(r"var count = (\d+);"), &s) {
            let seconds = n.parse::<u64>().map_err(|_| Error::Protocol)?;
            if seconds > 120 {
                return Err(wait(seconds));
            }
            for _ in 0..seconds {
                if self.cancel.is_cancelled() {
                    return Err(Error::Cancelled);
                }
                self.api.pause(Duration::from_secs(1));
            }
        }
        Ok(target)
    }
    fn emu(&mut self, s: &str) -> Result<Option<Url>, Error> {
        if let Some(src) = first(rx!(r#">\s*Download:?\s*<a href="(/[^"]+)""#), s) {
            return self.target(src);
        }
        let next;
        let html = if !self.link.url.path().contains("-download")
            && s.contains(&format!("{}-download\"", self.link.fid))
        {
            let (url, data) = self.page(self.join(&format!("{}-download", self.link.url))?)?;
            self.link.url = url;
            next = data;
            &next
        } else {
            s
        };
        self.target(
            first(rx!(r#""(/roms/get-download\.php[^"]+)""#), html).ok_or(Error::Restricted)?,
        )
    }
    fn hippo(&mut self, mut s: String) -> Result<Option<Url>, Error> {
        if let Some(path) = first(
            rx!(r#"href="([^"]+/download/?)"[^>]*data-meta="download-(?:free|latest)-version""#),
            &s,
        ) {
            (self.link.url, s) = self.page(self.join(path)?)?;
        }
        if let Some(path) = first(
            rx!(r"(/download_[\w-]+/post_download/\?dt=internalDownload)"),
            &s,
        ) {
            (self.link.url, s) = self.page(self.join(path)?)?;
        }
        if let Some(token) = first(
            rx!(r#"data-dw-type="internalDownload"\s+data-dw-token="([^"]+)""#),
            &s,
        ) {
            return self.target(&format!(
                "/download-launch/?token={}",
                encode(&decode(token))
            ));
        }
        match first(rx!(r#"data-dw-type="([^"]+)""#), &s) {
            Some("buyDownload") => Err(Error::Restricted),
            Some(_) => Err(Error::Unsupported),
            None => Err(Error::NotFound),
        }
    }
}
