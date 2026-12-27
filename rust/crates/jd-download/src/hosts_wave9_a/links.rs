use super::{Error, Url, first, on_domain, rx, validate};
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
    "abbywinters.com",
    "adrive.com",
    "adultempire.com",
    "amazon.com",
    "amazon.de",
    "amazon.es",
    "amazon.com.au",
    "amazon.co.uk",
    "amazon.fr",
    "amazon.ca",
    "amazon.it",
    "anotepad.com",
    "aparat.com",
    "archivebate.com",
    "archivebate.cc",
    "badoinkvr.com",
    "kinkvr.com",
    "babevr.com",
    "vrcosplayx.com",
    "18vr.com",
    "povr.com",
    "bang.com",
    "videosz.com",
    "eroticavipclub.com",
    "bangbros.com",
    "bangbrothers.com",
    "bangbrothers.net",
    "mygf.com",
    "baseshare.com",
    "bentbox.co",
    "blockfilestore.com",
    "tbib.org",
    "booru.org",
    "safebooru.org",
    "burningcamel.com",
    "camelstyle.net",
    "buzzheavier.com",
    "bzzhr.co",
    "bzzhr.to",
    "fuckingfast.net",
    "camvault.xyz",
    "camvault.to",
];
fn primary(d: &'static str) -> &'static str {
    match d {
        "archivebate.cc" => "archivebate.com",
        "videosz.com" => "bang.com",
        "bangbrothers.com" | "bangbrothers.net" => "bangbros.com",
        "camelstyle.net" => "burningcamel.com",
        "bzzhr.co" | "bzzhr.to" => "buzzheavier.com",
        "camvault.to" => "camvault.xyz",
        _ => d,
    }
}
pub(super) fn ard(site: &str) -> bool {
    matches!(
        site,
        "ardmediathek.de"
            | "daserste.de"
            | "sandmann.de"
            | "wdr.de"
            | "sportschau.de"
            | "wdrmaus.de"
            | "eurovision.de"
            | "sputnik.de"
            | "mdr.de"
            | "ndr.de"
            | "tagesschau.de"
    )
}
pub(super) fn vr(site: &str) -> bool {
    matches!(
        site,
        "badoinkvr.com" | "kinkvr.com" | "babevr.com" | "vrcosplayx.com" | "18vr.com" | "povr.com"
    )
}
pub(super) fn booru(site: &str) -> bool {
    matches!(site, "booru.org" | "tbib.org" | "safebooru.org")
}
pub(super) fn buzz(site: &str) -> bool {
    matches!(site, "buzzheavier.com" | "fuckingfast.net")
}
pub(super) fn allowed(site: &str, h: &str) -> bool {
    ALL_DOMAINS
        .iter()
        .any(|d| primary(d) == site && on_domain(h, d))
        || booru(site) && on_domain(h, "booru.org")
        || site == "aparat.com" && on_domain(h, "aparat.cloud")
        || site.starts_with("amazon.") && on_domain(h, "amazonaws.com")
}
fn host(h: &str) -> Option<&'static str> {
    let d = ALL_DOMAINS.iter().copied().find(|d| on_domain(h, d))?;
    let prefix = h.strip_suffix(d)?;
    let ok = match d {
        "adrive.com" => rx!(r"^(?:www[0-9]*\.)?$").is_match(prefix),
        "mygf.com" => prefix == "members.",
        "bangbros.com" => matches!(prefix, "" | "members."),
        "bangbrothers.net" | "bangbrothers.com" => prefix.is_empty(),
        _ if booru(d) => rx!(r"^(?:[a-z0-9_]+\.)?$").is_match(prefix),
        _ => ard(d) || matches!(prefix, "" | "www."),
    };
    ok.then_some(primary(d))
}
pub(super) struct Link {
    pub site: &'static str,
    pub url: Url,
    pub key: String,
    pub fid: String,
}
fn identify<'a>(site: &str, u: &'a Url) -> Option<&'a str> {
    let q = &u[url::Position::BeforePath..url::Position::AfterQuery];
    let re = match site {
        "abbywinters.com" => rx!(r"^/.+/video/([a-z0-9_]+)$"),
        "adrive.com" if u.query_pairs().any(|(k, _)| k == "path") => return None,
        "adrive.com" => rx!(r"^/public/([a-z0-9]+)$"),
        "adultempire.com" if u.path().starts_with("/gw/player/") => {
            return first(rx!(r"[?&]item_id=([0-9]+)(?:&|$)"), q);
        }
        "adultempire.com" => rx!(r"^/(?:unlimited/)?([0-9]+)/[a-z0-9-]+\.html$"),
        "anotepad.com" => rx!(r"^/notes/([a-z0-9]+)$"),
        "aparat.com" => rx!(r"^/v/([a-z0-9]+)(?:/.*)?$"),
        "archivebate.com" => rx!(r"^/(?:embed|watch)/([0-9]+)$"),
        "bang.com" | "eroticavipclub.com" => rx!(r"^/video/([a-z0-9_-]+)/[a-z0-9-]+$"),
        "bangbros.com" | "mygf.com" if u.host_str()?.starts_with("members.") => {
            rx!(r"^/product/[0-9]+/movie/([0-9]+)$")
        }
        "bangbros.com" => rx!(r"^/video([0-9]+)/[a-z0-9-]+$"),
        "baseshare.com" => rx!(r"^/(?:songs/embed/id|[^/]+/songs/[^/]+)/([0-9]+)/?$"),
        "bentbox.co" => return first(rx!(r"^/box(?:_view)?\?([a-z0-9]+)$"), q),
        "blockfilestore.com" => {
            return first(
                rx!(r"^/(?:api/download\?id=|down/)([a-f0-9-]+)(?:[?&]|$)"),
                q,
            );
        }
        "burningcamel.com" => {
            rx!(r"^(/video/[a-z0-9-]+(?:/[0-9]+)?|/[0-9]{4}/[0-9]{2}/[0-9]{2}/[a-z0-9_-]+/?)$")
        }
        "camvault.xyz" => rx!(r"^/cloud/file/([a-z0-9_/+=%-]+)$"),
        _ if ard(site) => rx!(r"/([^/]+\.(?:mp4|mp3|m4a|webm|xml|vtt|srt|m3u8|mpd))$"),
        _ if site.starts_with("amazon.") => {
            return first(
                rx!(r"^/(?:gp/|cloud)drive/share(?:/[^?]*)?\?(?:[^&]*&)*s=([a-z0-9_-]+)(?:&|$)"),
                q,
            )
            .or_else(|| first(rx!(r"^/clouddrive/share/([a-z0-9_-]+)/?$"), u.path()));
        }
        _ if vr(site) => rx!(r"^/(?:members/)?[a-z0-9_-]+/[a-z0-9_-]+-([0-9]+)/?$"),
        _ if booru(site) => {
            return first(
                rx!(r"^/.*?index\.php\?page=post&s=view&id=([0-9]+)(?:&|$)"),
                q,
            );
        }
        _ if buzz(site) => rx!(r"^/([a-z0-9]{12})$"),
        _ => return None,
    };
    first(re, u.path())
}
pub(super) fn parse(raw: &str) -> Result<Link, Error> {
    let mut url = Url::parse(raw).map_err(|_| Error::InvalidUrl)?;
    let site = host(url.host_str().ok_or(Error::InvalidUrl)?).ok_or(Error::InvalidUrl)?;
    if !matches!(url.scheme(), "http" | "https") || url.port().is_some() {
        return Err(Error::InvalidUrl);
    }
    let fid = identify(site, &url).ok_or(Error::InvalidUrl)?.to_owned();
    url.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
    url.set_fragment(None);
    match site {
        "blockfilestore.com" => {
            url.set_host(Some("www.blockfilestore.com"))
                .map_err(|_| Error::InvalidUrl)?;
            url.set_path("/api/download");
            url.set_query(Some(&format!("id={fid}")));
        }
        "archivebate.com" => {
            url.set_host(Some(site)).map_err(|_| Error::InvalidUrl)?;
            url.set_path(&format!("/watch/{fid}"));
            url.set_query(None);
        }
        "adultempire.com" if url.path().starts_with("/gw/player/") => {
            url.set_query(Some(&format!("item_id={fid}")));
        }
        _ if booru(site) => url.set_query(Some(&format!("page=post&s=view&id={fid}"))),
        _ if ard(site) || site == "bentbox.co" || site.starts_with("amazon.") => {}
        _ => url.set_query(None),
    }
    validate(site, &url)?;
    let key = match site {
        _ if vr(site) => format!("{site}://video/{fid}"),
        "adrive.com" => format!("adrivecom://{fid}"),
        "abbywinters.com" | "adultempire.com" | "bangbros.com" | "mygf.com" | "bentbox.co" => {
            url.to_string()
        }
        _ if ard(site) || site.starts_with("amazon.") => url.to_string(),
        "bang.com" | "eroticavipclub.com" => format!("{site}://{fid}_PREVIEW"),
        _ => format!("{site}://{fid}"),
    };
    Ok(Link {
        site,
        url,
        key,
        fid,
    })
}
#[must_use]
pub fn site_host(url: &str) -> Option<&'static str> {
    parse(url).ok().map(|l| l.site)
}
#[must_use]
pub fn is_file(url: &str) -> bool {
    site_host(url).is_some()
}
pub fn canonical(url: &str) -> Result<String, Error> {
    Ok(parse(url)?.url.into())
}
pub fn link_id(url: &str) -> Result<String, Error> {
    Ok(parse(url)?.key)
}
