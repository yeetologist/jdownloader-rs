use super::{ALL_DOMAINS, Url, on_domain, rx};

#[must_use]
pub fn site_host(url: &Url) -> Option<&'static str> {
    let host = url.host_str()?;
    let domain = ALL_DOMAINS.iter().copied().find(|d| on_domain(host, d))?;
    let sub = host.strip_suffix(domain)?;
    let ok = match domain {
        "e-hentai.org" | "exhentai.org" | "tbib.org" | "booru.org" | "safebooru.org" => {
            sub.matches('.').count() <= 1
        }
        "sketch.pixiv.net" => sub.is_empty(),
        "sankakucomplex.com" => matches!(sub, "" | "www." | "beta." | "chan."),
        _ => matches!(sub, "" | "www."),
    };
    ok.then_some(domain)
}

#[must_use]
pub fn is_container(url: &Url) -> bool {
    if !matches!(url.scheme(), "https" | "http")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return false;
    }
    let path = url.path().trim_end_matches('/');
    let raw = &url[url::Position::BeforePath..url::Position::AfterQuery];
    match site_host(url) {
        Some("e-hentai.org" | "exhentai.org") => {
            rx!(r"^/(g|mpv)/\d+/[a-z0-9]+(?:/|$)").is_match(path)
        },
        Some("nhentai.to" | "nhentai.net" | "nhentai.xxx" | "hitomila.to") => {
            rx!(r"^/g/\d+$").is_match(path)
        },
        Some("hitomi.la") => {
            rx!(r"^/(?:(?:galleries|reader)/\d+|[^/]+/.*?-\d+)\.html$").is_match(path)
        },
        Some("pixiv.net") => {
            rx!(r"^/(?:[a-z]{2}/)?(?:artworks/\d+|member_illust\.php\?mode=[a-z0-9]+&illust_id=\d+|users/\d+(?:/(?:artworks|illustrations|manga|bookmarks/artworks))?)/?(?:[?&]|$)").is_match(raw)
        },
        Some("sketch.pixiv.net") => {
            rx!(r"^/@[^/]+$").is_match(path)
        },
        Some("danbooru.donmai.us") => {
            rx!(r"^/posts\?(?:page=\d+&)?tags=[^&=?/<>]+").is_match(raw)
        },
        Some("gelbooru.com") => {
            rx!(r"^/index\.php\?page=post&s=list&tags=.+").is_match(raw)
        },
        Some("rule34.xxx") => {
            rx!(r"^/index\.php\?page=post&s=(?:view&id=\d+|list&tags=.+)").is_match(raw)
        },
        Some("xbooru.com") => {
            rx!(r"^/index\.php\?page=post&s=list&tags=[a-z0-9_]+").is_match(raw)
        },
        Some("tbib.org" | "safebooru.org" | "booru.org") => {
            rx!(r"^/.*?index\.php\?page=post&s=list&tags=[a-z0-9_-]+").is_match(raw)
        },
        Some("rule34.paheal.net") => {
            rx!(r"^/post/(list/[\w.%!-]+|view)/\d+$").is_match(path)
        },
        Some("sankakucomplex.com") => {
            rx!(r"^/(?:[a-z]{2,3}/)?(?:books/[a-z0-9]+|books\?tags=.+|(?:posts)?\?.+)").is_match(raw)
        },
        Some("mangadex.org" | "mangadex.cc") => {
            rx!(r"^/(chapter|title)/[a-f0-9-]+(?:/|$)").is_match(path)
        },
        Some("hentai-foundry.com") => {
            rx!(r"^/(pictures/user/[\w-]+(?:/scraps)?(?:/\d+)?|user/[\w-]+/(profile|faves/pictures))$").is_match(path)
        },
        Some("hentai2read.com") => {
            rx!(r"^/[a-z0-9]+[-_][a-z0-9_-]+(?:/\d+)?$").is_match(path) && !rx!(r"^/(hentai-list|wp-content|hentai-search|tag-doujnshi)(/|$)").is_match(path)
        },
        Some("hentairead.com") => {
            rx!(r"^/hentai/[^/]+$").is_match(path)
        },
        Some("webtoons.com") => {
            rx!(r"^/[a-z-]+/[^/]+/[^/]+/(?:[^/]+/viewer\?title_no=\d+&episode_no=\d+|list\?title_no=\d+)").is_match(raw)
        },
        Some("open3dlab.com" | "smutba.se" | "sfmlab.com") => {
            rx!(r"^/(project/[a-f0-9-]+|user/\d+)$").is_match(path)
        },
        Some("getcomics.org" | "getcomics.info") => {
            rx!(r"^/share/uploads/\d+/\d+/[\w-]+\.txt$").is_match(path) || (!path.starts_with("/share/") && !path.starts_with("/page/") && rx!(r"^/[^/]+/.+").is_match(path))
        },
        Some("azcomix.me" | "viewcomics.org" | "viewcomics.me" | "viewcomics.co") => {
            rx!(r"^/[\w-]+/issue-[\w-]+$").is_match(path)
        },
        _ => false,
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
    Some(out)
}
#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    Some(canonical(url)?.into())
}
