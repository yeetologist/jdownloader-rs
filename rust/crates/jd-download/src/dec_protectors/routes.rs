use super::{Url, on_domain, rx};

pub const ALL_DOMAINS: &[&str] = &[
    "3download.safelinking.net",
    "deni1743-safelink.tk",
    "downl.ink",
    "f95zone.to",
    "filecrypt.cc",
    "filecrypt.co",
    "filecrypt.to",
    "get-to.link",
    "guard.link",
    "hubcloud.foo",
    "keeplinks.co",
    "keeplinks.eu",
    "keeplinks.me",
    "keeplinks.org",
    "kprotector.com",
    "lbx.mobi",
    "lbx.so",
    "lbx.to",
    "link.tl",
    "linkbox.cloud",
    "linkbox.fun",
    "linkbox.to",
    "linkbox.zone",
    "linkcrypter.xyz",
    "linkguard.org",
    "linkhub.icu",
    "lnk.news",
    "lnk.parts",
    "lnk.snahp.eu",
    "lnkload.com",
    "locknex.com",
    "multi.hotshare.biz",
    "nexushd2urlprotector.tytung.com",
    "nsad.xcarlos.safelinking.net",
    "protect-mylinks.com",
    "protect.mmportal.info",
    "pubiza.com",
    "rapidcrypt.net",
    "safelinkconverter.com",
    "safelinking.com",
    "safelinking.mobi",
    "safelinking.net",
    "sflk.in",
    "sharezweb.com",
    "streamcrypt.net",
    "uploadmagnet.com",
    "vault.vhsclub.com",
];

pub(super) fn family(host: &str) -> Option<&'static str> {
    let plain = host.strip_prefix("www.").map_or(host, |v| v);
    Some(match plain {
        "filecrypt.cc" | "filecrypt.co" | "filecrypt.to" => "filecrypt.cc",
        "keeplinks.org" | "keeplinks.me" | "keeplinks.co" | "keeplinks.eu" => "keeplinks.org",
        "safelinking.net"
        | "3download.safelinking.net"
        | "deni1743-safelink.tk"
        | "nexushd2urlprotector.tytung.com"
        | "nsad.xcarlos.safelinking.net"
        | "protect.mmportal.info"
        | "safelinking.com"
        | "safelinking.mobi"
        | "vault.vhsclub.com"
        | "sflk.in" => "safelinking.net",
        "linkguard.org" | "guard.link" => "linkguard.org",
        "linkbox.to" | "linkbox.zone" | "sharezweb.com" | "linkbox.cloud" | "linkbox.fun"
        | "lbx.mobi" => "linkbox.to",
        "lbx.to" | "lbx.so" => "lbx.to",
        "uploadmagnet.com" | "multi.hotshare.biz" => "uploadmagnet.com",
        "link.tl" | "lnkload.com" | "lnk.parts" | "lnk.news" | "pubiza.com" => "link.tl",
        _ if on_domain(host, "streamcrypt.net") => "streamcrypt.net",
        _ if rx!(r"^[a-z0-9]+\.safelinkconverter\.com$").is_match(host) => "safelinkconverter.com",
        _ if rx!(r"^[a-z]{2}\.").is_match(host) && family_linkbox(host) => "linkbox.to",
        _ => ALL_DOMAINS.iter().copied().find(|d| *d == plain)?,
    })
}

fn family_linkbox(host: &str) -> bool {
    matches!(
        host.split_once('.').map(|(_, d)| d),
        Some(
            "linkbox.to"
                | "linkbox.zone"
                | "sharezweb.com"
                | "linkbox.cloud"
                | "linkbox.fun"
                | "lbx.mobi"
        )
    )
}

#[must_use]
pub fn site_host(url: &Url) -> Option<&'static str> {
    if url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || !matches!(url.scheme(), "http" | "https")
    {
        return None;
    }
    let host = url.host_str()?;
    let site = family(host)?;
    let p = url.path();
    let q = &url[url::Position::BeforePath..url::Position::AfterQuery];
    let valid = match site {
        "filecrypt.cc" => {
            rx!(r"^/Container/[a-z0-9]{10,16}(?:\.html)?(?:\?mirror=[0-9]+)?$").is_match(q)
        }
        "keeplinks.org" | "kprotector.com" => rx!(r"^/(p\d*|d)/[a-z0-9]+$").is_match(p),
        "safelinking.net" if on_domain(host, "sflk.in") => {
            host == "sflk.in" && rx!(r"^/[a-z0-9]{10}$").is_match(p)
        }
        "safelinking.net" => rx!(concat!(
            r#"^/(?:(?:p|d(?:/com)?)/[a-z0-9]{10}|[a-f0-9]{10}|(?:(?:p|d(?:/com)?)/)"#,
            r#"?(?-i:[123456789abcdefghijklmnopqrstuwxyzABCDEFGHIJKLMNPQRSTUWXYZ]{7}))$"#
        ))
        .is_match(p),
        "lnk.snahp.eu" => rx!(r"^/[^/]+$").is_match(p),
        "linkguard.org" => rx!(r"^/folder/[a-f0-9]{8}$").is_match(p),
        "locknex.com" => rx!(r"^/container/[0-9]+$").is_match(p),
        "protect-mylinks.com" => rx!(r#"^/(?:decrypt(?:\.php)?\?|f\?|v(?:\.php)?\?auth=[a-f0-9]{40}&l=[0-9]+&)i=[a-f0-9]{16}$"#)
        .is_match(q),
        "rapidcrypt.net" => rx!(r"^/[^/]+/[a-z0-9]+$").is_match(p),
        "streamcrypt.net" => {
            rx!(r"^/(?:hoster\.[\w.]+\.php\?id=|[^/]+/)[a-z0-9]+(?:-\d+x\d+\.html)?$").is_match(q)
        }
        "linkbox.to" => rx!(r"^/(a/[dfis]/[a-z0-9]+(?:\?pid=[0-9]+)?|f/[a-z0-9]+)$").is_match(q),
        "lbx.to" => rx!(r"^/[dfis]/[a-z0-9]+$").is_match(p),
        "safelinkconverter.com" => rx!(r"^/index\.php\?id=[a-z0-9_/+=%-]+(&.*)?$").is_match(q),
        "uploadmagnet.com" => rx!(r"^/(?:[a-z0-9]{1,2}_)?[a-z0-9]{12}$").is_match(p),
        "hubcloud.foo" => rx!(r"^/drive/[a-z0-9]{10,}$").is_match(p),
        "f95zone.to" => {
            rx!(r"^/(masked/.+|threads/(?:[^/]+\.)?\d+/(?:(?:page|post)-\d+)?)$").is_match(p)
        }
        "linkcrypter.xyz" => rx!(r"^/links/(?:captcha-verify/)?[a-f0-9-]+/?$").is_match(p),
        "linkhub.icu" => rx!(r"^/(view|get)/[a-z0-9]+$").is_match(p),
        "link.tl" => {
            rx!(r"^/[a-z0-9-]{4,}$").is_match(p)
                && !rx!(r"^/(login|payout-rates|register)").is_match(p)
        }
        "downl.ink" => rx!(r"(?-i)^/[a-f0-9]{6,}$").is_match(p),
        "get-to.link" => rx!(r"^/[a-z0-9-]+(?:/\?id=[a-z0-9_/+=%-]+)?$").is_match(q),
        _ => false,
    };
    valid.then_some(site)
}

#[must_use]
pub fn is_container(url: &Url) -> bool {
    site_host(url).is_some()
}

#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    let site = site_host(url)?;
    let mut u = url.clone();
    u.set_scheme("https").ok()?;
    u.set_fragment(None);
    match site {
        "filecrypt.cc" if !u.path().to_ascii_lowercase().ends_with(".html") => {
            u.set_path(&format!("{}.html", url.path()));
        }
        "keeplinks.org" => u.set_host(Some(site)).ok()?,
        "link.tl"
            if matches!(
                url.host_str()?.trim_start_matches("www."),
                "pubiza.com" | "lnk.parts"
            ) =>
        {
            u.set_host(Some(site)).ok()?;
        }
        "lbx.to" => return Url::parse(&format!("https://www.linkbox.to/a{}", url.path())).ok(),
        _ => {}
    }
    Some(u)
}

#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    canonical(url).map(Into::into)
}
