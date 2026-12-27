use crate::{Error, commands::Meter, length, reserve, reserve_replacing};
use http::{HeaderMap, header};
use jd_download::{
    backoff, bunkr,
    catalog::{Job, State},
    checkpoint::JobId,
    destination::{self, Reservation},
    expect::{self, Checks, Expected},
    integrity::{Digest, HashWriter},
    monitor::Monitor,
    probe::{self, Probe, Response},
    rangeget, reconcile,
    retry::Policy,
    segments,
    session::Session,
    signals, space,
    staging::Stage,
    throttle::Limits,
    transport::Timeouts,
    validators::Validator,
};
use jd_form::cancel::{CancelToken, Cancellable};
use std::{
    io::{self, Read, Write},
    path::Path,
};

type Result<T = ()> = std::result::Result<T, Error>;

const STREAM_BUFFER: usize = 256 * 1024;

pub struct Runtime {
    pub limits: Limits,
    pub monitor: Monitor,
    pub connections: usize,
    pub extract: bool,
    pub timeouts: Timeouts,
    pub retry: Policy,
    pub defer: bool,
    pub hints: crate::engine::Hints,
}

struct Transfer<'a> {
    runtime: &'a Runtime,
    job: &'a Job,
    dir: &'a Path,
    token: &'a CancelToken,
    session: Session,
    target: Target,
    checks: Checks,
    expected_size: Option<u64>,
    failure: ProviderFailure,
}

#[derive(Default)]
struct ProviderFailure(std::sync::Mutex<Option<Error>>);

impl ProviderFailure {
    fn observe(&self, error: &io::Error) {
        if let Some(issue) = crate::diagnostics::provider_error(error) {
            let mut slot = self
                .0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if slot.as_ref().is_none_or(|old| {
                crate::engine::server_wait(old, None) < crate::engine::server_wait(&issue, None)
            }) {
                *slot = Some(issue);
            }
        }
    }

    fn restore(&self, error: Error) -> Error {
        if matches!(
            error,
            Error::Probe(probe::Error::Fetch)
                | Error::Range(rangeget::Error::Fetch)
                | Error::Segments(segments::Error::Fetch(_))
        ) {
            return self
                .0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take()
                .unwrap_or(error);
        }
        error
    }
}

#[derive(Clone)]
struct Target {
    url: url::Url,
    page: Option<url::Url>,
    gofile: Option<jd_download::gofile::File>,
    pixeldrain: Option<jd_download::pixeldrain::File>,
    filester: Option<jd_download::filester::File>,
    cyberfile: Option<jd_download::cyberfile::File>,
    xfs: Option<jd_download::xfs::File>,
    kvs: Option<jd_download::kvs::File>,
    googledrive: Option<jd_download::googledrive::File>,
    mediafire: Option<jd_download::mediafire::File>,
    k2s: Option<jd_download::k2s::File>,
    turbobit: Option<jd_download::turbobit::File>,
    rapidgator: Option<jd_download::rapidgator::File>,
    templates: Option<jd_download::templates::File>,
    hosts: Option<jd_download::hosts::File>,
}

pub(crate) struct Single {
    pub response: Response,
    pub digest: Option<Digest>,
    pub checks: Checks,
}

pub(crate) fn single(url: &url::Url, token: &CancelToken) -> Result<Single> {
    if jd_download::streamcash::is_file(url) {
        return Err(jd_download::streamcash::Error::Unsupported.into());
    }
    let mut target = Target::new(url.as_str(), token)?;
    let response = target.get(&mut Session::new()?, &HeaderMap::new())?;
    let mut checks = Checks::default();
    target.add_checks(&mut checks);
    checks.add(expect::from_headers(response.status(), response.headers()));
    Ok(Single {
        response,
        digest: target.provider_sha256(),
        checks,
    })
}

impl Target {
    fn add_checks(&self, checks: &mut Checks) {
        let md5 = self
            .gofile
            .as_ref()
            .and_then(|f| f.md5())
            .or_else(|| self.k2s.as_ref().and_then(|f| f.md5()))
            .or_else(|| self.turbobit.as_ref().and_then(|f| f.md5()))
            .or_else(|| self.rapidgator.as_ref().and_then(|f| f.md5()))
            .or_else(|| self.googledrive.as_ref().and_then(|f| f.md5()))
            .or_else(|| self.mediafire.as_ref().and_then(|f| f.md5()));
        checks.add(md5.and_then(Expected::provider_md5));
    }

    fn new(source: &str, token: &CancelToken) -> Result<Self> {
        let page = url::Url::parse(source).map_err(|_| Error::Url)?;
        if jd_download::providers::unsupported_page(&page) {
            return Err(jd_download::xfs::Error::Unsupported.into());
        }
        if jd_download::grab::is_file_page(&page) {
            Ok(Self {
                url: crate::queued::resolve_page(page.clone())?.request()?,
                page: Some(page),
                gofile: None,
                pixeldrain: None,
                filester: None,
                cyberfile: None,
                xfs: None,
                kvs: None,
                googledrive: None,
                mediafire: None,
                k2s: None,
                turbobit: None,
                rapidgator: None,
                templates: None,
                hosts: None,
            })
        } else {
            Ok(Self {
                gofile: if jd_download::gofile::is_entry(&page)? {
                    Some(jd_download::gofile::File::resolve(&page)?)
                } else {
                    None
                },
                pixeldrain: if jd_download::pixeldrain::is_entry(&page) {
                    Some(jd_download::pixeldrain::File::resolve(&page)?)
                } else {
                    None
                },
                filester: if jd_download::filester::is_file(&page) {
                    Some(jd_download::filester::File::resolve(&page)?)
                } else {
                    None
                },
                cyberfile: if jd_download::cyberfile::is_file(&page) {
                    Some(jd_download::cyberfile::File::resolve(
                        &page,
                        crate::secrets::book(),
                        token,
                    )?)
                } else {
                    None
                },
                xfs: if jd_download::xfs::is_file(&page) {
                    Some(jd_download::xfs::File::resolve(&page, token)?)
                } else {
                    None
                },
                kvs: if jd_download::kvs::is_file(&page) {
                    Some(jd_download::kvs::File::resolve(&page, token)?)
                } else {
                    None
                },
                googledrive: if jd_download::googledrive::is_file(&page) {
                    Some(jd_download::googledrive::File::resolve(&page, token)?)
                } else {
                    None
                },
                mediafire: if jd_download::mediafire::is_file(&page) {
                    Some(jd_download::mediafire::File::resolve(&page, token)?)
                } else {
                    None
                },
                k2s: if jd_download::k2s::is_file(&page) {
                    Some(jd_download::k2s::File::resolve(&page, token)?)
                } else {
                    None
                },
                turbobit: if jd_download::turbobit::is_file(&page) {
                    Some(jd_download::turbobit::File::resolve(&page, token)?)
                } else {
                    None
                },
                rapidgator: if jd_download::rapidgator::is_file(&page) {
                    Some(jd_download::rapidgator::File::resolve(&page, token)?)
                } else {
                    None
                },
                templates: if jd_download::templates::is_file(&page) {
                    Some(jd_download::templates::File::resolve(&page, token)?)
                } else {
                    None
                },
                hosts: if jd_download::hosts::is_file(&page) {
                    Some(jd_download::hosts::File::resolve(&page, token)?)
                } else {
                    None
                },
                url: page,
                page: None,
            })
        }
    }

    fn provider_sha256(&self) -> Option<Digest> {
        self.pixeldrain
            .as_ref()
            .and_then(|f| f.sha256())
            .or_else(|| self.filester.as_ref().and_then(|f| f.sha256()))
            .or_else(|| self.googledrive.as_ref().and_then(|f| f.sha256()))
            .or_else(|| self.mediafire.as_ref().and_then(|f| f.sha256()))
            .and_then(|s| s.parse().ok())
    }

    fn get(&mut self, session: &mut Session, headers: &HeaderMap) -> io::Result<Response> {
        if let Some(file) = &self.gofile {
            return session.get_gofile(file, headers);
        }
        if let Some(file) = &self.pixeldrain {
            return session.get_pixeldrain(file, headers);
        }
        if let Some(file) = &self.filester {
            return session.get_filester(file, headers);
        }
        if let Some(file) = &self.cyberfile {
            return session.get_cyberfile(file, headers);
        }
        if let Some(file) = &self.xfs {
            return session.get_xfs(file, headers);
        }
        if let Some(file) = &self.kvs {
            return session.get_kvs(file, headers);
        }
        if let Some(file) = &self.googledrive {
            return session.get_googledrive(file, headers);
        }
        if let Some(file) = &self.mediafire {
            return session.get_mediafire(file, headers);
        }
        if let Some(file) = &self.k2s {
            return session.get_k2s(file, headers);
        }
        if let Some(file) = &self.turbobit {
            return session.get_turbobit(file, headers);
        }
        if let Some(file) = &self.rapidgator {
            return session.get_rapidgator(file, headers);
        }
        if let Some(file) = &self.templates {
            return session.get_templates(file, headers);
        }
        if let Some(file) = &self.hosts {
            return session.get_hosts(file, headers);
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let page = self.page.clone();
        self.fetch(
            |url| session.get_media(url, headers, page.as_ref()),
            |page| crate::queued::resolve_page(page)?.request(),
            now,
        )
    }

    fn fetch(
        &mut self,
        mut send: impl FnMut(&str) -> io::Result<Response>,
        renew: impl FnOnce(url::Url) -> Result<url::Url>,
        now: u64,
    ) -> io::Result<Response> {
        let Some(page) = self.page.clone() else {
            return send(self.url.as_str());
        };
        let mut renew = Some(renew);
        let mut refresh = |target: &mut Self| {
            let renew = renew
                .take()
                .ok_or_else(|| io::Error::other(bunkr::Failure::Expired))?;
            let url =
                renew(page.clone()).map_err(|_| io::Error::other("Bunkr link renewal failed"))?;
            if bunkr::maintenance(&url) {
                return Err(io::Error::other(bunkr::Failure::Maintenance));
            }
            if !bunkr::same_file(&target.url, &url) {
                return Err(io::Error::other(bunkr::Failure::Mismatch));
            }
            target.url = url;
            Ok(())
        };
        if bunkr::stale(&self.url, now) {
            refresh(self)?;
        }
        let mut response = send(self.url.as_str())?;
        if matches!(response.status().as_u16(), 401 | 403 | 410) {
            drop(response);
            refresh(self)?;
            response = send(self.url.as_str())?;
            if matches!(response.status().as_u16(), 401 | 403 | 410) {
                return Err(io::Error::other(bunkr::Failure::Expired));
            }
        }
        bunkr::check(response).map_err(io::Error::other)
    }
}

impl Runtime {
    pub fn execute(&self, job: &Job, dir: &Path, token: &CancelToken) -> Result {
        self.execute_replacing(job, dir, token, None)
    }

    pub fn execute_replacing(
        &self,
        job: &Job,
        dir: &Path,
        token: &CancelToken,
        replace: Option<jd_download::conflicts::Identity>,
    ) -> Result {
        let _watch = signals::watch(dir, token.clone())?;
        if replace.is_none() && reconcile::inspect(dir, &job.output, job.digest, token)? {
            return Ok(());
        }
        let slot = match replace {
            Some(confirmed) => reserve_replacing(&job.output, confirmed)?,
            None => reserve(&job.output)?,
        };
        if slot.path() != job.output {
            return Err(Error::Path);
        }
        self.monitor.update(job.id, State::Running, 0, None)?;
        if let Ok(page) = url::Url::parse(&job.url)
            && jd_download::streamcash::is_file(&page)
        {
            let resolved = jd_download::streamcash::resolve(&page, token)?;
            crate::queued::providers::verify_variant(dir, resolved.variant.as_deref())?;
            return self.download_hls_job(job, dir, token, slot, &resolved);
        }
        let mut transfer = Transfer {
            runtime: self,
            job,
            dir,
            token,
            session: Session::with_timeouts(self.timeouts)?,
            target: Target::new(&job.url, token)?,
            checks: Checks::default(),
            expected_size: None,
            failure: ProviderFailure::default(),
        };
        if transfer.target.xfs.is_some() || transfer.target.kvs.is_some() {
            let variant = transfer
                .target
                .xfs
                .as_ref()
                .and_then(|f| f.variant())
                .or_else(|| transfer.target.kvs.as_ref().and_then(|f| f.variant()));
            crate::queued::providers::verify_variant(dir, variant)?;
        }
        transfer.run(slot).map_err(|e| transfer.failure.restore(e))
    }
}

impl Transfer<'_> {
    fn run(&mut self, slot: Reservation) -> Result {
        let connections = self.connections();
        let job = self.job;
        let probe = probe::probe(|headers| self.get(headers))?;
        self.inspect(&probe)?;
        let _space = self.reserve_space(&probe, &slot)?;
        match probe {
            Probe::Full(response) if !response.headers().contains_key(header::CONTENT_LENGTH) => {
                self.stream(&slot, response.into_body())
            }
            Probe::Full(response) => {
                let total = length(&response)?;
                let body = Measured {
                    body: response.into_body(),
                    progress: Progress::new(&self.runtime.monitor, job.id, total, 0),
                };
                let digest = job.digest.or_else(|| self.target.provider_sha256());
                self.publish(slot, body, total, digest)
            }
            Probe::Ranges {
                total, validator, ..
            } => {
                let effective_digest = job.digest.or_else(|| self.target.provider_sha256());
                if connections > 1
                    && let Some(digest) = effective_digest
                {
                    self.parallel(slot, total, validator, digest)
                } else {
                    if connections > 1
                        && total >= 16 * 1024 * 1024
                        && job.digest.is_none()
                        && let Some(md5) = self.target.gofile.as_ref().and_then(|f| f.md5())
                    {
                        return self.parallel_gofile(slot, total, validator, md5);
                    }
                    self.sequential(slot, total, validator)
                }
            }
        }
    }
}

impl Runtime {
    fn download_hls_job(
        &self,
        job: &Job,
        dir: &Path,
        token: &CancelToken,
        slot: Reservation,
        source: &jd_download::streamcash::Resolved,
    ) -> Result {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| Error::Media(e.to_string()))?;
        let overrides = jd_media::tools::ToolOverrides {
            ytdlp: None,
            ffmpeg: std::env::var_os("JD_FFMPEG").map(std::path::PathBuf::from),
            ffprobe: None,
            managed_dir: None,
        };
        let suite = rt.block_on(jd_media::tools::discover_suite(&overrides, token));
        let ffmpeg_path = suite
            .ffmpeg
            .path
            .as_deref()
            .filter(|_| suite.ffmpeg.available)
            .ok_or_else(|| Error::Media("ffmpeg is not available".to_owned()))?;
        std::fs::create_dir_all(dir)?;
        let scratch = tempfile::tempdir_in(dir)?;
        let input = scratch.path().join("segments.ts");
        let staged = scratch.path().join("remux.mp4");
        let mut file = std::fs::File::create_new(&input)?;
        let mut done = 0u64;
        source.stage(token, |body| {
            let _space = space::reserve_all(&[(dir, 64 << 20)])?;
            let mut input =
                Cancellable::new(self.limits.wrap(job.id, body, token.clone()), token.clone())
                    .take((64 << 20) + 1);
            let n = io::copy(&mut input, &mut file)?;
            if n == 0 || n > 64 << 20 || n % 188 != 0 {
                return Err(io::Error::other("invalid transport segment"));
            }
            done += n;
            self.monitor
                .update(job.id, State::Running, done, None)
                .map_err(io::Error::other)?;
            Ok(())
        })?;
        drop(file);
        let _space =
            space::reserve_all(&[(dir, done), (job.output.parent().ok_or(Error::Path)?, done)])?;
        rt.block_on(jd_media::ffmpeg::remux_transport_stream(
            ffmpeg_path,
            &input,
            &staged,
            token,
            |_| {},
        ))
        .map_err(|e| Error::Media(e.to_string()))?;
        let meta = std::fs::metadata(&staged).map_err(Error::Io)?;
        let total = meta.len();
        if total == 0 {
            return Err(jd_download::streamcash::Error::Unavailable(300).into());
        }
        let file = std::fs::File::open(&staged).map_err(Error::Io)?;
        let mut writer = HashWriter::new(slot.stage(total)?);
        io::copy(&mut Cancellable::new(file, token.clone()), &mut writer)?;
        let (stage, digest) = writer.complete(total, job.digest)?;
        reconcile::record(dir, total, digest)?;
        stage.publish()?;
        self.monitor
            .update(job.id, State::Completed, total, Some(total))?;
        Ok(())
    }
}

fn provider_limit(requested: usize, bunkr: bool, gofile: bool) -> usize {
    if bunkr {
        1
    } else if gofile {
        requested.min(3)
    } else {
        requested
    }
}

impl Transfer<'_> {
    fn inspect(&mut self, probe: &Probe) -> Result {
        let (status, headers) = match probe {
            Probe::Full(response) => (response.status(), response.headers()),
            Probe::Ranges { headers, .. } => (http::StatusCode::PARTIAL_CONTENT, headers),
        };
        if self.target.page.is_none()
            && self.target.gofile.is_none()
            && self.target.pixeldrain.is_none()
            && self.target.filester.is_none()
            && self.target.cyberfile.is_none()
            && expect::looks_like_page(headers)
        {
            return Err(Error::WebPage);
        }
        self.target.add_checks(&mut self.checks);
        if let Some(size) = self
            .target
            .pixeldrain
            .as_ref()
            .and_then(jd_download::pixeldrain::File::size)
            .or_else(|| {
                self.target
                    .filester
                    .as_ref()
                    .and_then(jd_download::filester::File::size)
            })
            .or_else(|| {
                self.target
                    .googledrive
                    .as_ref()
                    .and_then(jd_download::googledrive::File::size)
            })
            .or_else(|| {
                self.target
                    .mediafire
                    .as_ref()
                    .and_then(jd_download::mediafire::File::size)
            })
            .or_else(|| {
                self.target
                    .k2s
                    .as_ref()
                    .and_then(jd_download::k2s::File::size)
            })
            .or_else(|| {
                self.target
                    .turbobit
                    .as_ref()
                    .and_then(jd_download::turbobit::File::size)
            })
            .or_else(|| {
                self.target
                    .gofile
                    .as_ref()
                    .and_then(jd_download::gofile::File::size)
            })
            && let Probe::Full(response) = probe
            && !response.headers().contains_key(header::CONTENT_LENGTH)
        {
            self.expected_size = Some(size);
        }
        self.checks.add(expect::from_headers(status, headers));
        Ok(())
    }

    fn connections(&self) -> usize {
        let requested = self.dir.parent().map_or(self.runtime.connections, |root| {
            crate::insights::apply_job_host_policy(
                root,
                self.job.id,
                &self.job.url,
                self.runtime.connections,
            )
        });
        if let Some(file) = &self.target.pixeldrain {
            return file.max_chunks(requested);
        }
        if let Some(file) = &self.target.filester {
            return file.max_chunks(requested);
        }
        if let Some(file) = &self.target.cyberfile {
            return file.max_chunks(requested);
        }
        if let Some(file) = &self.target.xfs {
            return file.max_chunks(requested);
        }
        if let Some(file) = &self.target.kvs {
            return file.max_chunks(requested);
        }
        if let Some(file) = &self.target.googledrive {
            return file.max_chunks(requested);
        }
        if let Some(file) = &self.target.mediafire {
            return file.max_chunks(requested);
        }
        if let Some(file) = &self.target.k2s {
            return file.max_chunks(requested);
        }
        if let Some(file) = &self.target.turbobit {
            return file.max_chunks(requested);
        }
        if let Some(file) = &self.target.rapidgator {
            return file.max_chunks(requested);
        }
        provider_limit(
            requested,
            self.target.page.is_some(),
            self.target.gofile.is_some(),
        )
    }

    fn get(&mut self, headers: &HeaderMap) -> io::Result<Response> {
        let response = backoff::get_with(self.runtime.retry, self.token, || {
            self.target
                .get(&mut self.session, headers)
                .inspect_err(|e| self.failure.observe(e))
        })?;
        if !response.status().is_success()
            && let jd_download::retry::RetryAfter::Delay(delay) =
                jd_download::retry::RetryAfter::parse(
                    response.headers(),
                    std::time::SystemTime::now(),
                )
        {
            self.runtime.hints.record(self.job.id, delay);
        }
        Ok(self.limited(response))
    }

    fn reserve_space(&self, probe: &Probe, slot: &Reservation) -> Result<space::Held> {
        let parent = slot.path().parent().ok_or(Error::Path)?;
        let total = match probe {
            Probe::Full(response) => match response.headers().get(header::CONTENT_LENGTH) {
                Some(_) => length(response)?,
                None => 0,
            },
            Probe::Ranges { total, .. } => {
                std::fs::create_dir_all(self.dir)?;
                let needed = if self.connections() > 1 && self.job.digest.is_some() {
                    segments::required_space(self.dir, *total)?
                } else {
                    total.saturating_sub(space::used(self.dir)?)
                };
                return Ok(space::reserve_all(&[(self.dir, needed), (parent, *total)])?);
            }
        };
        Ok(space::reserve_all(&[(parent, total)])?)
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
            connections: self.connections(),
        };
        let mut progress = Progress::new(&self.runtime.monitor, self.job.id, total, 0);
        let file = segments::resume(
            input,
            |headers| {
                let mut session = self.session.clone();
                let mut target = self.target.clone();
                backoff::get_with(self.runtime.retry, self.token, || {
                    target
                        .get(&mut session, headers)
                        .inspect_err(|e| self.failure.observe(e))
                })
                .map(|response| self.limited(response))
            },
            |position| progress.advance(position),
        )?;
        self.publish(slot, file, total, Some(digest))
    }

    fn parallel_gofile(
        &self,
        slot: Reservation,
        total: u64,
        validator: Validator,
        md5: &str,
    ) -> Result {
        let mut progress = None;
        let input = probe::Input {
            dir: self.dir,
            total,
            validator,
            token: self.token,
        };
        let digest = probe::resume_parallel(
            &input,
            self.connections(),
            md5,
            |headers| {
                let mut session = self.session.clone();
                let mut target = self.target.clone();
                backoff::get_with(self.runtime.retry, self.token, || {
                    target.get(&mut session, headers)
                })
                .map(|response| self.limited(response))
            },
            |position| {
                progress
                    .get_or_insert_with(|| {
                        Progress::new(&self.runtime.monitor, self.job.id, total, position)
                    })
                    .advance(position);
            },
        )?;
        self.publish(slot, probe::open(self.dir)?, total, Some(digest))?;
        if probe::cleanup(self.dir).is_err() {
            eprintln!("job {}: prefix cleanup failed", self.job.id.0);
        }
        Ok(())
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
        let expected = self.job.digest.or_else(|| self.target.provider_sha256());
        let checks = self.checks.clone();
        let md5 = self
            .target
            .gofile
            .as_ref()
            .and_then(|file| file.md5())
            .or_else(|| self.target.k2s.as_ref().and_then(|file| file.md5()))
            .or_else(|| self.target.turbobit.as_ref().and_then(|file| file.md5()))
            .map(str::to_owned);
        let stream = (self.target.gofile.is_some()
            || self.target.page.is_some()
            || self.target.pixeldrain.is_some()
            || self.target.filester.is_some()
            || self.target.cyberfile.is_some()
            || self.target.xfs.is_some()
            || self.target.kvs.is_some()
            || self.target.k2s.is_some()
            || self.target.turbobit.is_some()
            || self.target.rapidgator.is_some())
            && expected.is_none();
        let fetch = |headers: &HeaderMap| {
            if stream {
                return self.get(headers);
            }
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
                checks,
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
            let digest = if stream {
                let mut live = None;
                runtime.block_on(probe::resume_stream(
                    input,
                    md5.as_deref(),
                    fetch,
                    |position| {
                        live.get_or_insert_with(|| Progress::new(monitor, job, total, position))
                            .advance(position);
                    },
                ))?
            } else {
                runtime.block_on(probe::resume(input, fetch))?
            };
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
        let mut writer = HashWriter::new(self.checks.tee(stage));
        let mut reader = Cancellable::new(body, self.token.clone());
        let mut buffer = vec![0; STREAM_BUFFER];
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
        if self.expected_size.is_some_and(|size| size != total) {
            return Err(Error::Size);
        }
        let (stage, digest) = writer.complete(total, self.job.digest)?;
        let stage = stage.finish()?;
        let sealed = stage.seal(total).map_err(destination::Error::Stage)?;
        self.record(total, digest)?;
        slot.publish(sealed)?;
        Ok(())
    }

    fn publish(
        &self,
        slot: Reservation,
        body: impl Read,
        total: u64,
        expected: Option<Digest>,
    ) -> Result {
        let mut writer = HashWriter::new(self.checks.tee(slot.stage(total)?));
        io::copy(&mut Cancellable::new(body, self.token.clone()), &mut writer)?;
        let (stage, digest) = writer.complete(total, expected)?;
        let stage = stage.finish()?;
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
    use jd_download::bunkr::Failure;
    use jd_download::{catalog::State, checkpoint::JobId};
    use std::{cell::RefCell, collections::VecDeque};
    use url::Url;

    const PAGE: &str = "<a id=download-btn data-id=45>Download</a>";
    const META: &str =
        r#"{"mediafiles":"https://c7.cdn.cr","path":"/storage/x/clip.mp4","original":"Clip.mp4"}"#;
    const NOW: u64 = 1_000_000;

    #[test]
    fn provider_connection_limits() {
        for n in 1..=16 {
            assert_eq!(provider_limit(n, true, false), 1);
            assert_eq!(provider_limit(n, false, true), n.min(3));
            assert_eq!(provider_limit(n, false, false), n);
        }
    }

    fn page() -> Url {
        Url::parse("https://bunkr.cr/f/demo").unwrap()
    }

    fn reply(status: u16, kind: &str, body: Vec<u8>) -> Response {
        let mut response = Response::new(Box::new(io::Cursor::new(body)));
        *response.status_mut() = http::StatusCode::from_u16(status).unwrap();
        if !kind.is_empty() {
            response
                .headers_mut()
                .insert(header::CONTENT_TYPE, kind.parse().unwrap());
        }
        response
    }

    fn resolver(tokens: &RefCell<VecDeque<&'static str>>) -> impl Fn(Url) -> Result<Url> {
        move |source| {
            assert_eq!(source, page());
            let base = Url::parse("https://dl.bunkr.cr/file/45").unwrap();
            let file = bunkr::File::resolve_with(PAGE, &base, |_| {
                Ok(reply(200, "application/json", META.into()))
            })?;
            let token = tokens.borrow_mut().pop_front().unwrap();
            let body = format!(r#"{{"token":"{token}","ex":{}}}"#, NOW + 3600);
            Ok(file.sign_with(|| Ok(reply(200, "", body.into_bytes())))?)
        }
    }

    fn served(data: &[u8], headers: &HeaderMap) -> Response {
        let range = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
        let Some((a, b)) = range
            .and_then(|r| r.strip_prefix("bytes="))
            .and_then(|r| r.split_once('-'))
        else {
            let mut full = reply(200, "video/mp4", data.to_vec());
            full.headers_mut()
                .insert(header::CONTENT_LENGTH, data.len().into());
            return full;
        };
        let start: usize = a.parse().unwrap();
        let end = b
            .parse::<usize>()
            .map_or(data.len() - 1, |e| e.min(data.len() - 1));
        let mut part = reply(206, "video/mp4", data[start..=end].to_vec());
        let h = part.headers_mut();
        h.insert(header::ETAG, "\"v1\"".parse().unwrap());
        h.insert(header::CONTENT_LENGTH, (end + 1 - start).into());
        let content = format!("bytes {start}-{end}/{}", data.len());
        h.insert(header::CONTENT_RANGE, content.parse().unwrap());
        part
    }

    fn signed(token: &str, ex: u64) -> Target {
        let url = format!("https://c7.cdn.cr/storage/x/clip.mp4?n=Clip.mp4&token={token}&ex={ex}");
        Target {
            page: Some(page()),
            gofile: None,
            pixeldrain: None,
            filester: None,
            cyberfile: None,
            xfs: None,
            kvs: None,
            googledrive: None,
            mediafire: None,
            k2s: None,
            turbobit: None,
            rapidgator: None,
            templates: None,
            hosts: None,
            url: Url::parse(&url).unwrap(),
        }
    }

    fn token(url: &str) -> String {
        Url::parse(url)
            .unwrap()
            .query_pairs()
            .find(|(k, _)| k == "token")
            .map(|(_, v)| v.into_owned())
            .unwrap()
    }

    #[test]
    fn expired_target_renews_once_and_retains_the_page() {
        let tokens = RefCell::new(VecDeque::from(["new"]));
        let mut target = signed("old", NOW + 3600);
        let mut calls = Vec::new();
        let response = target
            .fetch(
                |url| {
                    calls.push(token(url));
                    let status = if calls.len() == 1 { 403 } else { 200 };
                    Ok(reply(status, "video/mp4", Vec::new()))
                },
                resolver(&tokens),
                NOW,
            )
            .unwrap();
        assert!(response.status().is_success());
        assert_eq!(calls, ["old", "new"]);
        assert_eq!(target.page, Some(page()));
    }

    #[test]
    fn stale_signature_renews_before_requesting() {
        let tokens = RefCell::new(VecDeque::from(["fresh"]));
        let mut target = signed("old", NOW + 60);
        let mut calls = Vec::new();
        target
            .fetch(
                |url| {
                    calls.push(token(url));
                    Ok(reply(200, "video/mp4", Vec::new()))
                },
                resolver(&tokens),
                NOW,
            )
            .unwrap();
        assert_eq!(calls, ["fresh"]);
        assert_eq!(bunkr::expiry(&target.url), Some(NOW + 3600));
    }

    #[test]
    fn repeated_denial_and_error_pages_fail_without_looping() {
        let tokens = RefCell::new(VecDeque::from(["new"]));
        let mut target = signed("old", NOW + 3600);
        let mut calls = 0;
        let error = target
            .fetch(
                |_| {
                    calls += 1;
                    Ok(reply(410, "text/html", b"gone".to_vec()))
                },
                resolver(&tokens),
                NOW,
            )
            .err()
            .unwrap();
        assert_eq!(calls, 2);
        assert!(error.to_string().contains("expired"));
        for (kind, body, failure) in [
            (
                "text/html",
                "<h1>Server under maintenance</h1>",
                Failure::Maintenance,
            ),
            (
                "text/html",
                "<div class=\"down_disabled\">busy</div>",
                Failure::Disabled,
            ),
            ("text/html", "<p>captcha</p>", Failure::Html),
            (
                "application/json",
                r#"{"error":"bad token"}"#,
                Failure::Json,
            ),
        ] {
            let tokens = RefCell::new(VecDeque::new());
            let error = signed("t", NOW + 3600)
                .fetch(
                    |_| Ok(reply(200, kind, body.into())),
                    resolver(&tokens),
                    NOW,
                )
                .err()
                .unwrap();
            assert_eq!(error.to_string(), failure.to_string());
        }
        let mut direct = Target {
            page: None,
            gofile: None,
            pixeldrain: None,
            filester: None,
            cyberfile: None,
            xfs: None,
            kvs: None,
            googledrive: None,
            mediafire: None,
            k2s: None,
            turbobit: None,
            rapidgator: None,
            templates: None,
            hosts: None,
            url: Url::parse("https://example.test/a.html").unwrap(),
        };
        let response = direct
            .fetch(
                |_| Ok(reply(200, "text/html", Vec::new())),
                |_| unreachable!(),
                NOW,
            )
            .unwrap();
        assert!(response.status().is_success());
    }

    #[test]
    fn foreign_renewal_is_rejected() {
        let mut target = signed("old", NOW + 3600);
        let error =
            target
                .fetch(
                    |_| Ok(reply(403, "", Vec::new())),
                    |_| {
                        Ok(Url::parse(
                            "https://c7.cdn.cr/storage/y/other.mp4?n=Other.mp4&token=x&ex=9",
                        )
                        .unwrap())
                    },
                    NOW,
                )
                .err()
                .unwrap();
        assert_eq!(error.to_string(), Failure::Mismatch.to_string());
        assert_eq!(token(target.url.as_str()), "old");
    }

    #[test]
    fn renewal_to_maintenance_media_is_rejected() {
        let mut target = signed("old", NOW + 3600);
        let error = target
            .fetch(
                |_| Ok(reply(403, "", Vec::new())),
                |_| Ok(Url::parse("https://c7.cdn.cr/v/maint.mp4?token=x&ex=9").unwrap()),
                NOW,
            )
            .err()
            .unwrap();
        assert_eq!(error.to_string(), Failure::Maintenance.to_string());
    }

    fn resume(
        target: &mut Target,
        data: &[u8],
        deny: usize,
    ) -> std::result::Result<Digest, probe::Error> {
        let dir = tempfile::tempdir().unwrap();
        let tokens = RefCell::new(VecDeque::from(["t2", "t3"]));
        let renew = resolver(&tokens);
        let mut requests = 0;
        let mut fetch = |headers: &HeaderMap| {
            target.fetch(
                |url| {
                    requests += 1;
                    if requests == deny && token(url) == "t1" {
                        return Ok(reply(403, "text/html", b"expired".to_vec()));
                    }
                    Ok(served(data, headers))
                },
                &renew,
                NOW,
            )
        };
        let Probe::Ranges {
            total, validator, ..
        } = probe::probe(&mut fetch).unwrap()
        else {
            panic!("expected ranges");
        };
        assert_eq!(total, data.len() as u64);
        let input = probe::Input {
            dir: dir.path(),
            total,
            validator,
            token: &CancelToken::default(),
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let result = runtime.block_on(probe::resume(input, &mut fetch));
        if result.is_ok() {
            let mut out = Vec::new();
            probe::open(dir.path())
                .unwrap()
                .read_to_end(&mut out)
                .unwrap();
            assert_eq!(out, data);
        }
        result
    }

    #[test]
    fn resolver_to_ranged_transfer_renews_mid_transfer() {
        let data: Vec<u8> = (0..2_500_000u32).map(|i| (i % 251) as u8).collect();
        let mut target = signed("t1", NOW + 3600);
        resume(&mut target, &data, 3).unwrap();
        assert_eq!(token(target.url.as_str()), "t2");
        assert_eq!(target.page, Some(page()));
    }

    #[test]
    fn ranged_transfer_stops_on_mid_transfer_error_page() {
        let data = vec![7u8; 1_500_000];
        let mut target = signed("t1", NOW + 3600);
        let dir = tempfile::tempdir().unwrap();
        let mut requests = 0;
        let mut fetch = |headers: &HeaderMap| {
            target.fetch(
                |_| {
                    requests += 1;
                    if requests == 3 {
                        return Ok(reply(
                            200,
                            "text/html",
                            b"<p>Server under maintenance</p>".to_vec(),
                        ));
                    }
                    Ok(served(&data, headers))
                },
                |_| unreachable!(),
                NOW,
            )
        };
        let Probe::Ranges {
            total, validator, ..
        } = probe::probe(&mut fetch).unwrap()
        else {
            panic!("expected ranges");
        };
        let input = probe::Input {
            dir: dir.path(),
            total,
            validator,
            token: &CancelToken::default(),
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        assert!(runtime.block_on(probe::resume(input, &mut fetch)).is_err());
    }

    fn full_response_outcomes(
        checks: Checks,
        expected_size: Option<u64>,
        length: bool,
    ) -> (bool, bool) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("state");
        std::fs::create_dir_all(&root).unwrap();
        let output = dir.path().join("out.bin");
        let runtime = Runtime {
            limits: Limits::open(&root).unwrap(),
            monitor: Monitor::open(&root).unwrap(),
            connections: 1,
            extract: false,
            defer: false,
            hints: crate::engine::Hints::default(),
            timeouts: Timeouts::default(),
            retry: Policy::default(),
        };
        let job = Job {
            id: JobId(1),
            url: "http://127.0.0.1:9/out.bin".into(),
            output: output.clone(),
            digest: None,
            state: State::Running,
        };
        let token = CancelToken::default();
        let transfer = Transfer {
            runtime: &runtime,
            job: &job,
            dir: &root.join("1"),
            token: &token,
            session: Session::new().unwrap(),
            target: Target {
                url: Url::parse(&job.url).unwrap(),
                page: None,
                gofile: None,
                pixeldrain: None,
                filester: None,
                cyberfile: None,
                xfs: None,
                kvs: None,
                googledrive: None,
                mediafire: None,
                k2s: None,
                turbobit: None,
                rapidgator: None,
                templates: None,
                hosts: None,
            },
            checks,
            expected_size,
            failure: ProviderFailure::default(),
        };
        std::fs::create_dir_all(root.join("1")).unwrap();
        let slot = reserve(&output).unwrap();
        let result = if length {
            transfer.publish(slot, &b"abc"[..], 3, None)
        } else {
            transfer.stream(&slot, &b"abc"[..])
        };
        (result.is_ok(), output.exists())
    }

    #[test]
    fn provider_checksum_and_size_apply_to_full_responses() {
        let wrong = || {
            let mut checks = Checks::default();
            checks.add(Expected::provider_md5("0123456789abcdef0123456789abcdef"));
            checks
        };
        let right = || {
            let mut checks = Checks::default();
            checks.add(Expected::provider_md5("900150983cd24fb0d6963f7d28e17f72"));
            checks
        };
        assert_eq!(full_response_outcomes(wrong(), None, true), (false, false));
        assert_eq!(full_response_outcomes(wrong(), None, false), (false, false));
        assert_eq!(full_response_outcomes(right(), None, true), (true, true));
        assert_eq!(full_response_outcomes(right(), None, false), (true, true));
        assert_eq!(
            full_response_outcomes(Checks::default(), Some(5), false),
            (false, false)
        );
        assert_eq!(
            full_response_outcomes(Checks::default(), Some(3), false),
            (true, true)
        );
    }
}
