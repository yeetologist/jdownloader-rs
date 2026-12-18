use jd_browser_host::{
    allowlist::{Allowlist, AllowlistError, extract_browser_caller},
    bridge::{Bridge, BridgeConfig},
    serve_stream,
    templates::{BrowserTarget, render_chromium_manifest, render_firefox_manifest},
};
use std::{env, ffi::OsString, io, path::PathBuf, process::ExitCode};

#[derive(Debug, thiserror::Error)]
enum HostError {
    #[error("invalid arguments: {0}")]
    Usage(String),
    #[error(transparent)]
    Allowlist(#[from] AllowlistError),
    #[error(transparent)]
    Template(#[from] jd_browser_host::templates::TemplateError),
    #[error(transparent)]
    Frame(#[from] jd_browser_host::protocol::FrameError),
}

struct CliOptions {
    state_dir: PathBuf,
    cli_path: PathBuf,
    allowlist_path: Option<PathBuf>,
    extra_chromium_origins: Vec<String>,
    extra_firefox_ids: Vec<String>,
    explicit_caller: Option<String>,
    print_template: Option<BrowserTarget>,
    positional: Vec<String>,
}

fn default_cli_path() -> PathBuf {
    if let Some(env_path) = env::var_os("JD_CLI_PATH") {
        return PathBuf::from(env_path);
    }
    if let Ok(exe) = env::current_exe()
        && let Some(parent) = exe.parent()
    {
        let sibling = parent.join(if cfg!(windows) {
            "jd-cli.exe"
        } else {
            "jd-cli"
        });
        if sibling.is_file() {
            return sibling;
        }
    }
    PathBuf::from("jd-cli")
}

fn parse_args(mut args: impl Iterator<Item = OsString>) -> Result<CliOptions, HostError> {
    let mut state_dir =
        env::var_os("JD_STATE_DIR").map_or_else(|| PathBuf::from(".jd-state"), PathBuf::from);
    let mut cli_path = default_cli_path();
    let mut allowlist_path = env::var_os("JD_BROWSER_ALLOWLIST").map(PathBuf::from);
    let mut extra_chromium_origins = Vec::new();
    let mut extra_firefox_ids = Vec::new();
    let mut explicit_caller = None;
    let mut print_template = None;
    let mut positional = Vec::new();

    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--state") => {
                let value = args
                    .next()
                    .ok_or_else(|| HostError::Usage("--state requires a directory".to_owned()))?;
                state_dir = PathBuf::from(value);
            }
            Some("--cli") => {
                let value = args
                    .next()
                    .ok_or_else(|| HostError::Usage("--cli requires a path".to_owned()))?;
                cli_path = PathBuf::from(value);
            }
            Some("--allowlist") => {
                let value = args
                    .next()
                    .ok_or_else(|| HostError::Usage("--allowlist requires a file".to_owned()))?;
                allowlist_path = Some(PathBuf::from(value));
            }
            Some("--allow-origin") => {
                let value = next_utf8(&mut args, "--allow-origin")?;
                extra_chromium_origins.push(value);
            }
            Some("--allow-firefox-id") => {
                let value = next_utf8(&mut args, "--allow-firefox-id")?;
                extra_firefox_ids.push(value);
            }
            Some("--caller") => {
                explicit_caller = Some(next_utf8(&mut args, "--caller")?);
            }
            Some("--print-template") => {
                let target = match next_utf8(&mut args, "--print-template")?.as_str() {
                    "brave" => BrowserTarget::Brave,
                    "chromium" => BrowserTarget::Chromium,
                    "chrome" => BrowserTarget::Chrome,
                    "firefox" => BrowserTarget::Firefox,
                    other => {
                        return Err(HostError::Usage(format!(
                            "unknown browser template target: {other}"
                        )));
                    }
                };
                print_template = Some(target);
            }
            Some(other) if other.starts_with("--") => {
                return Err(HostError::Usage(format!("unknown flag: {other}")));
            }
            Some(other) => positional.push(other.to_owned()),
            None => {
                return Err(HostError::Usage("arguments must be valid UTF-8".to_owned()));
            }
        }
    }

    Ok(CliOptions {
        state_dir,
        cli_path,
        allowlist_path,
        extra_chromium_origins,
        extra_firefox_ids,
        explicit_caller,
        print_template,
        positional,
    })
}

fn next_utf8(args: &mut impl Iterator<Item = OsString>, flag: &str) -> Result<String, HostError> {
    args.next()
        .ok_or_else(|| HostError::Usage(format!("{flag} requires a value")))?
        .into_string()
        .map_err(|_| HostError::Usage(format!("{flag} value must be valid UTF-8")))
}

fn build_allowlist(options: &CliOptions) -> Result<Allowlist, HostError> {
    let mut allowlist = match &options.allowlist_path {
        Some(path) => Allowlist::load_file(path)?,
        None => Allowlist::new(),
    };
    for origin in &options.extra_chromium_origins {
        allowlist.add_chromium_origin(origin)?;
    }
    for id in &options.extra_firefox_ids {
        allowlist.add_firefox_extension(id)?;
    }
    Ok(allowlist)
}

fn run() -> Result<(), HostError> {
    let options = parse_args(env::args_os().skip(1))?;
    let allowlist = build_allowlist(&options)?;
    if let Some(target) = options.print_template {
        let host_path = env::current_exe()
            .ok()
            .and_then(|p| p.to_str().map(str::to_owned))
            .unwrap_or_else(|| "/path/to/jd-browser-host".to_owned());
        let rendered = match target {
            BrowserTarget::Brave | BrowserTarget::Chromium | BrowserTarget::Chrome => {
                render_chromium_manifest(&host_path, &allowlist.chromium_origins())?
            }
            BrowserTarget::Firefox => {
                render_firefox_manifest(&host_path, &allowlist.firefox_extensions())?
            }
        };
        println!("{rendered}");
        return Ok(());
    }
    let caller = options
        .explicit_caller
        .or_else(|| extract_browser_caller(&options.positional));
    allowlist.verify_caller(caller.as_deref())?;
    let bridge = Bridge::new(BridgeConfig::new(options.cli_path, options.state_dir));
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = stdin.lock();
    let mut writer = stdout.lock();
    serve_stream(&mut reader, &mut writer, &bridge)?;
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("jd-browser-host: {error}");
            ExitCode::FAILURE
        }
    }
}
