use super::{Error, Url, Visit, decode, first, join, rx, size, wait};
use crate::hostweb::text::url_name;
pub(super) fn errors(site: &str, b: &str) -> Result<(), Error> {
    let gone = match site {
        "snotr.com" => rx!(r"This video does not exist"),
        "file.karelia.ru" => rx!(r"Файла не существует или он был удалён с сервера"),
        "gaytube.com" => rx!(
            r"<title>GayTube Presents </title>|This Video does not exist!|The following errors have occurred:"
        ),
        "vporno.tv" => rx!(r"<file>no authorised!</file>"),
        "126disk.com" => rx!(r"你访问的文件不存在。现在将转入首页！|你访问的文件包含违规内容…"),
        "tenfiles.com" => rx!(
            r">404<|Attention! This file was removed|This file has been deleted from our server by user who uploaded it on the server"
        ),
        "vitaminogretmen.com" => rx!(
            r"error-content|Kayıtlı video bulunmamaktadır|Eğitim Videoları -\s+Vitamin Öğretmen Portalı"
        ),
        "sharegadget.com" => rx!(r"file does not exist"),
        "global-files.net" => rx!(r">\s*The file was deleted"),
        _ => rx!(r"<title>\s*404\b"),
    };
    if site == "126disk.com" && rx!(r"<title>(Error|无法找到该页)</title>").is_match(b)
        || site == "tenfiles.com" && b.contains("All threads for IP")
    {
        return Err(Error::RateLimited(None));
    }
    if gone.is_match(b) {
        return Err(Error::NotFound);
    }
    if rx!(r"captcha required|g-recaptcha\b|h-captcha\b|cf-turnstile\b").is_match(b) {
        return Err(Error::CaptchaRequired);
    }
    let account = rx!(
        r"(?:premium|members?)[ -]only|(?:login|account|premium membership|sign in) required|please (?:log in|sign in)"
    );
    if account.is_match(b) {
        return Err(Error::AccountRequired);
    }
    if rx!(r"access denied|geo.blocked|private video").is_match(b) {
        return Err(Error::Restricted);
    }
    if let Some(n) =
        first(rx!(r"(?:please wait|retry in)\s+([0-9]+)\s*sec"), b).and_then(|n| n.parse().ok())
    {
        return Err(wait(n));
    }
    if rx!(r"too many requests|rate limit exceeded").is_match(b) {
        return Err(Error::RateLimited(None));
    }
    Ok(())
}
impl Visit<'_> {
    pub(super) fn extract(&mut self, part: Option<&str>) -> Result<Option<Url>, Error> {
        let mut url = self.link.url.clone();
        let fid = self.link.fid.clone();
        match self.link.site {
            "directimages.photobucket.com" | "trailers.apple.com" | "amunet.cloud" => {
                self.info.name = url_name(&fid).ok_or(Error::InvalidUrl)?;
                if self.link.site == "amunet.cloud" && self.download {
                    let (page, _) = self.page(url)?;
                    let (_, jwt) =
                        self.page(join(&page, &format!("/jwt.php?action=get&id={fid}"))?)?;
                    let token = jwt.trim();
                    if !rx!(r"^[a-z0-9._=-]+$").is_match(token) {
                        return Err(Error::Protocol);
                    }
                    self.cookies.set_domain(
                        page.host_str().ok_or(Error::InvalidUrl)?,
                        "jwt",
                        token,
                    );
                    url = page;
                }
                return Ok(Some(url));
            }
            "file.karelia.ru" => {
                url.set_host(Some("file.karelia.ru"))
                    .map_err(|_| Error::InvalidUrl)?;
                url.set_path(&format!("/{fid}/"));
            }
            "tenfiles.com" => self.cookies.set_domain("tenfiles.com", "lang", "us"),
            "googlegroups.com" => return self.group(url).map(Some),
            _ => {}
        }
        let (base, html) = self.page(url)?;
        let b = &html;
        if let Some(name) = part {
            return self.karelia_part(&base, b, name).map(Some);
        }
        let target = match self.link.site {
            "snotr.com" => {
                return Err(if rx!(r#"<source\s+src=["']"#).is_match(b) {
                    Error::Unsupported
                } else {
                    Error::Protocol
                });
            }
            "mojevideo.sk" => return self.moje(b).map(Some),
            "gaytube.com" => {
                let title = first(
                    rx!(r#"class="video-title font-bold font-24">\s*<div>([^<]+)"#),
                    b,
                )
                .or_else(|| first(rx!(r"<title>([^<]+?)- Gaytube\.com</title>"), b))
                .unwrap_or(&fid);
                self.info.name = format!("{}.mp4", title.trim());
                Some(quality(b).ok_or(Error::Protocol)?)
            }
            "vporno.tv" => return self.player().map(Some),
            "123video.nl" => {
                let src = first(rx!(r#""(https?://stream\.123video\.nl/[^"]+)""#), b)
                    .ok_or(Error::Protocol)?;
                let name = first(rx!(r#"<header class="titlerow">\s*<h1>([^<]+)"#), b);
                self.info.name = name.map_or_else(
                    || format!("{fid}.mp4"),
                    |n| format!("{}{}", n.trim(), extension(src, ".flv")),
                );
                Some(src)
            }
            "vitaminogretmen.com" => {
                let name = first(rx!(r#"itemprop="name"\s+content="([^"]+)""#), b).unwrap_or(&fid);
                self.info.name = format!("{}.mp4", name.trim());
                first(rx!(r#"(/_docs/video/[^"'<>]*?\.(?:flv|mp4))"#), b)
                    .or_else(|| first(rx!(r#"file\s*:\s*['"]([^"']+\.mp4)['"]"#), b))
            }
            "xkcd.com" => {
                let src = first(rx!(r#"or hotlinking/embedding.*?(https?://[^<>"'\s]+)"#), b);
                if src.is_some_and(|s| s.to_ascii_lowercase().ends_with("/comics/")) {
                    return Err(Error::Unsupported);
                }
                let name = first(rx!(r#"id="ctitle">([^<]+)"#), b)
                    .or_else(|| first(rx!(r"<title>xkcd: ([^<]+)"), b));
                self.info.name = name.map_or_else(
                    || format!("{fid}.png"),
                    |n| {
                        format!(
                            "{}{}",
                            n.trim().trim_end_matches('.'),
                            extension(src.unwrap_or_default(), ".png")
                        )
                    },
                );
                src
            }
            "126disk.com" => return self.disk(&base, b),
            _ => return self.storage(&base, b),
        };
        target.map(|src| join(&base, src)).transpose()
    }
    fn karelia_part(&mut self, base: &Url, html: &str, name: &str) -> Result<Url, Error> {
        let rows = rx!(r#"data-href="(https?://[^"]+)""#);
        let mut urls = rows
            .captures_iter(html)
            .filter_map(|row| row.get(1).map(|v| v.as_str()))
            .peekable();
        let first = urls.next().ok_or(Error::Protocol)?;
        let media = if urls.peek().is_none() {
            join(base, first)?
        } else {
            std::iter::once(first)
                .chain(urls)
                .filter_map(|raw| join(base, raw).ok())
                .find(|url| {
                    let Some(mut segments) = url.path_segments() else {
                        return false;
                    };
                    segments.next() == Some(self.link.fid.as_str())
                        && segments.next_back().is_some_and(|leaf| {
                            percent_encoding::percent_decode_str(leaf)
                                .decode_utf8()
                                .is_ok_and(|decoded| decoded == name)
                        })
                })
                .ok_or(Error::NotFound)?
        };
        name.clone_into(&mut self.info.name);
        self.info.id = format!("{}{name}", self.link.fid);
        Ok(media)
    }
    fn storage(&mut self, base: &Url, b: &str) -> Result<Option<Url>, Error> {
        let fid = &self.link.fid;
        let path = match self.link.site {
            "file.karelia.ru" => {
                let total = first(rx!(r#"общим размером <strong id="totalSize">([^<]+)"#), b)
                    .or_else(|| first(rx!(r#"class="totalSize">\d+ файл <strong>\(([^)]+)"#), b))
                    .ok_or(Error::Protocol)?;
                self.info.size = size(
                    &total
                        .replace("Гбайта", "GB")
                        .replace("Мбайта", "MB")
                        .replace("Мбайт", "MB")
                        .replace("Кбайта", "KB"),
                    None,
                );
                self.info.name = format!("{fid}.zip");
                first(rx!(r#"class="zip_button sel"\s+href="([^"]+)"#), b)
                    .or_else(|| first(rx!(r#"<a title="Скачать файл"[^>]*href="([^"]+)"#), b))
            }
            "tenfiles.com" => {
                if let Some(name) = first(rx!(r#"alt="file"\s*/>-->([^<]+)"#), b) {
                    name.clone_into(&mut self.info.name);
                }
                self.info.size =
                    first(rx!(r"Size\s*</th>\s*<td>([^<]+)"), b).and_then(|s| size(s, None));
                if self.download {
                    return Err(Error::CaptchaRequired);
                }
                None
            }
            "sharegadget.com" => {
                if let Some(name) = first(rx!(r#"class=['"]download-link['"]>([^<]+)"#), b) {
                    name.clone_into(&mut self.info.name);
                }
                self.info.size = first(rx!(r"File size: ([^<]+)"), b).and_then(|s| size(s, None));
                first(
                    rx!(r#"<a href=['"](/[^'"]+)['"][^>]*class=['"]download-link['"]"#),
                    b,
                )
                .or_else(|| first(rx!(r#"(/file/[^<>"']+)"#), b))
            }
            "global-files.net" => {
                if !rx!(r"#FileProperties").is_match(b) {
                    return Err(Error::NotFound);
                }
                let name = first(rx!(r#"data-yashareTitle="([^"]+) - Global-Files\.NET""#), b)
                    .or_else(|| first(rx!(r"Download file <strong>([^<]+)"), b));
                self.info.name = name.unwrap_or(fid).to_owned();
                self.info.size = first(rx!(r"File size: ([^<\r\n]+)"), b)
                    .or_else(|| first(rx!(r"Download file <strong>[^<]+</strong> \(([^)]+)"), b))
                    .and_then(|s| size(s, None));
                return join(base, &format!("/Save/{fid}")).map(Some);
            }
            _ => return Err(Error::InvalidUrl),
        };
        path.map(|p| join(base, p)).transpose()
    }
    fn moje(&mut self, b: &str) -> Result<Url, Error> {
        let title = first(rx!(r"<title>(.*?)</title>"), b)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or(Error::NotFound)?;
        let id = first(rx!(r"rvid=(\d+)"), b).ok_or(Error::NotFound)?;
        let hash = first(rx!(r"vHash=\['([^']+)'"), b).ok_or(Error::Protocol)?;
        let expiry = first(rx!(r"vEx='(\d+)'"), b).ok_or(Error::Protocol)?;
        self.info.name = format!("{title}.mp4");
        join(
            &self.link.url,
            &format!(
                "https://cache01.mojevideo.sk/securevideos69/{id}.mp4?md5={hash}&expires={expiry}"
            ),
        )
    }
    fn player(&mut self) -> Result<Url, Error> {
        let api = join(
            &self.link.url,
            &format!("https://api.vporno.tv/playerConfig/?id={}", self.link.fid),
        )?;
        let (base, b) = self.page(api)?;
        let title = first(rx!(r"title>(.*?)</title>"), &b).ok_or(Error::Protocol)?;
        self.info.name = format!("{}.mp4", title.trim());
        let src = first(rx!(r"<mp4>(http.*?)</mp4>"), &b)
            .or_else(|| {
                first(
                    rx!(r"(https?://v\d+\.vmedia\.tv/videos/[a-z0-9]+/[a-z0-9]+/vporno/\d+\.flv)"),
                    &b,
                )
            })
            .ok_or(Error::Protocol)?;
        join(&base, src)
    }
    fn group(&mut self, mut url: Url) -> Result<Url, Error> {
        let group = url
            .host_str()
            .and_then(|h| h.strip_suffix(".googlegroups.com"))
            .ok_or(Error::InvalidUrl)?;
        let (_, html) = self.page(join(
            &url,
            &format!("https://groups.google.com/group/{group}/files"),
        )?)?;
        let filename = percent_encoding::percent_decode_str(&self.link.fid)
            .decode_utf8()
            .map_err(|_| Error::InvalidUrl)?;
        let encoded: String = url::form_urlencoded::byte_serialize(filename.as_bytes()).collect();
        url.set_path(&format!("/web/{encoded}"));
        url.set_query(None);
        let rows = rx!(
            r#"<td class="namecol">.*?<a[^>]*href="([^"]*)">([^<]*)</a>.*?<td class="sizecol">([^<]*)</td>"#
        );
        for row in rows.captures_iter(&html) {
            if decode(&row[2]) == filename || row[1].contains(&url[url::Position::BeforeHost..]) {
                row[2].clone_into(&mut self.info.name);
                self.info.size = size(&row[3], None);
                return Ok(url);
            }
        }
        Err(Error::NotFound)
    }
    fn disk(&mut self, base: &Url, b: &str) -> Result<Option<Url>, Error> {
        if base.path() == "/error.php" {
            return Err(Error::NotFound);
        }
        self.info.name = first(rx!(r"<h1[^>]*>([^<]+)"), b)
            .unwrap_or(&self.link.fid)
            .to_owned();
        let value = first(rx!(r"大小：<[^>]+>([^<(]+)"), b)
            .or_else(|| first(rx!(r"文件大小：([^<]+)"), b))
            .ok_or(Error::Protocol)?;
        self.info.size = size(&format!("{}b", value.trim()), None);
        self.info.md5 =
            first(rx!(r"(?:M D 5值 ：</b>|文件MD5：)([a-f0-9]{32})"), b).map(str::to_owned);
        if !self.download {
            return Ok(None);
        }
        let time = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| Error::Protocol)?
            .as_millis();
        let endpoint = join(
            base,
            &format!(
                "/download.php?id={}&share=0&type=wt&t={time}",
                self.link.fid
            ),
        )?;
        let (_, page) = self.page(endpoint)?;
        join(
            base,
            first(
                rx!(r#""(https?://[a-z0-9]+\.126(?:disk|xy)\.com/[^"]+)""#),
                &page,
            )
            .ok_or(Error::Protocol)?,
        )
        .map(Some)
    }
}
fn quality(b: &str) -> Option<&str> {
    rx!(r#"flashvars\.quality_(1080|720|480|360|240|180)p\s*=\s*"(http[^"]+)""#)
        .captures_iter(b)
        .max_by_key(|c| c[1].parse::<u16>().ok())?
        .get(2)
        .map(|m| m.as_str())
}
fn extension<'a>(url: &'a str, default: &'a str) -> &'a str {
    first(
        rx!(r"(\.[a-z0-9]{1,4})$"),
        url.split(['?', '#']).next().unwrap_or_default(),
    )
    .unwrap_or(default)
}
