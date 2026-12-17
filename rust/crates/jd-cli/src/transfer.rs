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
    target: Target,
}

#[derive(Clone)]
struct Target {
    url: url::Url,
    page: Option<url::Url>,
}

impl Target {
    fn new(source: &str) -> Result<Self> {
        let page = url::Url::parse(source).map_err(|_| Error::Url)?;
        if jd_download::grab::is_file_page(&page) {
            Ok(Self {
                url: crate::queued::resolve_page(page.clone())?.request()?,
                page: Some(page),
            })
        } else {
            Ok(Self {
                url: page,
                page: None,
            })
        }
    }

    fn get(&mut self, session: &mut Session, headers: &HeaderMap) -> io::Result<Response> {
        self.fetch(
            |url| session.get(url, headers),
            |page| crate::queued::resolve_page(page)?.request(),
        )
    }

    fn fetch(
        &mut self,
        mut send: impl FnMut(&str) -> io::Result<Response>,
        renew: impl FnOnce(url::Url) -> Result<url::Url>,
    ) -> io::Result<Response> {
        let mut response = send(self.url.as_str())?;
        if let Some(page) = &self.page {
            if matches!(response.status().as_u16(), 401 | 403 | 410) {
                drop(response);
                self.url = renew(page.clone())
                    .map_err(|_| io::Error::other("Bunkr link renewal failed"))?;
                response = send(self.url.as_str())?;
            }
            if response
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|s| s.to_ascii_lowercase().contains("html"))
            {
                return Err(io::Error::other("expected a Bunkr file response"));
            }
        }
        Ok(response)
    }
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
            target: Target::new(&job.url)?,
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
        let response = backoff::get(self.token, || self.target.get(&mut self.session, headers))?;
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
                let mut target = self.target.clone();
                backoff::get(self.token, || target.get(&mut session, headers))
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

#[cfg(test)]
mod tests {
    use super::*;
    use url::Url;

    #[test]
    fn expired_target_renews_once_and_retains_the_page() {
        let page = Url::parse("https://bunkr.cr/f/demo").unwrap();
        let mut target = Target {
            page: Some(page.clone()),
            url: Url::parse("https://c1.cdn.cr/storage/demo.mp4?token=old").unwrap(),
        };
        let mut calls = 0;
        let response = target
            .fetch(
                |url| {
                    calls += 1;
                    let mut response = Response::new(Box::new(io::empty()));
                    if calls == 1 {
                        assert!(url.ends_with("old"));
                        *response.status_mut() = http::StatusCode::FORBIDDEN;
                    } else {
                        assert!(url.ends_with("new"));
                    }
                    Ok(response)
                },
                |source| {
                    assert_eq!(source, page);
                    Ok(Url::parse("https://c1.cdn.cr/storage/demo.mp4?token=new").unwrap())
                },
            )
            .unwrap();
        assert!(response.status().is_success());
        assert_eq!(calls, 2);
        assert_eq!(target.page, Some(page));
    }
}
