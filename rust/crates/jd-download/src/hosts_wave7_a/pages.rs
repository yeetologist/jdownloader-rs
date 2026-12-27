use super::{
    Error, HeaderMap, Response, Url, Visit, checked, decode, first, header, hostweb, is_file, rx,
    size, wait,
};
use crate::hostweb::text::url_name;

pub(super) fn errors(s: &str) -> Result<(), Error> {
    if rx!(
        r"error-title-oops\.png|The page you wanted to visit doesn't exist|target: 'motionbooks/"
    )
    .is_match(s)
        || rx!(r"class=.listh1|No Rom or Emulator found for uri|Download not available!")
            .is_match(s)
        || rx!(r"class=.messages error|Sorry, the share has been canceled").is_match(s)
        || rx!(r"文件已删除|此文件涉嫌有害信息不允许下载|找不到您需要的页面|该文件已不提供下载")
            .is_match(s)
    {
        return Err(Error::NotFound);
    }
    if rx!(r"Mature Content Filter|premium[ -]only|account required|login required|please log in to download").is_match(s)
    {
        return Err(Error::AccountRequired);
    }
    if rx!(r"g-recaptcha|h-captcha|cf-turnstile|captcha required").is_match(s) {
        return Err(Error::CaptchaRequired);
    }
    if let Some(n) = first(rx!(r"(?:wait|retry after)\s+(\d+)\s*(?:seconds?|s)\b"), s)
        .and_then(|n| n.parse().ok())
    {
        return Err(wait(n));
    }
    if rx!(r"access denied|not available in your country").is_match(s) {
        return Err(Error::Restricted);
    }
    Ok(())
}
pub(super) fn text(r: Response) -> Result<String, Error> {
    let s = hostweb::read_text(r)?;
    errors(&s)?;
    Ok(s)
}

pub(super) fn extension(name: &str, ext: &str) -> String {
    let name = name.trim();
    if name.to_ascii_lowercase().ends_with(&format!(".{ext}")) {
        name.to_owned()
    } else {
        format!("{name}.{ext}")
    }
}
impl Visit<'_> {
    pub(super) fn resolve(&mut self) -> Result<Option<Url>, Error> {
        let url = self.link.url.clone();
        match self.link.site {
            "megagames.com" => self.cookies.set_domain("megagames.com", "has_js", "1"),
            "icloud.com" => return Err(Error::NotFound),
            "modthesims.info" | "soundsnap.com" | "zophar.net" => return self.probe(url),
            "multcloud.com" if url.path().starts_with("/action/") => {
                self.share_query(&url);
                return Ok(Some(url));
            }
            "sta.sh" if matches!(self.link.fid.as_str(), "muro" | "writer" | "login") => {
                return Err(Error::NotFound);
            }
            "sta.sh" if url.path().starts_with("/zip/") => return self.probe(url),
            "games.reveur.de" if !rx!(r"/single/(\d+)/").is_match(url.path()) => {
                return Err(Error::NotFound);
            }
            "romsgames.net" => {
                self.page(self.join(&format!("https://www.romsgames.net/{}/", self.link.fid))?)?;
            }
            _ => {}
        }
        let (page, s) = self.page(url)?;
        match self.link.site {
            "sta.sh" => self.stash(&s),
            "thisav.com" | "hdsex.org" | "hdsex2.com" => self.video(&page, &s),
            "animeout.xyz" => {
                let next = first(
                    rx!(r#"(https?://ddl\.animeout\.(?:xyz|com)/public\.php[^"'< >]+)"#),
                    &s,
                )
                .ok_or(Error::Protocol)?;
                let (_, s) = self.page(self.join(next)?)?;
                let media =
                    first(rx!(r#"var url\s*=\s*["']([^"']+)"#), &s).ok_or(Error::Protocol)?;
                self.probe(self.join(media)?)
            }
            "uploads.ru" => {
                if !rx!(r#"id=["']viewing["']"#).is_match(&s) {
                    return Err(Error::NotFound);
                }
                let viewing = rx!(r#"id=["']viewing["']>\s*Просмотр\s*<a href=["']([^"']+)"#);
                let image =
                    rx!(r#"["'](https?://(?:(?:www\.)?uploads\.ru/i/|s\d+\.uploads\.ru/)[^"']+)"#);
                let src = first(viewing, &s)
                    .or_else(|| first(image, &s))
                    .ok_or(Error::Protocol)?;
                self.probe(self.join(src)?)
            }
            "vdisk.cn" => self.vdisk(&s),
            "multcloud.com" => self.share(),
            "doci.pl" => self.doci(&s),
            "games.reveur.de" if !is_file(page.as_str()) => Err(Error::NotFound),
            "games.reveur.de" => self.game(&s),
            "romsgames.net" => self.roms(&page, &s),
            "megagames.com" => self.mega(&page, &s),
            "gamemaps.com" => self.maps(&page, &s),
            _ => Err(Error::InvalidUrl),
        }
    }
    pub(super) fn probe(&mut self, url: Url) -> Result<Option<Url>, Error> {
        let (end, r) = self.request(url, None, HeaderMap::new())?;
        self.metadata(&end, r)
    }
    pub(super) fn metadata(&mut self, end: &Url, r: Response) -> Result<Option<Url>, Error> {
        let headers = r.headers();
        if headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|t| t.to_ascii_lowercase().contains("html"))
        {
            text(r)?;
            return Err(match self.link.site {
                "soundsnap.com" => Error::AccountRequired,
                "animeout.xyz" | "icloud.com" => wait(600),
                _ => Error::NotFound,
            });
        }
        self.info.size = headers
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok()?.parse().ok());
        let name = headers
            .get(header::CONTENT_DISPOSITION)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| {
                first(rx!(r#"filename\*=UTF-8''([^;]+)"#), s)
                    .or_else(|| first(rx!(r#"filename="?([^";]+)"#), s))
            })
            .and_then(url_name);
        if let Some(n) = name.or_else(|| {
            (self.info.name == self.link.fid)
                .then(|| url_name(end.path().rsplit('/').next()?))
                .flatten()
        }) {
            self.info.name =
                if self.info.site == "megagames.com" && rx!(r"\.(zip|mp4)d$").is_match(&n) {
                    n.trim_end_matches('d').to_owned()
                } else {
                    n
                };
        }
        if self.info.site == "soundsnap.com" && self.info.name == self.link.fid {
            self.info.name.push_str(".mp3");
        }
        checked(r)?;
        self.target(end.as_str())
    }
    fn vdisk(&mut self, s: &str) -> Result<Option<Url>, Error> {
        let name = first(rx!(r"文件名称:\s*<b>(.*?)</b>"), s)
            .or_else(|| first(rx!(r#"<meta content="([^"]+)" name="description""#), s))
            .or_else(|| first(rx!(r">文件名称</td>\s*<td>(.*?)</td>"), s))
            .or_else(|| first(rx!(r"<title>([^<]+) - 威盘网vdisk\.cn"), s));
        self.info.name = name.unwrap_or(&self.link.fid).to_owned();
        self.info.size = first(
            rx!(r"(?:文件大小:\s*|文件大小</td>\s*<td>|大小：)([\d.]+\s*(?:GB|MB|KB|B)?)"),
            s,
        )
        .and_then(|v| size(v, Some(true)));
        let src = first(
            rx!(r#"(http://[\w.]+?vdisk\.cn/[^/]+/[0-9A-Z]{2}/[A-Z0-9]{32}\?key=[a-z0-9]{32}[^"<>\s]*)"#),
            s,
        ).ok_or(Error::NotFound)?;
        self.target(src)
    }
    fn stash(&mut self, s: &str) -> Result<Option<Url>, Error> {
        let name = first(
            rx!(r#"(?:name|property)="og:title"[^>]*content="([^"]+)"#),
            s,
        )
        .unwrap_or(&self.link.fid);
        self.info.size = first(
            rx!(r"(?:Image|File) Size(?::\s*</label>|</dt><dd>)([^<]+)"),
            s,
        )
        .and_then(|n| size(&n.replace(',', ""), Some(true)));
        let s = s.replace("\\/", "/");
        let src = first(
            rx!(r#""(https?://[^/]+/(?:_api/download/file|download/)[^"]+)""#),
            &s,
        )
        .or_else(|| first(rx!(r#""src"\s*:\s*"([^"]+\.mp4)""#), &s))
        .or_else(|| {
            first(
                rx!(r#"(?:ResViewSizer_img|collect_rid=).*?src="([^"]+)""#),
                &s,
            )
        })
        .or_else(|| first(rx!(r#"og:image"[^>]*content="([^"]+)""#), &s))
        .ok_or(Error::Protocol)?;
        let url = self.join(src)?;
        let ext = first(
            rx!(
                r#"(?:Download Image\s*</strong>\s*<br><small>|class="text">\s*)([a-z0-9]{1,5})\b"#
            ),
            &s,
        )
        .or_else(|| first(rx!(r"\.([a-z0-9]{1,5})$"), url.path()));
        self.info.name = ext.map_or_else(
            || name.to_owned(),
            |e| extension(name, &e.to_ascii_lowercase()),
        );
        if self.info.size.is_none() {
            self.probe(url)
        } else {
            self.target(src)
        }
    }
    fn video(&mut self, page: &Url, s: &str) -> Result<Option<Url>, Error> {
        if self.link.site == "thisav.com" && !page.as_str().contains(&self.link.fid) {
            return Err(Error::NotFound);
        }
        let title = first(rx!(r#"video-title="([^"]+)"#), s)
            .or_else(|| first(rx!(r#"itemprop="name" content="([^"]+)"#), s))
            .or_else(|| first(rx!(r"<title>([^<]+?) - "), s));
        self.info.name = extension(title.unwrap_or(&self.link.fid), "mp4");
        let src = first(rx!(r#"<source src=["']([^"']+)["'][^>]+label=["']HD"#), s)
            .or_else(|| first(rx!(r#"<source src=["']([^"']+)["'][^>]+label=["']SD"#), s))
            .or_else(|| first(rx!(r#"<source src=["']([^"']+)["'][^>]*dash\+xml"#), s))
            .or_else(|| first(rx!(r#"<source [^>]*src=["']([^"']+\.mp4[^"']*)"#), s));
        let packed = if src.is_none() && self.link.site == "thisav.com" {
            packed_source(s)
        } else {
            None
        };
        let Some(src) = src.or(packed.as_deref()) else {
            return if self.download {
                Err(Error::Unsupported)
            } else {
                Ok(None)
            };
        };
        let url = self.join(src)?;
        if rx!(r"\.mp4$").is_match(url.path()) {
            return self.probe(url);
        }
        if rx!(r"\.m3u8$").is_match(url.path()) {
            return Err(Error::Unsupported);
        }
        let (manifest, xml) = self.page(url)?;
        self.info.size = rx!(r#"SegmentURL mediaRange="\d+-(\d+)""#)
            .captures_iter(&xml)
            .last()
            .and_then(|c| c.get(1)?.as_str().parse().ok());
        let base = first(rx!(r"<BaseURL>([^<>]+)</"), &xml).ok_or(Error::Unsupported)?;
        if xml.contains("<SegmentTemplate")
            || xml.contains("<ContentProtection")
            || base.ends_with('/')
        {
            return Err(Error::Unsupported);
        }
        let file = manifest.join(&decode(base)).map_err(|_| Error::Protocol)?;
        self.target(file.as_str())
    }
}

fn packed_source(s: &str) -> Option<String> {
    let caps = rx!(r"p\}\(\s*'(.*?)',\s*(\d+),\s*(\d+),\s*'([^']*)'\.split\('\|'\)").captures(s)?;
    let radix = caps
        .get(2)?
        .as_str()
        .parse::<u32>()
        .ok()
        .filter(|r| (2..=36).contains(r))?;
    let count = caps.get(3)?.as_str().parse::<usize>().ok()?.min(65536);
    let words = caps
        .get(4)?
        .as_str()
        .split('|')
        .take(count)
        .collect::<Vec<_>>();
    let input = caps.get(1)?.as_str().replace('\\', "");
    let mut output = String::new();
    let mut end = 0;
    for token in rx!(r"\b[a-z0-9]+\b").find_iter(&input) {
        let value = usize::from_str_radix(token.as_str(), radix)
            .ok()
            .and_then(|i| words.get(i))
            .copied()
            .filter(|w| !w.is_empty())
            .unwrap_or_else(|| token.as_str());
        output.push_str(&input[end..token.start()]);
        if output.len() + value.len() > 4 << 20 {
            return None;
        }
        output.push_str(value);
        end = token.end();
    }
    output.push_str(&input[end..]);
    first(rx!(r"source\s*=\s*'(https?://[^']+)'"), &output).map(str::to_owned)
}
