use super::{Url, first, on_domain, rx};

pub const ALL_DOMAINS: &[&str] = &[
    "archive.org",
    "civitai.com",
    "civitai.red",
    "cloud.mail.ru",
    "datacloudmail.ru",
    "onedrive.live.com",
    "skydrive.live.com",
    "1drv.ms",
    "sdrv.ms",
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
    "apkmirror.com",
    "moddb.com",
    "moddbdecrypted.com",
    "nexusmods.com",
    "coomer.st",
    "coomer.su",
    "coomer.party",
    "kemono.cr",
    "kemono.su",
    "kemono.party",
    "pawchive.pw",
    "pawchive.st",
    "tumblr.com",
    "pinterest.com",
    "pinterest.at",
    "pinterest.de",
    "pinterest.fr",
    "pinterest.it",
    "pinterest.es",
    "pinterest.co.uk",
    "pinterest.se",
    "uploadhaven.com",
];

pub(super) struct Link {
    pub host: &'static str,
    pub url: Url,
    pub id: String,
}

pub(super) fn param(url: &Url, key: &str) -> Option<String> {
    let mut values = url
        .query_pairs()
        .filter(|(k, _)| k.eq_ignore_ascii_case(key));
    let value = values.next()?.1;
    (!value.is_empty() && values.next().is_none()).then(|| value.into_owned())
}

fn number(url: &Url, key: &str) -> Option<String> {
    param(url, key).filter(|v| rx!(r"^[0-9]+$").is_match(v))
}

fn domain(h: &str) -> Option<&'static str> {
    let domain = ALL_DOMAINS.iter().copied().find(|d| on_domain(h, d))?;
    let sub = h.strip_suffix(domain)?.trim_end_matches('.');
    let www = matches!(sub, "" | "www");
    match domain {
        "archive.org" if rx!(r"^[a-z0-9_.]*$").is_match(sub) => Some(domain),
        "tumblr.com" if rx!(r"^(?:[a-z0-9]+\.media|vtt)$").is_match(sub) => Some(domain),
        "datacloudmail.ru" if rx!(r"^[a-z0-9]+$").is_match(sub) => Some("cloud.mail.ru"),
        "cloud.mail.ru" | "onedrive.live.com" if sub.is_empty() => Some(domain),
        "tumblr.com" | "cloud.mail.ru" | "datacloudmail.ru" | "onedrive.live.com"
        | "archive.org" => None,
        d if d.starts_with("pinterest.") && (www || rx!(r"^[a-z]{2}$").is_match(sub)) => {
            Some("pinterest.com")
        }
        "teraearn.com" | "1024tera.com" | "teraboxapp.com" | "dubox.com" | "4funbox.com"
        | "mirrobox.com" | "1024terabox.com" | "terabox.app" | "gibibox.com" | "goaibox.com"
        | "terabox.com"
            if rx!(r"^\w*$").is_match(sub) =>
        {
            Some("terabox.com")
        }
        _ if !www => None,
        "skydrive.live.com" | "1drv.ms" | "sdrv.ms" => Some("onedrive.live.com"),
        "civitai.red" => Some("civitai.com"),
        "moddbdecrypted.com" => Some("moddb.com"),
        "coomer.su" | "coomer.party" => Some("coomer.st"),
        "kemono.su" | "kemono.party" => Some("kemono.cr"),
        "pawchive.st" => Some("pawchive.pw"),
        d if d.starts_with("pinterest.") => None,
        _ => Some(domain),
    }
}

fn special_id(host: &str, url: &Url) -> Option<String> {
    let path = url.path();
    match host {
        "onedrive.live.com"
            if matches!(
                url.host_str(),
                Some("1drv.ms" | "sdrv.ms" | "www.1drv.ms" | "www.sdrv.ms")
            ) =>
        {
            rx!(r"^/(?:[a-z]/s!?)?[a-z0-9_!.-]+/?$")
                .is_match(path)
                .then(|| url.as_str().to_owned())
        }
        "onedrive.live.com"
            if rx!(r"^/(?:redir(?:\.aspx)?|download(?:\.aspx)?|embed|view\.aspx)?/?$")
                .is_match(path) =>
        {
            let item = param(url, "resid").or_else(|| param(url, "id"))?;
            let cid = first(rx!(r"^([a-f0-9]+)![a-z0-9_-]+$"), &item)?;
            if param(url, "cid").is_some_and(|v| !v.eq_ignore_ascii_case(cid)) {
                return None;
            }
            Some(format!("{host}://{item}"))
        }
        "terabox.com"
            if rx!(r"^/(?:[a-z0-9]+/)?(?:sharing|share)/(?:link|videoPlay|filelist|init)/?$")
                .is_match(path) =>
        {
            param(url, "surl").filter(|v| rx!(r"^[a-z0-9_-]+$").is_match(v))?;
            Some(format!("{host}://{}", number(url, "fsid")?))
        }
        "nexusmods.com" if url.scheme() == "nxm" => {
            let id = first(rx!(r"^/mods/[0-9]+/files/([0-9]+)$"), path)?;
            if !rx!(r"^[a-z0-9_-]+$").is_match(url.host_str()?)
                || !rx!(r"^key=[a-z0-9_/+=%\-]+&expires=[0-9]+&user_id=[0-9]+$")
                    .is_match(url.query()?)
            {
                return None;
            }
            Some(format!("{host}://{id}"))
        }
        "nexusmods.com" if path.eq_ignore_ascii_case("/Core/Libs/Common/Widgets/DownloadPopUp") => {
            number(url, "game_id")?;
            Some(format!("{host}://{}", number(url, "id")?))
        }
        "uploadhaven.com" => Some(format!(
            "{host}://{}",
            first(rx!(r"^/download/([a-f0-9]{32})/?$"), path)?
        )),
        "pinterest.com" => Some(format!(
            "pinterest_pin://{}",
            first(rx!(r"^/pin/([a-z0-9_-]+)/?$"), path)?
        )),
        "civitai.com" => {
            let (kind, id) = if let Some(id) = first(rx!(r"^/images/([0-9]+)/?$"), path) {
                ("image", id)
            } else {
                (
                    "download_models",
                    first(rx!(r"^/api/download/models/([0-9]+)/?$"), path)?,
                )
            };
            Some(format!("civitai://{kind}/{id}"))
        }
        _ => None,
    }
}

fn ordinary(host: &str, url: &Url) -> bool {
    let p = url.path();
    match host {
        "archive.org" => rx!(r"^/download/[^/]+/[^/]+(?:/[^/]+)*$").is_match(p),
        "cloud.mail.ru" if url.host_str() == Some(host) => {
            rx!(r"^/public/[a-z0-9]+/[a-z0-9]+(?:/[^/]+)*/?$").is_match(p)
        }
        "cloud.mail.ru" => rx!(r"^/weblink/(?:view|get)/[a-z0-9]+/[^/]+/[^/]+$").is_match(p),
        "apkmirror.com" => rx!(r"^/apk/[^/]+/[^/]+/[^/]+/[^/]+-download/?$").is_match(p),
        "moddb.com" => {
            rx!(r"^/(?:games|mods|engines|groups)/.+/(?:addons|downloads)/[a-z0-9-]+/?$")
                .is_match(p)
        }
        "tumblr.com" if url.host_str() == Some("vtt.tumblr.com") => {
            rx!(r"^/tumblr_[a-z0-9]+\.mp4$").is_match(p)
        }
        "tumblr.com" => p.len() > 1 && !p.ends_with('/'),
        "kemono.cr" | "coomer.st" | "pawchive.pw" => {
            rx!(r"^/[a-z0-9_-]+/user/[\w.-]+/post/(?:p-)?[a-z0-9]+(?:/revision/[0-9]+)?/?$")
                .is_match(p)
                || rx!(r"^/data/[a-f0-9]{2}/[a-f0-9]{2}/[a-f0-9]{64}(?:\.[a-z0-9]+)?$").is_match(p)
        }
        _ => false,
    }
}

pub(super) fn parse(input: &Url) -> Option<Link> {
    if input.port().is_some() || input.password().is_some() || !input.username().is_empty() {
        return None;
    }
    let mut url = input.clone();
    url.set_fragment(None);
    let host = match input.scheme() {
        "nxm" => "nexusmods.com",
        "http" | "https" => {
            let host = domain(input.host_str()?)?;
            url.set_scheme("https").ok()?;
            match host {
                "onedrive.live.com" if on_domain(input.host_str()?, "skydrive.live.com") => {
                    url.set_host(Some(host)).ok()?;
                }

                "kemono.cr" | "coomer.st" | "pawchive.pw" | "civitai.com" | "terabox.com" => {
                    url.set_host(Some(host)).ok()?;
                }
                "moddb.com" | "pinterest.com" | "apkmirror.com" | "nexusmods.com" => {
                    url.set_host(Some(&format!("www.{host}"))).ok()?;
                }
                _ => {}
            }
            host
        }
        _ => return None,
    };
    let id = if ordinary(host, &url) {
        if matches!(host, "kemono.cr" | "coomer.st" | "pawchive.pw") {
            first(
                rx!(r"^/data/[a-f0-9]{2}/[a-f0-9]{2}/([a-f0-9]{64})"),
                url.path(),
            )
            .map_or_else(
                || format!("kemonocoomer://path/{}", url.path()),
                |hash| format!("kemonocoomer://filehash_sha256/{hash}"),
            )
        } else {
            url.as_str().to_owned()
        }
    } else {
        special_id(host, &url)?
    };
    Some(Link { host, url, id })
}

#[must_use]
pub fn is_file(url: &Url) -> bool {
    parse(url).is_some()
}
#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    Some(parse(url)?.url)
}
#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    Some(parse(url)?.id)
}
#[must_use]
pub fn site_host(url: &Url) -> Option<&'static str> {
    Some(parse(url)?.host)
}
