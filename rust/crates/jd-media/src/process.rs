use jd_form::cancel::CancelToken;
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use thiserror::Error;
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader},
    process::Command,
    time,
};
use url::Url;

pub const DEFAULT_LOG_LIMIT: usize = 256 * 1024;

#[derive(Debug, Error)]
pub enum Error {
    #[error("invalid media URL: only public HTTP or HTTPS URLs without credentials are allowed")]
    InvalidUrl,
    #[error("invalid process argument")]
    InvalidArgument,
    #[error("invalid working or staging path")]
    InvalidPath,
    #[error("failed to start tool process: {0}")]
    Spawn(std::io::Error),
    #[error("process timed out after {0:?}")]
    Timeout(Duration),
    #[error("process cancelled")]
    Cancelled,
    #[error("tool exited with code {code:?}: {stderr}")]
    Exit { code: Option<i32>, stderr: String },
    #[error("process I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RunOutput {
    pub stdout: String,
    pub stderr: String,
    pub status_code: Option<i32>,
    pub stdout_truncated: bool,
    pub stderr_truncated: bool,
}

#[derive(Clone, Debug)]
pub struct RunSpec {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub workdir: Option<PathBuf>,
    pub timeout: Duration,
    pub max_stdout: usize,
    pub max_stderr: usize,
}

impl RunSpec {
    #[must_use]
    pub fn new(program: PathBuf, args: Vec<OsString>, timeout: Duration) -> Self {
        Self {
            program,
            args,
            workdir: None,
            timeout,
            max_stdout: DEFAULT_LOG_LIMIT,
            max_stderr: DEFAULT_LOG_LIMIT,
        }
    }

    #[must_use]
    pub fn with_workdir(mut self, dir: PathBuf) -> Self {
        self.workdir = Some(dir);
        self
    }

    #[must_use]
    pub fn with_limits(mut self, max_stdout: usize, max_stderr: usize) -> Self {
        self.max_stdout = max_stdout;
        self.max_stderr = max_stderr;
        self
    }
}

pub fn validate_public_url(raw: &str) -> Result<Url, Error> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') || trimmed.chars().any(char::is_control) {
        return Err(Error::InvalidUrl);
    }
    let parsed = Url::parse(trimmed).map_err(|_| Error::InvalidUrl)?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(Error::InvalidUrl);
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(Error::InvalidUrl);
    }
    if parsed.host_str().is_none() {
        return Err(Error::InvalidUrl);
    }
    Ok(parsed)
}

pub fn validate_arg(value: &str) -> Result<(), Error> {
    if value.contains('\0') || value.chars().any(|c| c == '\r' || c == '\n') {
        return Err(Error::InvalidArgument);
    }
    Ok(())
}

pub fn validate_path(path: &Path) -> Result<(), Error> {
    if path.as_os_str().is_empty() {
        return Err(Error::InvalidPath);
    }
    if path.to_string_lossy().contains('\0') {
        return Err(Error::InvalidPath);
    }
    Ok(())
}

#[must_use]
pub fn redact_sensitive(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for (idx, word) in input.split_whitespace().enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        if let Some(redacted) = redact_token(word) {
            out.push_str(&redacted);
        } else {
            out.push_str(word);
        }
    }
    out
}

fn redact_token(word: &str) -> Option<String> {
    let lower = word.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        let mut parsed = Url::parse(word).ok()?;
        let has_secret = !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.query().is_some_and(query_looks_sensitive);
        if has_secret {
            let _ = parsed.set_username("");
            let _ = parsed.set_password(None);
            if parsed.query().is_some() {
                parsed.set_query(Some("redacted=1"));
            }
            return Some(parsed.into());
        }
    }
    if lower.contains("authorization:")
        || lower.contains("cookie:")
        || lower.contains("token=")
        || lower.contains("sig=")
        || lower.contains("signature=")
    {
        return Some("[REDACTED]".to_owned());
    }
    None
}

fn query_looks_sensitive(query: &str) -> bool {
    let lower = query.to_ascii_lowercase();
    lower.contains("sig=")
        || lower.contains("signature=")
        || lower.contains("token=")
        || lower.contains("key=")
        || lower.contains("auth=")
        || lower.contains("expire=")
        || lower.contains("expires=")
        || lower.contains("cookie=")
}

#[must_use]
pub fn ytdlp_base_args() -> Vec<OsString> {
    vec![
        OsString::from("--ignore-config"),
        OsString::from("--no-config-locations"),
        OsString::from("--no-plugin-dirs"),
        OsString::from("--color"),
        OsString::from("no_color"),
    ]
}

async fn drain_bounded<R: AsyncRead + Unpin>(
    mut reader: R,
    limit: usize,
) -> std::io::Result<(Vec<u8>, bool)> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    let mut truncated = false;
    loop {
        let n = reader.read(&mut chunk).await?;
        if n == 0 {
            break;
        }
        if buf.len() < limit {
            let take = (limit - buf.len()).min(n);
            buf.extend_from_slice(&chunk[..take]);
            if take < n {
                truncated = true;
            }
        } else {
            truncated = true;
        }
    }
    Ok((buf, truncated))
}

pub async fn run_command(spec: &RunSpec, token: &CancelToken) -> Result<RunOutput, Error> {
    if token.is_cancelled() {
        return Err(Error::Cancelled);
    }
    validate_path(&spec.program)?;
    let mut cmd = Command::new(&spec.program);
    cmd.args(&spec.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(dir) = &spec.workdir {
        validate_path(dir)?;
        cmd.current_dir(dir);
    }
    let mut child = cmd.spawn().map_err(Error::Spawn)?;
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let max_out = spec.max_stdout;
    let max_err = spec.max_stderr;
    let out_task = tokio::spawn(async move {
        match stdout_pipe {
            Some(pipe) => drain_bounded(pipe, max_out).await,
            None => Ok((Vec::new(), false)),
        }
    });
    let err_task = tokio::spawn(async move {
        match stderr_pipe {
            Some(pipe) => drain_bounded(pipe, max_err).await,
            None => Ok((Vec::new(), false)),
        }
    });
    let status = wait_supervised(&mut child, spec.timeout, token).await?;
    let (out_bytes, stdout_truncated) =
        out_task.await.unwrap_or_else(|_| Ok((Vec::new(), true)))?;
    let (err_bytes, stderr_truncated) =
        err_task.await.unwrap_or_else(|_| Ok((Vec::new(), true)))?;
    let stdout = String::from_utf8_lossy(&out_bytes).into_owned();
    let stderr = redact_sensitive(&String::from_utf8_lossy(&err_bytes));
    if !status.success() {
        return Err(Error::Exit {
            code: status.code(),
            stderr,
        });
    }
    Ok(RunOutput {
        stdout,
        stderr,
        status_code: status.code(),
        stdout_truncated,
        stderr_truncated,
    })
}

pub async fn run_streaming<F>(
    spec: &RunSpec,
    token: &CancelToken,
    mut on_line: F,
) -> Result<RunOutput, Error>
where
    F: FnMut(&str) + Send,
{
    if token.is_cancelled() {
        return Err(Error::Cancelled);
    }
    validate_path(&spec.program)?;
    let mut cmd = Command::new(&spec.program);
    cmd.args(&spec.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(dir) = &spec.workdir {
        validate_path(dir)?;
        cmd.current_dir(dir);
    }
    let mut child = cmd.spawn().map_err(Error::Spawn)?;
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let max_err = spec.max_stderr;
    let err_task = tokio::spawn(async move {
        match stderr_pipe {
            Some(pipe) => drain_bounded(pipe, max_err).await,
            None => Ok((Vec::new(), false)),
        }
    });
    let mut collected = String::new();
    let mut stdout_truncated = false;
    let deadline = time::Instant::now() + spec.timeout;
    if let Some(pipe) = stdout_pipe {
        let mut lines = BufReader::new(pipe).lines();
        loop {
            if token.is_cancelled() {
                terminate_child(&mut child).await;
                return Err(Error::Cancelled);
            }
            let remaining = deadline.saturating_duration_since(time::Instant::now());
            if remaining.is_zero() {
                terminate_child(&mut child).await;
                return Err(Error::Timeout(spec.timeout));
            }
            let step = remaining.min(Duration::from_millis(100));
            match time::timeout(step, lines.next_line()).await {
                Ok(Ok(Some(line))) => {
                    on_line(&line);
                    if collected.len() < spec.max_stdout {
                        let avail = spec.max_stdout - collected.len();
                        let slice: String = line.chars().take(avail).collect();
                        collected.push_str(&slice);
                        collected.push('\n');
                    } else {
                        stdout_truncated = true;
                    }
                }
                Ok(Ok(None)) => break,
                Ok(Err(err)) => {
                    terminate_child(&mut child).await;
                    return Err(Error::Io(err));
                }
                Err(_) => {}
            }
        }
    }
    let remaining = deadline.saturating_duration_since(time::Instant::now());
    let status = wait_supervised(&mut child, remaining.max(Duration::from_secs(1)), token).await?;
    let (err_bytes, stderr_truncated) =
        err_task.await.unwrap_or_else(|_| Ok((Vec::new(), true)))?;
    let stderr = redact_sensitive(&String::from_utf8_lossy(&err_bytes));
    if !status.success() {
        return Err(Error::Exit {
            code: status.code(),
            stderr,
        });
    }
    Ok(RunOutput {
        stdout: collected,
        stderr,
        status_code: status.code(),
        stdout_truncated,
        stderr_truncated,
    })
}

async fn wait_supervised(
    child: &mut tokio::process::Child,
    timeout: Duration,
    token: &CancelToken,
) -> Result<std::process::ExitStatus, Error> {
    let deadline = time::Instant::now() + timeout;
    loop {
        if token.is_cancelled() {
            terminate_child(child).await;
            return Err(Error::Cancelled);
        }
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        let remaining = deadline.saturating_duration_since(time::Instant::now());
        if remaining.is_zero() {
            terminate_child(child).await;
            return Err(Error::Timeout(timeout));
        }
        time::sleep(remaining.min(Duration::from_millis(50))).await;
    }
}

async fn terminate_child(child: &mut tokio::process::Child) {
    let _ = child.start_kill();
    let _ = time::timeout(Duration::from_secs(3), child.wait()).await;
}
