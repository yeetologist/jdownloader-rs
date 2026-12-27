pub use super::domains::ALL_DOMAINS;
use super::{Error, Url, domains::OTHER, first, on_domain, rx, validate};

fn primary(d: &'static str) -> &'static str {
    match d {
        "iwara.ai" | "trollvids.com" => "iwara.tv",
        "kamababa.com" | "kamababa2.com" | "kamababa.desi" => "kamababax.com",
        "koofr.eu" | "k00.fr" => "koofr.net",
        "coomer.party" | "coomer.su" => "coomer.st",
        "kemono.party" | "kemono.su" => "kemono.cr",
        "pawchive.st" => "pawchive.pw",
        "booksdl.org" | "gen.lib.rus.ec" | "llhlf.com" => "libgen.li",
        d if d.starts_with("libgen.") => "libgen.li",
        _ => d,
    }
}
pub(super) fn peer(h: &str) -> Option<&'static str> {
    let h = h.strip_prefix("www.").unwrap_or(h);
    let domains = &ALL_DOMAINS[OTHER..];
    domains.binary_search(&h).ok().map(|i| domains[i])
}
pub(super) fn allowed(site: &str, h: &str) -> bool {
    if peer(site).is_some() {
        return peer(h) == Some(site);
    }
    ALL_DOMAINS[..OTHER]
        .iter()
        .any(|&d| primary(d) == site && on_domain(h, d))
        || match site {
            "instagram.com" => on_domain(h, "cdninstagram.com") || on_domain(h, "fbcdn.net"),
            "meocloud.pt" => on_domain(h, "cld.pt"),
            "majorgeeks.com" => on_domain(h, "majorgeeks.net"),
            "kink.com" => on_domain(h, "kinkcdn.com"),
            _ => false,
        }
}
pub(super) fn known(h: &str) -> bool {
    peer(h).is_some() || ALL_DOMAINS[..OTHER].iter().any(|&d| allowed(primary(d), h))
}
pub(super) fn jules(site: &str) -> bool {
    matches!(
        site,
        "julesjordan.com"
            | "manuelferrara.com"
            | "theassfactory.com"
            | "spermswallowers.com"
            | "girlgirl.com"
            | "auntjudysxxx.com"
    )
}
fn host(h: &str) -> Option<&'static str> {
    if let Some(d) = peer(h) {
        return Some(d);
    }
    let d = ALL_DOMAINS[..OTHER]
        .iter()
        .copied()
        .find(|d| on_domain(h, d))?;
    let prefix = h.strip_suffix(d)?;
    let site = primary(d);
    let ok = match site {
        "iwara.tv" | "khinsider.com" | "koofr.net" | "libgen.li" | "kemono.cr" | "pawchive.pw"
        | "coomer.st" => rx!(r"^(?:[a-z0-9_-]+\.)?$").is_match(prefix),
        "livedrive.com" => prefix == "public.",
        "massengeschmack.tv" => true,
        d if jules(d) => rx!(r"^(?:www\.|dl\d+\.)?$").is_match(prefix),
        _ => matches!(prefix, "" | "www."),
    };
    ok.then_some(site)
}
pub(super) struct Link {
    pub site: &'static str,
    pub url: Url,
    pub key: String,
    pub fid: String,
}
pub(super) fn koofr_path(u: &Url) -> Option<&str> {
    let path = u
        .query()?
        .split('&')
        .find_map(|s| s.strip_prefix("path="))?;
    Some(if path.starts_with("%2F%2F") {
        path.get(3..)?
    } else {
        path
    })
}
fn identify(site: &str, u: &Url) -> Option<String> {
    let p = u.path();
    let h = u.host_str()?;
    let re = match site {
        "instagram.com" => rx!(r"^/p/([a-z0-9_-]+)/?$"),
        "iwara.tv" => rx!(r"^/(?:images?|videos?)/([a-z0-9]+)/?$"),
        "kamababax.com" if !rx!(r"^/(?:tag|categories)").is_match(p) => rx!(r"^/([a-z0-9-]+)/?$"),
        "kemono.cr" | "coomer.st" | "pawchive.pw"
            if p.starts_with("/data/") || p.starts_with("/thumbnail/data/") =>
        {
            rx!(r"^/(?:thumbnail/)?data/(?:[^/]+/)*([^/]+)$")
        }
        "kemono.cr" | "coomer.st" | "pawchive.pw"
            if !h.starts_with("www.") && !ALL_DOMAINS[..OTHER].contains(&h) =>
        {
            return None;
        }
        "kemono.cr" | "coomer.st" | "pawchive.pw" => rx!(r"^/[^/]+/user/[^/]+/post/([a-z0-9]+)/?$"),
        "khinsider.com" => rx!(r"^/(?:[^/]+/)*([^/]+\.(?:mp3|flac|ogg|zip))$"),
        "kink.com" => rx!(r"^/shoot/(\d+)/?$"),
        "koofr.net"
            if u.query_pairs().any(|(k, v)| {
                k == "path" && !v.trim_end_matches('/').is_empty() && !v.ends_with('/')
            }) =>
        {
            rx!(r"^/links/([a-f0-9-]+)$")
        }
        "libgen.li" if p.starts_with("/comics/") => rx!(r"^/comics/(?:[^/]+/)*([^/]+)$"),
        "libgen.li" if matches!(p, "/get.php" | "/ads.php" | "/item/index.php") => {
            return u
                .query_pairs()
                .find(|(k, v)| k == "md5" && rx!(r"^[a-f0-9]{32}$").is_match(v))
                .map(|(_, v)| v.into_owned());
        }
        "liteapks.com" => rx!(r"^/download/[\w-]+-(\d+/\d+)/?$"),
        "livedrive.com" => rx!(r"^/portal/public-shares/[^/]+/file/\*_([a-z0-9_/+=%-]+)$"),
        "majorgeeks.com" => rx!(r"^/mg/(?:getmirror|get)/([^/,]+,\d+)\.html$"),
        "massengeschmack.tv" if h == site => rx!(r"^/dl[^/]*(?:/.*)?/([^/]+)$"),
        "massengeschmack.tv" => rx!(r"^/deliver[^/]*(?:/.*)?/([^/]+)$"),
        "megacrypter.noestasinvitado.com" => rx!(r"^/((?:!|%21)[a-z0-9_!%-]+)$"),
        "meocloud.pt" => rx!(r"^/link/[a-f0-9-]+/(?:[^/]+/)*([^/]+)$"),
        d if jules(d) && h.starts_with("dl") => rx!(r"^/dl/(?:[^/]+/)*([^/]+)$"),
        d if jules(d) => rx!(r"^/(?:trial|members)/(?:movies|scenes)/([^/]+)\.html$"),
        d if peer(d).is_some() => rx!(r"^/(?:videos/(?:watch|embed)|w)/([\w+-]+)/?$"),
        _ => return None,
    };
    Some(first(re, p)?.to_owned())
}
pub(super) fn parse(raw: &str) -> Result<Link, Error> {
    let mut url = Url::parse(raw).map_err(|_| Error::InvalidUrl)?;
    let site = url.host_str().and_then(host).ok_or(Error::InvalidUrl)?;
    if !matches!(url.scheme(), "https" | "http") || url.port().is_some() {
        return Err(Error::InvalidUrl);
    }
    url.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
    url.set_fragment(None);
    let mut fid = identify(site, &url).ok_or(Error::InvalidUrl)?;
    if site == "megacrypter.noestasinvitado.com" {
        fid = fid.replace("%21", "!");
        url.set_path(&format!("/{fid}"));
    }
    if site == "instagram.com" {
        url.set_path(&format!("/p/{fid}/"));
    }
    if !matches!(
        site,
        "koofr.net" | "libgen.li" | "massengeschmack.tv" | "khinsider.com"
    ) && !url.path().starts_with("/dl/")
        && !url.path().starts_with("/data/")
    {
        url.set_query(None);
    }
    validate(site, &url)?;
    let key = match site {
        "iwara.tv" | "kink.com" | "kamababax.com" | "livedrive.com" => format!("{site}://{fid}"),
        "libgen.li" if !url.path().starts_with("/comics/") => format!("{site}://{fid}"),
        "liteapks.com" | "majorgeeks.com" => format!("{site}://{}", fid.replace(['/', ','], "_")),
        "coomer.st" | "kemono.cr" | "pawchive.pw" => {
            let path = url.path();
            if path.starts_with("/thumbnail/") {
                format!("kemonocoomer://path/thumb/{path}")
            } else if let Some(hash) = first(rx!(r"/([a-f0-9]{64})"), path) {
                format!("kemonocoomer://filehash_sha256/{hash}")
            } else {
                format!("kemonocoomer://path/{path}")
            }
        }
        "koofr.net" => format!(
            "koofr://{fid}_{}",
            koofr_path(&url).ok_or(Error::InvalidUrl)?
        ),
        d if peer(d).is_some() => format!("{d}://{fid}"),
        _ => url.to_string(),
    };
    Ok(Link {
        site,
        url,
        key,
        fid,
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
