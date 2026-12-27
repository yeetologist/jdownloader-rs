use super::{Url, on_domain, rx};
macro_rules! routes {
    ($($primary:literal $(| $alias:literal)* => $path:literal),+ $(,)?) => {
        pub const ALL_DOMAINS:&[&str]=&[$($primary,$($alias,)*)+];
        pub(super) fn family(host:&str)->Option<&'static str>{
            let site = ALL_DOMAINS.iter().copied().find(|d|on_domain(host,d))?;
            match site { $($primary $(| $alias)* => Some($primary),)+ _=>None }
        }
        fn accepts(site:&str,path:&str)->bool{
            match site { $($primary => rx!(concat!("^/(?:",$path,")$")).is_match(path),)+ _=>false }
        }
    }
}
routes! {
    "pro.sh" => r"[a-z0-9]+",
    "propstoreauction.com" => r"(?:lot-details/index/catalog/|(?:view-)?auctions/catalog/id/|search\?)[\w/?=&%.+]+",
    "protect-stream.com" => r"(?:PS_(?:DL|SM)|VID)_[a-z0-9_-]+",
    "protected.to" => r"f-[a-f0-9]{16}|\?code=.+",
    "proxer.me" => r"watch/\d+/\d+/(?:ger|eng)sub",
    "peeplink.in" | "alfalink.to" | "alfalink.info" => r"[a-f0-9]+",
    "protected.socadvnet.com" => r"\?[a-z0-9-]+",
    "psa.wf" => r"[a-z0-9]{32}/.+",
    "publicfeet.com" => r"posts/[a-z0-9-]+",
    "putlockerhd.io" => r"film/[a-z0-9-]+",
    "q32.pw" | "q32.link" | "q32.ru" => r"\d+/c/[a-z0-9_-]+|[a-z0-9]+",
    "rghost.net" | "rghost.ru" | "rgho.st" => r".+",
    "urlcash.net" | "bat5.com" | "urlcash.org" | "clb1.com" | "celebclk.com" | "smilinglinks.com" | "peekatmygirlfriend.com" | "looble.net" => r".*",
    "rpnet.biz" => r"files/.*?/.+",
    "rapidgator.net" | "rapidgator.asia" | "rg.to" => r"folder/\d+/.*",
    "rappers.in" => r"(?:track|album)/[a-z0-9]+",
    "reactor.cc" | "joyreactor.cc" => r"post/\d+",
    "recordbate.com" => r"performer/\w+(?:/\d+/?)?",
    "recu.me" | "recurbate.me" | "recurbate.com" | "recurbate.xyz" | "recurbate.cc" => r"performer/[^/]+",
    "redbull.com" => r"de-de/(?:episodes|films)/[\w-]+",
    "reddxxx.com" => r".+",
    "reverbnation.com" => r"[^/]+/songs",
    "revivelink.com" => r"\??[a-z0-9]+",
    "rinku.me" => r"[a-z0-9]+",
}

#[must_use]
pub fn site_host(u: &Url) -> Option<&'static str> {
    if !matches!(u.scheme(), "http" | "https")
        || u.port().is_some()
        || !u.username().is_empty()
        || u.password().is_some()
    {
        return None;
    }
    let h = u.host_str()?;
    let site = ALL_DOMAINS.iter().copied().find(|d| on_domain(h, d))?;
    let group = family(h)?;
    let prefix = h.strip_suffix(site)?;
    let path = &u[url::Position::BeforePath..url::Position::AfterQuery];
    let valid = match group {
        "propstoreauction.com" | "protected.to" | "putlockerhd.io" => {
            rx!(r"^(?:\w+\.)?$").is_match(prefix)
        }
        "rghost.net" => rx!(r"^(?:[a-z0-9]+\.)?$").is_match(prefix),
        "rpnet.biz" => rx!(r"^tor-[\w.-]+\.$").is_match(prefix),
        "urlcash.net" if path == "/" => {
            rx!(r"^[\w-]{5,16}\.$").is_match(prefix) && !prefix.starts_with("master")
        }
        "urlcash.net" => rx!(r"^[\w.]*$").is_match(prefix)
            && !rx!(
                r"^/(?:\?ref=|promote|sitemap|reset_password|register_new|mailto|.*\.php|https?:)"
            )
            .is_match(path),
        _ => matches!(prefix, "" | "www."),
    };
    (valid && accepts(group, path)).then_some(site)
}

#[must_use]
pub fn is_container(u: &Url) -> bool {
    site_host(u).is_some()
}

#[must_use]
pub fn canonical(u: &Url) -> Option<Url> {
    let site = family(site_host(u)?)?;
    let mut out = u.clone();
    out.set_scheme("https").ok()?;
    out.set_fragment(None);
    if site == "recu.me" && site_host(u) != Some(site) {
        out.set_host(Some(site)).ok()?;
    }
    if site == "rghost.net" {
        out.set_host(Some(site)).ok()?;
        let p = u.path();
        if u.scheme() == "http"
            && (rx!(r"^/private/[a-z0-9]+/[a-f0-9]{32}/.+").is_match(p)
                || (!p.starts_with("/private/") && rx!(r"^/[a-z0-9]+/.+").is_match(p)))
        {
            out.set_path(p.rsplit_once('/')?.0);
            out.set_query(None);
        } else if let Some(base) = p.strip_suffix(".view") {
            out.set_path(base);
        }
    }
    Some(out)
}

#[must_use]
pub fn link_id(u: &Url) -> Option<String> {
    canonical(u).map(Into::into)
}
