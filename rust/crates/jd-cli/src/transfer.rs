use crate::{Error, commands::Meter, length, reserve};
use http::{HeaderMap, header};
use jd_download::{
    backoff,
    catalog::{Job, State},
    checkpoint::JobId,
    destination::{self, Reservation},
    integrity::{Digest, HashWriter},
    monitor::Monitor,
    probe::{self, Probe, Response},
    publish::{self, Collision},
    rangeget, reconcile, segments,
    session::Session,
    signals,
    staging::Stage,
    throttle::Limits,
    validators::Validator,
};
use jd_form::cancel::{CancelToken, Cancellable};
use std::{
    io::{self, Read, Write},
    path::Path,
};

type Result<T = ()> = std::result::Result<T, Error>;

pub struct Runtime {
    pub limits: Limits,
    pub monitor: Monitor,
    pub connections: usize,
    pub extract: bool,
}

struct Transfer<'a> {
    runtime: &'a Runtime,
    job: &'a Job,
    dir: &'a Path,
    token: &'a CancelToken,
    session: Session,
}

impl Runtime {
    pub fn execute(&self, job: &Job, dir: &Path, token: &CancelToken) -> Result {
        let _watch = signals::watch(dir, token.clone())?;
        if reconcile::inspect(dir, &job.output, job.digest, token)? {
            return Ok(());
        }
        let slot = reserve(&job.output)?;
        if slot.path() != job.output {
            return Err(Error::Path);
        }
        self.monitor.update(job.id, State::Running, 0, None)?;
        let mut transfer = Transfer {
            runtime: self,
            job,
            dir,
            token,
            session: Session::new()?,
        };
        let probe = probe::probe(|headers| transfer.get(headers))?;
        match probe {
            Probe::Full(response) if !response.headers().contains_key(header::CONTENT_LENGTH) => {
                transfer.stream(&slot, response.into_body())
            }
            Probe::Full(response) => {
                let total = length(&response)?;
                let body = Measured {
                    body: response.into_body(),
                    progress: Progress::new(&self.monitor, job.id, total, 0),
                };
                transfer.publish(slot, body, total, job.digest)
            }
            Probe::Ranges { total, validator } => {
                if self.connections > 1
                    && let Some(digest) = job.digest
                {
                    transfer.parallel(slot, total, validator, digest)
                } else {
                    transfer.sequential(slot, total, validator)
                }
            }
        }
    }
}

impl Transfer<'_> {
    fn get(&mut self, headers: &HeaderMap) -> io::Result<Response> {
        let response = backoff::get(self.token, || self.session.get(&self.job.url, headers))?;
        Ok(self.limited(response))
    }

    fn limited(&self, response: Response) -> Response {
        response.map(|body| {
            self.runtime
                .limits
                .wrap(self.job.id, body, self.token.clone())
        })
    }

    fn parallel(
        &self,
        slot: Reservation,
        total: u64,
        validator: Validator,
        digest: Digest,
    ) -> Result {
        let input = segments::Input {
            dir: self.dir,
            total,
            digest,
            validator,
            token: self.token,
            connections: self.runtime.connections,
        };
        let mut progress = Progress::new(&self.runtime.monitor, self.job.id, total, 0);
        let file = segments::resume(
            input,
            |headers| {
                let mut session = self.session.clone();
                backoff::get(self.token, || session.get(&self.job.url, headers))
                    .map(|response| self.limited(response))
            },
            |position| progress.advance(position),
        )?;
        self.publish(slot, file, total, Some(digest))
    }

    fn sequential(&mut self, slot: Reservation, total: u64, validator: Validator) -> Result {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()?;
        let mut progress = None;
        let job = self.job.id;
        let dir = self.dir;
        let token = self.token;
        let monitor = &self.runtime.monitor;
        let expected = self.job.digest;
        let fetch = |headers: &HeaderMap| {
            let start = headers
                .get(header::RANGE)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.strip_prefix("bytes="))
                .and_then(|v| v.split_once('-'))
                .and_then(|(s, _)| s.parse().ok())
                .ok_or(io::ErrorKind::InvalidInput)?;
            progress
                .get_or_insert_with(|| Progress::new(monitor, job, total, start))
                .advance(start);
            self.get(headers)
        };
        if let Some(digest) = expected {
            reconcile::record(dir, total, digest)?;
            let input = rangeget::Input {
                job,
                dir,
                total,
                digest,
                validator,
                reservation: slot,
                token,
            };
            let published = runtime.block_on(rangeget::run(input, fetch))?;
            if published.cleanup.is_err() {
                eprintln!("job {}: checkpoint cleanup failed", job.0);
            }
        } else {
            let input = probe::Input {
                dir,
                total,
                validator,
                token,
            };
            let digest = runtime.block_on(probe::resume(input, fetch))?;
            self.publish(slot, probe::open(dir)?, total, Some(digest))?;
            if probe::cleanup(dir).is_err() {
                eprintln!("job {}: prefix cleanup failed", job.0);
            }
        }
        if let Some(mut progress) = progress {
            progress.advance(total);
        }
        Ok(())
    }

    fn stream(&self, slot: &Reservation, body: impl Read) -> Result {
        let parent = slot.path().parent().ok_or(Error::Path)?;
        if !parent.symlink_metadata()?.is_dir() {
            return Err(Error::Path);
        }
        let stage = Stage::new(parent, u64::MAX / 8).map_err(destination::Error::Stage)?;
        let mut writer = HashWriter::new(stage);
        let mut reader = Cancellable::new(body, self.token.clone());
        let mut buffer = [0; 8192];
        loop {
            let n = reader.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            writer.write_all(&buffer[..n])?;
            let _ = self.runtime.monitor.update(
                self.job.id,
                State::Running,
                writer.bytes_hashed(),
                None,
            );
        }
        let total = writer.bytes_hashed();
        let (stage, digest) = writer.complete(total, self.job.digest)?;
        let sealed = stage.seal(total).map_err(destination::Error::Stage)?;
        self.record(total, digest)?;
        publish::publish(sealed, slot.name(), Collision::Fail)
            .map_err(|failure| destination::Error::Publish(failure.kind))?;
        Ok(())
    }

    fn publish(
        &self,
        slot: Reservation,
        body: impl Read,
        total: u64,
        expected: Option<Digest>,
    ) -> Result {
        let mut writer = HashWriter::new(slot.stage(total)?);
        io::copy(&mut Cancellable::new(body, self.token.clone()), &mut writer)?;
        let (stage, digest) = writer.complete(total, expected)?;
        self.record(total, digest)?;
        stage.publish()?;
        Ok(())
    }

    fn record(&self, total: u64, digest: Digest) -> Result {
        self.check_running()?;
        reconcile::record(self.dir, total, digest)?;
        self.check_running()
    }

    fn check_running(&self) -> Result {
        if self.token.is_cancelled() || signals::pending(self.dir)?.is_some() {
            return Err(io::Error::other("transfer stopped").into());
        }
        Ok(())
    }
}

struct Progress<'a> {
    monitor: &'a Monitor,
    id: JobId,
    total: u64,
    position: u64,
    meter: Meter,
}
impl<'a> Progress<'a> {
    fn new(monitor: &'a Monitor, id: JobId, total: u64, position: u64) -> Self {
        Self {
            monitor,
            id,
            total,
            position,
            meter: Meter::new(id.0, total, position),
        }
    }
    fn advance(&mut self, position: u64) {
        self.meter.update(position.saturating_sub(self.position));
        self.position = position;
        let _ = self
            .monitor
            .update(self.id, State::Running, position, Some(self.total));
    }
}
struct Measured<'a> {
    body: Box<dyn Read + Send>,
    progress: Progress<'a>,
}
impl Read for Measured<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.body.read(buf)?;
        if n != 0 {
            self.progress
                .advance(self.progress.position.saturating_add(n as u64));
        }
        Ok(n)
    }
}
