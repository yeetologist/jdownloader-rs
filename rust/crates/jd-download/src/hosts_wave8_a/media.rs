use super::{Error, Url, Visit, decode, first, is_file, pages::og, rx};

fn named(title: &str, src: &str, default: &str) -> String {
    let ext = first(rx!(r"(\.[a-z0-9]{2,5})(?:[?#].*)?$"), src).unwrap_or(default);
    let name = title.trim();
    if name.ends_with(ext) {
        name.to_owned()
    } else {
        format!("{name}{ext}")
    }
}
impl Visit<'_> {
    pub(super) fn image(
        &mut self,
        h: &str,
        id: &str,
        original: &Url,
    ) -> Result<Option<Url>, Error> {
        let (title, src) = match self.link.site {
            "tookapic.com" => {
                let title = first(rx!(r"<title>([^<]+?)(?: - Tookapic)?</title>"), h).unwrap_or(id);
                self.info.name = format!("{}.jpg", title.trim());
                if !self.download {
                    return Ok(None);
                }
                return self.target(
                    first(rx!(r#"zoom-in["']\s+data-src=["'][^|<>]+\|([^"'<>]+)"#), h)
                        .ok_or(Error::Protocol)?,
                );
            }
            "palcomix.com" => {
                let gallery = original
                    .path_segments()
                    .and_then(|mut p| p.next())
                    .ok_or(Error::Protocol)?;
                let path = match first(rx!(r#"<img\s+src=["']\.\.(/images/page[0-9]+[^"'<>]*)"#), h)
                {
                    Some(s) => s.to_owned(),
                    None => format!(
                        "/images/page{:02}.jpg",
                        id.parse::<u64>().map_err(|_| Error::Protocol)?
                    ),
                };
                (
                    format!("{gallery} - image{id}"),
                    format!("https://palcomix.com/{gallery}{path}"),
                )
            }
            _ => {
                if !rx!(r"[?&]id=[0-9]+").is_match(self.link.url.as_str()) {
                    return Err(Error::NotFound);
                }
                let title = first(rx!(r"<title>Xbooru - ([^<]+) \| [0-9]+</title>"), h)
                    .map_or_else(|| id.to_owned(), |t| format!("{id}_{t}"));
                let src = first(rx!(r#"["'](https?://[^"'<>]+)["']\s+id=["']image["']"#), h)
                    .or_else(|| {
                        first(
                            rx!(r#"["'](https?://img\.xbooru\.com//images/[0-9]+/[^"'<>]+)"#),
                            h,
                        )
                    })
                    .ok_or(Error::Protocol)?;
                (title, src.to_owned())
            }
        };
        self.info.name = named(&title, &src, ".jpg");
        self.target(&src)
    }
    pub(super) fn video(
        &mut self,
        h: &str,
        id: &str,
        original: &Url,
    ) -> Result<Option<Url>, Error> {
        match self.link.site {
            "badjojo.com" => {
                if h.contains("images/unavailablevideo.jpg") || !is_file(self.link.url.as_str()) {
                    return Err(Error::NotFound);
                }
                let title = first(rx!(r"<title>(.*?)\s*- badjojo\.com</title>"), h)
                    .or_else(|| first(rx!(r"<h1>(.*?)</h1>"), h))
                    .ok_or(Error::Protocol)?;
                self.info.name = format!("{}.flv", title.trim());
                let src = first(
                    rx!(r#"addVariable\(["']content_video["'],\s*["'](files/[^"']+)"#),
                    h,
                )
                .or_else(|| {
                    first(
                        rx!(r#"["'](files/videos/videos[A-Z0-9]+/[a-z0-9]+\.flv)["']"#),
                        h,
                    )
                })
                .ok_or(Error::Protocol)?;
                self.target(&format!("https://media.badjojo.com/{src}"))
            }
            "tmz.com" => {
                let title = og(h)
                    .or_else(|| {
                        first(
                            rx!(r#"class=["']main-title video-title["'][^>]*>([^<]+)"#),
                            h,
                        )
                    })
                    .unwrap_or(id);
                self.info.name = format!("{}.mp4", title.trim());
                let source = first(rx!(r#"name=["']VideoURL["']\s+content=["']([^"']+)"#), h)
                    .map(str::to_owned)
                    .or_else(|| {
                        serde_json::from_str::<String>(first(
                            rx!(r#""contentUrl"\s*:\s*("(?:\\.|[^"\\])*")"#),
                            h,
                        )?)
                        .ok()
                    });
                match source.as_deref().filter(|s| !s.is_empty()) {
                    Some(src) => self.target(src),
                    None if self.download => Err(Error::NotFound),
                    None => Ok(None),
                }
            }
            "xxxaporn.com" => self.xxxaporn(h, id, original),
            "tubous.com" => {
                let title = first(rx!(r"<title>([^<]+)- Free Tubous Video</title>"), h)
                    .or_else(|| first(rx!(r"^/(?:videos|embed)/(.+)"), original.path()))
                    .unwrap_or(id);
                let src = first(rx!(r#"<video\s+src=["']([^"']+)"#), h);
                self.info.name = named(title, src.unwrap_or_default(), ".mp4");
                src.map_or(Ok(None), |s| self.target(s))
            }
            "sigmatv.com" => {
                if self.download && rx!(r#"class=["']player restricted["']"#).is_match(h) {
                    return Err(Error::Restricted);
                }
                let src = first(
                    rx!(r#"<source\s+type=["']video/(?:mp4|flash)["']\s+src=["']([^"']+)"#),
                    h,
                )
                .or_else(|| {
                    first(
                        rx!(r#"(https?://[^/]+/media[0-9]*/[^"'<>]+\.(?:mp4|flv))["']"#),
                        h,
                    )
                });
                self.info.name = match first(rx!(r#"class=["']title_episodiu["']>([^<]+)"#), h) {
                    Some(t) => named(t, src.unwrap_or_default(), ".mp4"),
                    None => format!(
                        "{}.mp4",
                        original
                            .path()
                            .trim_start_matches("/shows/")
                            .replace('/', "_")
                    ),
                };
                src.map_or(Ok(None), |s| self.target(s))
            }
            _ => Err(Error::InvalidUrl),
        }
    }
    fn xxxaporn(&mut self, h: &str, id: &str, original: &Url) -> Result<Option<Url>, Error> {
        if h.contains("Invalid video key!") || h.contains("No htmlCode read") {
            return Err(Error::NotFound);
        }
        let (title, src) = if original.path().starts_with("/video/") {
            (
                first(rx!(r"xxxaporn\.com/video/[0-9]+/([a-z0-9-]+)</share>"), h).unwrap_or(id),
                first(rx!(r"<src>([^<]+)</src>"), h),
            )
        } else {
            let title = first(
                rx!(r"<title>Viewing Media - (.*?):: Free Amateur Sex, Amateur Porn"),
                h,
            )
            .or_else(|| first(rx!(r#"class=["']video-info["']>\s*<h1>(.*?)</h1>"#), h))
            .ok_or(Error::Protocol)?;
            let src = first(rx!(r#"'flashvars',\s*'file=([^']+)'"#), h).or_else(|| {
                first(
                    rx!(r#"<source\s+src=["']([^"']+)["']\s+type=["']video/"#),
                    h,
                )
            });
            (title, src)
        };
        self.info.name = format!("{}.mp4", title.trim());
        self.target(src.ok_or(Error::Protocol)?)
    }
    pub(super) fn sapo(&mut self, h: &str, original: &Url) -> Result<Option<Url>, Error> {
        if self.link.url.path().contains("/errorpage.html")
            || decode(h).contains("Está a tentar aceder a um vídeo privado.")
        {
            return Err(Error::NotFound);
        }
        let title = first(rx!(r#"class=["']tit["']>([^<]+)"#), h)
            .or_else(|| og(h))
            .map(decode);
        let rss = self.page(
            Url::parse(&format!("{original}/rss2?hide_comments=true"))
                .map_err(|_| Error::Protocol)?,
        )?;
        let src = match first(rx!(r"<sapo:videoFile>([^<]+)</sapo:videoFile>"), &rss) {
            Some(s) => s.to_owned(),
            None => sapo_playback(h, &rss, &self.link.fid)?,
        };
        let title = title
            .as_deref()
            .or_else(|| first(rx!(r"<item>.*?<title>(.*?)</title>"), &rss))
            .ok_or(Error::Protocol)?;
        self.info.name = format!("{}.mp4", title.trim_end_matches(" - SAPO Vídeos").trim());
        self.target(&src)
    }
}

fn sapo_playback(h: &str, rss: &str, id: &str) -> Result<String, Error> {
    use md5::{Digest, Md5};
    let play=first(rx!(r#"["'](https?://rd[0-9]+\.videos\.sapo\.(?:pt|cv|ao|mz|tl)/[a-z0-9]+/mov/[0-9]+)["']"#),h)
    .or_else(||first(rx!(r#"videoVerifyMrec\(["'](https?://[^"'<>]+)"#),h))
    .or_else(||first(rx!(r#"<media:content url=["'](https?://rd[0-9]+\.videos\.sapo\.(?:pt|cv|ao|mz|tl)/[a-z0-9]+/)pic"#),rss))
    .ok_or(Error::NotFound)?;
    let time = first(rx!(r"<lastBuildDate>(.*?)</lastBuildDate>"), rss)
        .and_then(|s| chrono::DateTime::parse_from_rfc2822(s.trim()).ok())
        .ok_or(Error::NotFound)?
        .timestamp();
    let prefix = std::env::var("JD_SAPO_PLAYBACK_PREFIX")
        .ok()
        .filter(|s| !s.is_empty())
        .ok_or(Error::Unsupported)?;
    let digest = Md5::digest(format!("{prefix}{id}{time}"));
    let digest = u128::from_be_bytes(digest.into());
    let mov = if play.contains("/mov/") { "" } else { "mov/1" };
    Ok(format!(
        "{play}{mov}?player=INTERNO&time={time}&token={digest:032x}"
    ))
}
