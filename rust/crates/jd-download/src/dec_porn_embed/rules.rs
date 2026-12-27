use super::{Error, Url, decode, first, rx, site_host};

pub(super) fn matches(site: &str, path: &str) -> bool {
    match site {
        "amateurmasturbations.com" => {
            rx!(r"^/(\d+/[a-z0-9\-]+/|video/[\w\-]+-\d+\.html)$").is_match(path)
        },
        "badjojo.com" => rx!(r"^/(\d+)/([a-z0-9\-]+)/?$").is_match(path),
        "boobinspector.com" => rx!(r"^/videos/(\d+)$").is_match(path),
        "boysfood.com" => {
            rx!(r"^/(?:free-porn-videos|videos)/\d+/[a-z0-9\-]+$").is_match(path)
        },
        "burningcamel.com" => {
            rx!(r"^(/video/([a-z0-9-]+(/\d+)?)|/\d{4}/\d{2}/\d{2}/([\w-]+)/?)$").is_match(path)
        },
        "camvideos.org" => rx!(r"^/videos/(\d+)/([^/#?]+)/$").is_match(path),
        "caminspector.net" => rx!(r"^/videos/\d+/([a-z0-9\-]+)/$").is_match(path),
        "camseek.tv" => rx!(r"^/videos/(\d+)/([a-z0-9\-]+)/?$").is_match(path),
        "camwhores.tv" => {
            rx!(r"^/videos/(?:\d+/[a-z0-9\-]+/|private/[a-z0-9\-]+/)$").is_match(path)
        },
        "cliphunter.com" => rx!(r"^/videos/(\d+)/([a-z0-9\-]+)/?$").is_match(path),
        "crazyporn.xxx" => rx!(r"^/videos/(\d+)/([\w\-]+)/$").is_match(path),
        "definebabe.com" => rx!(r"^/video/([a-z0-9]+)/([a-z0-9\-]+)/$").is_match(path),
        "donkparty.com" => rx!(r"^/videos/\d+/([\w\-]+)$").is_match(path),
        "ero-video.net" => rx!(r"^/movie/\?mcd=[A-Za-z0-9]+$").is_match(path),
        "fapbox.com" => rx!(r"^/videos/(\d+)/([\w\-]+)/?$").is_match(path),
        "freeviewmovies.com" => rx!(r"^/videos?/(\d+)/([a-z0-9\-]+)$").is_match(path),
        "frprn.com" => rx!(r"^/(?:embed|videos)/(\d+)/$").is_match(path),
        "fullporner.com" => rx!(r"^/watch/([a-f0-9]{24})$").is_match(path),
        "hqporner.com" => rx!(r"^/hdporn/\d+\-([^/]+)\.html$").is_match(path),
        "hqpornerpro.com" => rx!(r"^/([^/]+)$").is_match(path),
        "kamababax.com" => {
            !rx!(r"^/(tags?|categories)").is_match(path) && rx!(r"^/([a-z0-9\-]+)/?$").is_match(path)
        },
        "nudespree.com" => rx!(r"^/videos/(\d+)/([a-z0-9\-]+)/$").is_match(path),
        "pornado.co" | "tubesafari.com" => {
            rx!(r"^/video\?id=[a-z0-9\-_]+(?:&d=.+)?$").is_match(path)
        },
        "pornozavr.net" => rx!(r"^/video-(\d+)-([a-z0-9\-]+)\.html$").is_match(path),
        "pornvideost.com" => rx!(r"^/video/([\w\-]+)$").is_match(path),
        "pornzog.com" => rx!(r"^/video/\d+(?:/[a-z0-9\-]+/?)?$").is_match(path),
        "privaterecords.life" => rx!(r"^/videos/\d+-([a-z0-9\-]+)\.html$").is_match(path),
        "rasha-porno.cc" => rx!(r"^/video/\d+/?$").is_match(path),
        "rule34collection.com" => {
            !rx!(r"^/(actor|tags?|categories)").is_match(path) && rx!(r"^/[^/\?#]+/?$").is_match(path)
        },
        "sex.com" => {
            rx!(r"^(/video/\d+.*?|/(?:[a-z]{2}/)?shorts/(?:creator/)?(([\w\-]+)/video/([\w\-]+))|/user/([a-z0-9\-]+)/([a-z0-9\-]+)/|/pin/\d+(-[a-z0-9\-]+)?/|/[a-z]{2}/pics/\d+|/picture/\d+/?|/(?:[a-z]{2}/)?gifs/\d+/?|/link/out\?id=\d+)$").is_match(path)
        },
        "smutr.com" => rx!(r"^/v/(\d+)/?$").is_match(path),
        "pornrabbit.com" => {
            rx!(r"^/(video/[a-z0-9\-_]+-\d+\.html|videos/\d+/[a-z0-9\-_]+/?)$").is_match(path)
        },
        "stileproject.com" => {
            rx!(r"^/(video/[a-z0-9\-_]+-\d+\.html|videos/\d+/[a-z0-9\-_]+/?)$").is_match(path)
        },
        "pornsteep.com" => rx!(r"^/video/([a-z0-9-]+)\-(\d+)\.html$").is_match(path),
        "vidxporn.com" => rx!(r"^/video/([a-z0-9-]+)\-(\d+)\.html$").is_match(path),
        "pornziz.com" => rx!(r"^/video/([a-z0-9\-]+)\-\d+\.html$").is_match(path),
        "xnhub.com" => rx!(r"^/video/([a-z0-9\-]+)\-\d+\.html$").is_match(path),
        "watchfree.com" => rx!(r"^/video/([a-z0-9\-]+)-(\d+)\.html$").is_match(path),
        "wild-pornstars.com" => rx!(r"^/videos/(\d+)/([\w\-]+)/$").is_match(path),
        "xxxbunker.com" => {
            !rx!(r"^/(embed|player|terms-of-service|contact-us|privacy-policy|search|javascript|tos|flash|footer|display|videoList|embedcode_|categories|newest|toprated|mostviewed|pornstars|forgotpassword|ourfavorites|signup|contactus|community|tags)").is_match(path) && rx!(r"^/([a-z0-9_\-]+)$").is_match(path)
        },
        _ => false,
    }
}

pub(super) fn external_redirect(site: &str) -> bool {
    matches!(
        site,
        "amateurmasturbations.com"
            | "boobinspector.com"
            | "crazyporn.xxx"
            | "donkparty.com"
            | "smutr.com"
            | "watchfree.com"
            | "wild-pornstars.com"
    )
}

pub(super) fn check(site: &str, url: &Url, status: u16, body: &str) -> Result<(), Error> {
    let gone = url.path().contains("/404.php");
    let offline = match site {
        "badjojo.com" | "burningcamel.com" => site_host(url) != Some(site),
        "amateurmasturbations.com" | "cliphunter.com" | "privaterecords.life" => gone,
        "camwhores.tv" => rx!(r">\s*404 / Page not found").is_match(body),
        "crazyporn.xxx" => gone || !rx!(r"/embed/\d+").is_match(body),
        "definebabe.com" => rx!("Error with fetching video").is_match(body),
        "donkparty.com" => {
            rx!(r"Media not found!<|<title> free sex video - DonkParty</title>").is_match(body)
        }
        "freeviewmovies.com" => rx!(r">\s*404 Error Page").is_match(body),
        "pornvideost.com" => gone || body.contains("/embed//\""),
        "smutr.com" => gone || rx!(r">\s*This video has been removed").is_match(body),
        "stileproject.com" | "pornrabbit.com" => {
            rx!(r#">\s*404 Error Page|video_removed_dmca\.jpg"|error">We're sorry"#).is_match(body)
        }
        "pornsteep.com" | "vidxporn.com" => rx!(
            r#">\s*We're sorry, the content titled|class=["']player["'][^>]*>\s*Deleted\s*</div>"#
        )
        .is_match(body),
        "watchfree.com" => rx!("404 Not Found<|Page not found").is_match(body),
        "xxxbunker.com" => rx!(r">\s*VIDEO NOT AVAILABLE").is_match(body),
        _ => false,
    };
    match status {
        404 | 410 => Err(Error::NotFound),
        502 if site == "sex.com" => Err(Error::NotFound),
        401 => Err(Error::AccountRequired),
        403 => Err(Error::Restricted),
        429 => Err(Error::RateLimited(None)),
        500.. => Err(Error::Network),
        _ if offline => Err(Error::NotFound),
        _ => Ok(()),
    }
}

pub(super) fn selfhosted(site: &str, url: &Url, body: &str) -> bool {
    let host = url.domain().unwrap_or_default().trim_start_matches("www.");
    match site {
        "boobinspector.com" => rx!(r"/videos/embed/\d+").is_match(body),
        "burningcamel.com" => rx!(r#"createPlayer\("https?://[^"]+","http://|burningcamel\.com/media/videos/"#).is_match(body),
        "camwhores.tv" => {
            rx!(r">\s*This video is a private video uploaded").is_match(body)
                || first(rx!(r"/videos/(\d+)"),url.path())
                    .is_some_and(|id| body.contains(&format!("{host}/embed/{id}")))
        }
        "definebabe.com" => rx!(r#"video_id=\d+|id=['"]comment_object_id['"]\s+value=['"]\d+|['"]video_id['"]\s*:\s*\d+"#).is_match(body),
        "donkparty.com" => rx!(r#"get_file|video_id\s*:\s*['"]\d+"#).is_match(body),
        "frprn.com" => rx!(r"frprn\.com/embed/\d+").is_match(body),
        "kamababax.com" => rx!(r#"schema\.org/VideoObject|class=['"]video-player['"]"#).is_match(body),
        "pornozavr.net" => rx!(r#"property=['"]og:video:url['"]\s+content=['"]https?://"#).is_match(body),
        "privaterecords.life" => rx!(r#"video_url\s*:\s*['"][^'"]+/get_file/"#).is_match(body),
        "xxxbunker.com" => rx!(r"xxxbunker\.com/(embed|player)/\d+").is_match(body),
        _ => false,
    }
}

pub(super) fn title(site: &str, url: &Url, body: &str) -> Option<String> {
    let html = first(rx!(r"<title[^>]*>\s*([^<]+)</title>"), body);
    let og = first(
        rx!(r#"property=['"]og:title['"]\s+content=['"]([^"<>]+?)['"]\s*/?>"#),
        body,
    );
    let slug = url.path().trim_end_matches('/').rsplit('/').next()?;
    let clean = slug.trim_end_matches(".html");
    let simple = first(rx!(r"^(.+)-\d+$"), clean).unwrap_or(clean);
    let label = match site {
        "definebabe.com" => first(rx!(r#"<div id=['"]sp['"]>\s*<b>([^<]+)"#), body)
            .or(og)
            .or(html),
        "fullporner.com" => first(
            rx!(r#"class=['"]single-video-title[^>]*>\s*<h2>([^<]+)"#),
            body,
        ),
        "camwhores.tv" => first(rx!(r#"video_title\s*:\s*'([^']+)'"#), body),
        "hqporner.com" | "hqpornerpro.com" => first(
            rx!(r#"<h1[^>]*class=['"]main-h1['"][^>]*>\s*([^<]+)"#),
            body,
        ),
        "ero-video.net" => first(rx!(r#"class=['"]meta__title['"]>([^<]+)"#), body)
            .or(html)
            .map(|t| {
                t.trim_start_matches("Watch ")
                    .trim_end_matches("- Movie - Free Porn Video sharing site ero-video.net")
            })
            .or_else(|| url.query()?.strip_prefix("mcd=")),
        "smutr.com" => first(rx!(r#"<h1 class=['"]title['"]>([^<]+)"#), body)
            .or_else(|| html.map(|t| t.trim_end_matches(" Porn Video"))),
        "pornado.co" | "tubesafari.com" => html
            .and_then(|t| t.rsplit_once(" - ").map(|p| p.0))
            .or_else(|| url.query()?.split_once("&d=").map(|p| p.1)),
        "badjojo.com" | "boobinspector.com" | "frprn.com" => html,
        "xxxbunker.com" => og,
        "amateurmasturbations.com" => Some(url.path().trim_start_matches('/')),
        "camvideos.org" | "caminspector.net" | "camseek.tv" | "crazyporn.xxx"
        | "wild-pornstars.com" | "pornvideost.com" | "nudespree.com" => Some(slug),
        "watchfree.com" => Some(simple),
        "privaterecords.life" => Some(clean.split_once('-')?.1),
        _ => None,
    };
    if let Some(t) = label.filter(|t| !t.trim().is_empty()) {
        return Some(decode(t.trim()));
    }
    let raw = match site {
        "hqporner.com" => clean.split_once('-')?.1,
        "pornozavr.net" => clean.splitn(3, '-').nth(2)?,
        "camwhores.tv" => {
            return Some(
                rx!(r"(-[a-f0-9]{8})?-[a-f0-9]{16}-?$")
                    .replace_all(slug, "")
                    .replace('-', " "),
            );
        }
        "stileproject.com" | "pornrabbit.com" | "pornsteep.com" | "vidxporn.com"
        | "pornziz.com" | "xnhub.com"
            if clean != slug =>
        {
            simple
        }
        "boysfood.com" | "cliphunter.com" | "definebabe.com" | "donkparty.com" | "fapbox.com"
        | "freeviewmovies.com" | "kamababax.com" | "stileproject.com" | "pornrabbit.com"
        | "hqpornerpro.com" | "frprn.com" => slug,
        _ => return html.or(og).map(|t| decode(t.trim())),
    };
    Some(raw.replace('-', " ").trim().to_owned())
}
