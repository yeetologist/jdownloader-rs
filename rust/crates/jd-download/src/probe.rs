use crate::{
    contentrange::{self, Decision, Request},
    integrity::{self, Digest},
    ranges::{ByteRange, Segments},
    validators,
    validators::{Validator, ValidatorError},
    writecancel,
};
use http::{
    HeaderMap, HeaderValue, StatusCode,
    header::{ACCEPT_ENCODING, RANGE},
};
use jd_form::cancel::{CancelToken, Cancellable};
use sha2::{Digest as _, Sha256};
use std::{
    fmt,
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
};

pub type Body = Box<dyn Read + Send>;
pub type Response = http::Response<Body>;

pub enum Probe {
    Full(Response),
    Ranges { total: u64, validator: Validator },
}

#[derive(Debug)]
pub enum Error {
    Fetch,
    Cancelled,
    Changed,
    Integrity,
    State(io::ErrorKind),
    Transfer,
    Range(contentrange::Error),
    Validator(ValidatorError),
    UnexpectedStatus(StatusCode),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("download cancelled"),
            Self::Changed => f.write_str("representation changed"),
            Self::Integrity => f.write_str("invalid download checkpoint or payload"),
            Self::State(kind) => write!(f, "download storage failed: {kind}"),
            Self::Transfer => f.write_str("range transfer failed"),
            Self::Fetch => f.write_str("download request failed"),
            Self::Range(error) => error.fmt(f),
            Self::Validator(error) => error.fmt(f),
            Self::UnexpectedStatus(status) => {
                write!(f, "unexpected response status: {status}")
            }
        }
    }
}

impl std::error::Error for Error {}

pub fn probe(mut fetch: impl FnMut(&HeaderMap) -> io::Result<Response>) -> Result<Probe, Error> {
    let mut headers = HeaderMap::new();
    headers.insert(ACCEPT_ENCODING, HeaderValue::from_static("identity"));
    headers.insert(RANGE, HeaderValue::from_static("bytes=0-0"));
    let mut response = fetch(&headers).map_err(|_| Error::Fetch)?;
    let request = Request {
        start: 0,
        end_inclusive: Some(0),
        expected_total: None,
    };
    let status = response.status();
    match request
        .decide(status, response.headers())
        .map_err(Error::Range)?
    {
        Decision::Restart { .. } => return Ok(Probe::Full(response)),
        Decision::Append(segment) => {
            let delivered = io::copy(&mut response.body_mut().take(2), &mut io::sink())
                .map_err(|_| Error::Fetch)?;
            segment.check_delivered(delivered).map_err(Error::Range)?;
            match Validator::capture(status, response.headers()) {
                Ok(validator) => {
                    if let Some(total) = segment.total() {
                        return Ok(Probe::Ranges { total, validator });
                    }
                }
                Err(
                    ValidatorError::WeakTag
                    | ValidatorError::Missing(_)
                    | ValidatorError::InsufficientAge,
                ) => (),
                Err(error) => return Err(Error::Validator(error)),
            }
        }
        Decision::VerifyExisting { total: 0 } => (),
        _ => return Err(Error::UnexpectedStatus(status)),
    }
    drop(response);
    headers.remove(RANGE);
    let full = fetch(&headers).map_err(|_| Error::Fetch)?;
    if full.status() != StatusCode::OK {
        return Err(Error::UnexpectedStatus(full.status()));
    }
    request
        .decide(full.status(), full.headers())
        .map_err(Error::Range)?;
    Ok(Probe::Full(full))
}

const PART: &str = "sequential.part";
const RECORD: &str = "sequential.checkpoint";
const SIZE: u64 = 1024 * 1024;

pub struct Input<'a> {
    pub dir: &'a Path,
    pub total: u64,
    pub validator: Validator,
    pub token: &'a CancelToken,
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::State(error.kind())
    }
}

fn sync_dir(dir: &Path) -> io::Result<()> {
    if cfg!(unix) {
        File::open(dir)?.sync_all()?;
    }
    Ok(())
}

fn regular(path: &Path) -> io::Result<bool> {
    let meta = match path.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        result => result?,
    };
    if !meta.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    #[cfg(unix)]
    if std::os::unix::fs::MetadataExt::nlink(&meta) != 1 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(true)
}

pub fn open(dir: &Path) -> io::Result<File> {
    let path = dir.join(PART);
    regular(&path)?;
    File::open(path)
}

pub fn cleanup(dir: &Path) -> io::Result<()> {
    for name in [RECORD, PART] {
        let path = dir.join(name);
        if regular(&path)? {
            fs::remove_file(path)?;
        }
    }
    sync_dir(dir)
}

impl Input<'_> {
    fn check(&self) -> Result<(), Error> {
        if self.token.is_cancelled() {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }

    fn binding(&self, prefix: u64, digest: &[u8]) -> Result<[u8; 32], Error> {
        let condition = self.validator.if_range().map_err(Error::Validator)?;
        Ok(Sha256::new()
            .chain_update(b"jd-sequential-v1")
            .chain_update(self.total.to_be_bytes())
            .chain_update(prefix.to_be_bytes())
            .chain_update(digest)
            .chain_update(condition.as_bytes())
            .finalize()
            .into())
    }

    fn save(&self, prefix: u64, hash: &Sha256) -> Result<(), Error> {
        let digest = hash.clone().finalize();
        let mut record = tempfile::NamedTempFile::new_in(self.dir)?;
        record.write_all(&prefix.to_be_bytes())?;
        record.write_all(&digest)?;
        record.write_all(&self.binding(prefix, &digest)?)?;
        record.as_file().sync_all()?;
        record.persist(self.dir.join(RECORD)).map_err(|e| e.error)?;
        sync_dir(self.dir)?;
        Ok(())
    }

    fn restore(&self) -> Result<(File, u64, Sha256), Error> {
        let path = self.dir.join(PART);
        let record = self.dir.join(RECORD);
        let exists = regular(&path)?;
        let mut hash = Sha256::new();
        if !regular(&record)? {
            if exists && path.metadata()?.len() != 0 {
                return Err(Error::Integrity);
            }
            let file = if exists {
                File::options().write(true).open(path)?
            } else {
                tempfile::NamedTempFile::new_in(self.dir)?
                    .persist_noclobber(path)
                    .map_err(|e| e.error)?
            };
            file.sync_all()?;
            self.save(0, &hash)?;
            return Ok((file, 0, hash));
        }
        let mut state = File::open(record)?;
        if state.metadata()?.len() != 72 {
            return Err(Error::Integrity);
        }
        let mut length = [0; 8];
        let mut digest = [0; 32];
        let mut binding = [0; 32];
        state.read_exact(&mut length)?;
        state.read_exact(&mut digest)?;
        state.read_exact(&mut binding)?;
        let prefix = u64::from_be_bytes(length);
        if prefix > self.total || binding != self.binding(prefix, &digest)? {
            return Err(Error::Changed);
        }
        let mut file = File::options().read(true).write(true).open(path)?;
        let mut reader = (&mut file).take(prefix);
        let mut buf = [0; 8192];
        while reader.limit() > 0 {
            self.check()?;
            let n = reader.read(&mut buf)?;
            if n == 0 {
                return Err(Error::Integrity);
            }
            hash.update(&buf[..n]);
        }
        if hash.clone().finalize().as_slice() != digest {
            return Err(Error::Integrity);
        }
        file.set_len(prefix)?;
        Ok((file, prefix, hash))
    }

    fn segment(
        &self,
        range: ByteRange,
        fetch: &mut impl FnMut(&HeaderMap) -> io::Result<Response>,
    ) -> Result<(contentrange::Segment, Body), Error> {
        let ByteRange::Closed(bounds) = range else {
            return Err(Error::Integrity);
        };
        let mut request = http::Request::new(());
        range
            .apply(&http::Method::GET, request.headers_mut())
            .map_err(|_| Error::Transfer)?;
        self.validator
            .attach(&mut request)
            .map_err(Error::Validator)?;
        let response = fetch(request.headers());
        self.check()?;
        let (head, body) = response.map_err(|_| Error::Fetch)?.into_parts();
        if self
            .validator
            .check(head.status, &head.headers)
            .map_err(Error::Validator)?
            != validators::Decision::Matched
        {
            return Err(Error::Changed);
        }
        let expected = Request {
            start: bounds.first(),
            end_inclusive: Some(bounds.last()),
            expected_total: Some(self.total),
        };
        let Decision::Append(segment) = expected
            .decide(head.status, &head.headers)
            .map_err(Error::Range)?
        else {
            return Err(Error::Changed);
        };
        Ok((segment, body))
    }
}

pub async fn resume(
    input: Input<'_>,
    fetch: impl FnMut(&HeaderMap) -> io::Result<Response>,
) -> Result<Digest, Error> {
    receive(input, fetch, SIZE, |_| {}).await
}

pub async fn resume_stream(
    input: Input<'_>,
    fetch: impl FnMut(&HeaderMap) -> io::Result<Response>,
    progress: impl FnMut(u64),
) -> Result<Digest, Error> {
    let window = input.total.max(1);
    receive(input, fetch, window, progress).await
}

async fn receive(
    input: Input<'_>,
    mut fetch: impl FnMut(&HeaderMap) -> io::Result<Response>,
    window: u64,
    mut progress: impl FnMut(u64),
) -> Result<Digest, Error> {
    input.check()?;
    if input.total > u64::MAX / 8 || input.dir.as_os_str().is_empty() {
        return Err(Error::Integrity);
    }
    let (mut file, prefix, mut hash) = input.restore()?;
    let mut buffer = Vec::new();
    progress(prefix);
    let segments =
        Segments::new(prefix, Some(input.total), window).map_err(|_| Error::Integrity)?;
    for range in segments {
        input.check()?;
        let (segment, mut body) = input.segment(range, &mut fetch)?;
        let mut received = 0;
        while received < segment.length() {
            tokio::task::yield_now().await;
            input.check()?;
            let remaining = segment.length() - received;
            let size = remaining.min(SIZE);
            buffer.clear();
            let mut chunk = (&mut body).take(if remaining > SIZE { size } else { size + 1 });
            let copied = writecancel::copy(&mut chunk, &mut buffer, size, input.token.clone());
            input.check()?;
            received += copied.map_err(|_| Error::Transfer)?;
            if remaining <= SIZE || buffer.len() as u64 != size {
                segment.check_delivered(received).map_err(Error::Range)?;
            }
            file.write_all(&buffer)?;
            file.sync_all()?;
            hash.update(&buffer);
            let end = segment.offset() + received;
            input.save(end, &hash)?;
            progress(end);
        }
    }
    input.check()?;
    let digest = Digest::from(<[u8; 32]>::from(hash.finalize()));
    let mut reader = Cancellable::new(open(input.dir)?, input.token.clone());
    let result = integrity::verify(&mut reader, input.total, digest);
    input.check()?;
    result.map_err(|_| Error::Integrity)?;
    Ok(digest)
}
