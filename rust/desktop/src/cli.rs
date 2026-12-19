use crate::model::{Command, Data, Job, Link};
use crate::settings::Defaults;
use reqwest::Url;
use std::{
    env,
    ffi::OsString,
    fs::{self, File, TryLockError},
    path::{Path, PathBuf},
    process::Stdio,
};
use tokio::{io::AsyncWriteExt, process::Command as Process};

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum Error {
    #[error("Usage: jd-desktop [--state DIR]")]
    Usage,
    #[error(
        "Cannot launch jd-cli. Install it beside jd-desktop or set JD_CLI to its absolute path."
    )]
    Launch,
    #[error("Lost communication with jd-cli. Refresh to check the queue.")]
    Pipe,
    #[error("Unexpected jd-cli output. Check that the two binaries match.")]
    Format,
    #[error("Cannot read the queue. Check the state directory and close other queue writers.")]
    Read,
    #[error("Could not read progress. The last snapshot may be stale.")]
    Snapshot,
    #[error("Some downloads failed or could not start. Check job states and output permissions.")]
    Start,
    #[error(
        "Use a public Bunkr page or GoFile /d/ address without credentials, query or fragment."
    )]
    Page,
    #[error("Enter links or paste up to 1 MiB of text.")]
    Input,
    #[error("Collection failed. Check the input or page availability.")]
    Grab,
    #[error(
        "Could not queue every link. Check filenames, existing destinations and page availability."
    )]
    Promote,
    #[error("Unrecognized Bunkr download page. Check whether the file is still available.")]
    Dynamic,
    #[error("Bunkr could not provide download details. Try again later.")]
    Service,
    #[error("GoFile did not respond successfully. Check your connection and retry.")]
    GoFileRequest,
    #[error("GoFile returned unsupported or oversized file details.")]
    GoFileInvalid,
    #[error("This GoFile share requires account or premium access.")]
    GoFileRestricted,
    #[error("GoFile password missing or incorrect. Set JD_GOFILE_PASSWORD and restart the app.")]
    GoFilePassword,
    #[error("No downloadable files were found in this GoFile folder.")]
    GoFileEmpty,
    #[error("This GoFile file or folder is no longer available.")]
    GoFileMissing,
    #[error("GoFile is limiting requests. Wait before retrying.")]
    GoFileRateLimited,
    #[error("This GoFile folder exceeds the import limits. Try a smaller subfolder.")]
    GoFileLimit,
    #[error("Paste a GoFile /d/ share into LinkGrabber and choose Add links.")]
    GoFilePage,
    #[error("GoFile flagged this file as malicious. JDownloader refuses it by default.")]
    GoFileFlagged,
    #[error("Pixeldrain did not respond successfully. Check your connection and retry.")]
    PixeldrainRequest,
    #[error("Pixeldrain returned unsupported or oversized file details.")]
    PixeldrainInvalid,
    #[error("This Pixeldrain file or list is unavailable or removed.")]
    PixeldrainMissing,
    #[error("This Pixeldrain list or folder is empty.")]
    PixeldrainEmpty,
    #[error("Pixeldrain rate or transfer limit reached. Wait before retrying.")]
    PixeldrainRateLimited,
    #[error("Pixeldrain requires CAPTCHA verification in a browser before downloading.")]
    PixeldrainCaptcha,
    #[error("This Pixeldrain folder exceeds the import limits. Try a smaller subfolder.")]
    PixeldrainLimit,
    #[error(
        "Paste a Pixeldrain /l/, /d/ or album link into LinkGrabber and choose Add links (or Add selected album item from More)."
    )]
    PixeldrainPage,
    #[error("The requested Pixeldrain album item index is out of range.")]
    PixeldrainInvalidIndex,
    #[error("Pixeldrain API is unreachable or blocked on supported domains.")]
    PixeldrainBlocked,
    #[error("Filester did not respond successfully. Check your connection and retry.")]
    FilesterRequest,
    #[error("Filester returned unsupported or oversized page details.")]
    FilesterInvalid,
    #[error("This Filester file or folder was not found.")]
    FilesterMissing,
    #[error(
        "Filester password missing or incorrect. Set JD_FILESTER_PASSWORD and restart the app."
    )]
    FilesterPassword,
    #[error("This Filester folder is empty.")]
    FilesterEmpty,
    #[error("File host did not respond successfully. Check your connection and retry.")]
    CyberfileRequest,
    #[error("File host returned an unexpected page instead of file details or a file.")]
    CyberfileInvalid,
    #[error("This File host file or folder was not found.")]
    CyberfileMissing,
    #[error(
        "This CyberFile link is password-protected. Enter the password when asked; it is kept only for this session."
    )]
    CyberfilePassword,
    #[error("This File host folder is empty.")]
    CyberfileEmpty,
    #[error("File host is limiting downloads. Wait before retrying.")]
    CyberfileRateLimited,
    #[error("This File host file is temporarily unavailable. Retry later.")]
    CyberfileUnavailable,
    #[error("This File host folder exceeds the import limits. Try a smaller subfolder.")]
    CyberfileLimit,
    #[error("Paste a File host folder or shared link into LinkGrabber and choose Add links.")]
    CyberfilePage,
    #[error(
        "This File host item is private or needs an account or premium; it was not downloaded."
    )]
    CyberfilePrivate,
    #[error("File host requires a CAPTCHA in a browser; JDownloader does not solve it.")]
    CyberfileCaptcha,
    #[error("Some File host folders could not be read; the others were collected. Retry later.")]
    CyberfilePartial,
    #[error("The file host did not respond successfully. Check your connection and retry.")]
    FileHostRequest,
    #[error("The file host returned a page or route that is not supported.")]
    FileHostUnsupported,
    #[error("This file host file or folder was not found.")]
    FileHostMissing,
    #[error("This file host item is password-protected; passwords are not supported for it.")]
    FileHostPassword,
    #[error("This file host folder is empty.")]
    FileHostEmpty,
    #[error("The file host is limiting free downloads. The job waits and retries automatically.")]
    FileHostRateLimited,
    #[error("This file host item is temporarily unavailable. Retry later.")]
    FileHostUnavailable,
    #[error("This file host folder exceeds the import limits. Try a smaller subfolder.")]
    FileHostLimit,
    #[error("Paste the file host folder into LinkGrabber and choose Add links.")]
    FileHostPage,
    #[error("This file host item needs an account or premium; it was not downloaded.")]
    FileHostAccount,
    #[error("The file host requires a CAPTCHA in a browser; JDownloader does not solve it.")]
    FileHostCaptcha,
    #[error("Some file host folders could not be read; the others were collected. Retry later.")]
    FileHostPartial,
    #[error("The file host refuses this download.")]
    FileHostRefused,
    #[error("RapidGator did not respond successfully. Check your connection and retry.")]
    RapidgatorRequest,
    #[error("RapidGator link is invalid or unsupported.")]
    RapidgatorInvalid,
    #[error("This RapidGator file was removed or not found.")]
    RapidgatorMissing,
    #[error("This RapidGator file is password-protected.")]
    RapidgatorPassword,
    #[error("RapidGator requires a CAPTCHA in a browser; JDownloader does not solve it.")]
    RapidgatorCaptcha,
    #[error("This RapidGator file requires a premium account or publisher subscription.")]
    RapidgatorAccount,
    #[error("RapidGator rate or quota limit reached. Wait before retrying.")]
    RapidgatorRateLimited,
    #[error("This RapidGator file is temporarily unavailable. Retry later.")]
    RapidgatorUnavailable,
    #[error("RapidGator returned a web page instead of a downloadable file.")]
    RapidgatorPage,
    #[error("Filester is limiting requests. Wait before retrying.")]
    FilesterRateLimited,
    #[error("Filester file download is temporarily unavailable. Retry later.")]
    FilesterUnavailable,
    #[error("This Filester folder exceeds the import limits. Try a smaller subfolder.")]
    FilesterLimit,
    #[error("Paste a Filester /f/ folder into LinkGrabber and choose Add links.")]
    FilesterPage,
    #[error(
        "No supported direct file link found on the Bunkr page. Try a direct file URL instead."
    )]
    NoMedia,
    #[error("No supported file pages found in this Bunkr album.")]
    NoFiles,
    #[error(
        "Another job already uses this filename. Check Downloads or choose a different output name."
    )]
    Reserved,
    #[error("The destination already exists. Choose a different output name or folder.")]
    Exists,
    #[error("Select the link and enter a valid output filename before queueing.")]
    Filename,
    #[error("Queue busy. Wait for the active batch to finish and try again.")]
    Busy,
    #[error("Bunkr reports this page is missing or removed.")]
    Missing,
    #[error("Bunkr returned an HTTP error. Check the page in your browser before retrying.")]
    Http,
    #[error("Could not reach the Bunkr page. Check connectivity and redirects.")]
    Request,
    #[error("Check the default download directory in Settings before queueing.")]
    Directory,
    #[error("Could not clear the inbox. Check the CLI version and queue lock.")]
    Clear,
    #[error("Job control failed. Refresh and check the job state.")]
    Control,
    #[error("JDownloader is already open with this state directory. Use that window.")]
    Instance,
    #[error("Cannot create or access the state directory. Check its path and permissions.")]
    State,
    #[error("Cannot find the user profile folder. Pass --state DIR explicitly.")]
    Home,
}

impl Error {
    fn diagnostic(self, code: Option<i32>) -> Self {
        if !matches!(self, Self::Grab | Self::Promote | Self::Control) {
            return self;
        }
        match code {
            Some(20) => Self::Dynamic,
            Some(21) => Self::NoMedia,
            Some(22) => Self::NoFiles,
            Some(23) => Self::Reserved,
            Some(24) => Self::Exists,
            Some(25) => Self::Filename,
            Some(26) => Self::Busy,
            Some(27) => Self::Missing,
            Some(28) => Self::Http,
            Some(29) => Self::Request,
            Some(30) => Self::Service,
            Some(31) => Self::GoFileRequest,
            Some(32) => Self::GoFileInvalid,
            Some(33) => Self::GoFileRestricted,
            Some(34) => Self::GoFilePassword,
            Some(35) => Self::GoFileEmpty,
            Some(36) => Self::GoFileMissing,
            Some(37) => Self::GoFileRateLimited,
            Some(38) => Self::GoFileLimit,
            Some(39) => Self::GoFilePage,
            Some(40) => Self::GoFileFlagged,
            Some(41) => Self::PixeldrainRequest,
            Some(42) => Self::PixeldrainInvalid,
            Some(43) => Self::PixeldrainMissing,
            Some(44) => Self::PixeldrainEmpty,
            Some(45) => Self::PixeldrainRateLimited,
            Some(46) => Self::PixeldrainCaptcha,
            Some(47) => Self::PixeldrainLimit,
            Some(48) => Self::PixeldrainPage,
            Some(49) => Self::PixeldrainInvalidIndex,
            Some(50) => Self::PixeldrainBlocked,
            Some(51) => Self::FilesterRequest,
            Some(52) => Self::FilesterInvalid,
            Some(53) => Self::FilesterMissing,
            Some(54) => Self::FilesterPassword,
            Some(55) => Self::FilesterEmpty,
            Some(56) => Self::FilesterRateLimited,
            Some(57) => Self::FilesterUnavailable,
            Some(58) => Self::FilesterLimit,
            Some(59) => Self::FilesterPage,
            Some(60) => Self::CyberfileRequest,
            Some(61) => Self::CyberfileInvalid,
            Some(62) => Self::CyberfileMissing,
            Some(63) => Self::CyberfilePassword,
            Some(64) => Self::CyberfileEmpty,
            Some(65) => Self::CyberfileRateLimited,
            Some(66) => Self::CyberfileUnavailable,
            Some(67) => Self::CyberfileLimit,
            Some(68) => Self::CyberfilePage,
            Some(69) => Self::CyberfilePrivate,
            Some(70) => Self::CyberfileCaptcha,
            Some(71) => Self::CyberfilePartial,
            Some(72) => Self::FileHostRequest,
            Some(73) => Self::FileHostUnsupported,
            Some(74) => Self::FileHostMissing,
            Some(75) => Self::FileHostPassword,
            Some(76) => Self::FileHostEmpty,
            Some(77) => Self::FileHostRateLimited,
            Some(78) => Self::FileHostUnavailable,
            Some(79) => Self::FileHostLimit,
            Some(80) => Self::FileHostPage,
            Some(81) => Self::FileHostAccount,
            Some(82) => Self::FileHostCaptcha,
            Some(83) => Self::FileHostPartial,
            Some(84) => Self::FileHostRefused,
            Some(85) => Self::RapidgatorRequest,
            Some(86) => Self::RapidgatorInvalid,
            Some(87) => Self::RapidgatorMissing,
            Some(88) => Self::RapidgatorPassword,
            Some(89) => Self::RapidgatorCaptcha,
            Some(90) => Self::RapidgatorAccount,
            Some(91) => Self::RapidgatorRateLimited,
            Some(92) => Self::RapidgatorUnavailable,
            Some(93) => Self::RapidgatorPage,
            _ => self,
        }
    }
}

#[derive(Clone)]
pub struct Cli {
    path: PathBuf,
    pub state: PathBuf,
    pub defaults: Defaults,
    cwd: PathBuf,
    pub secrets: crate::cyberfile::Book,
}

impl Cli {
    #[cfg(test)]
    pub fn with_program(path: PathBuf, state: PathBuf) -> Self {
        let cwd = state.clone();
        Self {
            path,
            state,
            defaults: Defaults::default(),
            cwd,
            secrets: crate::cyberfile::Book::default(),
        }
    }

    #[cfg(test)]
    pub(crate) fn for_test(root: &std::path::Path) -> Self {
        let path = PathBuf::from(env::var_os("JD_DESKTOP_TEST_CLI").unwrap_or_default());
        Self {
            path: path.canonicalize().unwrap_or(path),
            ..Self::isolated(root)
        }
    }

    #[cfg(test)]
    pub fn isolated(root: &std::path::Path) -> Self {
        Self {
            path: root.join("unused"),
            cwd: root.into(),
            defaults: Defaults::default(),
            state: root.join("private state"),
            secrets: crate::cyberfile::Book::default(),
        }
    }

    #[cfg(test)]
    pub fn built(root: &std::path::Path) -> Option<Self> {
        Some(Self {
            path: PathBuf::from(env::var_os("JD_DESKTOP_TEST_CLI")?),
            ..Self::isolated(root)
        })
    }

    pub fn new() -> Result<Self, Error> {
        let (state, cwd) = if let Some(state) = state_dir(env::args_os().skip(1))? {
            (state, env::current_dir().map_err(|_| Error::Launch)?)
        } else {
            let (state, downloads) = locations(|name: &str| env::var_os(name))?;
            fs::create_dir_all(&downloads).map_err(|_| Error::State)?;
            (state, downloads)
        };
        let exe = env::current_exe().map_err(|_| Error::Launch)?;
        let path = crate::launch::resolve_cli(&exe, env::var_os("JD_CLI"))?;
        Ok(Self {
            path,
            state: std::path::absolute(state).map_err(|_| Error::Usage)?,
            defaults: Defaults::default(),
            cwd,
            secrets: crate::cyberfile::Book::default(),
        })
    }

    pub fn claim(&self) -> Result<File, Error> {
        claim(&self.state)
    }

    fn process(&self, args: &[&str], pipe: bool) -> Process {
        let mut child = Process::new(&self.path);
        child
            .current_dir(&self.cwd)
            .env("JD_DESKTOP_ERRORS", "1")
            .arg("--state")
            .arg(&self.state)
            .args(args)
            .stdin(if pipe { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        child.creation_flags(0x0800_0000);
        child
    }

    pub(crate) async fn call(
        &self,
        args: &[&str],
        input: Option<&str>,
        failure: Error,
    ) -> Result<String, Error> {
        self.call_with(args, input, failure, false).await
    }

    pub(crate) async fn call_killable(
        &self,
        args: &[&str],
        input: Option<&str>,
        failure: Error,
    ) -> Result<String, Error> {
        self.call_with(args, input, failure, true).await
    }

    async fn call_with(
        &self,
        args: &[&str],
        input: Option<&str>,
        failure: Error,
        killable: bool,
    ) -> Result<String, Error> {
        let preamble = self.secrets.preamble(args);
        let mut full: Vec<&str> = Vec::with_capacity(args.len() + 1);
        if preamble.is_some() {
            full.push(crate::cyberfile::FLAG);
        }
        full.extend_from_slice(args);
        let joined = preamble.map(|p| p + input.unwrap_or_default());
        let input = joined.as_deref().or(input);
        let mut child = self
            .process(&full, input.is_some())
            .kill_on_drop(killable)
            .spawn()
            .map_err(|_| Error::Launch)?;
        if let Some(input) = input {
            let mut stdin = child.stdin.take().ok_or(Error::Pipe)?;
            stdin
                .write_all(input.as_bytes())
                .await
                .map_err(|_| Error::Pipe)?;
        }
        let output = child.wait_with_output().await.map_err(|_| Error::Pipe)?;
        let stdout = String::from_utf8(output.stdout).map_err(|_| Error::Format)?;
        if !(output.status.success()
            || output.status.code() != Some(63)
                && args == ["grab", "-", "--expand", "--json"]
                && crate::inbox::adding::Summary::parse(&stdout)
                    .is_ok_and(|s| !s.failures.is_empty()))
        {
            return Err(failure.diagnostic(output.status.code()));
        }
        if joined.is_some() {
            self.secrets.absorb(&stdout);
        }
        Ok(stdout)
    }

    async fn spawn_worker(&self, args: &[&str]) -> Result<tokio::process::Child, Error> {
        let preamble = self.secrets.preamble(args);
        let mut full: Vec<&str> = Vec::with_capacity(args.len() + 1);
        if preamble.is_some() {
            full.push(crate::cyberfile::FLAG);
        }
        full.extend_from_slice(args);
        let mut child = self
            .process(&full, preamble.is_some())
            .stdout(Stdio::null())
            .spawn()
            .map_err(|_| Error::Launch)?;
        if let Some(preamble) = preamble {
            let mut stdin = child.stdin.take().ok_or(Error::Pipe)?;
            stdin
                .write_all(preamble.as_bytes())
                .await
                .map_err(|_| Error::Pipe)?;
        }
        Ok(child)
    }

    pub(crate) async fn check(&self, id: u64) -> Result<String, Error> {
        let id = id.to_string();
        for _ in 0..40 {
            let output = self
                .process(&["check", &id], false)
                .kill_on_drop(true)
                .output()
                .await
                .map_err(|_| Error::Launch)?;
            match output.status.code() {
                Some(0) => return String::from_utf8(output.stdout).map_err(|_| Error::Format),
                Some(26) => tokio::time::sleep(std::time::Duration::from_millis(25)).await,
                code => return Err(Error::Control.diagnostic(code)),
            }
        }
        Err(Error::Busy)
    }

    pub async fn history(&self) -> Result<Vec<Job>, Error> {
        self.call(&["history"], None, Error::Read)
            .await?
            .lines()
            .map(|line| Job::parse(line, false))
            .collect()
    }

    pub async fn worker(&self, verb: &str) -> Result<crate::activity::Worker, Error> {
        use crate::activity::Worker;
        if verb != "daemon" {
            return Worker::parse(&self.call(&[verb], None, Error::Control).await?);
        }
        let mut child = self.spawn_worker(&["daemon"]).await?;
        for _ in 0..40 {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            if child.try_wait().map_err(|_| Error::Pipe)?.is_some() {
                return Err(Error::Control);
            }
            if self
                .call(&["daemon-status"], None, Error::Control)
                .await?
                .trim()
                == "running"
            {
                tokio::spawn(async move {
                    let _ = child.wait().await;
                });
                return Ok(Worker::Running);
            }
        }
        Err(Error::Control)
    }

    pub async fn attach(&self) -> Result<(crate::activity::Worker, Vec<Job>), Error> {
        let polled = self.poll().await?;
        if polled.0 != crate::activity::Worker::Stopped {
            return Ok(polled);
        }
        let mut child = self.spawn_worker(&["daemon", "--auto"]).await?;
        for _ in 0..40 {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            if let Some(status) = child.try_wait().map_err(|_| Error::Pipe)? {
                return if status.success() {
                    self.poll().await
                } else {
                    Err(Error::Control)
                };
            }
            let status = self.call(&["daemon-status"], None, Error::Control).await?;
            if status.trim() == "running" {
                break;
            }
        }
        tokio::spawn(async move {
            let _ = child.wait().await;
        });
        self.poll().await
    }

    pub async fn poll(&self) -> Result<(crate::activity::Worker, Vec<Job>), Error> {
        let worker = crate::activity::Worker::parse(
            &self.call(&["daemon-status"], None, Error::Control).await?,
        )?;
        Ok((worker, self.status().await?))
    }

    pub async fn refresh(&self) -> Result<Data, Error> {
        let mut data = Data::default();
        for line in self.call(&["list"], None, Error::Read).await?.lines() {
            let job = Job::parse(line, false)?;
            data.jobs.insert(job.id, job);
        }
        let listing = match self.call(&["links", "--json"], None, Error::Read).await {
            Ok(raw) => raw,
            Err(_) => self.call(&["links"], None, Error::Read).await?,
        };
        crate::inbox::meta::load(&listing, &mut data)?;
        for line in self.call(&["filtered"], None, Error::Read).await?.lines() {
            let (id, rest) = line.split_once(' ').ok_or(Error::Format)?;
            let (url, rule) = rest.split_once(' ').unwrap_or((rest, ""));
            let link = Link::parse(&format!("{id} {url}"))?;
            data.filtered.push((link, rule.to_owned()));
        }
        for line in self.call(&["packages"], None, Error::Read).await?.lines() {
            let (priority, label) = line.split_once(' ').ok_or(Error::Format)?;
            data.packages.push((
                priority.parse().map_err(|_| Error::Format)?,
                crate::model::label(label),
            ));
        }
        if let Ok(raw) = self
            .call(&["pkg", "tree", "--json"], None, Error::Read)
            .await
            && !raw.trim().is_empty()
            && let Ok(tree) = serde_json::from_str::<crate::pkg_ui::PackageTreeDto>(&raw)
        {
            data.package_tree = tree.packages;
        }
        Ok(data)
    }

    pub async fn limit(&self) -> Result<(), Error> {
        let args = self.defaults.limit_args();
        let args: Vec<_> = args.iter().map(String::as_str).collect();
        self.call(&args, None, Error::Control).await?;
        Ok(())
    }

    pub async fn tools_doctor(&self) -> Result<String, Error> {
        self.call(&["tools", "doctor", "--json"], None, Error::Read)
            .await
    }

    pub async fn media_list(&self) -> Result<String, Error> {
        self.call(&["media", "list", "--json"], None, Error::Read)
            .await
    }

    pub async fn filtered(&self, args: &[String]) -> Result<String, Error> {
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        self.call(&refs, None, Error::Control).await
    }

    pub fn binary(&self) -> PathBuf {
        self.path.clone()
    }

    pub async fn insights(&self, args: &[String]) -> Result<String, Error> {
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        self.call(&refs, None, Error::Control).await
    }

    pub async fn rules(&self, args: &[String]) -> Result<String, Error> {
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        self.call(&refs, None, Error::Control).await
    }

    pub async fn pkg_command(&self, args: &[String]) -> Result<String, Error> {
        let mut refs = Vec::with_capacity(args.len() + 1);
        refs.push("pkg");
        refs.extend(args.iter().map(String::as_str));
        self.call(&refs, None, Error::Control).await
    }

    pub async fn run_raw(&self, args: &[String]) -> Result<String, String> {
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let output = self
            .process(&refs, false)
            .output()
            .await
            .map_err(|_| Error::Launch.to_string())?;
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr)
                .chars()
                .filter(|c| !c.is_control() || *c == ' ')
                .take(240)
                .collect::<String>();
            let trimmed = err.trim().to_owned();
            return Err(if trimmed.is_empty() {
                Error::Control.to_string()
            } else {
                trimmed
            });
        }
        String::from_utf8(output.stdout).map_err(|_| Error::Format.to_string())
    }

    pub async fn queue_command(&self, args: &[String]) -> Result<String, Error> {
        let mut owned = Vec::with_capacity(args.len() + 1);
        owned.push("queue".to_owned());
        owned.extend(args.iter().cloned());
        let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
        self.call(&refs, None, Error::Control).await
    }

    pub async fn status(&self) -> Result<Vec<Job>, Error> {
        self.call(&["status"], None, Error::Snapshot)
            .await?
            .lines()
            .map(|line| Job::parse(line, true))
            .collect()
    }

    pub(crate) async fn promote(&self, args: &[&str]) -> Result<String, Error> {
        let mut cli = self.clone();
        if let Some(directory) = self.defaults.destination(&self.state)? {
            cli.cwd = directory;
        }
        cli.call(args, None, Error::Promote).await
    }

    pub(crate) fn base_folder(&self) -> String {
        let directory = self.defaults.directory();
        if directory.is_empty() {
            self.cwd.display().to_string()
        } else {
            directory.to_owned()
        }
    }

    pub async fn run(&self, command: Command, input: String) -> Result<(), Error> {
        match command {
            Command::Grab => self.call(&["grab", "-"], Some(&input), Error::Grab).await?,
            Command::Fetch => match page(&input) {
                Ok(url) => {
                    self.call(&["grab", url.as_str()], None, Error::Grab)
                        .await?
                }
                Err(_) => {
                    self.call(&["grab", "-", "--expand"], Some(&input), Error::Grab)
                        .await?
                }
            },
            Command::FetchSelected => {
                self.call(
                    &["grab", "-", "--expand", "--selected"],
                    Some(&input),
                    Error::Grab,
                )
                .await?
            }
            Command::Promote(id) => self.promote(&["add-link", &id.to_string()]).await?,
            Command::PromoteAll => self.promote(&["add-links", "all"]).await?,
            Command::Clear => {
                self.call(&["remove-links", "all"], None, Error::Clear)
                    .await?
            }
            Command::Start => {
                let start = self.defaults.start_args();
                let args: Vec<_> = start.iter().map(String::as_str).collect();
                self.call(&args, None, Error::Start).await?
            }
            Command::Control(id, action) => {
                self.call(&[action.verb(), &id.to_string()], None, Error::Control)
                    .await?
            }
        };
        Ok(())
    }
}

fn state_dir(mut args: impl Iterator<Item = OsString>) -> Result<Option<PathBuf>, Error> {
    match (args.next(), args.next(), args.next()) {
        (None, None, None) => Ok(None),
        (Some(flag), Some(dir), None) if flag == "--state" && !dir.is_empty() => {
            Ok(Some(dir.into()))
        }
        _ => Err(Error::Usage),
    }
}

const APP: &str = "jdownloader-rs";

fn absolute(value: Option<OsString>) -> Option<PathBuf> {
    value.map(PathBuf::from).filter(|path| path.is_absolute())
}

pub(crate) fn locations(
    var: impl Fn(&str) -> Option<OsString>,
) -> Result<(PathBuf, PathBuf), Error> {
    #[cfg(windows)]
    let (data, home) = (
        absolute(var("LOCALAPPDATA")).or_else(|| absolute(var("APPDATA"))),
        absolute(var("USERPROFILE")).ok_or(Error::Home)?,
    );
    #[cfg(target_os = "macos")]
    let (data, home) = {
        let home = absolute(var("HOME")).ok_or(Error::Home)?;
        (Some(home.join("Library/Application Support")), home)
    };
    #[cfg(not(any(windows, target_os = "macos")))]
    let (data, home) = {
        let home = absolute(var("HOME")).ok_or(Error::Home)?;
        (
            absolute(var("XDG_DATA_HOME")).or_else(|| Some(home.join(".local/share"))),
            home,
        )
    };
    #[cfg(not(any(windows, target_os = "macos")))]
    let downloads = absolute(var("XDG_DOWNLOAD_DIR")).unwrap_or_else(|| home.join("Downloads"));
    #[cfg(any(windows, target_os = "macos"))]
    let downloads = home.join("Downloads");
    Ok((data.ok_or(Error::Home)?.join(APP), downloads))
}

fn claim(state: &Path) -> Result<File, Error> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder
        .recursive(true)
        .create(state)
        .map_err(|_| Error::State)?;
    if !state.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return Err(Error::State);
    }
    let path = state.join("desktop.lock");
    if path.symlink_metadata().is_ok_and(|m| !m.is_file()) {
        return Err(Error::State);
    }
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .map_err(|_| Error::State)?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(Error::Instance),
        Err(TryLockError::Error(_)) => Err(Error::State),
    }
}

fn page(input: &str) -> Result<Url, Error> {
    let raw = input.trim();
    let url = Url::parse(raw).map_err(|_| Error::Page)?;
    let supported = match url.host_str() {
        Some("bunkr.cr") => url.path().starts_with("/a/") || url.path().starts_with("/f/"),
        Some("gofile.io") => url.path().strip_prefix("/d/").is_some_and(|s| {
            let code = s.strip_suffix('/').unwrap_or(s);
            (1..=128).contains(&code.len())
                && code
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        }),
        Some(host)
            if matches!(
                host.strip_prefix("www.").unwrap_or(host),
                "pixeldrain.com"
                    | "pixeldrain.net"
                    | "pixeldra.in"
                    | "pixeldrain.nl"
                    | "pixeldrain.biz"
                    | "pixeldrain.tech"
                    | "pixeldrain.dev"
            ) =>
        {
            url.path().starts_with("/u/")
                || url.path().starts_with("/l/")
                || url.path().starts_with("/d/")
                || url.path().starts_with("/api/file/")
                || url.path().starts_with("/api/filesystem/")
        }
        Some(host)
            if matches!(
                host.strip_prefix("www.").unwrap_or(host),
                "filester.me" | "filester.si" | "filester.sh" | "filester.gg"
            ) =>
        {
            url.path().starts_with("/d/") || url.path().starts_with("/f/")
        }
        _ => false,
    };
    if raw.chars().any(char::is_whitespace)
        || url.scheme() != "https"
        || !supported
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(Error::Page);
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Action;
    use crate::settings::Msg;

    #[test]
    fn page_failures_are_distinct_from_local_problems() {
        for action in [Error::Grab, Error::Promote, Error::Control] {
            assert_eq!(action.diagnostic(Some(20)), Error::Dynamic);
            assert_eq!(action.diagnostic(Some(21)), Error::NoMedia);
            assert_eq!(action.diagnostic(Some(29)), Error::Request);
            assert_eq!(action.diagnostic(Some(31)), Error::GoFileRequest);
            assert_eq!(action.diagnostic(Some(32)), Error::GoFileInvalid);
            assert_eq!(action.diagnostic(Some(33)), Error::GoFileRestricted);
            assert_eq!(action.diagnostic(Some(34)), Error::GoFilePassword);
            assert_eq!(action.diagnostic(Some(35)), Error::GoFileEmpty);
            assert_eq!(action.diagnostic(Some(36)), Error::GoFileMissing);
            assert_eq!(action.diagnostic(Some(37)), Error::GoFileRateLimited);
            assert_eq!(action.diagnostic(Some(38)), Error::GoFileLimit);
            assert_eq!(action.diagnostic(Some(39)), Error::GoFilePage);
            assert_eq!(action.diagnostic(Some(40)), Error::GoFileFlagged);
            assert_eq!(action.diagnostic(Some(41)), Error::PixeldrainRequest);
            assert_eq!(action.diagnostic(Some(42)), Error::PixeldrainInvalid);
            assert_eq!(action.diagnostic(Some(43)), Error::PixeldrainMissing);
            assert_eq!(action.diagnostic(Some(44)), Error::PixeldrainEmpty);
            assert_eq!(action.diagnostic(Some(45)), Error::PixeldrainRateLimited);
            assert_eq!(action.diagnostic(Some(46)), Error::PixeldrainCaptcha);
            assert_eq!(action.diagnostic(Some(47)), Error::PixeldrainLimit);
            assert_eq!(action.diagnostic(Some(48)), Error::PixeldrainPage);
            assert_eq!(action.diagnostic(Some(49)), Error::PixeldrainInvalidIndex);
            assert_eq!(action.diagnostic(Some(50)), Error::PixeldrainBlocked);
            assert_eq!(action.diagnostic(Some(51)), Error::FilesterRequest);
            assert_eq!(action.diagnostic(Some(52)), Error::FilesterInvalid);
            assert_eq!(action.diagnostic(Some(53)), Error::FilesterMissing);
            assert_eq!(action.diagnostic(Some(54)), Error::FilesterPassword);
            assert_eq!(action.diagnostic(Some(63)), Error::CyberfilePassword);
            assert_eq!(action.diagnostic(Some(70)), Error::CyberfileCaptcha);
            assert_eq!(action.diagnostic(Some(71)), Error::CyberfilePartial);
            assert_eq!(action.diagnostic(Some(75)), Error::FileHostPassword);
            assert_eq!(action.diagnostic(Some(81)), Error::FileHostAccount);
            assert_eq!(action.diagnostic(Some(82)), Error::FileHostCaptcha);
            assert_eq!(action.diagnostic(Some(83)), Error::FileHostPartial);
            assert_eq!(action.diagnostic(Some(85)), Error::RapidgatorRequest);
            assert_eq!(action.diagnostic(Some(86)), Error::RapidgatorInvalid);
            assert_eq!(action.diagnostic(Some(87)), Error::RapidgatorMissing);
            assert_eq!(action.diagnostic(Some(88)), Error::RapidgatorPassword);
            assert_eq!(action.diagnostic(Some(89)), Error::RapidgatorCaptcha);
            assert_eq!(action.diagnostic(Some(90)), Error::RapidgatorAccount);
            assert_eq!(action.diagnostic(Some(91)), Error::RapidgatorRateLimited);
            assert_eq!(action.diagnostic(Some(92)), Error::RapidgatorUnavailable);
            assert_eq!(action.diagnostic(Some(93)), Error::RapidgatorPage);
            assert_eq!(action.diagnostic(Some(55)), Error::FilesterEmpty);
            assert_eq!(action.diagnostic(Some(56)), Error::FilesterRateLimited);
            assert_eq!(action.diagnostic(Some(57)), Error::FilesterUnavailable);
            assert_eq!(action.diagnostic(Some(58)), Error::FilesterLimit);
            assert_eq!(action.diagnostic(Some(59)), Error::FilesterPage);
            assert_eq!(action.diagnostic(Some(1)), action);
            assert_eq!(action.diagnostic(None), action);
        }
    }

    #[test]
    fn only_state_is_accepted() {
        let parse = |args: &[&str]| state_dir(args.iter().map(OsString::from));
        assert_eq!(parse(&[]).unwrap(), None);
        assert_eq!(
            parse(&["--state", "queue dir"]).unwrap(),
            Some(PathBuf::from("queue dir"))
        );
        for invalid in [
            &["--state"][..],
            &["--state", ""],
            &["--state", "q", "start"],
            &["start"],
        ] {
            assert_eq!(parse(invalid), Err(Error::Usage));
        }
    }

    #[test]
    #[cfg(not(any(windows, target_os = "macos")))]
    fn default_locations_follow_platform_conventions() {
        let env = |pairs: &'static [(&str, &str)]| {
            move |name: &str| {
                pairs
                    .iter()
                    .find(|(key, _)| *key == name)
                    .map(|(_, value)| OsString::from(value))
            }
        };
        assert_eq!(
            locations(env(&[("HOME", "/home/u")])).unwrap(),
            (
                PathBuf::from("/home/u/.local/share/jdownloader-rs"),
                PathBuf::from("/home/u/Downloads")
            )
        );
        assert_eq!(
            locations(env(&[
                ("HOME", "/home/u"),
                ("XDG_DATA_HOME", "/data"),
                ("XDG_DOWNLOAD_DIR", "/media/dl")
            ]))
            .unwrap(),
            (
                PathBuf::from("/data/jdownloader-rs"),
                PathBuf::from("/media/dl")
            )
        );
        assert_eq!(
            locations(env(&[
                ("HOME", "/home/u"),
                ("XDG_DATA_HOME", "rel"),
                ("XDG_DOWNLOAD_DIR", "rel")
            ]))
            .unwrap()
            .1,
            PathBuf::from("/home/u/Downloads")
        );
        for missing in [&[][..], &[("HOME", "relative")]] {
            assert_eq!(locations(env(missing)), Err(Error::Home));
        }
    }

    #[test]
    fn one_instance_per_state_directory() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("nested").join("state");
        let first = claim(&state).unwrap();
        assert_eq!(claim(&state).err(), Some(Error::Instance));
        assert!(claim(&dir.path().join("other")).is_ok());
        drop(first);
        assert!(claim(&state).is_ok());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&state).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
        }
        let file = dir.path().join("file");
        fs::write(&file, b"").unwrap();
        assert_eq!(claim(&file).err(), Some(Error::State));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&state, dir.path().join("link")).unwrap();
            assert_eq!(claim(&dir.path().join("link")).err(), Some(Error::State));
            fs::remove_file(state.join("desktop.lock")).unwrap();
            fs::create_dir(state.join("desktop.lock")).unwrap();
            assert_eq!(claim(&state).err(), Some(Error::State));
        }
    }

    #[test]
    fn remote_grab_rejects_local_files_and_sensitive_urls() {
        assert!(page("https://gofile.io/d/Example").is_ok());
        assert!(page("https://gofile.io/d/Example?token=secret").is_err());
        assert!(page("https://gofile.io.evil.test/d/Example").is_err());
        assert!(page("https://bunkr.cr/a/test").is_ok());
        assert!(page("https://bunkr.cr/f/test").is_ok());
        assert!(page("https://pixeldrain.com/u/Abc12345").is_ok());
        assert!(page("https://pixeldrain.net/l/List1234").is_ok());
        assert!(page("https://pixeldrain.com/d/Dir12345").is_ok());
        assert!(page("https://filester.me/d/Abc1234").is_ok());
        assert!(page("https://filester.gg/f/0123456789abcdef").is_ok());
        for raw in [
            "file.html",
            "https://example.test/a/test",
            "https://bunkr.cr/f/test?k=secret",
            "https://secret@bunkr.cr/f/test",
            "https://bunkr.cr/a/test#secret",
        ] {
            assert_eq!(page(raw), Err(Error::Page));
        }
    }

    #[test]
    #[ignore = "requires JD_DESKTOP_TEST_CLI pointing at a built jd-cli"]
    fn synthetic_clipboard_text_is_collected_filtered_and_armed() {
        use crate::inbox::{Msg as InboxMsg, clipboard::ClipboardMsg};
        let dir = tempfile::tempdir().unwrap();
        let cli = Cli {
            path: PathBuf::from(env::var_os("JD_DESKTOP_TEST_CLI").unwrap())
                .canonicalize()
                .unwrap(),
            ..Cli::isolated(dir.path())
        };
        std::fs::create_dir_all(&cli.state).unwrap();
        std::fs::write(
            cli.state.join("collection-rules.json"),
            r#"{"schema_version":1,"rules":[{"id":"d","name":"No thumbs","kind":"deny_filter","enabled":true,"op":"wildcard","pattern":"*thumb*","package_name":"","folder":"","rename":"","priority":0}]}"#,
        )
        .unwrap();
        let (mut app, _) = crate::App::boot(cli.clone());
        app.model.work = crate::model::Work::Idle;
        let _ = app.update_inbox(InboxMsg::Clipboard(ClipboardMsg::ToggleEnabled(true)));
        let _ = app.update_inbox(InboxMsg::Clipboard(ClipboardMsg::ToggleAutoConfirm(true)));
        let _ = app.update_inbox(InboxMsg::ClipboardText(Some(
            "https://example.test/old.bin".into(),
        )));
        let text = "see https://example.test/a.bin and https://example.test/thumb_1.jpg";
        assert!(
            app.inbox
                .clipboard
                .accept(text, crate::inbox::clipboard::now_epoch_ms())
        );
        let data = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                cli.run(Command::Grab, text.into()).await.unwrap();
                cli.refresh().await
            });
        let _ = app.update_inbox(InboxMsg::ClipboardCollected(data, Vec::new()));
        assert_eq!(app.model.data.links.len(), 1);
        assert_eq!(app.model.data.links[0].name, "example.test/a.bin");
        assert_eq!(app.model.data.filtered.len(), 1);
        assert!(app.inbox.clipboard.counting());
    }

    #[test]
    #[ignore = "requires JD_DESKTOP_TEST_CLI pointing at a built jd-cli"]
    fn automation_editor_saves_toggles_and_lists_rules_via_cli() {
        use crate::automation::{
            ActionKind, AutomationEditorState, AutomationMessage as M, parse_rules,
        };
        let dir = tempfile::tempdir().unwrap();
        let cli = Cli {
            path: PathBuf::from(env::var_os("JD_DESKTOP_TEST_CLI").unwrap())
                .canonicalize()
                .unwrap(),
            ..Cli::isolated(dir.path())
        };
        let mut editor = AutomationEditorState::default();
        for message in [
            M::IdChanged("pause-1".into()),
            M::NameChanged("Pause on failure".into()),
            M::TriggerSelected(crate::automation::TriggerChoice::TransferFailed),
            M::ActionKindSelected(ActionKind::PauseQueue),
            M::ActionParam("check network".into()),
            M::EnabledToggled(true),
        ] {
            editor.update(message);
        }
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let save = editor.cli_args(&M::SaveDraft).unwrap();
            cli.rules(&save).await.unwrap();
            let rows = parse_rules(&cli.rules(&["rules".into(), "list".into()]).await.unwrap());
            assert_eq!(rows.len(), 1);
            assert!(rows[0].enabled);
            assert_eq!(rows[0].name, "Pause on failure");
            let toggle = editor
                .cli_args(&M::ToggleRule {
                    id: "pause-1".into(),
                    enabled: false,
                })
                .unwrap();
            cli.rules(&toggle).await.unwrap();
            let rows = parse_rules(&cli.rules(&["rules".into(), "list".into()]).await.unwrap());
            assert!(!rows[0].enabled);
        });
    }

    #[test]
    #[ignore = "requires JD_DESKTOP_TEST_CLI pointing at a built jd-cli"]
    fn rule_editor_filters_reach_the_cli_and_restore() {
        use crate::inbox::rules::{MatchOp, RuleKind, RulesState, UiRule};
        let dir = tempfile::tempdir().unwrap();
        let cli = Cli {
            path: PathBuf::from(env::var_os("JD_DESKTOP_TEST_CLI").unwrap())
                .canonicalize()
                .unwrap(),
            ..Cli::isolated(dir.path())
        };
        let mut rules = RulesState::default();
        rules.rules.push(UiRule {
            id: "deny-1".into(),
            name: "No samples".into(),
            kind: RuleKind::DenyFilter,
            enabled: true,
            op: MatchOp::Contains,
            pattern: "sample".into(),
            package_name: String::new(),
            folder: String::new(),
            rename: String::new(),
            priority: 0,
        });
        std::fs::create_dir_all(&cli.state).unwrap();
        rules.save(&cli.state).unwrap();
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                cli.run(
                    Command::Grab,
                    "https://example.test/a.bin\nhttps://example.test/sample.bin".into(),
                )
                .await
                .unwrap();
                let data = cli.refresh().await.unwrap();
                assert_eq!(data.links.len(), 1);
                assert_eq!(data.filtered.len(), 1);
                assert_eq!(data.filtered[0].0.name, "example.test/sample.bin");
                assert_eq!(data.filtered[0].1, "No samples");
                let mut state = crate::inbox::filtered::FilteredState::default();
                state.sync(&data.filtered);
                let restored = state.handle(crate::inbox::filtered::FilteredMsg::RestoreAll);
                let ids: Vec<String> = restored.iter().map(|l| l.id.to_string()).collect();
                cli.filtered(&["restore-filtered".into(), ids.join(",")])
                    .await
                    .unwrap();
                let data = cli.refresh().await.unwrap();
                assert_eq!(data.links.len(), 2);
                assert!(data.filtered.is_empty());
            });
    }

    #[test]
    #[ignore = "requires JD_DESKTOP_TEST_CLI pointing at a built jd-cli"]
    fn offline_cli() {
        let dir = tempfile::tempdir().unwrap();
        #[cfg(not(unix))]
        let downloads = dir.path().join("download files");
        #[cfg(unix)]
        let downloads = dir.path().canonicalize().unwrap().join("download files");
        std::fs::create_dir(&downloads).unwrap();
        let cli = Cli {
            path: PathBuf::from(env::var_os("JD_DESKTOP_TEST_CLI").unwrap())
                .canonicalize()
                .unwrap(),
            ..Cli::isolated(dir.path())
        };
        let (mut app, _) = crate::App::boot(cli.clone());
        let _ = app.update_settings(Msg::Directory(downloads.display().to_string()));
        let _ = app.update_settings(Msg::Bandwidth("750KiB".into()));
        let _ = app.update_settings(Msg::Save);
        let (app, _) = crate::App::boot(cli);
        let cli = app.cli;
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                cli.limit().await.unwrap();
                assert_eq!(
                    std::fs::read_to_string(cli.state.join("bandwidth"))
                        .unwrap()
                        .trim(),
                    "768000"
                );
                cli.run(
                    Command::Grab,
                    "https://example.test/a.bin\nhttps://example.test/b.bin".into(),
                )
                .await
                .unwrap();
                cli.call(
                    &["add-package", "Local files", "--priority", "4"],
                    None,
                    Error::Read,
                )
                .await
                .unwrap();
                let data = cli.refresh().await.unwrap();
                assert_eq!(data.links.len(), 2);
                assert_eq!(data.packages[0].0, 4);
                cli.run(Command::Promote(data.links[0].id), String::new())
                    .await
                    .unwrap();
                for cmd in [Command::Promote(1), Command::PromoteAll] {
                    assert_eq!(cli.run(cmd, String::new()).await, Err(Error::Reserved));
                }
                cli.run(Command::Control(2, Action::Cancel), String::new())
                    .await
                    .unwrap();
                cli.call(&["forget", "2"], None, Error::Control)
                    .await
                    .unwrap();
                let jobs = cli.refresh().await.unwrap().jobs;
                assert_eq!(jobs[&1].state, "Queued");
                let expected = downloads.canonicalize().unwrap().join("a.bin");
                assert_eq!(
                    cli.call(&["list"], None, Error::Read)
                        .await
                        .unwrap()
                        .trim_end(),
                    format!("1 Queued {}", expected.display())
                );
                assert_eq!(
                    crate::desktop::locate(&cli, 1).await,
                    Ok(crate::desktop::Target::Folder(
                        downloads.canonicalize().unwrap()
                    ))
                );
                assert!(crate::desktop::locate(&cli, 9).await.is_err());
                for (action, state) in [
                    (Action::Pause, "Paused"),
                    (Action::Resume, "Queued"),
                    (Action::Cancel, "Cancelled"),
                ] {
                    cli.run(Command::Control(1, action), String::new())
                        .await
                        .unwrap();
                    assert_eq!(cli.status().await.unwrap()[0].state, state);
                }
                assert_eq!(cli.history().await.unwrap()[0].state, "Cancelled");
                cli.call(&["forget", "1"], None, Error::Control)
                    .await
                    .unwrap();
                assert!(cli.refresh().await.unwrap().jobs.is_empty());
                assert!(cli.history().await.unwrap().iter().any(|job| job.id == 1));
                check_worker(&cli).await;
            });
    }
    #[test]
    #[ignore = "requires JD_DESKTOP_TEST_CLI pointing at a built jd-cli"]
    fn boot_restarts_only_a_worker_that_was_running() {
        use crate::activity::Worker;
        let dir = tempfile::tempdir().unwrap();
        let cli = Cli {
            path: PathBuf::from(env::var_os("JD_DESKTOP_TEST_CLI").unwrap())
                .canonicalize()
                .unwrap(),
            ..Cli::isolated(dir.path())
        };
        std::fs::create_dir_all(&cli.state).unwrap();
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                assert!(cli.attach().await.unwrap().0 == Worker::Stopped);
                std::fs::write(
                    cli.state.join("engine-session.json"),
                    r#"{"version":1,"running":true,"paused":false,"speed":{"regular_limit":0,"regular_enabled":false,"pause_speed":10240}}"#,
                )
                .unwrap();
                assert!(cli.attach().await.unwrap().0 == Worker::Running);
                assert!(cli.attach().await.unwrap().0 == Worker::Running);
                assert!(cli.worker("daemon-stop").await.unwrap() == Worker::Stopping);
                for _ in 0..100 {
                    if cli.worker("daemon-status").await.unwrap() == Worker::Stopped {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
                assert!(cli.attach().await.unwrap().0 == Worker::Stopped);
            });
    }

    async fn check_worker(cli: &Cli) {
        use crate::activity::Worker;
        assert!(cli.worker("daemon-status").await.unwrap() == Worker::Stopped);
        let (idle, rows) = cli.poll().await.unwrap();
        assert!(idle == Worker::Stopped && rows.is_empty());
        let started = cli.worker("daemon").await;
        assert!(cli.poll().await.unwrap().0 == Worker::Running);
        let stopping = cli.worker("daemon-stop").await;
        assert!(started.unwrap() == Worker::Running);
        assert!(stopping.unwrap() == Worker::Stopping);
        for _ in 0..60 {
            if cli.worker("daemon-status").await.unwrap() == Worker::Stopped {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert!(cli.worker("daemon-status").await.unwrap() == Worker::Stopped);
    }

    #[test]
    #[ignore = "requires JD_DESKTOP_TEST_CLI pointing at a built jd-cli"]
    fn desktop_package_workflow_via_cli() {
        let Some(bin) = std::env::var_os("JD_DESKTOP_TEST_CLI") else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("state");
        let out1 = dir.path().join("out1");
        let out2 = dir.path().join("out2");
        std::fs::create_dir_all(&state).unwrap();
        std::fs::create_dir_all(&out1).unwrap();
        std::fs::create_dir_all(&out2).unwrap();

        let cli = Cli {
            path: std::path::PathBuf::from(bin),
            state,
            cwd: dir.path().to_path_buf(),
            defaults: crate::settings::Defaults::default(),
            secrets: crate::cyberfile::Book::default(),
        };
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            cli.call(
                &["add-package", "Alpha", "--folder", out1.to_str().unwrap()],
                None,
                Error::Control,
            )
            .await
            .unwrap();
            cli.call(
                &["add-package", "Beta", "--folder", out1.to_str().unwrap()],
                None,
                Error::Control,
            )
            .await
            .unwrap();
            cli.call(
                &[
                    "add",
                    "https://one.example/a.bin",
                    "--output",
                    out1.join("a.bin").to_str().unwrap(),
                ],
                None,
                Error::Control,
            )
            .await
            .unwrap();
            cli.call(
                &[
                    "add",
                    "https://two.example/b.bin",
                    "--output",
                    out1.join("b.bin").to_str().unwrap(),
                ],
                None,
                Error::Control,
            )
            .await
            .unwrap();
            cli.pkg_command(&["assign".into(), "Alpha".into(), "1".into()])
                .await
                .unwrap();
            cli.pkg_command(&["assign".into(), "Beta".into(), "2".into()])
                .await
                .unwrap();
            cli.pkg_command(&["rename".into(), "Alpha".into(), "Primary".into()])
                .await
                .unwrap();
            cli.pkg_command(&["priority".into(), "Primary".into(), "3".into()])
                .await
                .unwrap();
            cli.pkg_command(&[
                "destination".into(),
                out2.to_str().unwrap().into(),
                "Primary".into(),
            ])
            .await
            .unwrap();
            cli.pkg_command(&["merge".into(), "Primary".into(), "Beta".into()])
                .await
                .unwrap();

            let data = cli.refresh().await.unwrap();
            assert_eq!(data.package_tree.len(), 1);
            assert_eq!(data.package_tree[0].name, "Primary");
            assert_eq!(data.package_tree[0].priority, 3);
            assert_eq!(data.package_tree[0].jobs, vec![1, 2]);
            assert!(data.jobs[&1].name.contains("out2"));
        });
    }
}
