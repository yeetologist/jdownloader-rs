use super::{Error, Url, first, on_domain, rx};
pub const ALL_DOMAINS: &[&str] = &[
    "porndig.com",
    "shahid.mbc.net",
    "veoh.com",
    "veohdecrypted.com",
    "boyfriendtv.com",
    "ashemaletube.com",
    "pornoxo.com",
    "worldsex.com",
    "bigcamtube.com",
    "hulkshare.com",
    "hu.lk",
    "hulksharedecrypted.com",
    "freedisc.pl",
    "e-hentai.org",
    "exhentai.org",
    "uloz.to",
    "ulozto.sk",
    "ulozto.cz",
    "ulozto.net",
    "zachowajto.pl",
    "u.115.com",
    "115.com",
    "flimmit.com",
    "digitalcomicmuseum.com",
    "ishare.iask.sina.com.cn",
    "put.io",
    "viz.com",
    "vizdecrypted",
    "file2btc.com",
    "icerbox.com",
];
pub(super) struct Link {
    pub site: &'static str,
    pub url: Url,
    pub fid: String,
    pub key: String,
}
pub(super) fn allowed(site: &str, h: &str) -> bool {
    on_domain(h, site)
        || match site {
            "e-hentai.org" => ["exhentai.org", "hath.network", "ehgt.org"]
                .iter()
                .any(|s| on_domain(h, s)),
            "uloz.to" => ["ulozto.sk", "ulozto.cz", "ulozto.net", "zachowajto.pl"]
                .iter()
                .any(|s| on_domain(h, s)),
            "u.115.com" => on_domain(h, "115.com"),
            "put.io" => on_domain(h, "putio.com"),
            _ => false,
        }
}
fn identify(u: &Url) -> Result<(&'static str, String), Error> {
    let raw = u.as_str();
    let patterns = [
        (
            "porndig.com",
            rx!(r"^https?://(?:www\.)?porndig\.com/videos/(\d+)/[a-z0-9-]+\.html$"),
        ),
        (
            "shahid.mbc.net",
            rx!(r"^(?:shahid\.mbc\.net)?rtmpe://mbc\d\.csl\.delvenetworks\.com/(.+)$"),
        ),
        (
            "veoh.com",
            rx!(
                r"^https?://(?:www\.)?veoh(?:decrypted)?\.com/(?:browse/videos/category/.+?/)?watch/([a-z0-9]+)$"
            ),
        ),
        (
            "worldsex.com",
            rx!(r"^https?://(?:\w+\.)?worldsex\.com/videos/[a-z0-9_-]+-(\d+)(?:\.html|/)?$"),
        ),
        (
            "bigcamtube.com",
            rx!(r"^https?://(?:\w+\.)?bigcamtube\.com/videos/([a-z0-9_-]+)/$"),
        ),
        (
            "hulkshare.com",
            rx!(
                r"^https?://(?:www\.)?(?:(?:(?:old\.)?hulkshare\.com|hu\.lk)/dl/|hulkshare(?:decrypted)?\.com/)([a-z0-9]{12}|playlistsong/\d+)$"
            ),
        ),
        (
            "freedisc.pl",
            rx!(
                r"^https?://(?:(?:www|m)\.)?freedisc\.pl/(?:(?:#(?:!|%21))?[a-z0-9_-]+,f-|embed/(?:audio|video)/)(\d+)(?:,[\w-]+)?$"
            ),
        ),
        ("e-hentai.org", rx!(r"^ehentaiarchive://\d+/([a-z0-9]+)$")),
        (
            "uloz.to",
            rx!(
                r"^https?://(?:www\.)?(?:uloz\.to|ulozto\.(?:sk|cz|net)|zachowajto\.pl)/(?:file|soubory)/([!a-z0-9]+)(?:/[\w-]+)?$"
            ),
        ),
        (
            "u.115.com",
            rx!(r"^http://(?:www\.)?(?:u\.)?115\.com/file/([a-z0-9]+)$"),
        ),
        ("flimmit.com", rx!(r"^https?://flimmit\.com/(\d+)$")),
        (
            "digitalcomicmuseum.com",
            rx!(r"^https?://(?:www\.)?digitalcomicmuseum\.com/[^?#]*\?dl?id=(\d+)$"),
        ),
        (
            "ishare.iask.sina.com.cn",
            rx!(r"^https?://(?:www\.)?ishare\.iask\.sina\.com\.cn/f/(\d+)\.html$"),
        ),
        (
            "put.io",
            rx!(
                r"^https?://(?:[a-z0-9-]+\.)?put\.io/(?:(?:v2/)?files/\d+/(?:mp4/)?download(?:/[^/?]*)?|(?:zipstream|download)/\d+[^?]*)\?oauth_token=([a-z0-9]+).*$"
            ),
        ),
        ("viz.com", rx!(r"^http://vizdecrypted/(\d+_\d+_\d+)$")),
        (
            "file2btc.com",
            rx!(r"^https?://(?:www\.)?file2btc\.com/file\.([a-z0-9]+)$"),
        ),
        (
            "icerbox.com",
            rx!(r"^https?://(?:www\.)?icerbox\.com/([a-z0-9]{8})$"),
        ),
    ];
    if let Some(pair) = special(raw) {
        return Ok(pair);
    }
    patterns
        .iter()
        .find_map(|(site, re)| first(re, raw).map(|id| (*site, id.to_owned())))
        .ok_or(Error::InvalidUrl)
}
fn special(raw: &str) -> Option<(&'static str, String)> {
    let tube = rx!(
        r"^https?://(?:\w+\.)?(boyfriendtv\.com|ashemaletube\.com|pornoxo\.com)/videos/(\d+)/[a-z0-9_-]+/$"
    );
    if let Some(c) = tube.captures(raw) {
        let site = ALL_DOMAINS.iter().copied().find(|s| *s == &c[1])?;
        return Some((site, c[2].to_owned()));
    }
    for re in [
        rx!(r"^https?://(?:[a-z0-9-]+\.)?(?:e-hentai|exhentai)\.org/s/[a-f0-9]{10}/(\d+)-(\d+)$"),
        rx!(
            r"^https?://(?:[a-z0-9-]+\.)?(?:e-hentai|exhentai)\.org/mpv/(\d+)/[a-f0-9]{10}/#page(\d+)$"
        ),
    ] {
        if let Some(c) = re.captures(raw) {
            return Some(("e-hentai.org", format!("{}_{}", &c[1], &c[2])));
        }
    }
    None
}
pub(super) fn parse(raw: &str) -> Result<Link, Error> {
    let mut url = Url::parse(raw).map_err(|_| Error::InvalidUrl)?;
    if url.password().is_some() || !url.username().is_empty() || url.port().is_some() {
        return Err(Error::InvalidUrl);
    }
    let (site, mut fid) = identify(&url)?;
    if (site == "freedisc.pl" && url.path().starts_with("/embed/") && url.path().contains(','))
        || (site == "hulkshare.com"
            && fid.starts_with("playlistsong/")
            && url.path().starts_with("/dl/"))
    {
        return Err(Error::InvalidUrl);
    }
    let corrected = match site {
        "veoh.com" => url.as_str().replace("veohdecrypted.com/", "veoh.com/"),
        "shahid.mbc.net" => url.as_str().trim_start_matches("shahid.mbc.net").to_owned(),
        "hulkshare.com" if fid.starts_with("playlistsong/") => url
            .as_str()
            .replace("hulksharedecrypted.com", "hulkshare.com"),
        "hulkshare.com" => format!("http://www.hulkshare.com/{fid}"),
        "uloz.to" => format!("https://uloz.to{}", url.path()),
        "freedisc.pl" => format!(
            "https://freedisc.pl/{}",
            url.as_str()
                .split_once(".pl/")
                .ok_or(Error::InvalidUrl)?
                .1
                .trim_start_matches("#!")
                .trim_start_matches("#%21")
        ),
        _ => url.to_string(),
    };
    url = Url::parse(&corrected).map_err(|_| Error::InvalidUrl)?;
    let key = match site {
        "put.io" => {
            first(rx!(r"/(?:files|download|zipstream)/(\d+)"), url.path())
                .ok_or(Error::InvalidUrl)?
                .clone_into(&mut fid);
            if url.path().starts_with("/zipstream/") {
                format!("put_io://zipstream/{fid}")
            } else {
                format!("put_io://file/{fid}")
            }
        }
        "e-hentai.org" if url.scheme() == "ehentaiarchive" => corrected,
        "porndig.com"
        | "freedisc.pl"
        | "e-hentai.org"
        | "uloz.to"
        | "digitalcomicmuseum.com"
        | "file2btc.com"
        | "icerbox.com" => format!("{site}://{fid}"),
        _ => corrected,
    };
    Ok(Link {
        site,
        url,
        fid,
        key,
    })
}
#[must_use]
pub fn is_file(url: &str) -> bool {
    parse(url).is_ok()
}
pub fn canonical(url: &str) -> Result<String, Error> {
    Ok(parse(url)?.url.to_string())
}
pub fn link_id(url: &str) -> Result<String, Error> {
    Ok(parse(url)?.key)
}
#[must_use]
pub fn site_host(url: &str) -> Option<&'static str> {
    parse(url).ok().map(|l| l.site)
}
