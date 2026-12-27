use super::{Url, on_domain, rx};
macro_rules! sites {
    ($($kind:ident => [$($host:literal),+]),+ $(,)?) => {
        pub const ALL_DOMAINS: &[&str] = &[$($($host,)+)+];
        #[derive(Clone,Copy,PartialEq,Eq)]
        pub(super) enum Site { $($kind,)+ }
        impl Site {
            pub(super) fn scope(self) -> fn(&str)->bool {
                match self {
                    $(Self::$kind => |h| $(on_domain(h,$host))||+ || (matches!(Self::$kind,Self::Magenta) && h=="wcps.t-online.de"),)+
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
    Joy => ["reactor.cc", "joyreactor.cc", "joyreactor.com"],
    Jules => ["julesjordan.com", "manuelferrara.com", "theassfactory.com", "spermswallowers.com", "girlgirl.com", "auntjudysxxx.com"],
    Jump => ["jumpshare.com"],
    Catholic => ["katholisch.de"],
    Keep => ["keepshield.org"],
    Music => ["khinsider.com"],
    Kinos => ["kinos.to", "kinox.to", "kinoz.to", "kinox.ae", "kinox.li"],
    Kinox => ["kinox.af", "kinox.ai", "kinox.am", "kinox.click", "kinox.cloud", "kinox.club", "kinox.digital", "kinox.direct", "kinox.express", "kinox.fan", "kinox.fun", "kinox.bar", "kinox.fyi", "kinox.gratis", "kinox.gs", "kinox.gy", "kinox.io", "kinox.lol", "kinox.me", "kinox.mobi", "kinox.ms", "kinox.nu", "kinox.pe", "kinox.party", "kinox.pub", "kinox.sg", "kinox.si", "kinox.space", "kinox.sx", "kinox.tel", "kinox.tube", "kinox.tv", "kinox.wtf", "kinox.salon", "kinox.fast", "kinoy.af", "kinoy.ai", "kinoy.am", "kinoy.click", "kinoy.cloud", "kinoy.club", "kinoy.digital", "kinoy.direct", "kinoy.express", "kinoy.fan", "kinoy.fun", "kinoy.bar", "kinoy.fyi", "kinoy.gratis", "kinoy.gs", "kinoy.gy", "kinoy.io", "kinoy.li", "kinoy.lol", "kinoy.me", "kinoy.mobi", "kinoy.ms", "kinoy.nu", "kinoy.pe", "kinoy.party", "kinoy.pub", "kinoy.sg", "kinoy.si", "kinoy.space", "kinoy.sx", "kinoy.tel", "kinoy.to", "kinoy.tube", "kinoy.tv", "kinoy.wtf", "kinoy.salon", "kinoy.fast", "kinoz.af", "kinoz.ai", "kinoz.am", "kinoz.click", "kinoz.cloud", "kinoz.club", "kinoz.digital", "kinoz.direct", "kinoz.express", "kinoz.fan", "kinoz.fun", "kinoz.bar", "kinoz.fyi", "kinoz.gratis", "kinoz.gs", "kinoz.gy", "kinoz.io", "kinoz.li", "kinoz.lol", "kinoz.me", "kinoz.mobi", "kinoz.ms", "kinoz.nu", "kinoz.pe", "kinoz.party", "kinoz.pub", "kinoz.sg", "kinoz.si", "kinoz.space", "kinoz.sx", "kinoz.tel", "kinoz.tube", "kinoz.tv", "kinoz.wtf", "kinoz.salon", "kinoz.fast"],
    Kind => ["kindgirls.com"],
    Leech => ["leechpub.com"],
    Leit => ["leitup.com", "leit.link"],
    Forum => ["forum.lewdweb.net"],
    Lez => ["lezlezlez.com"],
    Manga => ["lhtranslation.net"],
    Library => ["libgen.li", "libgen.ee", "libgen.gs", "libgen.lc", "libgen.rocks", "libgen.org", "libgen.vg", "libgen.io", "gen.lib.rus.ec", "booksdl.org", "libgen.pm", "libgen.rs", "libgen.is", "libgen.st", "libgen.fun", "libgen.la", "libgen.bz", "libgen.gl", "llhlf.com"],
    Pork => ["linkinpork.com"],
    Spy => ["linkspy.cc", "l4s.cc"],
    Lite => ["liteapks.com"],
    LiveMe => ["liveme.com"],
    Tape => ["livemixtapes.com"],
    Stream => ["livestream.com"],
    LinkTo => ["linkto.net"],
    Lock => ["lockmy.link"],
    Magenta => ["magentamusik.de", "magenta-musik-360.de"],
    Geeks => ["majorgeeks.com"],
    Short => ["jmp.sh"],
    TapeShort => ["livemixtap.es"],
}
fn route(u: &Url) -> Option<(Site, &'static str)> {
    if !matches!(u.scheme(), "http" | "https")
        || u.port().is_some()
        || !u.username().is_empty()
        || u.password().is_some()
    {
        return None;
    }
    let h = u.host_str()?;
    let (site, d) = lookup(h)
        .or_else(|| lookup(h.split_once('.')?.1))
        .or_else(|| on_domain(h, "linkto.net").then_some((Site::LinkTo, "linkto.net")))?;
    let prefix = h.strip_suffix(d)?;
    let valid = match site {
        Site::Music => prefix == "downloads.",
        Site::Kinos | Site::Kinox => rx!(r"^(?:[w0-9]+\.)?$").is_match(prefix),
        Site::Library => rx!(r"^(?:[a-z0-9_]+\.)?$").is_match(prefix),
        Site::LinkTo => rx!(r"^[a-z0-9_.]*$").is_match(prefix),
        Site::Forum => prefix.is_empty(),
        _ => matches!(prefix, "" | "www."),
    };
    let path = &u[url::Position::BeforePath..url::Position::AfterQuery];
    (valid && matches_path(site, path)).then_some((site, d))
}
fn matches_path(site: Site, path: &str) -> bool {
    let re = match site {
        Site::Joy => rx!(r"^/post/[0-9]+$"),
        Site::Jules => rx!(r"^/(trial|members)/(movies|scenes)/[^/]+\.html$"),
        Site::Jump => rx!(r"^/(b/[a-z0-9]+|folder/[a-z0-9]+(/[a-z0-9]+)?)$"),
        Site::Short | Site::Leit | Site::TapeShort => rx!(r"^/[a-z0-9]+$"),
        Site::Catholic => rx!(r"^/video/[0-9]+[a-z0-9-]+$"),
        Site::Keep => rx!(r"^/(safe|katf)/[a-f0-9]{8,}$"),
        Site::Music => rx!(r"^/(cp/add_album_TODO_FIXME_/[0-9]+|[^/]+/album/[^/?]+(/[^/?]+)?)$"),
        Site::Kinos => rx!(r"^/stream/[\w-]+\.html$"),
        Site::Kinox => rx!(r"^/(stream/|[0-9]+-)[\w-]+\.html$"),
        Site::Kind => rx!(r"^/(gallery|girls|video)\.php\?id=[0-9]+$"),
        Site::Leech => rx!(r"^/[a-f0-9]{32}/?$"),
        Site::Forum => rx!(r"^/threads/[a-z-]+\.[0-9]+/$"),
        Site::Lez => rx!(r#"^/mediaswf\.php\?type=vid&name=[^<>"/]+\.flv$"#),
        Site::Manga => rx!(r"^/manga/[a-z0-9-]+/(chapter-[0-9-]+/?)?$"),
        Site::Library | Site::Spy => rx!(r"^/.+$"),
        Site::Pork => rx!(r"^/\?s=.+$"),
        Site::Lite => rx!(r"^/([\w-]+\.html|download/[\w-]+-[0-9]+)$"),
        Site::LiveMe => rx!(
            r"^/(media/play/\?videoid=\d+|media/liveshort/dist/\?videoid=\d+&.*|live\.html\?videoid=\d+.*|.*?/\d+/index.html)$"
        ),
        Site::Tape => rx!(r"^/mixtape/[a-z0-9-]+$"),
        Site::Stream => rx!(r#"^/[^<>"]+/events/\d+/?$"#),
        Site::LinkTo => rx!(r"^/\?[0-9a-z]+\.[0-9]{8}$"),
        Site::Lock => rx!(r"^/l/[a-z0-9]+/?$"),
        Site::Magenta => {
            return !rx!(r"^/(artists|collection|genre|uploads)").is_match(path)
                && rx!(r"^/[\w/-]+$").is_match(path);
        }
        Site::Geeks => rx!(r"^/files/details/[^/]+\.html$"),
    };
    re.is_match(path)
}
pub(super) fn kind(u: &Url) -> Option<Site> {
    route(u).map(|v| v.0)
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
        Site::Kinox if !matches!(d, "kinox.fast" | "kinoz.bar") => {
            v.set_host(Some("kinox.fast")).ok()?;
        }
        Site::Library if !matches!(d, "libgen.la" | "libgen.vg" | "libgen.gl" | "llhlf.com") => {
            v.set_host(Some("libgen.li")).ok()?;
        }
        _ => (),
    }
    Some(v)
}
#[must_use]
pub fn link_id(u: &Url) -> Option<String> {
    canonical(u).map(Into::into)
}
