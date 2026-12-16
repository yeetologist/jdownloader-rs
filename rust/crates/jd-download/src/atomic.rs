use crate::{
    integrity::{self, Digest, HashWriter},
    publish::{self, Collision},
    staging::{self, Stage},
    writecancel::CancelWriter,
};
use jd_form::{
    cancel::{CancelToken, Cancellable},
    incremental::{self, Receipt},
    limits::Limits,
    redirect::Method,
};
use std::{
    fmt,
    io::{BufRead, Write},
    path::Path,
};

#[derive(Clone, Copy)]
pub struct Target<'a> {
    pub dir: &'a Path,
    pub name: &'a str,
    pub length: u64,
    pub digest: Digest,
}

#[derive(Debug)]
pub enum Error {
    Cancelled,
    Stage(staging::Error),
    Replay(incremental::Error),
    Status(i32),
    Flush(std::io::Error),
    Verify(integrity::Error),
    Publish(publish::PublishErrorKind),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("download cancelled"),
            Self::Stage(e) => e.fmt(f),
            Self::Replay(e) => e.fmt(f),
            Self::Status(status) => {
                write!(f, "expected complete HTTP 200 response, received {status}")
            }
            Self::Flush(e) => e.fmt(f),
            Self::Verify(e) => e.fmt(f),
            Self::Publish(e) => e.fmt(f),
        }
    }
}
impl std::error::Error for Error {}

fn check(token: &CancelToken) -> Result<(), Error> {
    if token.is_cancelled() {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}

pub fn download<R: BufRead>(
    reader: &mut R,
    target: Target<'_>,
    limits: Limits,
    token: &CancelToken,
) -> Result<Receipt, Error> {
    check(token)?;
    publish::validate_name(target.name)
        .map_err(|e| Error::Publish(publish::PublishErrorKind::InvalidName(e)))?;
    let stage = Stage::new(target.dir, target.length).map_err(Error::Stage)?;
    let mut input = Cancellable::new(reader, token.clone());
    let mut output = CancelWriter::new(HashWriter::new(stage), token.clone());
    let result = incremental::replay(&mut input, &mut output, Method::Get, limits);
    check(token)?;
    let receipt = result.map_err(Error::Replay)?;
    if receipt.head.status != 200 {
        return Err(Error::Status(receipt.head.status));
    }
    output.flush().map_err(Error::Flush)?;
    let stage = output
        .into_inner()
        .finish(target.length, target.digest)
        .map_err(Error::Verify)?;
    let sealed = stage.seal(target.length).map_err(Error::Stage)?;
    check(token)?;
    publish::publish(sealed, target.name, Collision::Fail).map_err(|e| Error::Publish(e.kind))?;
    Ok(receipt)
}
