use http::{
    HeaderMap, StatusCode,
    header::{
        ACCEPT_ENCODING, CONTENT_ENCODING, CONTENT_LENGTH, CONTENT_RANGE, ETAG, IF_RANGE, RANGE,
    },
};
use jd_download::{
    integrity::Digest,
    segments::{Error, Input, run},
    validators::Validator,
};
use jd_form::cancel::CancelToken;
use sha2::{Digest as _, Sha256};
use std::{
    fs,
    io::{self, Cursor, Read},
    path::Path,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicUsize, Ordering::SeqCst},
    },
    time::Duration,
};

const SIZE: usize = 1 << 20;
const TAG: &str = "\"synthetic\"";
type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;
type Response = http::Response<Box<dyn Read + Send>>;

fn input<'a>(dir: &'a Path, token: &'a CancelToken, data: &[u8]) -> Result<Input<'a>> {
    let mut headers = HeaderMap::new();
    headers.insert(ETAG, TAG.parse()?);
    Ok(Input {
        dir,
        token,
        total: data.len() as u64,
        digest: Digest::from(<[u8; 32]>::from(Sha256::digest(data))),
        validator: Validator::capture(StatusCode::OK, &headers)?,
        connections: 2,
    })
}

fn part(range: &str, body: impl Read + Send + 'static) -> io::Result<Response> {
    http::Response::builder()
        .status(206)
        .header(ETAG, TAG)
        .header(CONTENT_RANGE, range)
        .body(Box::new(body) as Box<dyn Read + Send>)
        .map_err(io::Error::other)
}

fn empty(dir: &Path) -> Result {
    assert!(fs::read_dir(dir)?.next().is_none());
    Ok(())
}

#[derive(Default)]
struct Activity {
    active: AtomicUsize,
    peak: AtomicUsize,
    progressed: Mutex<bool>,
    changed: Condvar,
}

struct Tracked {
    activity: Arc<Activity>,
    data: Cursor<Vec<u8>>,
    wait: bool,
}

impl Read for Tracked {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.wait || self.activity.peak.load(SeqCst) < 2 {
            let guard = self
                .activity
                .progressed
                .lock()
                .map_err(|_| io::ErrorKind::Other)?;
            let (_guard, timeout) = self
                .activity
                .changed
                .wait_timeout_while(guard, Duration::from_secs(5), |seen| {
                    if self.wait {
                        !*seen
                    } else {
                        self.activity.peak.load(SeqCst) < 2
                    }
                })
                .map_err(|_| io::ErrorKind::Other)?;
            if timeout.timed_out() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            self.wait = false;
        }
        self.data.read(buf)
    }
}

impl Drop for Tracked {
    fn drop(&mut self) {
        self.activity.active.fetch_sub(1, SeqCst);
    }
}

#[test]
fn parallel_bodies_finish_out_of_order_with_absolute_progress() -> Result {
    let dir = tempfile::tempdir()?;
    let token = CancelToken::default();
    let mut data = vec![1; SIZE];
    data.extend(vec![2; SIZE]);
    data.extend(b"end");
    let activity = Arc::new(Activity::default());
    let mut progress = Vec::new();
    let fetch = |headers: &HeaderMap| {
        assert_eq!(headers[ACCEPT_ENCODING], "identity");
        assert_eq!(headers[IF_RANGE], TAG);
        let (first, last) = match headers[RANGE].as_bytes() {
            b"bytes=0-1048575" => (0, SIZE - 1),
            b"bytes=1048576-2097151" => (SIZE, SIZE * 2 - 1),
            b"bytes=2097152-2097154" => (SIZE * 2, SIZE * 2 + 2),
            _ => return Err(io::ErrorKind::InvalidInput.into()),
        };
        {
            let _guard = activity
                .progressed
                .lock()
                .map_err(|_| io::ErrorKind::Other)?;
            let active = activity.active.fetch_add(1, SeqCst) + 1;
            activity.peak.fetch_max(active, SeqCst);
            activity.changed.notify_all();
        }
        part(
            &format!("bytes {first}-{last}/{}", data.len()),
            Tracked {
                activity: Arc::clone(&activity),
                data: Cursor::new(data[first..=last].to_vec()),
                wait: first == 0,
            },
        )
    };
    let mut file = run(input(dir.path(), &token, &data)?, fetch, |written| {
        progress.push(written);
        if let Ok(mut seen) = activity.progressed.lock() {
            *seen = true;
            activity.changed.notify_all();
        }
    })?;
    assert_eq!(activity.peak.load(SeqCst), 2);
    assert_eq!(activity.active.load(SeqCst), 0);
    assert_eq!(progress.len(), 3);
    assert_eq!(progress[0], SIZE as u64);
    assert!(matches!(progress[1], 2_097_152 | 1_048_579));
    assert_eq!(progress[2], data.len() as u64);
    let mut actual = Vec::new();
    file.read_to_end(&mut actual)?;
    assert_eq!(actual, data);
    drop(file);
    empty(dir.path())
}

#[test]
fn rejects_invalid_headers_and_lengths_before_progress() -> Result {
    let dir = tempfile::tempdir()?;
    let token = CancelToken::default();
    for (name, value) in [
        (ETAG, "\"different\""),
        (ETAG, "W/\"synthetic\""),
        (CONTENT_RANGE, "bytes 1-2/3"),
        (CONTENT_RANGE, "bytes 0-1/3"),
        (CONTENT_RANGE, "bytes 0-2/4"),
        (CONTENT_RANGE, "bytes 0-2/*"),
        (CONTENT_LENGTH, "4"),
        (CONTENT_ENCODING, "gzip"),
    ] {
        let mut progress = Vec::new();
        let result = run(
            input(dir.path(), &token, b"abc")?,
            |_| {
                let mut response = part("bytes 0-2/3", &b"abc"[..])?;
                response
                    .headers_mut()
                    .insert(name.clone(), http::HeaderValue::from_static(value));
                Ok(response)
            },
            |n| progress.push(n),
        );
        assert!(matches!(result, Err(Error::Validator(_) | Error::Range(_))));
        assert_eq!(progress, [] as [u64; 0]);
        empty(dir.path())?;
    }
    for bytes in [&b"ab"[..], b"abcd"] {
        let result = run(
            input(dir.path(), &token, b"abc")?,
            |_| part("bytes 0-2/3", bytes),
            |_| {},
        );
        assert!(matches!(result, Err(Error::Range(_))));
        empty(dir.path())?;
    }
    Ok(())
}

#[test]
fn rejects_missing_validator_and_non_partial_responses() -> Result {
    let dir = tempfile::tempdir()?;
    let token = CancelToken::default();
    for status in [200, 206, 412, 416, 500] {
        let result = run(
            input(dir.path(), &token, b"abc")?,
            |_| {
                let mut response = part("bytes 0-2/3", &b"abc"[..])?;
                response.headers_mut().remove(ETAG);
                *response.status_mut() = StatusCode::from_u16(status).map_err(io::Error::other)?;
                Ok(response)
            },
            |_| {},
        );
        assert!(matches!(result, Err(Error::Validator(_) | Error::Restart)));
        empty(dir.path())?;
    }
    Ok(())
}

#[test]
fn checks_final_sha_and_removes_corrupt_assembly() -> Result {
    let dir = tempfile::tempdir()?;
    let token = CancelToken::default();
    let mut progress = Vec::new();
    let result = run(
        input(dir.path(), &token, b"abc")?,
        |_| part("bytes 0-2/3", &b"xyz"[..]),
        |n| progress.push(n),
    );
    assert!(matches!(result, Err(Error::Integrity)));
    assert_eq!(progress, [3]);
    empty(dir.path())
}

#[test]
fn zero_length_zero_connections_and_precancel_do_not_fetch() -> Result {
    let dir = tempfile::tempdir()?;
    let token = CancelToken::default();
    let calls = AtomicUsize::new(0);
    let fetch = |_: &HeaderMap| {
        calls.fetch_add(1, SeqCst);
        Err(io::ErrorKind::Other.into())
    };
    let file = run(input(dir.path(), &token, b"")?, fetch, |_| {})?;
    assert_eq!(file.as_file().metadata()?.len(), 0);
    drop(file);
    let mut invalid = input(dir.path(), &token, b"a")?;
    invalid.connections = 0;
    assert!(matches!(
        run(invalid, fetch, |_| {}),
        Err(Error::Connections)
    ));
    token.cancel();
    assert!(matches!(
        run(input(dir.path(), &token, b"a")?, fetch, |_| {}),
        Err(Error::Cancelled)
    ));
    assert_eq!(calls.load(SeqCst), 0);
    empty(dir.path())
}

struct CancelReader(CancelToken);

impl Read for CancelReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.cancel();
        io::repeat(0).read(buf)
    }
}

#[test]
fn cancellation_during_read_or_progress_removes_file() -> Result {
    let dir = tempfile::tempdir()?;
    let token = CancelToken::default();
    let result = run(
        input(dir.path(), &token, b"abc")?,
        |_| part("bytes 0-2/3", CancelReader(token.clone())),
        |_| {},
    );
    assert!(matches!(result, Err(Error::Cancelled)));
    empty(dir.path())?;
    let token = CancelToken::default();
    let result = run(
        input(dir.path(), &token, b"abc")?,
        |_| part("bytes 0-2/3", &b"abc"[..]),
        |_| token.cancel(),
    );
    assert!(matches!(result, Err(Error::Cancelled)));
    empty(dir.path())
}

#[test]
fn failure_after_first_segment_is_redacted_and_cleans_up() -> Result {
    let dir = tempfile::tempdir()?;
    let token = CancelToken::default();
    let mut job = input(dir.path(), &token, &vec![0; SIZE + 1])?;
    job.connections = 1;
    let mut progress = Vec::new();
    let result = run(
        job,
        |headers| {
            if headers[RANGE] == "bytes=0-1048575" {
                part("bytes 0-1048575/1048577", io::repeat(0).take(SIZE as u64))
            } else {
                Err(io::Error::other("synthetic-private-url"))
            }
        },
        |n| progress.push(n),
    );
    let error = result.err().ok_or("expected failure")?;
    assert!(matches!(error, Error::Fetch(_)));
    assert!(!format!("{error} {error:?}").contains("synthetic-private-url"));
    assert_eq!(progress, [SIZE as u64]);
    assert!(!token.is_cancelled());
    empty(dir.path())
}

struct BrokenBody;

impl Read for BrokenBody {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::new(
            io::ErrorKind::ConnectionReset,
            "synthetic-private-body",
        ))
    }
}

#[test]
fn body_failure_stops_siblings_without_cancelling_caller() -> Result {
    let dir = tempfile::tempdir()?;
    let token = CancelToken::default();
    let mut job = input(dir.path(), &token, b"")?;
    job.total = 10 * SIZE as u64;
    let calls = AtomicUsize::new(0);
    let result = run(
        job,
        |headers| {
            calls.fetch_add(1, SeqCst);
            let range = headers[RANGE].to_str().map_err(io::Error::other)?;
            let bounds = range
                .strip_prefix("bytes=")
                .ok_or(io::ErrorKind::InvalidInput)?;
            part(&format!("bytes {bounds}/10485760"), BrokenBody)
        },
        |_| {},
    );
    let error = result.err().ok_or("expected read failure")?;
    assert!(matches!(error, Error::Read(io::ErrorKind::ConnectionReset)));
    assert!(!format!("{error} {error:?}").contains("synthetic-private-body"));
    assert!((1..=2).contains(&calls.load(SeqCst)));
    assert!(!token.is_cancelled());
    empty(dir.path())
}
