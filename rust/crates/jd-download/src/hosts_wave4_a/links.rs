use super::{Error, Url, first, on_domain, rx, validate};

pub const ALL_DOMAINS: &[&str] = &[
    "icerbox.biz",
    "nitrobit.net",
    "brighteon.com",
    "pxp.news",
    "pornxp.net",
    "pornxp.cc",
    "pornxp.org",
    "pornxp.com",
    "copycase.com",
    "uxlo.com",
    "otr.datenkeller.net",
    "otr.datenkeller.at",
    "mocha.my",
    "jamendo.com",
    "jamen.do",
    "fex.net",
    "extmatrix.com",
    "megaload.org",
    "biqle.ru",
    "hatfile.com",
    "hypnotube.com",
    "shesfreaky.com",
    "playmate.to",
    "desihoes.com",
    "porndoe.com",
];

fn primary(domain: &str) -> Option<&'static str> {
    Some(match domain {
        "nitrobit.net" => "icerbox.biz",
        "pornxp.net" | "pornxp.cc" | "pornxp.org" | "pornxp.com" => "pxp.news",
        "otr.datenkeller.at" => "otr.datenkeller.net",
        "jamen.do" => "jamendo.com",
        _ => ALL_DOMAINS.iter().copied().find(|d| *d == domain)?,
    })
}

pub(super) fn allowed(site: &str, h: &str) -> bool {
    ALL_DOMAINS
        .iter()
        .any(|d| primary(d) == Some(site) && on_domain(h, d))
        || match site {
            "otr.datenkeller.net" => ["datenkeller.net", "datenkeller.at", "lastverteiler.net"]
                .iter()
                .any(|d| on_domain(h, d)),
            "biqle.ru" => [
                "daxab.com",
                "dxb.to",
                "vkuser.net",
                "userapi.com",
                "vk-cdn.net",
                "mycdn.me",
            ]
            .iter()
            .any(|d| on_domain(h, d)),
            "jamendo.com" => on_domain(h, "jamendo.net"),
            _ => false,
        }
}

pub(super) struct Link {
    pub site: &'static str,
    pub url: Url,
    pub key: String,
    pub fid: String,
    pub folder: Option<String>,
}

fn domain(h: &str) -> Option<&'static str> {
    if rx!(r"^(?:[a-z]{2}\.)?porndoe\.com$").is_match(h) {
        return Some("porndoe.com");
    }
    if rx!(r"^(?:[a-z0-9]+\.)?extmatrix\.com$").is_match(h) {
        return Some("extmatrix.com");
    }
    let site = primary(h.strip_prefix("www.").unwrap_or(h))?;
    if matches!(site, "porndoe.com" | "biqle.ru")
        || site == "otr.datenkeller.net" && h.starts_with("www.")
    {
        return None;
    }
    Some(site)
}

fn simple<'a>(site: &str, p: &'a str) -> Option<&'a str> {
    let pattern = match site {
        "icerbox.biz" => rx!(r"^/(?:view|watch)/([A-Z0-9]+)$"),
        "brighteon.com" => rx!(r"^/(?:embed/)?([a-f0-9-]{32,}|[0-9]+)$"),
        "pxp.news" => rx!(r"^/videos/([0-9]+)$"),
        "jamendo.com" => rx!(r"^/(?:[a-z]{2}/)?(?:track|t)/([0-9]+)$"),
        "extmatrix.com" => rx!(r"^/(?:v2/)?files/([a-z0-9]+)(?:/[^/]*)?$"),
        "hatfile.com" => rx!(r"^/([a-f0-9]{6}-[a-f0-9]{6})(?:/[^/]*)?$"),
        "hypnotube.com" | "shesfreaky.com" => {
            rx!(r"^/(?:video/[a-z0-9-]*-([0-9]+)\.html|embed/([0-9]+))$")
        }
        "playmate.to" => rx!(r"^/watch/([a-z0-9]+)$"),
        "desihoes.com" => rx!(r"^/(?:video/[0-9]+(/[a-z0-9-]+)|embed/([a-f0-9]+))$"),
        "porndoe.com" => rx!(r"^/((?:video(?:/embed)?/[0-9]+|watch)(?:/[a-z0-9-]+)?)$"),
        _ => return None,
    };
    let c = pattern.captures(p)?;
    Some(c.get(1).or_else(|| c.get(2))?.as_str())
}

fn grouped<'a>(site: &str, p: &'a str) -> Option<(Option<&'a str>, &'a str)> {
    let re = match site {
        "mocha.my" => rx!(r"^/dl/([a-z0-9_-]+)(?:/([a-f0-9-]{36}))?$"),
        "fex.net" => rx!(r"^/folder/([a-z0-9]+)/file/([0-9]+)$"),
        "copycase.com" | "uxlo.com" => rx!(
            r"^/(?:folder/([a-z0-9]+)/file/([a-z0-9]{16})|(?:file|download)/([a-z0-9]{16})(?:/[^/]+)?)$"
        ),
        _ => return Some((None, simple(site, p)?)),
    };
    let c = re.captures(p)?;
    if site == "mocha.my" && c.get(2).is_none() {
        return Some((None, c.get(1)?.as_str()));
    }
    Some((
        c.get(1).map(|v| v.as_str()),
        c.get(2).or_else(|| c.get(3))?.as_str(),
    ))
}

pub(super) fn parse(input: &str) -> Result<Link, Error> {
    let mut u = Url::parse(input).map_err(|_| Error::InvalidUrl)?;
    if u.port().is_some() || u.password().is_some() || !u.username().is_empty() {
        return Err(Error::InvalidUrl);
    }
    u.set_fragment(None);
    if u.scheme() == "biqledecrypted" {
        let url = Url::parse(&u.as_str().replacen("biqledecrypted:", "https:", 1))
            .map_err(|_| Error::InvalidUrl)?;
        validate("biqle.ru", &url)?;
        let fid = url
            .path_segments()
            .and_then(|mut s| s.next_back())
            .filter(|v| !v.is_empty())
            .ok_or(Error::InvalidUrl)?
            .to_owned();
        return Ok(Link {
            site: "biqle.ru",
            key: url.to_string(),
            url,
            fid,
            folder: None,
        });
    }
    if !matches!(u.scheme(), "http" | "https") {
        return Err(Error::InvalidUrl);
    }
    let site = domain(u.host_str().ok_or(Error::InvalidUrl)?).ok_or(Error::InvalidUrl)?;
    let original = u.to_string();
    u.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
    let p = u.path().strip_suffix('/').unwrap_or_else(|| u.path());
    let path_query = &u[url::Position::BeforePath..];
    let (folder, fid) = match site {
        "otr.datenkeller.net" => (
            None,
            first(
                rx!(r"^/(?:\?(?:file|getFile)=|queueForFile/)([^/?&]+\.(?:otrkey|otr2))(?:&.*)?$"),
                path_query,
            )
            .ok_or(Error::InvalidUrl)?
            .to_owned(),
        ),
        "megaload.org" => {
            let id = if let Some(g) = first(rx!(r"^/File\.aspx\?id=([a-f0-9-]{36})$"), path_query) {
                g.to_ascii_lowercase()
            } else {
                format!(
                    "s/{}",
                    first(rx!(r"^/s\.ashx\?c=([a-z0-9]+)$"), path_query)
                        .ok_or(Error::InvalidUrl)?
                )
            };
            (None, id)
        }
        _ => {
            let (folder, id) = grouped(site, p).ok_or(Error::InvalidUrl)?;
            (folder.map(str::to_owned), id.to_owned())
        }
    };
    if site != "megaload.org" {
        u.set_query(None);
    }
    match site {
        "icerbox.biz" => u
            .set_host(Some("www.icerbox.biz"))
            .map_err(|_| Error::InvalidUrl)?,
        "otr.datenkeller.net" => {
            u.set_host(Some(site)).map_err(|_| Error::InvalidUrl)?;
            u.set_path(&format!("/queueForFile/{fid}"));
        }
        "hatfile.com" => {
            u.set_host(Some(site)).map_err(|_| Error::InvalidUrl)?;
            u.set_path(&format!("/{fid}/"));
        }
        "porndoe.com" => u.set_path(&u.path().replace("/embed/", "/")),
        _ => {}
    }
    let key = match (site, folder.as_deref()) {
        ("porndoe.com", _) => original,
        ("mocha.my", Some(t)) => format!("mochamy://{t}/{fid}"),
        ("mocha.my", None) => format!("mochamy://{fid}"),
        ("copycase.com" | "uxlo.com", Some(f)) => format!("{site}://{f}_{fid}"),
        _ => format!("{site}://{fid}"),
    };
    Ok(Link {
        site,
        url: u,
        key,
        fid,
        folder,
    })
}

#[must_use]
pub fn site_host(url: &str) -> Option<&'static str> {
    parse(url).ok().map(|l| l.site)
}
#[must_use]
pub fn is_file(url: &str) -> bool {
    site_host(url).is_some()
}
pub fn canonical(url: &str) -> Result<String, Error> {
    Ok(parse(url)?.url.into())
}
pub fn link_id(url: &str) -> Result<String, Error> {
    Ok(parse(url)?.key)
}
