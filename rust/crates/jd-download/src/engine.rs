use crate::{
    checkpoint::{self, Repository},
    destination::{self, Reservation},
    resume::{self, Plan, Tail},
};
use http::{Request, Response};
use jd_form::cancel::CancelToken;
use std::{
    fmt,
    fs::File,
    io::{self, Read},
    path::PathBuf,
};

pub struct Transfer {
    pub plan: Plan,
    pub total: u64,
    pub checks: crate::expect::Checks,
}
#[derive(Debug)]
#[must_use]
pub struct Published {
    pub path: PathBuf,
    pub cleanup: Result<(), checkpoint::Error>,
}
#[derive(Debug)]
pub enum Error {
    Copy(crate::writecancel::CopyError),
    Verify(crate::integrity::Error),
    Checkpoint(checkpoint::Error),
    WrongResource,
    Open(io::Error),
    Resume(resume::Error),
    Destination(destination::Error),
    Expected(crate::expect::Mismatch),
    Cancelled,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Copy(e) => write!(f, "staging failed: {e}"),
            Self::Verify(e) => write!(f, "staged content mismatch: {e}"),
            Self::Checkpoint(e) => write!(f, "checkpoint lookup: {e}"),
            Self::WrongResource => f.write_str("missing or mismatched transfer checkpoint"),
            Self::Open(e) => write!(f, "cannot reuse partial file: {e}"),
            Self::Resume(e) => write!(f, "transfer failed: {e}"),
            Self::Destination(e) => write!(f, "destination: {e}"),
            Self::Expected(e) => e.fmt(f),
            Self::Cancelled => f.write_str("cancelled before publication"),
        }
    }
}
impl std::error::Error for Error {}
impl Transfer {
    pub async fn run<R: Read>(
        &self,
        repo: &Repository,
        part: &mut File,
        tail: Tail,
        reservation: Reservation,
        token: &CancelToken,
        fetch: impl FnMut(&Request<()>) -> io::Result<Response<R>>,
    ) -> Result<Published, Error> {
        if token.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let saved = repo
            .read(self.plan.job)
            .await
            .map_err(Error::Checkpoint)?
            .ok_or(Error::WrongResource)?;
        if saved.total != self.total {
            return Err(Error::WrongResource);
        }
        let mut done = self
            .plan
            .run(
                repo,
                part.try_clone().map_err(Error::Open)?,
                tail,
                token,
                fetch,
            )
            .await
            .map_err(|f| Error::Resume(f.error))?;
        if repo.read(self.plan.job).await.map_err(Error::Checkpoint)? != Some(done.checkpoint)
            || done.checkpoint.total != self.total
        {
            return Err(Error::WrongResource);
        }
        let stage = reservation.stage(self.total).map_err(Error::Destination)?;
        let mut writer = crate::integrity::HashWriter::new(self.checks.tee(stage));
        crate::writecancel::copy(&mut done.file, &mut writer, self.total, token.clone())
            .map_err(Error::Copy)?;
        let staged = writer
            .finish(self.total, self.plan.digest)
            .map_err(Error::Verify)?
            .finish()
            .map_err(Error::Expected)?;
        if token.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let path = staged.publish().map_err(Error::Destination)?;
        let cleanup = repo.delete(self.plan.job, done.checkpoint.generation).await;
        Ok(Published { path, cleanup })
    }
}
