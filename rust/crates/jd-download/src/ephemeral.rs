use crate::{
    contentrange::{Decision, Request},
    probe::Response,
    transport::Client,
};
use http::{
    HeaderMap, StatusCode,
    header::{CONTENT_LENGTH, CONTENT_TYPE},
};
use reqwest::Url;
use std::{
    cell::Cell,
    fmt,
    io::{self, Cursor, Read},
};

const MAX_URL: usize = 8192;

#[derive(Debug)]
enum Error {
    InvalidLink,
    Request,
    NotFile,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidLink => "invalid temporary Bunkr file link",
            Self::Request => "temporary download request failed",
            Self::NotFile => "expected a full file response",
        })
    }
}

impl std::error::Error for Error {}

impl From<Error> for io::Error {
    fn from(error: Error) -> Self {
        let kind = match error {
            Error::InvalidLink => io::ErrorKind::InvalidInput,
            Error::Request => io::ErrorKind::Other,
            Error::NotFile => io::ErrorKind::InvalidData,
        };
        Self::new(kind, error)
    }
}

fn link(raw: &str) -> Result<Url, Error> {
    if raw.len() > MAX_URL || raw.contains(['#', '\\']) {
        return Err(Error::InvalidLink);
    }
    let (_, rest) = raw.split_once("://").ok_or(Error::InvalidLink)?;
    let (authority, _) = rest.split_once('/').ok_or(Error::InvalidLink)?;
    if authority.contains(['@', '%', '?']) || authority.ends_with(':') {
        return Err(Error::InvalidLink);
    }
    let violation = Cell::new(false);
    let url = Url::options()
        .syntax_violation_callback(Some(&|_| violation.set(true)))
        .parse(raw)
        .map_err(|_| Error::InvalidLink)?;
    let host = url.host_str().ok_or(Error::InvalidLink)?;
    if violation.get()
        || url.scheme() != "https"
        || url.port().is_some()
        || url.as_str().len() > MAX_URL
        || host.split('.').any(str::is_empty)
        || !(host == "bunkr.cr"
            || host.ends_with(".bunkr.cr")
            || host.ends_with(".bunkr.ru")
            || host.ends_with(".bunkr.is"))
        || !file_path(&url)
    {
        return Err(Error::InvalidLink);
    }
    Ok(url)
}

fn file_path(url: &Url) -> bool {
    let Some(leaf) = url.path_segments().and_then(|mut parts| parts.next_back()) else {
        return false;
    };
    let leaf = leaf.to_ascii_lowercase();
    !matches!(
        leaf.as_str(),
        "maintenance-vid.mp4" | "maintenance-kek-bunkr.webm" | "maintenance.mp4" | "maint.mp4"
    ) && leaf.rsplit_once('.').is_some_and(|(name, ext)| {
        !name.is_empty()
            && matches!(
                ext,
                "mp4"
                    | "webm"
                    | "mov"
                    | "mkv"
                    | "jpg"
                    | "jpeg"
                    | "gif"
                    | "png"
                    | "webp"
                    | "zip"
                    | "rar"
                    | "7z"
                    | "mp3"
                    | "flac"
                    | "pdf"
            )
    })
}

pub fn get(raw: &str) -> io::Result<Response> {
    fetch(raw, |url| Client::new()?.get(url, &HeaderMap::new()))
}

fn fetch(raw: &str, send: impl FnOnce(&str) -> io::Result<Response>) -> io::Result<Response> {
    let response = send(link(raw)?.as_str()).map_err(|_| Error::Request)?;
    let request = Request {
        start: 0,
        end_inclusive: None,
        expected_total: None,
    };
    if response.status() != StatusCode::OK || html(response.headers()) {
        return Err(Error::NotFile.into());
    }
    let Ok(Decision::Restart { length }) = request.decide(response.status(), response.headers())
    else {
        return Err(Error::NotFile.into());
    };
    let mut body = response.into_body();
    let mut prefix = Vec::new();
    body.by_ref()
        .take(512)
        .read_to_end(&mut prefix)
        .map_err(|_| Error::Request)?;
    let start = prefix
        .strip_prefix(b"\xef\xbb\xbf")
        .unwrap_or(&prefix)
        .trim_ascii_start();
    if start.starts_with(b"<") {
        return Err(Error::NotFile.into());
    }
    let mut file = Response::new(Box::new(Cursor::new(prefix).chain(body)));
    if let Some(length) = length {
        file.headers_mut().insert(CONTENT_LENGTH, length.into());
    }
    Ok(file)
}

fn html(headers: &HeaderMap) -> bool {
    headers.get(CONTENT_TYPE).is_some_and(|value| {
        let mime = value
            .as_bytes()
            .split(|&b| b == b';')
            .next()
            .unwrap_or_default()
            .trim_ascii();
        mime.eq_ignore_ascii_case(b"text/html")
            || mime.eq_ignore_ascii_case(b"application/xhtml+xml")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::Body;
    use http::HeaderValue;

    const LINK: &str = "https://cdn.bunkr.cr/files/sample.MP4?key=private%2Bvalue&v=1&v=2";

    fn reply(data: &'static [u8]) -> Response {
        let mut response = Response::new(Box::new(data));
        response
            .headers_mut()
            .insert(CONTENT_LENGTH, data.len().into());
        response
            .headers_mut()
            .insert("location", HeaderValue::from_static(LINK));
        response
            .headers_mut()
            .insert("set-cookie", HeaderValue::from_static("key=private"));
        response
    }

    #[test]
    fn query_reaches_only_one_request_and_prefix_is_replayed() -> io::Result<()> {
        let data = &[42; 4096];
        let mut response = fetch(LINK, |url| {
            assert_eq!(url, LINK);
            Ok(reply(data))
        })?;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers().len(), 1);
        assert_eq!(response.headers()[CONTENT_LENGTH], "4096");
        let mut received = Vec::new();
        response.body_mut().read_to_end(&mut received)?;
        assert_eq!(&received, data);
        Ok(())
    }

    #[test]
    fn dropping_a_partial_download_releases_the_stream() -> io::Result<()> {
        let (released, check) = std::sync::mpsc::channel::<()>();
        let response = fetch(LINK, |_| {
            let stream = io::repeat(1).take(512).chain(Unread(released));
            Ok(Response::new(Box::new(stream)))
        })?;
        assert_eq!(check.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty));
        drop(response);
        assert_eq!(
            check.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Disconnected)
        );
        Ok(())
    }

    struct Unread(std::sync::mpsc::Sender<()>);

    impl Read for Unread {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            let _ = self.0.send(());
            Ok(0)
        }
    }

    #[test]
    fn accepts_only_direct_https_media_before_sending() {
        for host in [
            "bunkr.cr",
            "cdn.bunkr.cr:443",
            "a.b.bunkr.ru",
            "cdn.bunkr.is",
        ] {
            assert!(link(&format!("https://{host}/some%20file.zip")).is_ok());
        }
        for raw in [
            "https://bunkr.is/file.mp4",
            "https://bunkr.ru/file.mp4",
            "https://notbunkr.cr/file.mp4",
            "https://.bunkr.cr/file.mp4",
            "https://cdn.bunkr.cr.example/file.mp4",
            "https://cdn.bunkr.cr:8443/file.mp4",
            "https://cdn.bunkr.cr:/file.mp4",
            "https://@cdn.bunkr.cr/file.mp4",
            "https://user:private@cdn.bunkr.cr/file.mp4",
            "http://cdn.bunkr.cr/file.mp4",
            "https:///cdn.bunkr.cr/file.mp4",
            "https://cdn.bunkr.cr\\file.mp4",
            "https://cdn.bunkr.cr/file.mp4#fragment",
            "https://cdn.bunkr.cr/file.mp4?key=%zz",
            "https://cdn.bunkr.cr/file.mp4?key=foo\nbar",
            "https://bunkr.cr/f/id?name=file.mp4",
            "https://cdn.bunkr.cr/maint.mp4",
            "https://cdn.bunkr.cr/page.html",
            &format!("{LINK}{}", "x".repeat(MAX_URL)),
        ] {
            let result = fetch(raw, |_| panic!("invalid link reached transport"));
            assert!(matches!(result, Err(e) if e.kind() == io::ErrorKind::InvalidInput));
        }
    }

    fn rejected(response: Response) {
        let error = fetch(LINK, |_| Ok(response))
            .err()
            .expect("unexpected file");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(!format!("{error:?} {error}").contains("private"));
    }

    #[test]
    fn rejects_redirects_partial_responses_and_html() {
        for status in [
            StatusCode::FOUND,
            StatusCode::FORBIDDEN,
            StatusCode::PARTIAL_CONTENT,
        ] {
            let mut response = reply(b"body");
            *response.status_mut() = status;
            rejected(response);
        }
        for (name, value) in [
            ("content-range", "bytes 0-3/8"),
            ("content-encoding", "gzip"),
            ("content-type", "Text/HTML ; charset=UTF-8"),
            ("content-type", "application/xhtml+xml"),
        ] {
            let mut response = reply(b"body");
            response
                .headers_mut()
                .insert(name, HeaderValue::from_static(value));
            rejected(response);
        }
        rejected(reply(b"\xef\xbb\xbf \r\n<!DOCTYPE html>"));
        rejected(reply(b"<html>private</html>"));
    }

    #[test]
    fn request_and_prefix_failures_do_not_retain_the_url() {
        let request = fetch(LINK, |url| Err(io::Error::other(url.to_owned())));
        let body = fetch(LINK, |_| {
            let failed = io::repeat(1).take(1).chain(Failure);
            Ok(Response::new(Box::new(failed) as Body))
        });
        for result in [request, body] {
            let error = result.err().expect("unexpected success");
            let report = format!("{error} {error:?}");
            assert!(!report.contains("private"));
            assert!(!report.contains("bunkr.cr"));
        }
    }

    struct Failure;

    impl Read for Failure {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other(LINK))
        }
    }
}
