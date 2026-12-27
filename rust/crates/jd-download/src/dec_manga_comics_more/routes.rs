use super::{ALL_DOMAINS, Url, on_domain, rx};

#[must_use]
pub fn site_host(url: &Url) -> Option<&'static str> {
    let host = url.host_str()?;
    let domain = ALL_DOMAINS.iter().copied().find(|d| on_domain(host, d))?;
    let sub = host.strip_suffix(domain)?;
    let valid = match domain {
        "genshin.hoyoverse.com" => sub.is_empty(),
        "newcomic.info" => rx!(r"^(?:\w+\.)?$").is_match(sub),
        d if fox(d) => rx!(r"^[\w.]*$").is_match(sub),
        _ => matches!(sub, "" | "www."),
    };
    valid.then_some(domain)
}

fn fox(d: &str) -> bool {
    d == "fanfox.net" || d.starts_with("mangafox.")
}

#[must_use]
pub fn is_container(url: &Url) -> bool {
    if !matches!(url.scheme(), "http" | "https")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return false;
    }
    let Some(d) = site_host(url) else {
        return false;
    };
    let p = url.path();
    match d {
        "genshin.hoyoverse.com" => {
            rx!(r"^/(?:[a-z]{2}/)?manga/detail/\d+/?$").is_match(p)
        },
        "manga-tx.com" => {
            url.query().is_none()
                && rx!(r"^/manga/[\w-]+(?:/chapter-[\d.]+)?/?$").is_match(p)
        },
        d if fox(d) => {
            rx!(r"^/manga/[\w-]+/(?:(?:v[a-z\d]+/)?c[\d.]+/?)?$").is_match(p)
        },
        "mangahome.com" | "mangakoi.com" => {
            rx!(r"^/manga/[\w-]+/(?:v\d+/)?c\d+(?:\.\d+)?/?$").is_match(p)
        },
        "mangakakalot.gg" | "mangakakalot.com" => {
            url.query().is_none()
                && rx!(r"^/(?:manga[-/][a-z0-9-]+/?|(?:manga-|chapter/)[\w-]+/chapter[-_]\d+(?:\.\d+)?|manga/[\w-]+/chapter[-_]\d+(?:[.-]\d+)?)$").is_match(p)
        },
        "mangareader.to" => {
            rx!(r"^/(?:read/[a-z\d-]+-\d+/[a-z]{2}/chapter-\d+|[a-z\d-]+-\d+)/?$").is_match(p)
        },
        "mangatown.com" => {
            rx!(r"^/manga/[^/]+/c\d+/(?:\d+\.html)?$").is_match(p)
        },
        d if d.starts_with("union") => {
            rx!(r"^/(?:leitor/[^/]+/[a-z\d.]+[^/\s]*|manga/[a-z\d.-]+)/?$").is_match(p)
        },
        "wiemanga.com" => {
            rx!(r"^/chapter/[^/]+/\d+/?$").is_match(p)
        },
        "comic-walker.com" => {
            rx!(r"^/(viewer|contents/detail)/.+").is_match(p)
        },
        "newcomic.info" => {
            rx!(r"^/[\w.%/-]+$").is_match(p)
        },
        "readallcomics.com" => {
            rx!(r"^/(?:category/)?[^/]+/?$").is_match(p)
        },
        "readcomicsonline.ru" => {
            rx!(r"^/comic/.+").is_match(p)
        },
        "zipcomic.com" => {
            rx!(r"^/[\w-]+-issue-[\w-]+/?$").is_match(p)
        },
        "readmng.com" => {
            rx!(r"^/[^/]+(?:/[\d.a-z]+)?/?$").is_match(p)
                && !rx!(r"^/(new-manga|category|dist|member|noblesse|uploads|latest-releases|hot-manga|cdn-cgi)(/|$)").is_match(p)
        },
        "hentai.animestigma.com" => {
            rx!(r"^/[a-z0-9-]{2,}/?$").is_match(p)
                && !rx!(r"^/(wp-includes|feed|wp-content|site-shutting-down)/?$").is_match(p)
        },
        "hentaidude.com" => {
            p.starts_with("/page/")
                || (p == "/" && url.query().is_none_or(|q| q.starts_with("tid=")))
        },
        "hanime.tv" => {
            rx!(r"^/videos/hentai/[\w-]+/?$").is_match(p)
        },
        "ilikecomix.com" => {
            rx!(r"^/(?:allporn/comics/[\w-]+/[\w-]+|manga/c/[\w-]+(?:/[\w-]+)?|[\w-]+/[\w-]+(?:/page/\d+)?)/?$").is_match(p)
        },
        _ => {
            rx!(r"^/manga/[^/]+/(?:\S*\d+(?:\.\d+|[a-z])?|one-shot)/?$").is_match(p)
        },
    }
}

#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    if !is_container(url) {
        return None;
    }
    let mut out = url.clone();
    out.set_fragment(None);
    out.set_scheme("https").ok()?;
    let host = match site_host(url)? {
        d if fox(d) => "fanfox.net",
        "mangakoi.com" => "mangahome.com",
        "mangakakalot.com" => "mangakakalot.gg",
        _ => return Some(out),
    };
    out.set_host(Some(host)).ok()?;
    Some(out)
}
#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    Some(canonical(url)?.into())
}
