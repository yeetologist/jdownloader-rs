use super::{Error, Url, Visit, decode, first, rx, size, url_name};

impl Visit<'_> {
    pub(super) fn locate(&mut self) -> Result<Option<Url>, Error> {
        let site = self.link.site;
        match site {
            "playviddecrypted.com" | "jianguoyundecrypted.com" => return Err(Error::Unsupported),
            "pornlib.com" | "av-th.xyz" | "loadx.ws" => return self.player(),
            "onf.ca" | "nfb.ca" => return self.film(),
            "mais.uol.com.br" => return self.mais(),
            "sendvid.com" => {
                self.read(&format!(
                    "https://sendvid.com/api/v1/videos/{}/status.json",
                    self.link.fid
                ))?;
            }
            "megawrzuta.pl" => self.cookies.set_domain(site, "popupConsent1", "true"),
            _ => {}
        }
        let (url, page) = self.page(self.link.url.clone())?;
        self.link.url = url;
        match site {
            "dzen.ru" => self.dzen(page),
            "playvids.com" | "pornflip.com" => self.flip(&page),
            "pdfdrive.com" => self.pdf(&page),
            "mods.to" => self.mods(&page),
            "tokyomotion.net" | "osakamotion.net" | "sendvid.com" => self.sources(&page),
            "muchohentai.com" => self.archive(&page),
            "megawrzuta.pl" => self.mega(&page),
            "pimpandhost.com" | "listal.com" => self.image(&page),
            "jianguoyun.com" => self.share(&page),
            "5sing.kugou.com" => self.song(&page),
            _ => Err(Error::InvalidUrl),
        }
    }
    fn sources(&mut self, p: &str) -> Result<Option<Url>, Error> {
        if rx!(r"This video is not available on this platform").is_match(p) {
            return Err(Error::NotFound);
        }
        let send = self.link.site == "sendvid.com";
        let title = first(rx!(r#"shareTitle\s*:\s*["']([^"']+)"#), p)
            .or_else(|| {
                first(
                    rx!(r#"(?:name|property)=["']twitter:title["'][^>]*content=["']([^"']+)"#),
                    p,
                )
            })
            .or_else(|| {
                first(
                    rx!(r#"(?:name|property)=["']og:title["'][^>]*content=["']([^"']+)"#),
                    p,
                )
            });
        let slug = first(rx!(r"^/video/[0-9]+/([^/]+)$"), self.link.url.path())
            .map(|s| s.replace('-', " "));
        self.video_name(title.or(slug.as_deref()));
        if rx!(r"This is a private video").is_match(p) {
            return self.blocked(Error::AccountRequired);
        }
        let mut selected = None;
        let mut adaptive = false;
        for tag in rx!(r"<source\b[^>]*>").find_iter(p) {
            let Some(src) = first(rx!(r#"\bsrc=["']([^"']+)"#), tag.as_str()) else {
                continue;
            };
            if rx!(r"\.(m3u8|mpd)|mpegurl|dash\+xml").is_match(tag.as_str()) {
                adaptive = true;
                continue;
            }
            if !send && !rx!(r"video/(mp4|flv)").is_match(tag.as_str()) {
                continue;
            }
            selected = Some(src);
            if send || src.contains("/hd/") {
                break;
            }
        }
        match selected {
            Some(src) => self.target(src),
            None if adaptive => self.blocked(Error::Unsupported),
            None => self.blocked(Error::Protocol),
        }
    }
    fn flip(&mut self, p: &str) -> Result<Option<Url>, Error> {
        if rx!(r"Video not found|This video has been removed|play-error|error-sorry|remove-video")
            .is_match(p)
        {
            return Err(Error::NotFound);
        }
        if p.contains("secimgkey") {
            return Err(Error::CaptchaRequired);
        }
        let title = first(rx!(r#""name"\s*:\s*"([^"]+)"#), p)
            .or_else(|| first(rx!(r#"itemprop="name" content="([^"]+)"#), p))
            .or_else(|| first(rx!(r#"id="mediaPlayerTitleLink"[^>]*>([^<]+)"#), p))
            .unwrap_or(&self.link.fid);
        let vars = decode(first(rx!(r#"flashvars="([^"]+)""#), p).unwrap_or(p));
        let qualities = rx!(
            r#"(?:data-src([0-9]+)|([0-9]+)p\]?)=\s*["']?(https?://[^"'&<>\s]+(?:&sec[^"'&<>\s]+)*)"#
        );
        let best = qualities
            .captures_iter(&vars)
            .filter_map(|c| {
                let q = c
                    .get(1)
                    .or_else(|| c.get(2))?
                    .as_str()
                    .parse::<u32>()
                    .ok()?;
                matches!(q, 2160 | 1080 | 720 | 480 | 360).then_some((q, c.get(3)?.as_str()))
            })
            .max_by_key(|(n, _)| (*n != 720, *n));
        let Some((q, src)) = best else {
            self.info.name = format!("{title}.mp4");
            return self.blocked(if rx!(r"m3u8|hds_manifest|data-hls-src").is_match(p) {
                Error::Unsupported
            } else {
                Error::Protocol
            });
        };
        self.info.id = format!("{}//{}/{q}p", self.link.site, self.link.fid);
        self.info.name = format!("{}_{q}p.mp4", title.trim());
        if q == 720 {
            return self.blocked(Error::AccountRequired);
        }
        self.target(src)
    }
    fn image(&mut self, p: &str) -> Result<Option<Url>, Error> {
        if rx!(r"Image not found").is_match(p) {
            return Err(Error::NotFound);
        }
        self.info.name = format!("{}.jpg", self.link.fid);
        if rx!(r"is protected with password").is_match(p) {
            return self.blocked(Error::Restricted);
        }
        let listal = self.link.site == "listal.com";
        let src = if listal {
            first(rx!(r#"<center>\s*<img\s+src=['"]([^'"]+)"#), p)
        } else {
            first(rx!(r#"data-src=['"]([^'"]+)"#), p).or_else(|| {
                first(
                    rx!(r#"<img[^>]*class=['"]normal['"][^>]*src=['"]([^'"]+)"#),
                    p,
                )
            })
        };
        let Some(src) = src else {
            return self.blocked(Error::Protocol);
        };
        let target = self.target(src)?;
        let leaf = target.as_ref().and_then(|u| u.path_segments()?.next_back());
        if listal {
            if let Some(name) = leaf.and_then(url_name) {
                self.info.name = name;
            }
        } else {
            self.info.size =
                first(rx!(r"&gt;Size:\s*([^&]+)&"), p).and_then(|s| size(s, Some(true)));
            if let Some(name) = first(rx!(r#"data-filename=['"]([^'"]+)"#), p) {
                let ext = leaf
                    .and_then(|l| l.rsplit_once('.'))
                    .map_or("jpg", |(_, x)| x);
                let stem = first(rx!(r"^(.+)\.(?:png|jpe?g|webp|gif|bmp)$"), name).unwrap_or(name);
                self.info.name = format!("{stem}.{ext}");
            }
        }
        Ok(target)
    }
}
