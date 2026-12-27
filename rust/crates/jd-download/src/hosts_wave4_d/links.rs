use super::{Error, Url, first, on_domain, rx};

macro_rules! sites {
    ($($main:literal $(| $alias:literal)*),+ $(,)?) => {
        pub const ALL_DOMAINS: &[&str] = &[$($main, $($alias,)*)+];
        pub(super) fn pages(host: &str) -> fn(&str) -> bool {
            match host {
                $($main => |d| on_domain(d,$main) $(|| on_domain(d,$alias))*,)+
                _ => |_| false,
            }
        }
        fn primary(domain: &str) -> Option<&'static str> {
            match domain {
                $($main $(| $alias)* => Some($main),)+
                _=>None
            }
        }
    }
}
sites! {
"streamflash.sx" | "turbostream.tv",
"eroprofile.com",
"f2h.io" | "f2h.co.il" | "f2h.nana10.co.il",
"fyptt.to",
"loadvid.com",
"download.ru",
"imdb.com",
"definebabe.com" | "definebabes.com",
"definefetish.com",
"uploadg.com",
"vids.st",
"megaup.cc" | "megaup.live",
"fastshare.cloud" | "fastshare.live" | "fastshare.cz" | "fastshare.pl" | "netshare.cz" | "dinoshare.cz",
"swiftuploads.com",
"uploadzap.com",
"akirabox.com" | "akirabox.to",
"filearn.top",
"up4share.org",
"zapupload.top",
"omfo.space" | "365file.me" | "365file.net",
"fantasymassage.com" | "fantasymassagedecryptedmembers.fantasymassage.com"
}

pub(super) struct Link {
    pub site: &'static str,
    pub id: String,
    pub url: Url,
}

fn domain(raw: &str) -> Option<&'static str> {
    let bare = raw.strip_prefix("www.").unwrap_or(raw);
    match raw {
        "cdn.loadvid.com" => Some("loadvid.com"),
        _ if rx!(r"^[a-z0-9_]+\.eroprofile\.com$").is_match(raw) => Some("eroprofile.com"),
        _ if rx!(r"^f2h\.nana[0-9]+\.co\.il$").is_match(bare) => Some("f2h.io"),
        _ if raw
            .strip_prefix("fantasymassagedecrypted")
            .is_some_and(|d| on_domain(d, "fantasymassage.com")) =>
        {
            Some("fantasymassage.com")
        }
        _ => primary(bare).filter(|h| !matches!(*h, "loadvid.com" | "fantasymassage.com")),
    }
}

fn identifier<'a>(site: &str, path: &'a str) -> Option<&'a str> {
    let pattern = match site {
        "streamflash.sx" => {
            rx!(r"^/(?:watch\.php\?(?:id|v)|download_page\.php\?video_id)=([a-z0-9]+)$")
        }
        "eroprofile.com" => rx!(r"^/[mp]/(?:videos|photos)/view/([a-z0-9_-]+)$"),
        "f2h.io" => rx!(r"^/((?:he/)?[a-z0-9]+)$"),
        "fyptt.to" => rx!(r"^/([0-9]+)/[a-z0-9-]+/?$"),
        "loadvid.com" => rx!(r"^/videos/play/([a-z0-9]{15,})$"),
        "download.ru" => rx!(r"^/files/([a-z0-9]{8})$"),
        "imdb.com" => rx!(
            r"^/(?:video(?:player)?/(?:[a-z0-9_-]+/)?vi|(?:[a-z]{2}/)?(?:name|title)/[a-z]{2}[0-9]+/mediaviewer/rm)([0-9]+)/?$"
        ),
        "definebabe.com" | "definefetish.com" => rx!(r"^/video/([a-z0-9]+)/[a-z0-9-]+/$"),
        "uploadg.com" => rx!(r"^/drive/s/([a-z0-9]{30})$"),
        "vids.st" => rx!(r"^/[ev]/([0-9]+)$"),
        "megaup.cc" => rx!(r"^/download/([a-z0-9_-]{26})$"),
        "fastshare.cloud" => rx!(r"^/([0-9]+|[a-f0-9]{32,})(?:/[^/]+)?$"),
        "zapupload.top" => rx!(r"^/(?:[a-z]{2}/)?([a-z0-9]+)/file$"),
        "omfo.space" => rx!(r"^/([a-z0-9]{10,})$"),
        "fantasymassage.com" => rx!(r"^/(.+)$"),
        _ => rx!(r"^/([a-z0-9]+)/file$"),
    };
    first(pattern, path)
}

pub(super) fn parse(input: &Url) -> Option<Link> {
    if !matches!(input.scheme(), "http" | "https")
        || input.port().is_some()
        || !input.username().is_empty()
        || input.password().is_some()
    {
        return None;
    }
    let raw = input.host_str()?;
    let site = domain(raw)?;
    let path = input.path();
    let watch = format!("{path}?{}", input.query().unwrap_or_default());
    let id = identifier(
        site,
        if site == "streamflash.sx" {
            watch.split('&').next()?
        } else {
            path
        },
    )?
    .to_owned();
    let target = match site {
        "streamflash.sx" if path.eq_ignore_ascii_case("/download_page.php") => {
            format!("{site}/watch.php?v={id}")
        }
        "streamflash.sx" => format!("{site}{}", watch.split('&').next()?),
        "vids.st" => format!("{site}/v/{id}"),
        "imdb.com" if !path.to_ascii_lowercase().contains("/mediaviewer/") => {
            format!("www.imdb.com/video/screenplay/vi{id}")
        }
        "eroprofile.com" => format!("www.eroprofile.com/m/{}", path.get(3..)?),
        "f2h.io" => format!("{site}{path}"),
        "omfo.space" if on_domain(raw, "365file.net") => format!("{site}{path}"),
        "fantasymassage.com" => format!("{}{path}", raw.strip_prefix("fantasymassagedecrypted")?),
        _ => format!("{raw}{path}"),
    };
    let mut url = Url::parse(&format!("https://{target}")).ok()?;
    if site == "fantasymassage.com" {
        url.set_scheme(input.scheme()).ok()?;
        url.set_query(input.query());
    }
    Some(Link { site, id, url })
}

impl Link {
    pub(super) fn key(&self) -> String {
        if self.site == "fantasymassage.com" {
            return self.url.to_string();
        }
        format!("{}://{}", self.site, self.id)
    }
}
fn from_str(s: &str) -> Result<Link, Error> {
    Url::parse(s)
        .ok()
        .and_then(|u| parse(&u))
        .ok_or(Error::InvalidUrl)
}
#[must_use]
pub fn is_file(url: &str) -> bool {
    from_str(url).is_ok()
}
#[must_use]
pub fn site_host(url: &str) -> Option<&'static str> {
    Some(from_str(url).ok()?.site)
}
pub fn canonical(url: &str) -> Result<String, Error> {
    Ok(from_str(url)?.url.into())
}
pub fn link_id(url: &str) -> Result<String, Error> {
    Ok(from_str(url)?.key())
}
