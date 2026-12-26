use super::{Url, first, on_domain, rx};

macro_rules! sites {
    ($($primary:literal $(| $alias:literal)*),+ $(,)?) => {
        pub const ALL_DOMAINS: &[&str] = &[$($primary, $($alias,)*)+];
        fn domain(h: &str) -> Option<&'static str> {
            match h {
                $($primary $(| $alias)* => Some($primary),)+
                _ => None,
            }
        }
        fn family(site: &str) -> fn(&str) -> bool {
            match site {
                $($primary => |h| on_domain(h, $primary) $(|| on_domain(h, $alias))*,)+
                _ => |_| false,
            }
        }
    };
}

sites!(
    "mypikpak.com" | "mypikpak.net" | "pickpackapp.com",
    "chunkzer.com",
    "upstore.net" | "upsto.re",
    "uploadgig.com",
    "mountfile.net",
    "file4go.net" | "file4go.com",
    "uploader.jp" | "getuploader.com",
    "data.hu",
    "upfile.vn",
    "file-upload.net",
    "androidfilehost.com",
    "fast2share.com" | "f2s.im",
    "vidara.to"
        | "vidara.so"
        | "vidaraa.cc"
        | "streamix.so"
        | "stmix.io"
        | "oisauh.co"
        | "vabiou.com"
        | "czzbgnw.com"
        | "gasobni.com",
    "firestream.to" | "frstream.life",
);

pub(super) fn pages(site: &str) -> fn(&str) -> bool {
    match site {
        "vidara.to" => |h| on_domain(h, "vidara.to"),
        "mypikpak.com" => |h| {
            matches!(
                h,
                "mypikpak.com" | "user.mypikpak.com" | "api-drive.mypikpak.com"
            )
        },
        _ => family(site),
    }
}

pub(super) fn allowed(site: &str, h: &str) -> bool {
    match site {
        "vidara.to" if on_domain(h, "stmix.io") || on_domain(h, "streamix.so") => false,
        "uploader.jp" => rx!(r"^d(?:ownload|l)(?:x|[0-9]+)\.getuploader\.com$").is_match(h),
        "mypikpak.com" => on_domain(h, "mypikpak.com") || on_domain(h, "mypikpakusercontent.com"),
        _ => family(site)(h),
    }
}

pub(super) struct Link {
    pub host: &'static str,
    pub url: Url,
    pub fid: String,
}

impl Link {
    pub fn id(&self) -> String {
        match self.host {
            "androidfilehost.com" => self.fid.clone(),
            "mypikpak.com" => format!("mypikpak://{}", self.fid),
            "upfile.vn" => format!("http://upfile.vn{}", self.url.path()),
            "mountfile.net" | "file-upload.net" => self.url.as_str().to_owned(),
            host => format!("{host}://{}", self.fid),
        }
    }
}

fn identifier(host: &str, url: &Url) -> Option<String> {
    let p = url.path();
    let raw = &url[url::Position::BeforePath..];
    let pattern = match host {
        "mypikpak.com" => {
            let c =
                rx!(r"^/s/([a-z0-9_-]+)(?:/[a-z0-9_-]+)*\?fileid=([a-z0-9_-]+)$").captures(raw)?;
            return Some(format!("{}/{}", &c[1], &c[2]));
        }
        "chunkzer.com" => rx!(r"^/[fve]/([a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12})$"),
        "upstore.net" => {
            let id = first(rx!(r"^/([a-z0-9]{2,})(?:/[^/]+)?$"), p)?;
            return (!rx!("faq|terms|dmca|privacy|premium|contacts|imprint").is_match(id))
                .then(|| id.to_owned());
        }
        "uploadgig.com" => rx!(r"^/file/download/([a-z0-9]+)(?:/[a-z0-9%._-]+)?$"),
        "mountfile.net" => rx!(r"^/([a-z0-9]+)$"),
        "file4go.net" => rx!(r"^/[^/]+/([a-z0-9_=]+)$"),
        "uploader.jp" => {
            let c = rx!(r"^/([a-z0-9_-]+)/download/([0-9]+)$").captures(p)?;
            return Some(format!("{}_{}", &c[1], &c[2]));
        }
        "data.hu" => rx!(r#"^/get/([0-9]+)/[^<>"/%]+$"#),
        "upfile.vn" if !rx!("^/(faq|register|login|terms|report_file)").is_match(p) => {
            rx!(r"^/([a-z0-9~]+)(?:/.+\.html)?$")
        }
        "file-upload.net" if p == "/member/data3.php" => {
            return first(rx!(r"^user=[^&]+&name=([^&]+)$"), url.query()?).map(str::to_owned);
        }
        "file-upload.net" if p.starts_with("/member/view_") => {
            rx!(r"^/member/view_([0-9]+)_.+\.html$")
        }
        "file-upload.net" => {
            rx!(r"^/(?:(?:member/)?download-|view-)([0-9]+)/.+\.html$")
        }
        "androidfilehost.com" => return first(rx!(r"^/\?fid=([0-9]+)$"), raw).map(str::to_owned),
        "fast2share.com" => rx!(r"^/f/([a-z0-9-]+)$"),
        "vidara.to" => rx!(r"^/[ev]/([a-z0-9]{12,})$"),
        "firestream.to" => rx!(r"^/e/([a-z0-9]+)$"),
        _ => return None,
    };
    first(pattern, p).map(str::to_owned)
}

pub(super) fn parse(input: &Url) -> Option<Link> {
    if !matches!(input.scheme(), "http" | "https")
        || input.port().is_some()
        || !input.username().is_empty()
        || input.password().is_some()
    {
        return None;
    }
    let h = input.host_str()?;
    let host = if rx!(r"^u[a-z0-9]\.getuploader\.com$").is_match(h) {
        "uploader.jp"
    } else if h == "en.file-upload.net" {
        "file-upload.net"
    } else {
        let site = domain(h.strip_prefix("www.").unwrap_or(h))?;
        if site == "uploader.jp" {
            return None;
        }
        site
    };
    let mut url = input.clone();
    url.set_scheme("https").ok()?;
    url.set_fragment(None);
    if !matches!(host, "mypikpak.com" | "androidfilehost.com") && url.path() != "/member/data3.php"
    {
        url.set_query(None);
    }
    let fid = identifier(host, &url)?;
    let target = match host {
        "uploader.jp" => h,
        "file-upload.net" => "www.file-upload.net",
        _ => host,
    };
    url.set_host(Some(target)).ok()?;
    if host == "data.hu" {
        let path = url.path().trim_end_matches(".html").to_owned();
        url.set_path(&path);
        identifier(host, &url)?;
    }
    Some(Link { host, url, fid })
}

#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    Some(parse(url)?.url)
}
#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    Some(parse(url)?.id())
}
#[must_use]
pub fn is_file(url: &Url) -> bool {
    parse(url).is_some()
}
#[must_use]
pub fn site_host(url: &Url) -> Option<&'static str> {
    Some(parse(url)?.host)
}
