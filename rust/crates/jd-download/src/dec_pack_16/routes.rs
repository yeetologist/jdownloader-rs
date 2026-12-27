use super::{Url, first, leaf, on_domain, rx, url};
pub const ALL_DOMAINS: &[&str] = &[
    "vdisk.cn",
    "veoh.com",
    "titfap.com",
    "veporno.net",
    "veporn.net",
    "veporns.com",
    "pornxs.com",
    "vidbasic.top",
    "streameeeeee.site",
    "rapid-cloud.co",
    "videacesky.cz",
    "videobox.com",
    "video.fc2.com",
    "video.laxd.com",
    "videofloppy.com",
    "vidsrc.sh",
    "vidsrc.net",
    "vidsrcme.ru",
    "vidsrcme.su",
    "vsrc.su",
    "vidsrc-embed.ru",
    "vidsrc-embed.su",
    "vsdash.net",
    "viet69.be",
    "viet69.mu",
    "viet69.moi",
    "viet69.gg",
    "viet69.in",
    "viet69.net",
    "viet69.co",
    "viet69.love",
    "viet69.page",
    "viet69.vc",
    "viet69.tube",
    "viet69.zip",
    "viet69.ec",
    "vimm.net",
    "vine.co",
    "vipergirls.to",
    "viper.to",
    "mtv.de",
    "mtviggy.com",
    "mtvdesi.com",
    "mtvk.com",
    "southpark.de",
    "southpark.cc.com",
    "southparkstudios.com",
    "mtv.com.au",
    "mtv.co.uk",
    "mtv.com",
    "cc.com",
    "de.funnyclips.cc",
    "comedycentral.tv",
    "nick.de",
    "tvland.com",
    "spike.com",
    "thedailyshow.cc.com",
    "tosh.cc.com",
    "mtvu.com",
    "viz.com",
    "volafile.org",
    "volafile.io",
    "vsco.co",
    "vvvvid.it",
    "wcoforever.tv",
    "wcoforever.net",
    "wcoforever.com",
    "wcostream.com",
    "pless.pl",
];
pub(super) fn family(h: &str) -> Option<&'static str> {
    let d = domain(h)?;
    Some(match d {
        "titfap.com" | "veporno.net" | "veporn.net" | "veporns.com" => "titfap.com",
        "streameeeeee.site" | "rapid-cloud.co" => "streameeeeee.site",
        "video.fc2.com" | "video.laxd.com" => "video.fc2.com",
        "vidsrc.sh" | "vidsrc.net" | "vidsrcme.ru" | "vidsrcme.su" | "vsrc.su"
        | "vidsrc-embed.ru" | "vidsrc-embed.su" | "vsdash.net" => "vidsrc.sh",
        "viet69.be" | "viet69.mu" | "viet69.moi" | "viet69.gg" | "viet69.in" | "viet69.net"
        | "viet69.co" | "viet69.love" | "viet69.page" | "viet69.vc" | "viet69.tube"
        | "viet69.zip" | "viet69.ec" => "viet69.be",
        "vipergirls.to" | "viper.to" => "vipergirls.to",
        "mtv.de"
        | "mtviggy.com"
        | "mtvdesi.com"
        | "mtvk.com"
        | "southpark.de"
        | "southpark.cc.com"
        | "southparkstudios.com"
        | "mtv.com.au"
        | "mtv.co.uk"
        | "mtv.com"
        | "cc.com"
        | "de.funnyclips.cc"
        | "comedycentral.tv"
        | "nick.de"
        | "tvland.com"
        | "spike.com"
        | "thedailyshow.cc.com"
        | "tosh.cc.com"
        | "mtvu.com" => "mtv.de",
        "volafile.org" | "volafile.io" => "volafile.org",
        "wcoforever.tv" | "wcoforever.net" | "wcoforever.com" => "wcoforever.tv",
        _ => d,
    })
}
fn domain(h: &str) -> Option<&'static str> {
    ALL_DOMAINS
        .iter()
        .copied()
        .filter(|d| on_domain(h, d))
        .max_by_key(|d| d.len())
}
#[must_use]
pub fn site_host(u: &Url) -> Option<&'static str> {
    if !matches!(u.scheme(), "https" | "http")
        || u.port().is_some()
        || !u.username().is_empty()
        || u.password().is_some()
    {
        return None;
    }
    let h = u.host_str()?;
    let d = domain(h)?;
    let f = family(h)?;
    let prefix = h.strip_suffix(d)?;
    let normal = matches!(prefix, "" | "www.");
    let valid = match f {
        "titfap.com" => normal || prefix == "m.",
        "pornxs.com" if prefix == "embed." => rx!(r"^/embed\.php\?id=\d+$")
            .is_match(&u[url::Position::BeforePath..url::Position::AfterQuery]),
        "vsco.co" => normal || rx!(r"^/grid/\d+$").is_match(u.path()),
        "wcoforever.tv" | "wcostream.com" => {
            prefix.is_empty()
                || rx!(r"^www\d*\.$").is_match(prefix)
                || (prefix == "embed." && f == "wcostream.com")
        }
        "pless.pl" => prefix.is_empty() || rx!(r"^\w+\.$").is_match(prefix),
        "mtv.de" if d.ends_with(".cc.com") || d == "de.funnyclips.cc" => prefix.is_empty(),
        _ => normal,
    };
    (valid && accepts(f, u)).then_some(d)
}
fn accepts(f: &str, u: &Url) -> bool {
    let p = u.path();
    let q = &u[url::Position::BeforePath..url::Position::AfterQuery];
    let ignore = rx!(concat!(
        r"^/(?:bai-viet|bdsm|camera|check-hang|lienhe|may-bay-ba-gia|my-videos|",
        r"sex-viet|sinh-vien|teen|thu-dam|upload|wp-admin|wp-content|wp-includes)/?$"
    ));
    let movie = rx!(concat!(
        r"^/(?:video\.php\?id=\d+|playlists/[^/]+/(?:[^/]+\.html)?|",
        r"[a-z0-9-]+/\d+-[a-z0-9-]*\.html|embed/\d+)$"
    ));
    match f {
        "vdisk.cn" => p != "/down/" && rx!(r"^/[a-z0-9]{4,}/$").is_match(q),
        "veoh.com" => {
            rx!(r"^/(?:(?:browse/videos/category/.+?/)?watch|videos)/[a-z0-9]+$").is_match(p)
        }
        "titfap.com" => rx!(r"^/video/[a-z0-9_-]+$").is_match(p),
        "pornxs.com" => {
            movie.is_match(q) || (u.host_str() == Some("embed.pornxs.com") && p == "/embed.php")
        }
        "vidbasic.top" => rx!(r"^/embed/[a-z0-9]{8,}$").is_match(p),
        "streameeeeee.site" => rx!(r"^/embed-(?:1/v3|2/v2)/e-1/[a-z0-9]+\?z=").is_match(q),
        "videacesky.cz" => rx!(r"^/video/[a-z0-9-]+$").is_match(p),
        "videobox.com" => rx!(r"^/(?:movie-details\?contentId=|.*?flashPage/)\d+$").is_match(q),
        "video.fc2.com" => rx!(r"^/(?:a/)?account/\d+$").is_match(p),
        "videofloppy.com" => rx!(r"^/Video/[a-f0-9-]+$").is_match(p),
        "vidsrc.sh" => rx!(r"^/embed/(movie|tv)(?:/(?:tt)?\d+|\?(?:imdb|tmdb)=.+)").is_match(q),
        "viet69.be" => rx!(r"^/[a-z0-9-]+/?$").is_match(p) && !ignore.is_match(p),
        "vimm.net" => u.fragment().is_none() && rx!(r"^/vault/(?:\?p=play&id=)?\d+$").is_match(q),
        "vine.co" => p.len() > 1 && !p.starts_with("/v/"),
        "vipergirls.to" => rx!(r"^/(?:secure/[a-f0-9]+$|threads/\d+[a-z0-9-]+)").is_match(p),
        "viz.com" => {
            let re = rx!(concat!(
                r"^/(read/)?[^/]+/[^/]+/(?:chapter|issue|product|",
                r"manga/product(?:/digital)?|promo)/\d+$"
            ));
            u.fragment().is_none() && re.is_match(p)
        }
        "volafile.org" => rx!(r"^/r/[a-z0-9_-]+$").is_match(p),
        "vsco.co" => rx!(r"^/(?:grid/\d+|[\w-]+(?:/grid/\d+|/(?:media|video)/[a-f0-9-]{24,})?)/?$")
            .is_match(p),
        "vvvvid.it" => {
            q == "/"
                && u.fragment()
                    .is_some_and(|s| rx!(r"^!show/\d+/[a-z0-9-]+(?:/\d+/\d+)?$").is_match(s))
        }
        "pless.pl" => rx!(r"^/galeria/\d+/\d+$").is_match(p),
        _ => q.len() > 1,
    }
}
#[must_use]
pub fn is_container(u: &Url) -> bool {
    site_host(u).is_some()
}
#[must_use]
pub fn canonical(u: &Url) -> Option<Url> {
    let site = site_host(u)?;
    let mut v = u.clone();
    v.set_scheme("https").ok()?;
    if !(matches!(site, "vvvvid.it" | "mtv.com")
        || family(site) == Some("vipergirls.to") && u.path().starts_with("/threads/"))
    {
        v.set_fragment(None);
    }
    match site {
        "veoh.com" if u.path().starts_with("/videos/") => {
            v.set_path(&format!("/watch/{}", leaf(u)));
        }
        "pornxs.com" if u.path().starts_with("/embed") => {
            return url(&format!(
                "https://pornxs.com/video.php?id={}",
                first(rx!(r"(\d+)$"), v.as_str())?
            ))
            .ok();
        }
        "vimm.net" => {
            return url(&format!(
                "https://vimm.net/vault/{}",
                first(rx!(r"(\d+)$"), v.as_str())?
            ))
            .ok();
        }
        "viet69.gg" | "viet69.co" | "viet69.love" | "viet69.vc" | "viet69.ec" | "viet69.moi"
        | "viet69.page" => v.set_host(Some("viet69.be")).ok()?,
        "volafile.io" => v.set_host(Some("volafile.org")).ok()?,
        _ if family(site) == Some("vidsrc.sh") => v.set_host(Some("vidsrc.sh")).ok()?,
        _ if u.host_str()?.starts_with("m.") && family(site) == Some("titfap.com") => {
            v.set_host(Some(&format!("www.{site}"))).ok()?;
        }
        _ => {}
    }
    Some(v)
}
#[must_use]
pub fn link_id(u: &Url) -> Option<String> {
    canonical(u).map(Into::into)
}
