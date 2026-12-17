use http::{
    HeaderMap, StatusCode,
    header::{CONTENT_RANGE, ETAG, IF_RANGE, RANGE},
};
use jd_download::{
    integrity::Digest,
    segments::{Error, Input, cleanup, resume},
    validators::Validator,
};
use jd_form::cancel::CancelToken;
use sha2::{Digest as _, Sha256};
use std::{
    fs,
    io::{self, Read},
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering::SeqCst},
    },
};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;
type Response = http::Response<Box<dyn Read + Send>>;

fn input<'a>(dir: &'a Path, token: &'a CancelToken, data: &[u8], tag: &str) -> Result<Input<'a>> {
    let mut headers = HeaderMap::new();
    headers.insert(ETAG, tag.parse()?);
    Ok(Input {
        dir,
        token,
        total: data.len() as u64,
        digest: Digest::from(<[u8; 32]>::from(Sha256::digest(data))),
        validator: Validator::capture(StatusCode::OK, &headers)?,
        connections: 1,
    })
}

fn part(tag: &str, range: &str, body: impl Read + Send + 'static) -> io::Result<Response> {
    http::Response::builder()
        .status(206)
        .header(ETAG, tag)
        .header(CONTENT_RANGE, range)
        .body(Box::new(body) as Box<dyn Read + Send>)
        .map_err(io::Error::other)
}

struct Cut(io::Cursor<Vec<u8>>);

impl Read for Cut {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self.0.read(buf)? {
            0 => Err(io::ErrorKind::ConnectionReset.into()),
            n => Ok(n),
        }
    }
}

fn cut(data: &[u8], from: usize, to: usize) -> Cut {
    Cut(io::Cursor::new(data[from..to].to_vec()))
}

fn sample() -> Vec<u8> {
    (0..5000u32).map(|i| (i * 7 % 251) as u8).collect()
}

const TAG: &str = "\"v1\"";

fn interrupted(dir: &Path, data: &[u8], cuts: &[usize]) -> Result<Vec<String>> {
    let token = CancelToken::default();
    let seen = Mutex::new(Vec::new());
    let calls = AtomicUsize::new(0);
    let total = data.len();
    let result = resume(
        input(dir, &token, data, TAG)?,
        |headers| {
            let range = headers[RANGE]
                .to_str()
                .map_err(io::Error::other)?
                .to_owned();
            assert_eq!(headers[IF_RANGE], TAG);
            seen.lock().map_err(|_| io::ErrorKind::Other)?.push(range);
            let index = calls.fetch_add(1, SeqCst);
            let start = if index == 0 { 0 } else { cuts[index - 1] };
            let header = format!("bytes {start}-{}/{total}", total - 1);
            part(TAG, &header, cut(data, start, cuts[index]))
        },
        |_| {},
    );
    assert!(matches!(
        result,
        Err(Error::Read(io::ErrorKind::ConnectionReset))
    ));
    Ok(seen.into_inner().map_err(|_| "poisoned")?)
}

#[test]
fn retries_continue_from_bytes_already_received() -> Result {
    let dir = tempfile::tempdir()?;
    let data = sample();
    let seen = interrupted(dir.path(), &data, &[1000, 2500, 3000])?;
    assert_eq!(seen, ["bytes=0-4999", "bytes=1000-4999", "bytes=2500-4999"]);
    let token = CancelToken::default();
    let calls = AtomicUsize::new(0);
    let mut file = resume(
        input(dir.path(), &token, &data, TAG)?,
        |headers| {
            calls.fetch_add(1, SeqCst);
            assert_eq!(headers[RANGE], "bytes=3000-4999");
            part(
                TAG,
                "bytes 3000-4999/5000",
                io::Cursor::new(sample()[3000..].to_vec()),
            )
        },
        |_| {},
    )?;
    assert_eq!(calls.load(SeqCst), 1);
    let mut actual = Vec::new();
    file.read_to_end(&mut actual)?;
    assert_eq!(actual, data);
    drop(file);
    let leftovers: Vec<_> = fs::read_dir(dir.path().join("segments"))?
        .map(|e| e.map(|e| e.file_name()))
        .collect::<io::Result<_>>()?;
    assert_eq!(leftovers, ["0000000000000000.chunk"]);
    cleanup(dir.path())?;
    assert!(fs::read_dir(dir.path())?.next().is_none());
    Ok(())
}

fn full_refetch(dir: &Path, data: &[u8], tag: &str) -> Result {
    let token = CancelToken::default();
    let calls = AtomicUsize::new(0);
    let owned = data.to_vec();
    let total = data.len();
    let mut file = resume(
        input(dir, &token, data, tag)?,
        |headers| {
            calls.fetch_add(1, SeqCst);
            assert_eq!(headers[RANGE], format!("bytes=0-{}", total - 1));
            let range = format!("bytes 0-{}/{total}", total - 1);
            part(tag, &range, io::Cursor::new(owned.clone()))
        },
        |_| {},
    )?;
    assert_eq!(calls.load(SeqCst), 1);
    let mut actual = Vec::new();
    file.read_to_end(&mut actual)?;
    assert_eq!(actual, data);
    Ok(())
}

#[test]
fn tampered_partial_is_discarded_and_refetched() -> Result {
    let dir = tempfile::tempdir()?;
    let data = sample();
    interrupted(dir.path(), &data, &[700, 800, 900])?;
    let path = dir.path().join("segments").join("0000000000000000.part");
    let mut stored = fs::read(&path)?;
    assert_eq!(stored.len(), 32 + 900);
    stored[40] ^= 0xff;
    fs::write(&path, stored)?;
    full_refetch(dir.path(), &data, TAG)
}

#[test]
fn partial_is_bound_to_the_validator() -> Result {
    let dir = tempfile::tempdir()?;
    let data = sample();
    interrupted(dir.path(), &data, &[1200, 1300, 1400])?;
    full_refetch(dir.path(), &data, "\"v2\"")
}

#[test]
fn oversized_or_empty_partials_are_ignored() -> Result {
    let dir = tempfile::tempdir()?;
    let data = sample();
    interrupted(dir.path(), &data, &[10, 20, 30])?;
    let path = dir.path().join("segments").join("0000000000000000.part");
    fs::write(&path, vec![0; 32 + data.len()])?;
    full_refetch(dir.path(), &data, TAG)?;
    cleanup(dir.path())?;
    interrupted(dir.path(), &data, &[10, 20, 30])?;
    fs::write(&path, [0; 32])?;
    full_refetch(dir.path(), &data, TAG)
}

#[test]
fn stale_pending_files_are_swept_on_reopen() -> Result {
    let dir = tempfile::tempdir()?;
    let data = sample();
    interrupted(dir.path(), &data, &[100, 200, 300])?;
    let cache = dir.path().join("segments");
    fs::write(cache.join(".pending-Ab12Cd"), b"crash leftover")?;
    fs::write(cache.join("keep.txt"), b"foreign")?;
    let token = CancelToken::default();
    drop(resume(
        input(dir.path(), &token, &data, TAG)?,
        |headers| {
            assert_eq!(headers[RANGE], "bytes=300-4999");
            part(
                TAG,
                "bytes 300-4999/5000",
                io::Cursor::new(sample()[300..].to_vec()),
            )
        },
        |_| {},
    )?);
    assert!(!cache.join(".pending-Ab12Cd").exists());
    assert!(cache.join("keep.txt").exists());
    Ok(())
}
