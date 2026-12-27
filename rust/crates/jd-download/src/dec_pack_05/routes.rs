use super::{Url, is_auto_container, is_ftp, on_domain, rx};

macro_rules! sites {
    ($($domain:literal => $pattern:literal),+ $(,)?) => {
        pub const ALL_DOMAINS: &[&str] = &[$($domain),+];
        pub(super) fn scope(site: &str) -> fn(&str) -> bool {
            if matches!(site, "gdflix.co" | "gdflix.cc") {
                return |h| on_domain(h,"gdflix.co") || on_domain(h,"gdflix.cc");
            }
            if site.starts_with("fsiblog") {
                return |h| ALL_DOMAINS.iter().any(|d| d.starts_with("fsiblog") && on_domain(h,d));
            }
            match site {
                $($domain => |host| on_domain(host, $domain),)+
                _ => |_| false,
            }
        }
        fn matches_site(site: &str, raw: &str) -> bool {
            match site {
                $($domain => rx!($pattern).is_match(raw),)+
                _ => false,
            }
        }
    }
}

sites! {
    "file2.me" => r"^(?:[a-z0-9]+\.)?file2\.me/d/[a-z0-9]+$",
    "filehippo.com" => r"^(?:www\.)?update\.filehippo\.com/(?:[a-z]{2}/)?update/check/[a-z0-9-]+/detailed$",
    "file.karelia.ru" => r"^(?:www\.)?file\.karelia\.ru/[a-z0-9]+/$",
    "file.sampo.ru" => r"^(?:www\.)?file\.sampo\.ru/[a-z0-9]+/$",
    "filesmonster.com" => r"^(?:www\.)?filesmonster\.com/(?:download\.php\?id=[\w-]+(?:&wbst=[^&]+)?|player/v\d+/video/[\w-]+|dl/[\w-]+/free/.+)$",
    "filmpalast.to" => r"^(?:www\.)?filmpalast\.to/stream/[a-z0-9-]+$",
    "5mod-file.ru" => r"^(?:www\.)?5mod-file\.ru/download/file/\d+\.php$",
    "fkbae.to" => r"^(?:www\.)?fkbae\.to/(?:\d+/|snstr(?:hls)?\.php\?fileid=[a-z0-9]+)$",
    "flashget.com" => r"^flashget://.+",
    "fotograf.de" => r"^[\w-]+\.fotograf\.de/[^/]+$",
    "4players.de" => r"^(?:www\.)?4players\.de/\S*/download/\d+/(?:[01]/)?index\.html?$",
    "free-loops.com" => r"^(?:www\.)?free-loops\.com/\d+[a-z0-9-]+\.html$",
    "freemoviesfull.cc" => r"^(?:www\.)?freemoviesfull\.cc/watch-tv/[a-z0-9-]+-\d+\.\d+$",
    "firsturl.de" => r"^[\w.]*firsturl\.de/[a-z0-9]{7}$",
    "fsiblogx.com" => r"^(?:www\.)?fsiblogx\.com/[a-z0-9-]+/[a-z0-9-]+/?$",
    "fsiblog.club" => r"^(?:www\.)?fsiblog\.club/[a-z0-9-]+/[a-z0-9-]+/?$",
    "fsiblog2.com" => r"^(?:www\.)?fsiblog2\.com/[a-z0-9-]+/[a-z0-9-]+/?$",
    "fsiblog3.club" => r"^(?:www\.)?fsiblog3\.club/[a-z0-9-]+/[a-z0-9-]+/?$",
    "funimation.com" => r"^www\.funimation\.com/shows/[a-z0-9-]+/[a-z0-9-]+.*$",
    "furaffinity.net" => r"^(?:www\.)?furaffinity\.net/(gallery|scraps|user)/[^/?]+(?:/folder/\d+(?:/[^/?]+)?)?/?$",
    "fuskator.com" => r"^(?:www\.)?fuskator\.com/(thumbs|expanded)/[^/]+/[^/]+\.html$",
    "gamebanana.com" => r"^gamebanana\.com/(?:mods/(?:download/)?\d+(?:#.*)?|linkfilter\?url=https?%3a%2f%2f.+)$",
    "gamestar.de" => r"^(?:www\.)?gamestar\.de/videos/.+$",
    "gaskrank.tv" => r"^(?:www\.)?gaskrank\.tv/tv/.*?/(?:filme[^/]+\.htm)?$",
    "gayfilesmonster.com" => r"^(?:www\.)?gayfilesmonster\.com/(?:video/go\.php\?file=[a-z0-9_/+=%-]+|[^/]+/video/[^/]+\.html)$",
    "gdflix.co" => r"^(?:[\w-]+\.)?gdflix\.co/file/[a-z0-9]+$",
    "gdflix.cc" => r"^(?:[\w-]+\.)?gdflix\.cc/file/[a-z0-9]+$",
    "uploadonall.com" => r"^(?:www\.)?uploadonall\.com/(?:(?:download|files)/|download\.php\?uid=)[a-z0-9]{8}$",
    "noriskdomain.com" => r"^(?:www\.)?noriskdomain\.com/[a-f0-9]{32}/analyze\?u=[a-z0-9_/+=%-]+$",
    "hbrowse.com" => r"^(?:\w+\.)?hbrowse\.com/redirect/[a-z0-9_/+=%-]+$",
    "bookgn.com" => r"^(?:www\.)?bookgn\.com/engine/go\.php\?url=[a-z0-9_/+=%-]+$",
    "vip-files.net" => r"^(?:www\.)?vip-files\.net/download\.php\?e=[a-z0-9_/+=%-]+$",
    "psdkeys.com" => r"^(?:www\.)?psdkeys\.com/engine/go\.php\?url=[a-z0-9_/+=%-]+$",
    "hovatek.com" => r"^(?:www\.)?hovatek\.com/redirectcode\.php\?link=[a-z0-9_/+=%-]+$",
    "ctvout.buzz" => r"^(?:www\.)?ctvout\.buzz/#[a-z0-9_/+=%-]+$",
}

#[must_use]
pub fn site_host(u: &Url) -> Option<&'static str> {
    if u.scheme() == "flashget" && matches_site("flashget.com", u.as_str()) {
        return Some("flashget.com");
    }
    if !matches!(u.scheme(), "http" | "https")
        || u.port().is_some()
        || !u.username().is_empty()
        || u.password().is_some()
    {
        return None;
    }
    let h = u.host_str()?;
    let site = ALL_DOMAINS.iter().copied().find(|d| on_domain(h, d))?;
    if (site == "firsturl.de" && u.path().eq_ignore_ascii_case("/kontakt"))
        || (site == "vip-files.net" && u.scheme() != "http")
        || (site == "funimation.com" && u.scheme() != "https")
        || (site.starts_with("fsiblog")
            && rx!(r"/(?:page|category|tag|wp-admin|wp-content|wp-includes)(?:/|$)")
                .is_match(u.path()))
    {
        return None;
    }
    matches_site(site, &u[url::Position::BeforeHost..]).then_some(site)
}

#[must_use]
pub fn is_container(u: &Url) -> bool {
    site_host(u).is_some() || is_ftp(u) || is_auto_container(u)
}

#[must_use]
pub fn canonical(u: &Url) -> Option<Url> {
    if is_ftp(u) || is_auto_container(u) {
        return Some(u.clone());
    }
    let site = site_host(u)?;
    let mut v = u.clone();
    if matches!(site, "flashget.com" | "vip-files.net" | "ctvout.buzz") {
        return Some(v);
    }
    v.set_scheme("https").ok()?;
    v.set_fragment(None);
    match site {
        "file.sampo.ru" | "file.karelia.ru" => v.set_host(Some("file.karelia.ru")).ok()?,
        "filehippo.com" => v.set_path(&rx!(r"^/(es|en|pl|jp|de)/").replace_all(u.path(), "/")),
        "gamebanana.com" => v.set_path(&u.path().replace("/mods/download/", "/mods/")),
        "furaffinity.net" => v.set_path(u.path().trim_end_matches('/')),
        "filesmonster.com" if u.path().starts_with("/player/") => {
            let id = u.path().rsplit('/').next()?;
            v.set_path("/download.php");
            v.set_query(Some(&format!("id={id}")));
        }
        _ => {}
    }
    Some(v)
}

#[must_use]
pub fn link_id(u: &Url) -> Option<String> {
    canonical(u).map(Into::into)
}
