use crate::{
    hostweb::{
        self, Api, Method, Net, Page, Scope, Session,
        text::{decode, rx},
    },
    providers::{DIRECT_MAX_CHUNKS, on_domain},
};
use http::{HeaderMap, HeaderValue, StatusCode, header};
use jd_form::cancel::CancelToken;
use reqwest::Url;
use std::fmt;

pub const DOMAINS: [&str; 1] = ["streamcash.to"];
pub const MAX_CHUNKS: usize = DIRECT_MAX_CHUNKS;
pub const LOOPBACK_VAR: &str = "JD_VIDEO_LOOPBACK_PORT";
const PROCESSING_WAIT_SECS: u64 = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Missing,
    Captcha,
    Request,
    Unavailable(u64),
    Unsupported,
    Cancelled,
}

impl Error {
    #[must_use]
    pub const fn wait(self) -> Option<std::time::Duration> {
        match self {
            Self::Unavailable(s) => Some(std::time::Duration::from_secs(s)),
            _ => None,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid => f.write_str("Invalid or oversized StreamCash response"),
            Self::Missing => f.write_str("StreamCash video not found"),
            Self::Captcha => {
                f.write_str("StreamCash requires a CAPTCHA or challenge; not solved automatically")
            }
            Self::Request => f.write_str("StreamCash request failed"),
            Self::Unavailable(s) => {
                write!(
                    f,
                    "StreamCash video is processing or unavailable; retry in {s} s"
                )
            }
            Self::Unsupported => f.write_str("StreamCash stream URL is unavailable or unsupported"),
            Self::Cancelled => f.write_str("StreamCash request cancelled"),
        }
    }
}

impl std::error::Error for Error {}

impl From<hostweb::Fault> for Error {
    fn from(fault: hostweb::Fault) -> Self {
        match fault {
            hostweb::Fault::Invalid => Self::Invalid,
            hostweb::Fault::Request => Self::Request,
            hostweb::Fault::Cancelled => Self::Cancelled,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub fuid: String,
}

impl Link {
    #[must_use]
    pub fn watch_url(&self) -> Url {
        Url::parse(&format!("https://streamcash.to/watch/{}", self.fuid)).unwrap_or_else(|_| {
            Url::parse("https://streamcash.to/").unwrap_or_else(|_| unreachable!())
        })
    }

    #[must_use]
    pub fn link_id(&self) -> String {
        format!("streamcash.to://{}", self.fuid)
    }

    #[must_use]
    pub fn default_name(&self) -> String {
        format!("{}.mp4", self.fuid)
    }
}

fn bare(host: &str) -> String {
    let lower = host.trim_end_matches('.').to_ascii_lowercase();
    lower
        .strip_prefix("www.")
        .map_or_else(|| lower.clone(), str::to_owned)
}

#[must_use]
pub fn is_host(host: &str) -> bool {
    let lower = host.trim_end_matches('.').to_ascii_lowercase();
    DOMAINS.iter().any(|d| on_domain(&lower, d))
}

fn is_page_host(host: &str) -> bool {
    DOMAINS.contains(&bare(host).as_str())
}

#[must_use]
pub fn parse(url: &Url) -> Option<Link> {
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.fragment().is_some()
        || url.query().is_some()
    {
        return None;
    }
    let host = url.host_str()?;
    if !is_page_host(host) {
        return None;
    }
    let caps = rx!(r"^/(?:watch|embed)/([a-zA-Z0-9]{10})$").captures(url.path())?;
    Some(Link {
        fuid: caps.get(1)?.as_str().to_owned(),
    })
}

#[must_use]
pub fn is_file(url: &Url) -> bool {
    parse(url).is_some()
}

#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    Some(parse(url)?.link_id())
}

#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    Some(parse(url)?.watch_url())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    pub available: bool,
    pub name: String,
    pub size: Option<u64>,
    pub variant: Option<String>,
    pub hls_url: Option<Url>,
    pub restriction: Option<Error>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub name: String,
    pub hls_url: Url,
    pub referer: String,
    pub variant: Option<String>,
}

fn scope() -> Scope {
    Scope {
        label: "StreamCash",
        loopback_var: LOOPBACK_VAR,
        media: is_host,
        plain_media: true,
    }
}

fn session<'a, A: Api + ?Sized>(api: &'a A, cancel: Option<&'a CancelToken>) -> Session<'a, A> {
    Session::new(api, cancel, is_host)
}

fn is_challenge(page: &Page) -> bool {
    matches!(page.status, 403 | 503)
        && rx!(r"(?i)challenge-platform|cf-chl|cf-browser-verification|Just a moment\.\.\.|cf-turnstile")
            .is_match(&page.body)
}

fn is_processing(body: &str) -> bool {
    rx!(r">\s*Video is being processed").is_match(body)
}

fn extract_name(link: &Link, body: &str) -> String {
    let raw = rx!(r#"class="video-title"[^>]*>([^<]+)</div>"#)
        .captures(body)
        .and_then(|c| c.get(1))
        .map(|m| decode(m.as_str()).trim().to_owned());
    match raw {
        Some(mut name) if !name.is_empty() => {
            if !name.to_ascii_lowercase().ends_with(".mp4") {
                name.push_str(".mp4");
            }
            name
        }
        _ => link.default_name(),
    }
}

fn extract_hls(body: &str) -> Option<Url> {
    let raw = rx!(r#"src:\s*'(https://[^"']+/index\.m3u8)'"#)
        .captures(body)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str())?;
    Url::parse(raw).ok()
}

fn select_hls_variant(master_url: &Url, body: &str) -> Result<(Url, Option<String>), Error> {
    if !body.trim_start().starts_with("#EXTM3U") {
        return Err(Error::Unavailable(300));
    }
    if body.contains("#EXT-X-KEY") {
        return Err(Error::Unsupported);
    }
    let mut best: Option<(u64, Option<String>, Url)> = None;
    let lines: Vec<&str> = body.lines().map(str::trim).collect();
    let bw_re = rx!(r"BANDWIDTH=(\d+)");
    let res_re = rx!(r"RESOLUTION=(\d+x\d+)");
    for (idx, line) in lines.iter().enumerate() {
        if !line.starts_with("#EXT-X-STREAM-INF:") {
            continue;
        }
        let bw = bw_re
            .captures(line)
            .and_then(|c| c.get(1))
            .and_then(|m| m.as_str().parse::<u64>().ok())
            .unwrap_or(0);
        let res = res_re
            .captures(line)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().to_owned());
        let Some(next) = lines
            .iter()
            .skip(idx + 1)
            .find(|l| !l.is_empty() && !l.starts_with('#'))
        else {
            continue;
        };
        if let Ok(u) = master_url.join(next)
            && best.as_ref().is_none_or(|(b, _, _)| bw > *b)
        {
            best = Some((bw, res, u));
        }
    }
    match best {
        Some((_, res, u)) => Ok((u, res)),
        None => Ok((master_url.clone(), Some("hls".to_owned()))),
    }
}

fn fetch_page<A: Api + ?Sized>(session: &mut Session<'_, A>, link: &Link) -> Result<Page, Error> {
    let page = session.page(Method::Get, &link.watch_url())?;
    if is_challenge(&page) {
        return Err(Error::Captcha);
    }
    if page.status == 404 {
        return Err(Error::Missing);
    }
    if page.status >= 400 {
        return Err(Error::Unavailable(300));
    }
    Ok(page)
}

pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    check_with(&Net::new(scope())?, url, cancel)
}

pub(crate) fn check_with(
    api: &(impl Api + ?Sized),
    url: &Url,
    cancel: &CancelToken,
) -> Result<Info, Error> {
    let link = parse(url).ok_or(Error::Invalid)?;
    let mut session = session(api, Some(cancel));
    let page = fetch_page(&mut session, &link)?;
    if is_processing(&page.body) {
        return Ok(Info {
            available: true,
            name: link.default_name(),
            size: None,
            variant: None,
            hls_url: None,
            restriction: Some(Error::Unavailable(PROCESSING_WAIT_SECS)),
        });
    }
    let name = extract_name(&link, &page.body);
    let hls_url = extract_hls(&page.body);
    let restriction = hls_url.is_none().then_some(Error::Unsupported);
    let variant = hls_url.as_ref().map(|_| "hls".to_owned());
    Ok(Info {
        available: true,
        name,
        size: None,
        variant,
        hls_url,
        restriction,
    })
}

pub fn resolve(url: &Url, cancel: &CancelToken) -> Result<Resolved, Error> {
    resolve_with(&Net::new(scope())?, url, cancel)
}

pub(crate) fn resolve_with(
    api: &(impl Api + ?Sized),
    url: &Url,
    cancel: &CancelToken,
) -> Result<Resolved, Error> {
    let link = parse(url).ok_or(Error::Invalid)?;
    let mut session = session(api, Some(cancel));
    let page = fetch_page(&mut session, &link)?;
    if is_processing(&page.body) {
        return Err(Error::Unavailable(PROCESSING_WAIT_SECS));
    }
    let name = extract_name(&link, &page.body);
    let hls = extract_hls(&page.body).ok_or(Error::Unsupported)?;
    let mut headers = HeaderMap::new();
    if let Ok(val) = HeaderValue::from_str(page.url.as_str()) {
        headers.insert(header::REFERER, val);
    }
    let resp = session.get_headers(&hls, &headers)?;
    if resp.status() != StatusCode::OK {
        return Err(Error::Unavailable(300));
    }
    let body = hostweb::read_text(resp)?;
    let (selected, variant) = select_hls_variant(&hls, &body)?;
    Ok(Resolved {
        name,
        hls_url: selected,
        referer: page.url.as_str().to_owned(),
        variant,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hostweb::fixture::Fixture;
    use std::path::Path;

    fn video_fixture() -> Fixture {
        Fixture::new(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/video"))
    }

    #[test]
    fn patterns_and_link_id_match_java() {
        for raw in [
            "https://streamcash.to/watch/AbCd123456",
            "https://www.streamcash.to/embed/AbCd123456",
        ] {
            let url = Url::parse(raw).unwrap();
            assert!(is_file(&url), "{raw}");
            assert_eq!(link_id(&url).as_deref(), Some("streamcash.to://AbCd123456"));
            assert_eq!(
                canonical(&url).unwrap().as_str(),
                "https://streamcash.to/watch/AbCd123456"
            );
        }
        for bad in [
            "https://streamcash.to/watch/short",
            "https://streamcash.to/video/AbCd123456",
            "https://other.example.test/watch/AbCd123456",
            "https://streamcash.to:8443/watch/AbCd123456",
        ] {
            assert!(!is_file(&Url::parse(bad).unwrap()), "{bad}");
        }
    }

    #[test]
    fn check_and_resolve_match_java_fixtures() {
        let fx = video_fixture();
        let cancel = CancelToken::default();

        let watch = check_with(
            &fx,
            &Url::parse("https://streamcash.to/watch/AbCd123456").unwrap(),
            &cancel,
        )
        .unwrap();
        assert_eq!(watch.name, "Sample & Clip.mp4");
        assert_eq!(watch.hls_url.unwrap().path(), "/hls/AbCd123456/index.m3u8");
        assert_eq!(watch.restriction, None);

        let embed = check_with(
            &fx,
            &Url::parse("https://streamcash.to/embed/AbCd123456").unwrap(),
            &cancel,
        )
        .unwrap();
        assert_eq!(embed.name, "Sample & Clip.mp4");

        let resolved = resolve_with(
            &fx,
            &Url::parse("https://streamcash.to/watch/AbCd123456").unwrap(),
            &cancel,
        )
        .unwrap();
        assert_eq!(resolved.variant.as_deref(), Some("1920x1080"));
        assert_eq!(resolved.hls_url.path(), "/hls/AbCd123456/high.m3u8");

        let mp4 = check_with(
            &fx,
            &Url::parse("https://streamcash.to/watch/Mp4Title12").unwrap(),
            &cancel,
        )
        .unwrap();
        assert_eq!(mp4.name, "AlreadyNamed.mp4");

        let proc_info = check_with(
            &fx,
            &Url::parse("https://streamcash.to/watch/Proc123456").unwrap(),
            &cancel,
        )
        .unwrap();
        assert_eq!(proc_info.restriction, Some(Error::Unavailable(300)));
        assert_eq!(
            resolve_with(
                &fx,
                &Url::parse("https://streamcash.to/watch/Proc123456").unwrap(),
                &cancel,
            )
            .unwrap_err(),
            Error::Unavailable(300)
        );

        let nosrc = check_with(
            &fx,
            &Url::parse("https://streamcash.to/watch/NoSrc12345").unwrap(),
            &cancel,
        )
        .unwrap();
        assert_eq!(nosrc.name, "No Stream Yet.mp4");
        assert_eq!(nosrc.restriction, Some(Error::Unsupported));
        assert_eq!(
            resolve_with(
                &fx,
                &Url::parse("https://streamcash.to/watch/NoSrc12345").unwrap(),
                &cancel,
            )
            .unwrap_err(),
            Error::Unsupported
        );

        assert_eq!(
            check_with(
                &fx,
                &Url::parse("https://streamcash.to/watch/Gone123456").unwrap(),
                &cancel,
            )
            .unwrap_err(),
            Error::Missing
        );
    }
}
