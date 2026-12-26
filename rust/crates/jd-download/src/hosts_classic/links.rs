use super::{Url, first, rx};
use crate::providers::on_domain;

macro_rules! families {
    ($($name:ident: $primary:literal $(, $alias:literal)*;)+) => {
        pub const ALL_DOMAINS: &[&str] = &[$($primary, $($alias,)*)+];
        #[derive(Clone, Copy, PartialEq, Eq)]
        pub(super) enum Host { $($name,)+ }
        impl Host {
            fn find(domain:&str)->Option<Self>{
                match domain { $($primary $(| $alias)* => Some(Self::$name),)+ _=>None }
            }
            pub fn domain(self)->&'static str{
                match self { $(Self::$name => $primary,)+ }
            }
            pub fn allowed(self)->fn(&str)->bool{
                match self { $(Self::$name => |h| on_domain(h,$primary) $(|| on_domain(h,$alias))* || extra(Self::$name,h),)+ }
            }
        }
    };
}
families! {
    Alfa:"alfafile.net";
    Deposit:"depositfiles.com","depositfiles.org","dfiles.eu","dfiles.ru","dfiles.com";
    Fikper:"fikper.com";
    Factory:"filefactory.com";
    Filer:"filer.net";
    Shared:"4shared.com","4shared-china.com","4s.io";
    Nitro:"nitroflare.com","nitroflare.net","nitro.download";
    Mother:"motherless.xxx","motherless.com";
    Drop:"dropmefiles.com.ua","dropmefiles.net","dropmefiles.top";
    Easy:"easyupload.us";
    Gfy:"gfycat.com";
    Disk:"disk.yandex.net","disk.yandex.com","disk.yandex.ru","yadi.sk","yadisk.cc","disk.yandex.com.tr","disk.yandex.ua","disk.yandex.kz";
}

fn extra(host: Host, h: &str) -> bool {
    match host {
        Host::Mother => on_domain(h, "motherlessmedia.com"),
        Host::Disk => {
            h == "cloud-api.yandex.com"
                || on_domain(h, "yandexdisk.net")
                || on_domain(h, "disk.yandexusercontent.com")
        }
        _ => false,
    }
}

pub(super) fn network(h: &str) -> bool {
    ALL_DOMAINS.iter().any(|d| on_domain(h, d)) || extra(Host::Mother, h) || extra(Host::Disk, h)
}

pub(super) struct Link {
    pub host: Host,
    pub id: String,
    pub url: Url,
    pub key: String,
}

pub(super) fn parse(input: &Url) -> Option<Link> {
    if !matches!(input.scheme(), "https" | "http")
        || input.port().is_some()
        || !input.username().is_empty()
        || input.password().is_some()
    {
        return None;
    }
    let domain = input.host_str()?;
    let root = domain.strip_prefix("www.").unwrap_or(domain);
    let api = matches!(domain, "api.4shared.com" | "api.4shared-china.com");
    let host = match domain {
        "classic.filefactory.com" => Host::Factory,
        _ if api => Host::Shared,
        _ => Host::find(root)?,
    };
    route(input, domain, root, api, host)
}

fn route(input: &Url, domain: &str, root: &str, api: bool, host: Host) -> Option<Link> {
    let path = input.path();
    let mut base = host.domain();
    let mut kind = None;
    let (id, route) = match host {
        Host::Disk => return disk(input),
        Host::Alfa => (
            first(rx!(r"^/file/([a-z0-9]+)(?:/[^/]*)?$"), path)?,
            "file/",
        ),
        Host::Deposit => (
            first(rx!(r"^/(?:[a-z0-9_]{1,3}/)?files/([a-z0-9_]+)/?$"), path)?,
            "de/files/",
        ),
        Host::Fikper => (first(rx!(r"^/([a-z0-9]+)(?:/[^/]*)?$"), path)?, ""),
        Host::Factory => {
            base = "www.filefactory.com";
            (
                first(
                    rx!(
                        r"^/(?:file|image|preview|stream|trafficshare/[a-f0-9]{32})/([a-z0-9]+)(?:/[^/]*)?$"
                    ),
                    path,
                )?,
                "file/",
            )
        }
        Host::Filer => (
            first(
                rx!(r"(?-i)^/(?:app\.php/)?(?:get|dl)/([a-z0-9]{16,})/?$"),
                path,
            )?,
            "get/",
        ),
        Host::Shared => {
            let m=rx!(r"^/(?:account/)?(download|get|file|document|embed|photo|video|audio|mp3|office|rar|zip|archive|music|mobile)/([a-z0-9_-]+)(?:/.*)?$").captures(path)?;
            kind = Some(m.get(1)?.as_str().to_ascii_lowercase());
            if api && kind.as_deref() != Some("download") {
                return None;
            }
            base = if api { domain } else { "www.4shared.com" };
            (m.get(2)?.as_str(), if api { "download/" } else { "file/" })
        }
        Host::Nitro => (
            first(rx!(r"(?-i)^/(?:view|watch)/([A-Z0-9]+)(?:/[^/]*)?$"), path)?,
            "view/",
        ),
        Host::Mother => (first(rx!(r"^/([a-f0-9]+)$"), path)?, ""),
        Host::Drop => {
            base = root;
            (
                first(rx!(r"^/(?:[a-z]{2}//?)?([a-z0-9]{3,})/?$"), path)?,
                "en/",
            )
        }
        Host::Easy => (
            first(rx!(r"^/([a-z0-9]{10,})/(?:file|preview)/?$"), path)?,
            "",
        ),
        Host::Gfy => (
            first(rx!(r"^/(?:ifr/)?([a-z0-9]+)(?:-[^/]*)?/?$"), path)?,
            "",
        ),
    };
    if !id.is_ascii() {
        return None;
    }
    let suffix = if host == Host::Easy { "/file" } else { "" };
    let mut url = Url::parse(&format!("https://{base}/{route}{id}{suffix}")).ok()?;
    if api {
        url.set_query(input.query());
    }
    let id = if host == Host::Gfy {
        id.to_ascii_lowercase()
    } else {
        id.into()
    };
    let key = kind.map_or_else(
        || format!("{}://{id}", host.domain()),
        |k| format!("{k}_{id}"),
    );
    Some(Link { host, id, url, key })
}

fn disk(input: &Url) -> Option<Link> {
    let path = input.path().trim_end_matches('/');
    let id = if matches!(path, "/public" | "/disk/public" | "/mail") {
        input
            .query_pairs()
            .find(|(k, _)| k == "hash")
            .map(|(_, v)| v.into_owned())
            .or_else(|| {
                Some(
                    percent_encoding::percent_decode_str(input.fragment()?)
                        .decode_utf8()
                        .ok()?
                        .into_owned(),
                )
            })?
    } else {
        let m = rx!(r"^/([di])/([a-z0-9_-]+)(/.*)?$").captures(path)?;
        let mut key = format!(
            "https://{}/{}/{}",
            input.host_str()?,
            m.get(1)?.as_str(),
            m.get(2)?.as_str()
        );
        if let Some(rest) = m.get(3) {
            key.push(':');
            key.push_str(
                &percent_encoding::percent_decode_str(rest.as_str())
                    .decode_utf8()
                    .ok()?,
            );
        }
        key
    };
    if id.is_empty() || id.starts_with(":/") || id.chars().any(char::is_control) {
        return None;
    }
    let mut url = Url::parse("https://disk.yandex.com/public/").ok()?;
    url.query_pairs_mut().append_pair("hash", &id);
    Some(Link {
        host: Host::Disk,
        key: format!("disk.yandex.net://{id}"),
        id,
        url,
    })
}

#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    Some(parse(url)?.url)
}
#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    Some(parse(url)?.key)
}
#[must_use]
pub fn site_host(url: &Url) -> Option<&'static str> {
    Some(parse(url)?.host.domain())
}
#[must_use]
pub fn is_file(url: &Url) -> bool {
    parse(url).is_some()
}
