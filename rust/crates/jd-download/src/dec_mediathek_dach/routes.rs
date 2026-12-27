use super::{Url, on_domain, rx};

pub const ALL_DOMAINS: &[&str] = &[
    "ardmediathek.de",
    "daserste.de",
    "sandmann.de",
    "wdr.de",
    "sportschau.de",
    "wdrmaus.de",
    "eurovision.de",
    "sputnik.de",
    "mdr.de",
    "ndr.de",
    "tagesschau.de",
    "swrfernsehen.de",
    "swr.de",
    "ard.de",
    "ardaudiothek.de",
    "ardsounds.de",
    "arte.tv",
    "arte.fr",
    "br.de",
    "frankenfernsehen.tv",
    "baden-tv.com",
    "muenchen.tv",
    "tvingolstadt.de",
    "niederbayerntv.de",
    "kika.de",
    "kurz.zdf.de",
    "zdf.de",
    "logo.de",
    "zdfheute.de",
    "3sat.de",
    "phoenix.de",
    "maithinkx.de",
    "tvthek.orf.at",
    "orf.at",
    "atv.at",
];

pub(super) fn allowed(host: &str) -> bool {
    ALL_DOMAINS.iter().any(|d| on_domain(host, d))
}

#[must_use]
pub fn site_host(url: &Url) -> Option<&'static str> {
    let h = url.host_str()?;
    if !matches!(url.scheme(), "http" | "https")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let d = ALL_DOMAINS.iter().copied().find(|d| on_domain(h, d))?;
    let sub = h.strip_suffix(d)?.trim_end_matches('.');
    let www = matches!(sub, "" | "www");
    let word = sub.is_empty() || rx!(r"^[a-z0-9_]+$").is_match(sub);
    let p = url.path();
    if p.len() < 2 {
        return None;
    }
    let valid = match d {
        "ard.de" => word && !sub.is_empty() && rx!(r"^/\w+/?$").is_match(p),
        "kurz.zdf.de" | "maithinkx.de" => (sub.is_empty() || d == "maithinkx.de" && www) && rx!(r"^/\w+/?$").is_match(p),
        "ardmediathek.de" | "wdrmaus.de" | "orf.at" => word,
        "tvthek.orf.at" => sub.is_empty() || www && rx!(r"^/(?:index\.php/)?(?:programs?|topic|profile)/.+").is_match(p),
        "wdr.de" if sub.starts_with("deviceids-") => rx!(r"^deviceids-[a-z0-9-]+$").is_match(sub) && rx!(r"^/ondemand/\d+/\d+\.js$").is_match(p),
        "daserste.de" | "wdr.de" | "sportschau.de" | "eurovision.de" | "sputnik.de" | "mdr.de" | "ndr.de" | "tagesschau.de" => word && (d != "mdr.de" || www) && rx!(r"\.html$").is_match(p),
        "ardaudiothek.de" | "ardsounds.de" => www && rx!(r"^/(?:sendung|episode)/(?:[\w-]+/)*(?:\d+|urn:ard:[a-z]+:[a-fA-F0-9]+)/?$").is_match(p),
        "arte.tv" | "arte.fr" => www && rx!(r"^/(?:[a-z]{2}/videos/(?:\d+-\d+-[A-Z]+|RC-\d+)(?:/[a-z0-9-]*)?/?|embeds/[a-z]{2}/\d+-\d+-[A-Z]+)$").is_match(p),
        "br.de" => www && rx!(r"^/mediathek/podcast/[\w-]+/(?:[\w-]+/)?\d+/?$").is_match(p),
        "frankenfernsehen.tv" | "baden-tv.com" | "muenchen.tv" | "tvingolstadt.de" | "niederbayerntv.de" => rx!(r"^[a-z0-9]*$").is_match(sub) && rx!(r"^/mediathek/video/[^/]+/?$").is_match(p),
        "kika.de" => www && rx!(r"^/.*/videos/(?:filme/)?.+").is_match(p),
        "3sat.de" => www && rx!(r"^/(?:.+/[\w-]+\.html|uri/(?:syncvideoimport_beitrag_\d+|transfer_SCMS_[a-f0-9-]+|[a-z0-9-]+))$").is_match(p),
        "phoenix.de" => www && rx!(r"^/(?:.*?-\d+\.html.*|podcast/[A-Za-z0-9]+/video/rss\.xml)$").is_match(p),
        "atv.at" => www && rx!(r"(?i)^/(?:[\w-]+/[\w-]+/[dv]\d+/|tv/(?:[a-z0-9-]+/){3}[a-z0-9-]+/?)$").is_match(p),
        _ => www,
    };
    valid.then_some(d)
}
#[must_use]
pub fn is_container(url: &Url) -> bool {
    site_host(url).is_some()
}
#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    site_host(url)?;
    let mut u = url.clone();
    u.set_scheme("https").ok()?;
    u.set_fragment(None);
    Some(u)
}
#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    canonical(url).map(Into::into)
}
