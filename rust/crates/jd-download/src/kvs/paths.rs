use super::{ALL_SITES, DOMAINS, Link, Site, Url, UrlKind, rx};
use crate::hostweb::text::Pattern;
use std::{collections::HashMap, sync::LazyLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Standard,
    Numeric,
    Slug,
    Root,
    All,
    Dash,
    Anysex,
    VideosId,
    Cartoon,
    Watch,
    OptionalSlug,
    International,
    LooseSlug,
    Singular,
    Mixed,
    LeadingId,
    Taboo,
    VideoId,
    PornMovies,
    Nested,
    SingularSlug,
    OptionalId,
    Php,
    View,
    Arabic,
    Html,
    Short,
    Sun,
    ShortSlug,
    Movies,
    Hyphen,
    LooseRoot,
    DashHtml,
    Category,
    VideosHtml,
    Tube,
}

static INDEX: LazyLock<HashMap<&str, &Site>> = LazyLock::new(|| {
    ALL_SITES
        .iter()
        .flat_map(|site| site.domains.iter().map(move |&domain| (domain, site)))
        .collect()
});

pub(super) fn lookup(host: &str) -> Option<(&'static str, &'static Site)> {
    let lowercase = host.trim_end_matches('.').to_ascii_lowercase();
    let mut suffix = lowercase.as_str();
    loop {
        if let Some((&domain, &site)) = INDEX.get_key_value(suffix) {
            return Some((domain, site));
        }
        suffix = suffix.split_once('.')?.1;
    }
}

pub(super) fn page_site(url: &Url) -> Option<(&'static str, &'static Site)> {
    let host = url.host_str()?.trim_end_matches('.');
    let (domain, site) = lookup(host)?;
    let prefix = host.strip_suffix(domain)?;
    if !matches!(prefix, "" | "www.") {
        let sub = prefix.strip_suffix('.')?;
        let allowed = matches!(
            site.shape,
            Shape::Standard
                | Shape::Numeric
                | Shape::Slug
                | Shape::Root
                | Shape::All
                | Shape::International
                | Shape::Mixed
                | Shape::LeadingId
                | Shape::View
        ) || matches!(site.class, "OkXxx" | "HdtubePorn" | "SexvidXxx")
            || (site.shape == Shape::Movies && sub == "m");
        if !allowed || site.host == DOMAINS[0] || !rx!(r"^\w+$").is_match(sub) {
            return None;
        }
    }
    Some((domain, site))
}

fn pattern(shape: Shape, path: &str) -> &'static Pattern {
    use Shape::{
        All, Anysex, Arabic, Cartoon, Category, Dash, DashHtml, Html, Hyphen, International,
        LeadingId, LooseRoot, LooseSlug, Mixed, Movies, Nested, Numeric, OptionalId, OptionalSlug,
        Php, PornMovies, Root, Short, ShortSlug, Singular, SingularSlug, Slug, Standard, Sun,
        Taboo, Tube, VideoId, VideosHtml, VideosId, View, Watch,
    };
    match shape {
        Standard | All if rx!(r"^/(?:[a-z]{2}/)?videos?/\d+/[^/]").is_match(path) => {
            rx!(r"^/(?:[a-z]{2}/)?videos?/(?P<id>\d+)/(?P<slug>[\w-]+)/?$")
        }
        Standard | Slug => rx!(r"^/(?:[a-z]{2}/)?videos?/(?P<slug>[\w-]+)/?$"),
        All if rx!(r"^/(?:[a-z]{2}/)?videos?/").is_match(path) => {
            rx!(r"^/(?:[a-z]{2}/)?videos?/(?P<slug>[\w-]+?)(?:-(?P<id>\d+)(?:\.html)?)?/?$")
        }
        All if rx!(r"^/\d+/?$").is_match(path) => pattern(Numeric, path),
        All if rx!(r"^/(?:[a-z]{2}/)?\d+/").is_match(path) => pattern(Mixed, path),
        All => rx!(r"^/(?:[a-z]{2}/)?(?:(?P<id>\d+)-)?(?P<slug>[a-z0-9-]+)(?:\.html)?/?$"),
        Root => rx!(r"^/(?:[a-z]{2}/)?(?P<slug>[a-z0-9-]+)/?$"),
        Anysex if !rx!(r"^/video/").is_match(path) => rx!(r"^/(?P<id>\d+)/?$"),
        Numeric => rx!(r"^/(?P<id>\d+)/?$"),
        Anysex | Singular | Php => rx!(r"^/video/(?P<id>\d+)/(?P<slug>[\w-]+)/?$"),
        Dash => rx!(r"^/videos/(?P<id>\d+)-(?P<slug>[a-z0-9-]+)/?$"),
        DashHtml => rx!(r"^/videos/(?P<id>\d+)-(?P<slug>[a-z0-9-]+)\.html/?$"),
        VideosId => rx!(r"^/videos/(?P<id>\d+)/?$"),
        Cartoon => rx!(r"^/video(?P<id>\d+)/(?P<slug>[a-z0-9-]+)/?$"),
        Watch => rx!(r"^/watch/(?P<slug>[a-z0-9-]+?)(?:-(?P<id>[a-z0-9]+))?/?$"),
        OptionalSlug => rx!(r"^/(?:[a-z]{2}/)?video/(?P<id>\d+)(?:/(?P<slug>[a-z0-9-]+))?/?$"),
        International => rx!(r"^/(?:[a-z]{2}/)?videos?/(?P<id>\d+)/(?P<slug>[^/]+)/?$"),
        LooseSlug => rx!(r"^/videos?/(?P<slug>[^/]+)/?$"),
        Mixed => rx!(r"^/(?:[a-z]{2}/)?(?:videos?/)?(?P<id>\d+)/(?P<slug>[\w-]+)/?$"),
        LeadingId => rx!(r"^/(?:[a-z]{2}/)?(?P<id>\d+)-(?P<slug>[a-z0-9-]+)/?$"),
        Taboo => rx!(r"^/(?:video/)?(?P<slug>[\w-]+)/?$"),
        VideoId => rx!(r"^/video/(?P<id>\d+)/?$"),
        PornMovies => rx!(r"^/porn-movies/(?P<slug>[a-z0-9-]+)/?$"),
        Nested if path.starts_with("/videos/") => {
            rx!(r"^/videos/videos/(?:(?P<id>\d+)/)?(?P<slug>[^/]+)/?$")
        }
        Nested | SingularSlug => rx!(r"^/video/(?P<slug>[a-z0-9-]+)/?$"),
        OptionalId => rx!(r"^/video/(?:(?P<id>\d+)/)?(?P<slug>[a-z0-9-]+)/?$"),
        View => rx!(r"^/(?:vid|view)/(?P<id>\d+)(?:/(?P<slug>[\w-]+))?/?$"),
        Arabic => rx!(r"^/(?P<slug>[a-z0-9%-]+)/?$"),
        Html => rx!(r"^/(?P<slug>[a-z0-9-]+)\.html/?$"),
        Short => rx!(r"^/v/(?P<id>\d+)/?$"),
        Sun if path.starts_with("/videos/") => pattern(VideosId, path),
        Sun => rx!(r"^/v/(?P<id>\d+)/(?P<slug>[a-z0-9-]+)/?$"),
        ShortSlug => rx!(r"^/v/(?P<slug>[^/]+)/?$"),
        Movies => rx!(r"^/movies/(?P<slug>[a-z0-9-]+)/?$"),
        Hyphen => rx!(r"^/video-(?P<id>\d+)/?$"),
        LooseRoot => rx!(r"^/(?:videos?/)?(?P<slug>[^/]+)/?$"),
        Category => rx!(r"^/[a-z0-9-]+/(?P<id>[^/]+)/?$"),
        VideosHtml => rx!(r"^/videos/(?P<slug>[a-z0-9-]+)\.html/?$"),
        Tube => rx!(r"^/tube/videos/(?P<slug>[a-z0-9-]+)/?$"),
    }
}

fn embed(site: &Site, path: &str) -> Option<String> {
    use Shape::{
        Category, Hyphen, LeadingId, Nested, OptionalId, Php, PornMovies, Tube, VideosHtml, View,
        Watch,
    };
    let re = match site.shape {
        Php => rx!(r"^/embed\.php\?id=(\d+)$"),
        Hyphen => rx!(r"^/embed-(\d+)/?$"),
        Nested => rx!(r"^/videos/(?:videos/)?embed/(\d+)/?$"),
        VideosHtml => rx!(r"^/videos/embed/(\d+)/?$"),
        Watch | LeadingId | PornMovies | OptionalId | Category | Tube | View => return None,
        _ if matches!(site.class, "BravopornCom" | "SexvidXxx") => return None,
        _ => rx!(r"^/embed/(\d+)/?$"),
    };
    super::first(re, path)
}

pub(super) fn parse_path(url: &Url, site: &'static Site, domain: &'static str) -> Option<Link> {
    use Shape::{Arabic, Nested, Php, PornMovies, Standard, Tube, Watch};
    let mut path = url.path().to_owned();
    if site.shape == Php && path.eq_ignore_ascii_case("/embed.php") {
        path.push('?');
        path.push_str(url.query()?);
    }
    let mut link = Link {
        site,
        domain,
        path,
        kind: UrlKind::Embed,
        slug: None,
        fuid: None,
    };
    if let Some(id) = embed(site, &link.path) {
        link.fuid = Some(id);
        return Some(link);
    }
    if site.shape == Arabic && rx!(r"^/(?:categories|category|latest-updates|models|most-popular|search|tags?|top-rated|get_file|rss|login-required|signup|login|feedback|terms|dmca|2257)").is_match(&link.path) {
        return None;
    }
    let caps = pattern(site.shape, &link.path).captures(&link.path)?;
    link.slug = caps.name("slug").map(|s| s.as_str().to_owned());
    link.fuid = caps.name("id").map(|s| s.as_str().to_owned());
    if link.fuid.is_none() && matches!(site.shape, Watch | PornMovies | Tube | Nested) {
        link.fuid.clone_from(&link.slug);
    }
    if site.shape == Standard && link.fuid.is_none() {
        let slug = link.slug.as_deref()?;
        if slug.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        if site.host != DOMAINS[0]
            && let Some((name, id)) = slug.rsplit_once('-')
            && !id.is_empty()
            && id.bytes().all(|b| b.is_ascii_digit())
        {
            link.fuid = Some(id.to_owned());
            link.slug = Some(name.to_owned());
        }
    }
    link.kind = if link.fuid.is_some() {
        UrlKind::VideosFuidSlug
    } else {
        UrlKind::VideosSlugOnly
    };
    Some(link)
}
