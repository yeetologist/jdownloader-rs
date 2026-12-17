use crate::{
    checkpoint::{self, JobId, Repository},
    destination::Reservation,
    engine::{self, Published, Transfer},
    integrity::Digest,
    resume::{self, Plan, Tail},
    validators::Validator,
};
use http::{HeaderMap, Response};
use jd_form::cancel::CancelToken;
use sha2::{Digest as _, Sha256};
use std::{
    fmt,
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
};

const BINDING: &str = "binding";
const PART: &str = "payload.part";
const DATABASE: &str = "checkpoint.db";
const SIDECARS: [&str; 2] = ["checkpoint.db-wal", "checkpoint.db-tshm"];

pub struct Input<'a> {
    pub job: JobId,
    pub dir: &'a Path,
    pub total: u64,
    pub digest: Digest,
    pub validator: Validator,
    pub reservation: Reservation,
    pub token: &'a CancelToken,
    pub checks: crate::expect::Checks,
}

#[derive(Debug)]
pub enum Error {
    Cancelled,
    State(io::ErrorKind),
    InvalidState,
    Changed,
    Checkpoint,
    Fetch,
    Integrity,
    Transfer,
    Publication,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Cancelled => "range download cancelled",
            Self::State(kind) => return write!(f, "range state access failed: {kind}"),
            Self::InvalidState => "invalid range download state",
            Self::Changed => "range download identity changed",
            Self::Checkpoint => "range checkpoint operation failed",
            Self::Fetch => "range request failed",
            Self::Integrity => "range download verification failed",
            Self::Transfer => "range transfer failed",
            Self::Publication => "range publication failed",
        })
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::State(error.kind())
    }
}

impl From<checkpoint::Error> for Error {
    fn from(_: checkpoint::Error) -> Self {
        Self::Checkpoint
    }
}

impl From<engine::Error> for Error {
    fn from(error: engine::Error) -> Self {
        match error {
            engine::Error::Cancelled | engine::Error::Resume(resume::Error::Cancelled) => {
                Self::Cancelled
            }
            engine::Error::WrongResource
            | engine::Error::Resume(resume::Error::Validator(_) | resume::Error::Restart(_)) => {
                Self::Changed
            }
            engine::Error::Checkpoint(_)
            | engine::Error::Resume(resume::Error::Checkpoint(_) | resume::Error::Advance { .. }) => {
                Self::Checkpoint
            }
            engine::Error::Resume(resume::Error::Fetch(_) | resume::Error::Copy(_)) => Self::Fetch,
            engine::Error::Verify(_)
            | engine::Error::Expected(_)
            | engine::Error::Resume(resume::Error::Verify(_)) => Self::Integrity,
            engine::Error::Destination(_) | engine::Error::Copy(_) => Self::Publication,
            _ => Self::Transfer,
        }
    }
}

fn binding(input: &Input<'_>) -> Result<[u8; 32], Error> {
    let condition = input
        .validator
        .if_range()
        .map_err(|_| Error::InvalidState)?;
    Ok(Sha256::new()
        .chain_update(b"jd-rangeget-v1")
        .chain_update(input.job.0.to_be_bytes())
        .chain_update(input.total.to_be_bytes())
        .chain_update(input.digest.as_bytes())
        .chain_update(condition.as_bytes())
        .finalize()
        .into())
}

async fn initialize(input: &Input<'_>, state: &Path, identity: &[u8; 32]) -> Result<(), Error> {
    let mut record = File::create_new(state.join(BINDING))?;
    record.write_all(identity)?;
    record.sync_all()?;
    File::create_new(state.join(PART))?.sync_all()?;
    let repo = Repository::create(state.join(DATABASE)).await?;
    repo.insert(input.job, input.total).await?;
    drop(repo);
    #[cfg(unix)]
    File::open(state)?.sync_all()?;
    Ok(())
}

fn check_file(path: &Path, optional: bool) -> Result<(), Error> {
    let meta = match path.symlink_metadata() {
        Err(e) if optional && e.kind() == io::ErrorKind::NotFound => return Ok(()),
        other => other?,
    };
    if !meta.is_file() {
        return Err(Error::InvalidState);
    }
    #[cfg(unix)]
    if std::os::unix::fs::MetadataExt::nlink(&meta) != 1 {
        return Err(Error::InvalidState);
    }
    Ok(())
}

async fn open(input: &Input<'_>, state: &Path) -> Result<(Repository, File), Error> {
    let identity = binding(input)?;
    match state.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let temp = tempfile::tempdir_in(input.dir)?;
            initialize(input, temp.path(), &identity).await?;
            fs::rename(temp.path(), state)?;
            #[cfg(unix)]
            File::open(input.dir)?.sync_all()?;
        }
        Err(e) => return Err(e.into()),
        Ok(meta) if !meta.is_dir() => return Err(Error::InvalidState),
        Ok(_) => (),
    }
    for name in [BINDING, PART, DATABASE] {
        check_file(&state.join(name), false)?;
    }
    for name in SIDECARS {
        check_file(&state.join(name), true)?;
    }
    let record = state.join(BINDING);
    if record.metadata()?.len() != 32 || fs::read(record)? != identity {
        return Err(Error::Changed);
    }
    let repo = Repository::open(state.join(DATABASE)).await?;
    let part = File::options()
        .read(true)
        .write(true)
        .open(state.join(PART))?;
    Ok((repo, part))
}

fn cleanup(state: &Path) -> io::Result<()> {
    for name in [PART, DATABASE, BINDING].into_iter().chain(SIDECARS) {
        match fs::remove_file(state.join(name)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            other => other?,
        }
    }
    fs::remove_dir(state)
}

pub async fn run(
    input: Input<'_>,
    mut fetch: impl FnMut(&HeaderMap) -> io::Result<Response<Box<dyn Read + Send>>>,
) -> Result<Published, Error> {
    if input.token.is_cancelled() {
        return Err(Error::Cancelled);
    }
    let state = &input.dir.join("range");
    let (repo, mut part) = open(&input, state).await?;
    let transfer = Transfer {
        total: input.total,
        plan: Plan {
            job: input.job,
            validator: input.validator,
            digest: input.digest,
            segment_size: 1024 * 1024,
        },
        checks: input.checks,
    };
    let mut published = transfer
        .run(
            &repo,
            &mut part,
            Tail::Discard,
            input.reservation,
            input.token,
            |request| fetch(request.headers()),
        )
        .await
        .map_err(|error| {
            if input.token.is_cancelled() {
                Error::Cancelled
            } else {
                error.into()
            }
        })?;
    drop(part);
    drop(repo);
    published.cleanup = published
        .cleanup
        .and_then(|()| cleanup(state).map_err(checkpoint::Error::File));
    Ok(published)
}
