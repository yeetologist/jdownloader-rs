use super::{Url, on_domain, rx, valid};
pub const ALL_DOMAINS: &[&str] = &[
    "2li.ru",
    "4shared.com",
    "8chan.ce",
    "8chan.moe",
    "8chan.se",
    "8trx.com",
    "a-s.re",
    "ab.co",
    "afl.to",
    "alturl.com",
    "anotepad.com",
    "artofx.org",
    "atu.ca",
    "avohdlinks.latinomegahd.net",
    "baffleswerv.cc",
    "baidu.com",
    "binbox.io",
    "bit.ly",
    "bneo.info",
    "box.sphinxanime.net",
    "budurl.com",
    "cdn.web-dl.eu.org",
    "chilp.it",
    "clck.ru",
    "clickthru.ca",
    "compupaste.com",
    "controlc.com",
    "crop.dog",
    "cur.bz",
    "cutl.in",
    "cutmy.name",
    "cutt.ly",
    "cutt.us",
    "dai.ly",
    "db.tt",
    "decenturl.com",
    "dlc.ovh",
    "dwld.link",
    "easyurl.net",
    "eepurl.com",
    "engt.co",
    "f5y.info",
    "fburls.com",
    "feedproxy.google.com",
    "fullpaste.todofullxd.com",
    "fvs.io",
    "gelen.org",
    "gg.gg",
    "go.madmimi.com",
    "gpaste.us",
    "hbaz.co",
    "high-way.me",
    "hopepaste.download",
    "hungryleech.com",
    "ift.tt",
    "ivpaste.com",
    "ixxx.com",
    "jpst.it",
    "justpaste.it",
    "jwpaste.com",
    "katfile.dlc.ovh",
    "khsm.io",
    "lan.wtf",
    "lc.cx",
    "ligman.me",
    "link-hs.com",
    "linkth.at",
    "linx.cloud",
    "lnk.acb.im",
    "lowlifeinc.us2.list-manage.com",
    "lupaste.com",
    "maticulo.us",
    "moourl.com",
    "multipaste.org",
    "mydealz.de",
    "noref.co",
    "nudevista.com",
    "ovh.to",
    "ow.ly",
    "pasfox.co",
    "pasfox.com",
    "paste2.org",
    "pastebin.com",
    "pasted.co",
    "pastehere.xyz",
    "pastehill.com",
    "pettyurl.com",
    "pfree.gatonplayseries.com",
    "pip.bz",
    "po.st",
    "ponychan.net",
    "prfrtv.co",
    "rapidsky.net",
    "rb.gy",
    "rebrandly.com",
    "redirects.ca",
    "ri.ms",
    "securely.link",
    "sendurl.me",
    "share-films.net",
    "sharingdb.com",
    "short.redirect.am",
    "smarturl.eu",
    "smarturl.it",
    "smv.tv",
    "somosmovies.com",
    "soo.gd",
    "spaste.com",
    "starturl.com",
    "sth.gdn",
    "tbnvid.com",
    "textup.fr",
    "tiny.pl",
    "tinypaste.com",
    "tinyw.in",
    "tma.cx",
    "tny.cz",
    "trib.al",
    "u.to",
    "uboachan.net",
    "up.ht",
    "upx.nz",
    "urlm.in",
    "video.nudevista.com",
    "wapurl.co.uk",
    "workers.cloudflare.com",
    "workers.dev",
    "xfile.link",
    "yhoo.it",
    "ymlp.com",
    "yourserie.com",
    "youtu.be",
    "youtubz.link",
    "zpaste.net",
];
fn generic(domain: &str, url: &Url) -> bool {
    let path = &url[url::Position::BeforePath..url::Position::AfterQuery];
    match domain {
        "tma.cx" | "lc.cx" | "a-s.re" | "lan.wtf" | "cutl.in" | "hbaz.co" | "8trx.com"
        | "eepurl.com" | "youtubz.link" | "securely.link" | "ligman.me" | "cur.bz" | "ovh.to"
        | "po.st" | "rapidsky.net" | "smarturl.it" | "up.ht" | "dai.ly" | "db.tt" | "gg.gg"
        | "cutt.us" | "link-hs.com" | "rb.gy" => rx!(r"^/[A-Za-z0-9]+$").is_match(path),
        "crop.dog" => rx!(r"^/[a-zA-Z0-9_]+$").is_match(path),
        "sendurl.me" | "upx.nz" | "engt.co" | "ift.tt" | "urlm.in" | "tinyw.in" | "budurl.com"
        | "moourl.com" => rx!(r"^/[a-zA-Z0-9]+$").is_match(path),
        "xfile.link" => rx!(r"^/links/download/[0-9a-fA-F]+$").is_match(path),
        "mydealz.de" => rx!(r"^/visit/threaddesc/\d+/\d+$").is_match(path),
        "yourserie.com" => rx!(r"^/l/\w+$").is_match(path),
        "linx.cloud" => rx!(r"^/download/[a-z0-9]+$").is_match(path),
        "ixxx.com" => rx!(r"^/out/\?l=[A-Za-z0-9&=%/]+$").is_match(path),
        "4shared.com" => rx!(r"^/s/f[a-zA-Z0-9]+$").is_match(path),
        "hungryleech.com" => rx!(r"^/redir/[a-zA-Z0-9]+(?:/[\w-]+)?$").is_match(path),
        "soo.gd" => rx!(r"^/.+$").is_match(path),
        "afl.to" => rx!(r"^/[a-z0-9A-Z]{7}$").is_match(path),
        "noref.co" => rx!(r"^/\?id=\d+$").is_match(path),
        "somosmovies.com" | "smv.tv" => rx!(r"^/link/[A-Za-z0-9=]+/?$").is_match(path),
        "feedproxy.google.com" => rx!(r"^/~r/.+$").is_match(path),
        "pip.bz" | "u.to" => rx!(r"^/[A-Za-z0-9-]+$").is_match(path),
        "share-films.net" => rx!(r"^/redirect\.php\?url=[a-z0-9]+$").is_match(path),
        "fburls.com" => rx!(r"^/\d+-[A-Za-z0-9]+$").is_match(path),
        "go.madmimi.com" => rx!(r"^/redirects/[a-zA-Z0-9]+\?pa=\d+$").is_match(path),
        "alturl.com" | "sharingdb.com" | "ri.ms" | "artofx.org" => {
            rx!(r"^/[a-z0-9]+$").is_match(path)
        }
        "yhoo.it" | "ow.ly" | "maticulo.us" | "trib.al" | "ab.co" | "tiny.pl" | "sth.gdn"
        | "cutt.ly" => rx!(r"^/[\w]+$").is_match(path),
        "cutmy.name" => rx!(r"^/(u/[a-f0-9]{6,8}|[a-z0-9]+)$").is_match(path),
        "baidu.com" => rx!(r"^/link\?url=[A-Za-z0-9_-]+$").is_match(path),
        "clck.ru" => rx!(r"^/(d/[A-Za-z0-9_-]+|[A-Za-z0-9_-]+)$").is_match(path),
        "youtu.be" => rx!(r"^/[a-z_A-Z0-9-]+(?:\?\S+)?$").is_match(path),
        "redirects.ca" | "clickthru.ca" | "atu.ca" | "easyurl.net" => {
            rx!(r"^(/[a-zA-Z0-9]+)?$").is_match(path)
        }
        "smarturl.eu" => rx!(r"^/\?[a-zA-Z0-9]+$").is_match(path),
        "linkth.at" => rx!(r"^/[a-z]+$").is_match(path),
        "gelen.org" => rx!(r"^/[0-9]+$").is_match(path),
        "pettyurl.com" => rx!(r"^/[0-9a-z]+$").is_match(path),
        "decenturl.com" => rx!(r"^/[a-z0-9.-]+$").is_match(path),
        "f5y.info" => rx!(r"^/[a-zA-Z-]+$").is_match(path),
        "starturl.com" => rx!(r"^/[a-z_]+$").is_match(path),
        "wapurl.co.uk" => rx!(r"^/\?[0-9A-Z]+$").is_match(path),
        "short.redirect.am" => rx!(r"^/\?[\w]+$").is_match(path),
        "2li.ru" => rx!(r"^//[a-z0-9]+$").is_match(path),
        "ymlp.com" => rx!(r"^(www\.)?t\.ymlp\d+\.com/[a-z0-9]+/click\.php$")
            .is_match(&url[url::Position::BeforeHost..url::Position::AfterQuery]),
        "lowlifeinc.us2.list-manage.com" => {
            rx!(r"^/track/click\?u=[a-z0-9]+&id=[a-z0-9]+&e=[a-z0-9]+$").is_match(path)
        }
        "chilp.it" => rx!(r"^/\??\w{6}$").is_match(path),
        "bit.ly" => rx!(r"^/[\w-]+$").is_match(path),
        "prfrtv.co" => rx!(r"^/links/[A-Za-z0-9]+/?$").is_match(path),
        "fvs.io" => rx!(r"^/redirector?.+$").is_match(path),
        "video.nudevista.com" => rx!(r"^video\.nudevista\.com/video/.+$")
            .is_match(&url[url::Position::BeforeHost..url::Position::AfterQuery]),
        "tbnvid.com" => rx!(r"^/v/[A-Za-z0-9]+$").is_match(path),
        "baffleswerv.cc" => rx!(r"^/\?bs=.*$").is_match(path),
        "bneo.info" => rx!(r"^/file-id=\d+/?$").is_match(path),
        _ => false,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Directory,
    Drive,
    Board,
    Thread,
    Redirect,
    Paste,
}

pub(super) fn domain(host: &str) -> Option<&'static str> {
    if rx!(r"^(www\.)?t\.ymlp\d+\.com$").is_match(host) {
        return Some("ymlp.com");
    }
    ALL_DOMAINS
        .iter()
        .copied()
        .filter(|d| on_domain(host, d))
        .max_by_key(|d| d.len())
}

pub(super) fn classify(url: &Url) -> Option<(&'static str, Kind)> {
    if !valid(url) {
        return None;
    }
    let host = url.host_str()?;
    let d = domain(host)?;
    let p = url.path();
    let full = &url[url::Position::BeforePath..url::Position::AfterQuery];
    let bare = host.strip_prefix("www.").map_or(host, |h| h) == d;
    let k = match d {
        "workers.dev" | "workers.cloudflare.com" | "cdn.web-dl.eu.org" if p.len() > 1 => {
            Kind::Drive
        }
        "high-way.me" | "dwld.link"
            if host != d && rx!(r"^/(dl(u|t|\d+)/[a-z0-9]+/.*|dav/.+)$").is_match(p) =>
        {
            Kind::Directory
        }
        "ponychan.net" | "uboachan.net"
            if bare && rx!(r"^/.+/(res/\d+|\d+|index)\.html$").is_match(p) =>
        {
            Kind::Board
        }
        "8chan.moe" | "8chan.se" | "8chan.ce"
            if bare && rx!(r"^/[^/]+/res/\d+\.html$").is_match(p) =>
        {
            Kind::Thread
        }
        "khsm.io" if rx!(r"^/link/\d+$").is_match(p) => Kind::Redirect,
        "dlc.ovh" | "katfile.dlc.ovh"
            if host != "dlc.ovh"
                && rx!(r"^/(enlace/redireccion|online/mostrar)/[^/]+$").is_match(p) =>
        {
            Kind::Redirect
        }
        _ if bare && paste_path(d, full) => Kind::Paste,
        "artofx.org" if p.starts_with("/links") => return None,
        _ if generic(d, url) => Kind::Redirect,
        _ => return None,
    };
    Some((d, k))
}

fn paste_path(d: &str, path: &str) -> bool {
    match d {
        "anotepad.com" => rx!(r"^/notes/[a-z0-9]+$").is_match(path),
        "justpaste.it" | "jpst.it" => {
            rx!(r"^/[a-z0-9]+$").is_match(path)
                && path
                    .bytes()
                    .any(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        }
        "jwpaste.com" => rx!(r"^/v/\d+$").is_match(path),
        "lnk.acb.im" | "paste2.org" | "pastehere.xyz" | "textup.fr" | "gpaste.us" | "pasfox.co"
        | "pasfox.com" => rx!(r"^/[a-z0-9]+/?$").is_match(path),
        "pastebin.com" => {
            rx!(r"^/(?:(?:download|raw)\.php\?i=|(?:raw|dl|print|report)/)?[a-z0-9]{2,}$")
                .is_match(path)
        }
        "pastehill.com" => rx!(r"^/(?:download/|embed/)?[a-z0-9]+$").is_match(path),
        "compupaste.com"
        | "lupaste.com"
        | "pfree.gatonplayseries.com"
        | "avohdlinks.latinomegahd.net"
        | "hopepaste.download"
        | "fullpaste.todofullxd.com"
        | "box.sphinxanime.net"
        | "multipaste.org" => rx!(r"^/(index\.php)?\?v=[a-z0-9-]+$").is_match(path),
        "ivpaste.com" => rx!(r"^/(v/|view\.php\?id=)[a-z0-9]+$").is_match(path),
        "controlc.com" | "tinypaste.com" | "tny.cz" | "pasted.co" | "binbox.io" => {
            rx!(r"^/[a-z0-9]+$").is_match(path)
                && !rx!(r"^/(tools|terms|api|contact|login|register|press)").is_match(path)
        }
        "spaste.com" => rx!(
            r"^/((site/checkPasteUrl|p/?)\?c=[a-z0-9]{10}|s/[a-z0-9]{6}|r/[a-z0-9]{6}\?link=.+)$"
        )
        .is_match(path),
        "zpaste.net" => rx!(r"^/p/[a-z0-9]+$").is_match(path),
        _ => false,
    }
}
