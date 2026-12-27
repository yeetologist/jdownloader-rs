use super::{Url, on_domain, rx};
macro_rules! sites {
    ($($kind:ident => [$($host:literal),+]),+ $(,)?) => {
        pub const ALL_DOMAINS: &[&str] = &[$($($host,)+)+];
        #[derive(Clone,Copy,PartialEq,Eq)]
        pub(super) enum Site { $($kind,)+ }
        impl Site {
            pub(super) fn scope(self) -> fn(&str)->bool {
                match self {
                    $(Self::$kind => |h| $(on_domain(h,$host))||+,)+
                }
            }
        }
        fn lookup(host:&str)->Option<(Site,&'static str)> {
            match host {
                $($($host => Some((Site::$kind,$host)),)+)+
                _=>None
            }
        }
    };
}
sites! {
    Mass => ["massengeschmack.tv"],
    Mdh => ["mdh.to"],
    Line => ["me2line.com"],
    Ccc => ["media.ccc.de"],
    Art => ["metartnetwork.com", "metart.com", "sexart.com", "alsscan.com", "domai.com", "eroticbeauty.com", "errotica-archives.com", "eternaldesire.com", "goddessnudes.com", "lovehairy.com", "metartx.com", "rylskyart.com", "stunning18.com", "thelifeerotic.com", "vivthomas.com", "straplez.com"],
    Mik => ["mikseri.net"],
    Ace => ["mirrorace.com", "mirrorace.org"],
    Mirrored => ["mirrored.to", "mirrorcreator.com", "mir.cr"],
    Mixlr => ["mixlr.com"],
    Mixotic => ["mixotic.net"],
    Sims => ["modthesims.info", "modthesims.com", "modthesims2.info", "modthesims2.com"],
    Model => ["model-kartei.de"],
    Moon => ["mooncloud.site"],
    Fans => ["filmfans.org", "serienfans.org", "serienfreaks.org"],
    Metalink => ["metalinker.org"],
    Area => ["metalarea.org"],
    Multi => ["multiup.io", "multiup.eu", "multiup.org", "goflix.sbs"],
    Music => ["music.163.com"],
    Mail => ["my.mail.ru"],
    Pik => ["mypikpak.com", "mypikpak.net", "pickpackapp.com"],
    Spass => ["myspass.de"],
    Cima => ["mycima.cc"],
    Link => ["mylink.vc", "mylink.li", "mylink.how", "mylink.cx", "myl.li"],
    Rip => ["mysiterip.com"],
}

pub(super) fn route(u: &Url) -> Option<(Site, &'static str)> {
    if !matches!(u.scheme(), "http" | "https")
        || u.port().is_some()
        || !u.username().is_empty()
        || u.password().is_some()
    {
        return None;
    }
    let h = u.domain()?;
    let path = &u[url::Position::BeforePath..url::Position::AfterQuery];
    if h.contains('.')
        && !h.ends_with(".localhost")
        && rx!(r"^/.*\.(metalink|meta4)$").is_match(path)
    {
        return Some((Site::Metalink, "metalinker.org"));
    }
    let (site, d) = lookup(h).or_else(|| lookup(h.split_once('.')?.1))?;
    let prefix = h.strip_suffix(d)?;
    let valid = match site {
        Site::Sims => rx!(r"^([a-z0-9_]+\.)?$").is_match(prefix),
        Site::Cima => u.scheme() == "https" && rx!(r"^([a-z]+\.)?$").is_match(prefix),
        _ => matches!(prefix, "" | "www."),
    };
    if !valid {
        return None;
    }
    let re = match site {
        Site::Mass => rx!(r"^/((play|clip|live)/|index_single\.php\?id=)[a-z0-9-]+$"),
        Site::Mdh => rx!(r"^/link/[0-9]+/[0-9]+$"),
        Site::Line => rx!(r"^/data-id=[0-9]+$"),
        Site::Ccc => rx!(r"^/[vc]/[a-z0-9_-]+$"),
        Site::Art => rx!(r"^/model/[^/?]+/(gallery|movie)/[0-9]+/[a-z0-9_-]+$"),
        Site::Mik => rx!(r"^/artists/([^/]+/[^/]+/[0-9]+/|\?id=[0-9]+|[^?]+\.[0-9]+)$"),
        Site::Ace => rx!(r"^/m/[a-z0-9]+$"),
        Site::Mirrored => {
            rx!(r"^/(multilinks/[a-z0-9]+|(files/|download\.php\?uid=)?[0-9a-z]{8})$")
        }
        Site::Mixlr => rx!(r"^/[a-z0-9-]+/[a-z0-9-]+/?([a-z0-9-]+/?|\?page=[0-9]+)?$"),
        Site::Mixotic => rx!(r"^/dj-(sets|mixes)/.*$"),
        Site::Sims => rx!(r"^/d/[0-9]+/[a-z0-9_-]+\.html$"),
        Site::Model => rx!(
            r"^/((photos|fotos)/(gallery|galerie)/[0-9]+/?|sedcards/[a-z0-9_-]+/[0-9]+/[a-z0-9_-]+/?tagged/?)$"
        ),
        Site::Moon => rx!(r"^/download\?id=[a-z0-9]+&site=.+$"),
        Site::Fans => rx!(r"^/external/([0-9]+/)?[a-z0-9]{32}$"),
        Site::Metalink => return None,
        Site::Area => rx!(r"^/forum/index\.php\?showtopic=[0-9]+$"),
        Site::Multi => rx!(
            r#"^/(en/?|fr/)?(fichiers/download/[a-z0-9]{32}_[^<>"'&%]+|([a-z]{2}/)?(download|mirror)/[a-z0-9]{32}(/[^<>"'&%]+)?|\?lien=[a-z0-9]{32}_[^<>"'&%]+|(project/)?[a-f0-9]{32})$"#
        ),
        Site::Music => {
            let p = if path == "/" {
                u.fragment()?.strip_prefix('/')?
            } else {
                path.strip_prefix('/')?
            };
            return rx!(r"^(album|artist/album|playlist)\?id=[0-9]+$")
                .is_match(p)
                .then_some((site, d));
        }
        Site::Mail => rx!(r"^/[^/?]+/[^/?]+/photo(\?album_id=[a-z0-9_-]+)?$"),
        Site::Pik => rx!(r"^/s/[a-z0-9_-]+(/[^?]*)?$"),
        Site::Spass if u.scheme() == "https" && path.starts_with("/details?") => {
            rx!(r"^/details\?.+$")
        }
        Site::Spass => rx!(r"^/((myspass/)?shows/(tv|web)shows/|channels/).+$"),
        Site::Cima => rx!(r"^/[a-z]+\.php\?vid=[a-z0-9]+$"),
        Site::Link => rx!(r"^/[a-z0-9]+$"),
        Site::Rip => rx!(r"^/[0-9]+-[a-z0-9_-]+/?$"),
    };
    re.is_match(path).then_some((site, d))
}

#[must_use]
pub fn site_host(u: &Url) -> Option<&'static str> {
    route(u).map(|v| v.1)
}
#[must_use]
pub fn is_container(u: &Url) -> bool {
    route(u).is_some()
}
#[must_use]
pub fn canonical(u: &Url) -> Option<Url> {
    let (site, d) = route(u)?;
    let mut v = u.clone();
    v.set_scheme("https").ok()?;
    v.set_fragment(None);
    match site {
        Site::Mass if !u.path().starts_with("/live/") => {
            let id = u
                .query()
                .and_then(|q| q.strip_prefix("id="))
                .unwrap_or_else(|| super::leaf(u));
            return Url::parse(&format!("https://massengeschmack.tv/play/{id}")).ok();
        }
        Site::Music if u.path() == "/" => return v.join(u.fragment()?).ok(),
        Site::Mik if rx!(r"\.[0-9]+$").is_match(u.path()) => {
            return Url::parse(&format!(
                "https://www.mikseri.net/artists/?id={}",
                u.path().rsplit_once('.')?.1
            ))
            .ok();
        }
        Site::Sims => v.set_host(Some("modthesims.info")).ok()?,
        Site::Mirrored if !u.path().starts_with("/multilinks/") => {
            let id = u.as_str().split('#').next()?.rsplit(['=', '/']).next()?;
            return Url::parse(&format!("https://www.mirrored.to/download.php?uid={id}")).ok();
        }
        Site::Multi => {
            if d == "multiup.org" {
                v.set_host(Some("multiup.io")).ok()?;
            }
            let path = &u[url::Position::BeforePath..url::Position::AfterQuery];
            if let Some(c) =
                rx!(r"^/(?:fr/|en/)?(?:fichiers/download/|\?lien=)([a-z0-9]{32})_(.+)$")
                    .captures(path)
            {
                v.set_query(None);
                v.set_path(&format!("/download/{}/{}", &c[1], &c[2]));
            } else {
                v.set_path(&u.path().replacen("/fr/", "/en/", 1));
            }
        }
        Site::Cima => v.set_path("/downloads.php"),
        _ => (),
    }
    Some(v)
}
#[must_use]
pub fn link_id(u: &Url) -> Option<String> {
    canonical(u).map(Into::into)
}
