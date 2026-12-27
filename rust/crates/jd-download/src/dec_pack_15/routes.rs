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
    "thinfi.com" => r"[a-z0-9]+",
    "thingiverse.com" => r"(?:thing|make):\d+|[^/]+/(?:about|designs|collections(?:/[^/]+)?|makes|likes|things)|groups/[^/]+(?:/(?:things|about))?",
    "13dl.net" | "13dl.link" | "13dl.to" => r"wp/(?:link|zip)/.*?url=.+",
    "3cat.cat" => r".+/(?:audio|video)/\d+/",
    "playout.3qsdn.com" => r"(?:(?:config|embed)/)?[a-f0-9-]+(?:\?[^/]+)?",
    "thumbzilla.com" => r"video/ph[a-z0-9]+/[a-z0-9-]+",
    "ti1ca.com" => r"Album-.+",
    "tiny.cc" => r"[a-z0-9]+",
    "tistory.com" => r"\d+",
    "tm-exchange.com" => r"(?:get\.aspx\?action=trackgbx|\?action=trackshow)&id=\d+",
    "topdocumentaryfilms.com" => r"[^/]+/",
    "topky.sk" | "zoznam.sk" => r"cl?/\d+/(?:\d+/)?[a-z0-9-]+",
    "tortugacloud.com" | "tg-c.cc" => r"[a-z0-9]+",
    "tr.link" | "ay.link" | "aylink.co" => r"[a-z0-9]+",
    "trntbl.me" => r"[a-z0-9-]+",
    "trinimixzone.com" => r"forum/[^\s/]+",
    "tube.perverzija.com" | "pervtube.net" => r"[\w-]+/?",
    "tv.adobe.com" => r"(?:watch|embed)/[a-z0-9-]+/[a-z0-9-]+/?|v/[a-z0-9-]+",
    "tvshows.club" | "tvshows.show" | "tvshows.me" | "tvshows.ac" => r"[^/]+(?:/[^/]+)?",
    "tvnow.de" | "tvnow.at" | "tvnow.ch" => r".+",
    "21members.com" => r"[a-z]{2}/video/.+\d+",
    "two.re" => r"(?:link|watch)/\d+",
    "ub.uni-koeln.de" => r"cdm/[a-z0-9]+/collection/[\w-]+/id/\d+",
    "udemy.com" => r"course/[^/]+|share/.+",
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
        "ti1ca.com" | "playout.3qsdn.com" | "tube.perverzija.com" => prefix.is_empty(),
        "tm-exchange.com" | "two.re" => rx!(r"^(?:\w+\.)?$").is_match(prefix),
        "topky.sk" => rx!(r"^(?:[\w-]+\.)?$").is_match(prefix),
        "tistory.com" => rx!(r"^[a-z0-9]+\.$").is_match(prefix),
        "21members.com" => prefix == "members." && u.scheme() == "https",
        "tv.adobe.com" => matches!(prefix, "" | "www." | "video."),
        "tvnow.de" if h == "link.tvnow.de" => rx!(r"^/\?f=\d+&e=\d+$").is_match(path),
        "tortugacloud.com" => site == "tg-c.cc" && matches!(prefix, "" | "www."),
        "tr.link" => {
            matches!(prefix, "" | "www.") && !rx!(r"^/(?:dmca|skype|webroot)").is_match(path)
        }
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
    site_host(u)?;
    let mut out = u.clone();
    out.set_fragment(None);
    out.set_scheme("https").ok()?;
    Some(out)
}
#[must_use]
pub fn link_id(u: &Url) -> Option<String> {
    canonical(u).map(Into::into)
}
