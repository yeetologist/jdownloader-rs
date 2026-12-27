use super::{Url, on_domain, rx};

pub const ALL_DOMAINS: &[&str] = &[
    "wikifeet.com",
    "wikifeetx.com",
    "wittytv.it",
    "wnacg.org",
    "wolfstream.tv",
    "aparat.cam",
    "wolfstream.top",
    "worldstarhiphop.com",
    "worldstar.com",
    "hoerbuch.in",
    "hi10anime.com",
    "scene-rls.com",
    "scene-rls.net",
    "cgpersia.com",
    "wunschgutschein.de",
    "wunschgutschein.at",
    "x-art.com",
    "xchina.co",
    "xporn.to",
    "xxxaporn.com",
    "ex.ua",
    "xiaoshenke.net",
    "yande.re",
    "youku.com",
    "video.tudou.com",
    "tudou.com",
    "younow.com",
    "youtv.de",
    "yumpu.com",
    "zaycev.net",
    "zscans.com",
    "zeroscans.com",
    "zophar.net",
    "go.zovo.ink",
    "zovo2.top",
    "zzup.com",
];

pub(super) fn domain(h: &str) -> Option<&'static str> {
    ALL_DOMAINS.iter().copied().find(|d| on_domain(h, d))
}
pub(super) fn family(d: &'static str) -> &'static str {
    match d {
        "wikifeetx.com" => "wikifeet.com",
        "aparat.cam" | "wolfstream.top" => "wolfstream.tv",
        "worldstar.com" => "worldstarhiphop.com",
        "scene-rls.net" => "scene-rls.com",
        "wunschgutschein.at" => "wunschgutschein.de",
        "video.tudou.com" | "tudou.com" => "youku.com",
        "zeroscans.com" => "zscans.com",
        "zovo2.top" => "go.zovo.ink",
        _ => d,
    }
}

fn accepts(d: &str, p: &str) -> bool {
    let re = match d {
        "wikifeet.com" | "wikifeetx.com" => {
            return !rx!(r"^/(photos|videos|privacy|upload|rules)").is_match(p)
                && rx!(r"^/[\w-]").is_match(p);
        }
        "wittytv.it" => rx!(r"^/[^/]+/.+"),
        "wnacg.org" => rx!(r"^/(download|photos)-index-aid-\d+\.html$"),
        "wolfstream.tv" | "aparat.cam" | "wolfstream.top" => rx!(r"^/u/[a-zA-Z0-9]+$"),
        "worldstarhiphop.com" | "worldstar.com" => rx!(
            r"^/(video\d*\.php\?v=[a-zA-Z0-9]+|videos/[A-Za-z0-9]+/[a-z0-9-]+|embed/\d+|featured/\d+)$"
        ),
        "hoerbuch.in" => rx!(r"^/blog\.php\?id=\d+$"),
        "hi10anime.com" => rx!(r"^/\?page_id=.+"),
        "scene-rls.com" | "scene-rls.net" => {
            return !rx!(r"^/(category|releases|contact|wp-json)/").is_match(p)
                && rx!(r"^/[\w/-]+$").is_match(p);
        }
        "cgpersia.com" => rx!(r"^/\d+/\d+/[^/$]+\.html?$"),
        "wunschgutschein.de" | "wunschgutschein.at" => rx!(r"^/merchantcode/[a-f0-9]{32}$"),
        "x-art.com" => rx!(r"^/.+"),
        "xchina.co" => rx!(r"^/(photo|video)/id-[a-f0-9]+\.html$"),
        "xporn.to" => rx!(r"^/video/[\w-]+/?$"),
        "xxxaporn.com" => rx!(r"^/\d+/[\w-]+\.html$"),
        "ex.ua" => rx!(r"^/get/\d+/\d+$"),
        "xiaoshenke.net" => rx!(r"^/video(h|videotr|x)/[a-f0-9]+$"),
        "yande.re" => rx!(r#"^/post\?tags=[^<>"/]+$"#),
        "youku.com" => rx!(r"^/v_show/id_[A-Za-z0-9=]+(?:\.html)?$"),
        "video.tudou.com" => rx!(r"^/v/[A-Za-z0-9=]+$"),
        "tudou.com" => rx!(r"^/programs/view/[A-Za-z0-9_-]+/?$"),
        "younow.com" => rx!(r"^/[^/]+(?:/\d+)?$"),
        "youtv.de" => rx!(r"^/videorekorder"),
        "yumpu.com" => rx!(
            r"(?i)^/(?:[a-z]{2}/document/read/\d+/[a-z0-9-]+|[\w-]+/[a-z]{2}/issue/\d+-[\w-]+(?:/read)?)$"
        ),
        "zaycev.net" => rx!(r"^/artist/\d+(?:\?page=\d+)?$"),
        "zscans.com" | "zeroscans.com" => rx!(r"^/comics/[a-z0-9-]+(?:/\d+)?$"),
        "zophar.net" => {
            return !p.starts_with("/download_file")
                && rx!(r#"^/[^<>"/]+/[^<>"/]+(?:/[^<>"/]+)?\.html$"#).is_match(p);
        }
        "go.zovo.ink" | "zovo2.top" => rx!(r"^/[a-zA-Z0-9]{5,}$"),
        "zzup.com" => {
            rx!(r"^/content/[a-zA-Z0-9_/+=%-]+/[\w-]+/[a-zA-Z0-9_/+=%-]+/(page-\d+|index)\.html$")
        }
        _ => return false,
    };
    re.is_match(p)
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
    let d = domain(h)?;
    let prefix = h.strip_suffix(d)?;
    let valid = match family(d) {
        "wikifeet.com" | "xchina.co" | "zzup.com" => {
            rx!(r"^(?:\w+\.)?$").is_match(prefix)
                && !(family(d) == "wikifeet.com"
                    && (prefix.starts_with("pics") || prefix == "thumbs."))
        }
        "wunschgutschein.de" => prefix == "app.",
        "scene-rls.com" => matches!(prefix, "" | "www." | "nfo."),
        "xporn.to" | "go.zovo.ink" => prefix.is_empty(),
        "youku.com" => match d {
            "youku.com" => prefix == "v.",
            "video.tudou.com" => prefix.is_empty(),
            _ => matches!(prefix, "" | "www."),
        },
        "xxxaporn.com" | "ex.ua" => u.scheme() == "http" && matches!(prefix, "" | "www."),
        _ => matches!(prefix, "" | "www."),
    };
    (valid && accepts(d, &u[url::Position::BeforePath..url::Position::AfterQuery])).then_some(d)
}
#[must_use]
pub fn is_container(u: &Url) -> bool {
    site_host(u).is_some()
}
#[must_use]
pub fn canonical(u: &Url) -> Option<Url> {
    let site = family(site_host(u)?);
    let mut v = u.clone();
    if !matches!(site, "xxxaporn.com" | "ex.ua") {
        v.set_scheme("https").ok()?;
    }
    if site != "wikifeet.com" || !u.fragment().is_some_and(|s| rx!(r"^pid=\d+$").is_match(s)) {
        v.set_fragment(None);
    }
    match site {
        "wnacg.org" => v.set_path(&u.path().replacen("/photos-", "/download-", 1)),
        "zzup.com" => v = v.join("index.html").ok()?,
        "x-art.com"
            if !u.path().starts_with("/members/") && !u.path().starts_with("/download/") =>
        {
            v.set_path(&format!("/members{}", u.path()));
        }
        _ => {}
    }
    Some(v)
}
#[must_use]
pub fn link_id(u: &Url) -> Option<String> {
    canonical(u).map(Into::into)
}
