use super::{
    Url,
    domains::{ALL_DOMAINS, family},
    on_domain, rx,
};

pub(super) fn domain(host: &str) -> Option<&'static str> {
    let name = host.strip_prefix("www.").map_or(host, |s| s);
    if let Ok(i) = ALL_DOMAINS.binary_search(&name) {
        if name != host
            && (family(name) == Some("short-jambo.ink")
                || matches!(name, "cpmlink.net" | "uskip.me"))
        {
            return None;
        }
        return ALL_DOMAINS.get(i).copied();
    }
    if let Some(d) = ["goo.gl", "share.google"]
        .into_iter()
        .find(|d| on_domain(host, d) && !host.contains('-'))
    {
        return Some(d);
    }
    if host == "preview.tinyurl.com" {
        return Some("tinyurl.com");
    }
    let (prefix, tail) = host.split_once('.')?;
    if !prefix.is_empty()
        && prefix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        let d = *ALL_DOMAINS.get(ALL_DOMAINS.binary_search(&tail).ok()?)?;
        match family(d)? {
            "linksly.co" | "shortxlinks.com" if prefix == "go" => return Some(d),
            "shrinkme.click" if prefix == "en" => return Some(d),
            "shrink-service.it" => return Some(d),
            "ouo.io" if d == "ouo.today" => return Some(d),
            _ => {}
        }
    }
    None
}

pub(super) fn route(u: &Url) -> Option<(&'static str, &'static str)> {
    if !super::valid(u) {
        return None;
    }
    let d = domain(u.host_str()?)?;
    let f = family(d)?;
    let p = u.path().strip_prefix('/')?;
    let full = &u[url::Position::BeforePath..url::Position::AfterQuery];
    let ok = match f {
        "shorts-link.com" | "clicksfly.com" => {
            (!p.starts_with("full") && rx!(r"^[a-z0-9]{2,}/?$").is_match(p))
                || (f == "clicksfly.com" && rx!(r"^entrar/[a-z0-9-]+$").is_match(p))
                || (d == "up4cash.com" && rx!(r"^s/[a-z0-9]{2,}$").is_match(p))
        }
        "shortpay.org" => rx!(r"^[a-z0-9]{2,}$").is_match(p),
        "shurt.pw" => rx!(r"^u/[a-z0-9]+$").is_match(p),
        "swzz.xyz" => rx!(r"^(?:(?:link|t)/)?[a-z0-9]+/?$").is_match(p),
        "tei.ai" => rx!(r"^[a-z0-9]+/?$").is_match(p),
        "uii.io" | "try2link.com" if p == "full" => {
            if f == "uii.io" {
                rx!(r"^/full\?api=[a-f0-9]+&url=[a-z0-9_/+=%-]+&type=1$").is_match(full)
            } else {
                rx!(r"^/full\?api=[a-f0-9]+&url=aHR[a-z0-9_/+=%-]+$").is_match(full)
            }
        }
        "uii.io" => rx!(r"^[a-z0-9]+/?$").is_match(p),
        "ouo.io" => match d {
            "ouo.today" => {
                rx!(r"^/\?[^/]*\b(?:s|cr)=(?:(?:http|ftp).+|[a-z0-9+/]+(?:%3D|=){0,2})$")
                    .is_match(full)
            }
            "cpmlink.net" | "uskip.me" => rx!(r"^[a-z0-9]+$").is_match(p),
            _ => rx!(r"^/(?:s/[a-z0-9]{4,}\?s=(?:http|ftp).+|[a-z0-9]{4,})$").is_match(full),
        },
        "adf.ly" | "sh.st" => !p.is_empty(),
        "adfoc.us" => rx!(r"^/(?:serve/\?id=[a-z0-9]+|[a-z0-9]+)$").is_match(full),
        "bc.vc" => rx!(r"^(?:/?[0-9]+/.+|[a-z0-9]{5,7})$").is_match(p),
        "tinyurl.com" => rx!(r"^[a-z0-9]+(?:/[^/]+)*$").is_match(p),
        "goo.gl" => rx!(r"^(?:photos/)?[a-z0-9]+$").is_match(p),
        "share.google" if d == "google.com" => rx!(r"^/share\.google\?q=[a-z0-9]+$").is_match(full),
        "short.am" => {
            !rx!(r"^(images|include|login|templates|js|assets|join|manage)").is_match(p)
                && rx!(r"^[a-z0-9]+$").is_match(p)
        }
        "shink.me" => rx!(r"^(?:s/)?[a-z0-9]{5,}$").is_match(p),
        "shortxlinks.com" => {
            !rx!(r"^(register|contact)").is_match(p) && rx!(r"^[a-z0-9]+$").is_match(p)
        }
        "shrink-service.it" => rx!(r"^(?:(?:btn|s)/)?[a-z0-9]{2,}$").is_match(p),
        "gourl.us" => rx!(r"^/[a-z0-9_-]+$").is_match(full),
        _ => rx!(r"^[a-z0-9]+$").is_match(p),
    };
    ok.then_some((d, f))
}

pub(super) fn normalize(url: &Url) -> Option<Url> {
    let (d, f) = route(url)?;
    let mut u = url.clone();
    u.set_fragment(None);
    let host = match d {
        "linksly.co" => "go.linksly.co",
        "tinyurl.com" => d,
        "adshort.im" | "adshort.me" | "shrtvip.com" | "bcvc.live" | "shink.in" => f,
        _ if matches!(f, "shrinkme.click" | "uii.io") => f,
        _ if matches!(f, "ouo.io" | "bc.vc" | "adf.ly" | "tinyurl.com")
            && url.host_str() == Some(&format!("www.{d}")) =>
        {
            d
        }
        _ => url.host_str()?,
    };
    u.set_host(Some(host)).ok()?;
    if matches!(
        f,
        "adshort.co"
            | "linkjust.com"
            | "miklpro.com"
            | "samaa-pro.com"
            | "short-cash2.xyz"
            | "try2link.com"
            | "goo.gl"
            | "share.google"
            | "ouo.io"
            | "bc.vc"
            | "gourl.us"
            | "shrink-service.it"
    ) || d == "adf.ly"
    {
        u.set_scheme("https").ok()?;
    }
    if d == "up4cash.com"
        && let Some(id) = url.path().strip_prefix("/s/")
    {
        u.set_path(id);
    }
    if f == "sh.st" && url.path().contains("%29") {
        u.set_path(
            &url.path()
                .replace("%29", ")")
                .replace("%28", "(")
                .replace('_', "i")
                .replace('*', "u")
                .replace('!', "a"),
        );
    }
    Some(u)
}
