use super::{Error, Url, first, on_domain, rx, validate};
pub const ALL_DOMAINS: &[&str] = &[
    "pluralsight.com",
    "pornhub.com",
    "pornhub.org",
    "pornhubpremium.com",
    "pornhubpremium.org",
    "pornbox.com",
    "pornozavr.net",
    "pornportal.com",
    "spicevids.com",
    "babes.com",
    "blackisbetter.com",
    "biempire.com",
    "brazzers.com",
    "brazzer.com",
    "digitalplayground.com",
    "erito.com",
    "eritos.com",
    "fakehub.com",
    "femalefaketaxi.com",
    "fakedrivingschool.com",
    "fakehostel.com",
    "hentaipros.com",
    "lilhumpers.com",
    "milehighmedia.com",
    "sweetheartvideo.com",
    "realityjunkies.com",
    "metrohd.com",
    "familyhookups.com",
    "kinkyspa.com",
    "mofos.com",
    "publicpickups.com",
    "iknowthatgirl.com",
    "dontbreakme.com",
    "propertysex.com",
    "realitykings.com",
    "gfleaks.com",
    "inthevip.com",
    "mikesapartment.com",
    "8thstreetlatinas.com",
    "bignaturals.com",
    "cumfiesta.com",
    "happytugs.com",
    "milfhunter.com",
    "momsbangteens.com",
    "momslickteens.com",
    "moneytalks.com",
    "roundandbrown.com",
    "sneakysex.com",
    "teenslovehugecocks.com",
    "welivetogether.com",
    "blackgfs.com",
    "daredorm.com",
    "sexyhub.com",
    "fitnessrooms.com",
    "spankwirepremium.com",
    "squirted.com",
    "transangels.com",
    "transsensual.com",
    "trueamateurs.com",
    "twistys.com",
    "teenpinkvideos.com",
    "whynotbi.com",
    "bangbros.com",
    "bangbrothers.com",
    "bangbrothers.net",
    "seancody.com",
    "dancingbear.com",
    "adultmobile.com",
    "mygf.com",
    "letsdoeit.com",
    "site-ma.touchmywife.com",
    "redgifs.com",
    "gifdeliverynetwork.com",
    "romhustler.org",
    "romhustler.net",
    "ronemo.com",
    "ronemo.net",
    "save.tv",
    "spankbang.com",
    "spankbang.party",
    "srf.ch",
    "rts.ch",
    "rsi.ch",
    "rtr.ch",
    "swissinfo.ch",
    "pornrabbit.com",
    "stileproject.com",
    "streamrecorder.io",
    "suicidegirls.com",
    "swisstransfer.com",
    "terabox.com",
    "teraearn.com",
    "1024tera.com",
    "teraboxapp.com",
    "dubox.com",
    "4funbox.com",
    "mirrobox.com",
    "1024terabox.com",
    "terabox.app",
    "gibibox.com",
    "goaibox.com",
    "tvnow.de",
    "tvnow.ch",
    "tvnow.at",
];
fn primary(d: &'static str) -> &'static str {
    match d {
        "pornhub.org" | "pornhubpremium.com" | "pornhubpremium.org" => "pornhub.com",
        "babes.com" | "blackisbetter.com" => "spicevids.com",
        "brazzer.com" => "brazzers.com",
        "eritos.com" => "erito.com",
        "femalefaketaxi.com" | "fakedrivingschool.com" | "fakehostel.com" => "fakehub.com",
        "sweetheartvideo.com" | "realityjunkies.com" => "milehighmedia.com",
        "familyhookups.com" | "kinkyspa.com" => "metrohd.com",
        "publicpickups.com" | "iknowthatgirl.com" | "dontbreakme.com" => "mofos.com",
        "gfleaks.com"
        | "inthevip.com"
        | "mikesapartment.com"
        | "8thstreetlatinas.com"
        | "bignaturals.com"
        | "cumfiesta.com"
        | "happytugs.com"
        | "milfhunter.com"
        | "momsbangteens.com"
        | "momslickteens.com"
        | "moneytalks.com"
        | "roundandbrown.com"
        | "sneakysex.com"
        | "teenslovehugecocks.com"
        | "welivetogether.com"
        | "blackgfs.com"
        | "daredorm.com" => "realitykings.com",
        "fitnessrooms.com" => "sexyhub.com",
        "teenpinkvideos.com" => "twistys.com",
        "bangbrothers.com" | "bangbrothers.net" => "bangbros.com",
        "gifdeliverynetwork.com" => "redgifs.com",
        "romhustler.net" => "romhustler.org",
        "ronemo.net" => "ronemo.com",
        "spankbang.party" => "spankbang.com",
        "teraearn.com" | "1024tera.com" | "teraboxapp.com" | "dubox.com" | "4funbox.com"
        | "mirrobox.com" | "1024terabox.com" | "terabox.app" | "gibibox.com" | "goaibox.com" => {
            "terabox.com"
        }
        "tvnow.ch" | "tvnow.at" => "tvnow.de",
        _ => d,
    }
}
pub(super) fn portal(site: &str) -> bool {
    !matches!(
        site,
        "pluralsight.com"
            | "pornhub.com"
            | "pornbox.com"
            | "pornozavr.net"
            | "redgifs.com"
            | "romhustler.org"
            | "ronemo.com"
            | "save.tv"
            | "spankbang.com"
            | "srf.ch"
            | "rts.ch"
            | "rsi.ch"
            | "rtr.ch"
            | "swissinfo.ch"
            | "stileproject.com"
            | "pornrabbit.com"
            | "streamrecorder.io"
            | "suicidegirls.com"
            | "swisstransfer.com"
            | "terabox.com"
            | "tvnow.de"
    )
}
pub(super) fn allowed(site: &str, h: &str) -> bool {
    ALL_DOMAINS
        .iter()
        .any(|d| primary(d) == site && on_domain(h, d))
        || match site {
            "pornhub.com" => on_domain(h, "phncdn.com"),
            "pluralsight.com" => on_domain(h, "pluralsightcdn.com"),
            "spankbang.com" => on_domain(h, "sb-cd.com"),
            "srf.ch" | "rts.ch" | "rsi.ch" | "rtr.ch" | "swissinfo.ch" => {
                on_domain(h, "srgssr.ch") || on_domain(h, "srgcdn.ch")
            }
            _ => {
                portal(site)
                    && (h == "site-api.project1service.com" || on_domain(h, "pornportal.com"))
            }
        }
}
pub(super) struct Link {
    pub site: &'static str,
    pub url: Url,
    pub key: String,
    pub fid: String,
}
fn identify<'a>(site: &str, prefix: &str, u: &'a Url) -> Option<&'a str> {
    let q = &u[url::Position::BeforePath..url::Position::AfterQuery];
    let p = u.path();
    let regular = matches!(prefix, "" | "www.");
    if !regular
        && !match site {
            "pluralsight.com" => prefix == "app.",
            "pornhub.com" | "spankbang.com" => rx!(r"^[a-z]{2}\.$").is_match(prefix),
            "terabox.com" | "save.tv" => rx!(r"^[a-z0-9-]+\.$").is_match(prefix),
            "tvnow.de" => prefix == "link.",
            "redgifs.com" => prefix == "v3.",
            _ => portal(site) && prefix == "site-ma.",
        }
    {
        return None;
    }
    let re = match site {
        "pluralsight.com" => {
            return (prefix == "app." && u.scheme() == "https")
                .then(|| first(rx!(r"^/course-player\?clipId=([a-f0-9-]+)(?:&.*)?$"), q))?;
        }
        "pornhub.com" => rx!(r"^/(?:photo|(?:embed)?gif)/(\d+)$"),
        "pornbox.com" => rx!(r"^/application/watch-page/(\d+)/?$"),
        "pornozavr.net" => rx!(r"^/video-(\d+)-[a-z0-9-]+\.html$"),
        "redgifs.com" => rx!(r"^/watch/([a-z0-9]+)/?$"),
        "romhustler.org" => rx!(r"^/rom/[^/]+/([^/]+)(?:/[^/]+)?/?$"),
        "ronemo.com" => rx!(r"^/video/([a-z0-9_-]+)(?:/[a-z0-9_-]+)?/?$"),
        "save.tv" if regular && p.starts_with("/STV/") => {
            return first(
                rx!(
                    r"^/STV/M/obj/(?:archive/VideoArchive(?:Details|Streaming)|TC/SendungsDetails)\.cfm\?TelecastID=(\d+)(?:&.*)?$"
                ),
                q,
            );
        }
        "save.tv" => return (!prefix.is_empty()).then(|| first(rx!(r"^/\d+_(\d+)_.+$"), p))?,
        "spankbang.com" => rx!(r"^/([a-z0-9]+)/(?:video|embed)/[^/]*$"),
        "srf.ch" | "rts.ch" | "rsi.ch" | "rtr.ch" | "swissinfo.ch" => {
            return regular.then(|| {
                first(
                    rx!(r"^/(?:audio|play)/.+\?(?:id|urn)=([a-z0-9:-]+)(?:&.*)?$"),
                    q,
                )
            })?;
        }
        "stileproject.com" | "pornrabbit.com" if p.starts_with("/video/") => {
            rx!(r"^/video/[a-z0-9_-]+-(\d+)\.html$")
        }
        "stileproject.com" | "pornrabbit.com" if p.starts_with("/embed/") => rx!(r"^/embed/(\d+)$"),
        "stileproject.com" | "pornrabbit.com" => rx!(r"^/videos/(\d+)/[a-z0-9_-]+/?$"),
        "streamrecorder.io" if p.starts_with("/clip/") => rx!(r"^/clip/([^/]+)$"),
        "streamrecorder.io" => rx!(r"^/userrecordings/recording/(\d+)$"),
        "suicidegirls.com" => rx!(r"^/videos/(\d+)/[a-z0-9_-]+/$"),
        "swisstransfer.com" => rx!(r"^/dl?/([a-z0-9-]+)/?$"),
        "terabox.com" if !p.starts_with("/s/") => {
            return first(
                rx!(
                    r"^/(?:[a-z0-9_/]+/(?:init|link|filelist)|web/share/videoPlay)\?surl=([a-z0-9_-]+)(?:&.*)?$"
                ),
                q,
            );
        }
        "terabox.com" => rx!(r"^/s/([a-z0-9_-]+)/?$"),
        "tvnow.de" if prefix == "link." => return first(rx!(r"^/\?f=\d+&e=(\d+)$"), q),
        "tvnow.de" if p.starts_with("/filme/") => rx!(r"^/filme/([^/]+)/?$"),
        "tvnow.de" => {
            return first(rx!(r"^/(?:serien|shows)/[^/]+/(?:[^/]+/)?([^/]+)/?$"), p)
                .filter(|s| !s.starts_with("staffel-"));
        }
        _ if prefix == "site-ma." || site.starts_with("site-ma.") => {
            rx!(r"^/(?:gallery|trailer|scene|series)/(\d+)(?:/[a-z0-9-]+)?/?$")
        }
        _ => rx!(r"^/(?:scene|series|video)/(\d+)(?:/[a-z0-9-]+)?/?$"),
    };
    first(re, p)
}
pub(super) fn parse(raw: &str) -> Result<Link, Error> {
    let mut url = Url::parse(raw).map_err(|_| Error::InvalidUrl)?;
    let h = url.host_str().ok_or(Error::InvalidUrl)?;
    let domain = ALL_DOMAINS
        .iter()
        .copied()
        .find(|d| on_domain(h, d))
        .ok_or(Error::InvalidUrl)?;
    let site = primary(domain);
    if !matches!(url.scheme(), "https" | "http") {
        return Err(Error::InvalidUrl);
    }
    let prefix = h.strip_suffix(domain).ok_or(Error::InvalidUrl)?;
    let fid = identify(site, prefix, &url)
        .ok_or(Error::InvalidUrl)?
        .to_owned();
    url.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
    url.set_fragment(None);
    validate(site, &url)?;
    match site {
        "pluralsight.com" => url.set_query(Some(&format!("clipId={fid}"))),
        "redgifs.com" => {
            url.set_host(Some("www.redgifs.com"))
                .map_err(|_| Error::InvalidUrl)?;
            url.set_path(&format!("/watch/{fid}"));
            url.set_query(None);
        }
        "save.tv" => {
            url = Url::parse(&format!(
                "https://www.save.tv/STV/M/obj/archive/VideoArchiveDetails.cfm?TelecastId={fid}"
            ))
            .map_err(|_| Error::InvalidUrl)?;
        }
        "pornhub.com" => {
            if url.path().starts_with("/embedgif/") {
                url.set_path(&format!("/gif/{fid}"));
            }
            url.set_query(None);
        }
        "spankbang.com" | "srf.ch" | "rts.ch" | "rsi.ch" | "rtr.ch" | "swissinfo.ch"
        | "terabox.com" | "tvnow.de" => {}
        _ => url.set_query(None),
    }
    let key = match site {
        "terabox.com" => url
            .query_pairs()
            .find(|(k, v)| k == "fsid" && rx!(r"^[0-9]+$").is_match(v))
            .map_or_else(|| url.to_string(), |(_, id)| format!("{site}://{id}")),
        "redgifs.com" | "ronemo.com" | "suicidegirls.com" => format!("{site}://{fid}"),
        "stileproject.com" | "pornrabbit.com" if !url.path().starts_with("/videos/") => {
            format!("{site}://{fid}")
        }
        "save.tv" => format!("save.tv://telecast-id/{fid}"),
        "streamrecorder.io" if url.path().starts_with("/clip/") => format!("{site}://clip/{fid}"),
        _ => url.to_string(),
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
