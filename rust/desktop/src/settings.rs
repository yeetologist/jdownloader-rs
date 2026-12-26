use crate::{App, Cli, Message, cli};
use iced::{
    Alignment::Center,
    Element, Fill, Task,
    widget::{button, checkbox, column, container, row, scrollable, text, text_input},
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read},
    path::{Component, Path, PathBuf},
};

const FILE: &str = "desktop-settings.json";
const VERSION: u8 = 4;
const NETWORK: [u32; 4] = [10, 30, 3, 5];
fn network_defaults() -> [u32; 4] {
    NETWORK
}
const MAX_BYTES: u64 = 32 * 1024;

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("Cannot access desktop-settings.json. Check the state directory and permissions.")]
    Storage,
    #[error(
        "Invalid or unsupported desktop-settings.json. Move it aside or repair it before saving."
    )]
    Format,
    #[error("Jobs and per-host limits must be 1–256. Connections must be 1–16.")]
    Limits,
    #[error("Jobs × connections cannot exceed 256.")]
    Total,
    #[error("Use an existing absolute folder outside state, without symlinks or parent steps.")]
    Directory,
    #[error("Enter a bandwidth limit such as 0, 512KiB or 5MB. Zero means unlimited.")]
    Bandwidth,
    #[error("Use 1–3600 seconds per timeout, 1–100 attempts and 1–86400 seconds for retries.")]
    Policy,
    #[error("Use an absolute path, no symlinks, at most 32 KiB. Export requires a new file.")]
    Backup,
    #[error("Settings saved, but the CLI rejected the bandwidth limit. Save again to retry.")]
    Apply,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Defaults {
    version: u8,
    light: bool,
    #[serde(default)]
    extract: bool,
    jobs: u16,
    per_host: u16,
    #[serde(default)]
    per_host_enabled: bool,
    connections: u16,
    directory: String,
    #[serde(default)]
    bandwidth: u64,
    #[serde(default = "network_defaults")]
    network: [u32; 4],
    #[serde(default)]
    ytdlp_path: String,
    #[serde(default)]
    ffmpeg_path: String,
    #[serde(default)]
    ffprobe_path: String,
    #[serde(default)]
    auto_analyze_paste: Paste,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(from = "bool", into = "bool")]
pub enum Paste {
    #[default]
    Manual,
    Analyze,
}

impl From<bool> for Paste {
    fn from(value: bool) -> Self {
        if value { Self::Analyze } else { Self::Manual }
    }
}

impl From<Paste> for bool {
    fn from(value: Paste) -> Self {
        value == Paste::Analyze
    }
}

impl Default for Defaults {
    fn default() -> Self {
        Self {
            version: VERSION,
            light: false,
            extract: false,
            jobs: 3,
            per_host: 1,
            per_host_enabled: false,
            connections: 1,
            directory: String::new(),
            bandwidth: 0,
            network: NETWORK,
            ytdlp_path: String::new(),
            ffmpeg_path: String::new(),
            ffprobe_path: String::new(),
            auto_analyze_paste: Paste::Manual,
        }
    }
}

fn rate(input: &str) -> Result<u64, Error> {
    let input = input.trim();
    let digits = input.bytes().take_while(u8::is_ascii_digit).count();
    let (number, unit) = input.split_at(digits);
    let unit = unit.trim().to_ascii_lowercase();
    let factor: u64 = match unit.strip_suffix("/s").unwrap_or(&unit) {
        "" | "b" => 1,
        "kb" => 1_000,
        "mb" => 1_000_000,
        "gb" => 1_000_000_000,
        "kib" => 1 << 10,
        "mib" => 1 << 20,
        "gib" => 1 << 30,
        _ => return Err(Error::Bandwidth),
    };
    number
        .parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(factor))
        .ok_or(Error::Bandwidth)
}

fn show_rate(bytes: u64) -> String {
    [(1 << 30, "GiB"), (1 << 20, "MiB"), (1 << 10, "KiB")]
        .into_iter()
        .chain([(1_000_000_000, "GB"), (1_000_000, "MB"), (1_000, "kB")])
        .find(|(unit, _)| bytes != 0 && bytes.is_multiple_of(*unit))
        .map_or_else(
            || bytes.to_string(),
            |(unit, name)| format!("{}{name}", bytes / unit),
        )
}

impl Defaults {
    pub fn connections(&self) -> u16 {
        self.connections
    }

    fn limits(&self) -> [String; 3] {
        [self.jobs, self.per_host, self.connections].map(|n| n.to_string())
    }

    pub fn start_args(&self) -> Vec<String> {
        let [jobs, host, connections] = self.limits();
        let mut args = vec!["start".into(), "--jobs".into(), jobs];
        if self.per_host_enabled {
            args.extend(["--per-host".into(), host]);
        }
        args.extend(["--connections".into(), connections]);
        if self.network != NETWORK {
            for (name, value) in [
                "--connect-timeout",
                "--stall-timeout",
                "--retries",
                "--retry-window",
            ]
            .into_iter()
            .zip(self.network)
            {
                args.extend([name.into(), value.to_string()]);
            }
        }
        if self.extract {
            args.push("--extract".into());
        }
        args
    }

    pub fn limit_args(&self) -> [String; 2] {
        ["limit".into(), self.bandwidth.to_string()]
    }

    fn decode(data: &[u8]) -> Result<Self, Error> {
        let mut settings: Self = serde_json::from_slice(data).map_err(|_| Error::Format)?;
        if !(1..=VERSION).contains(&settings.version) {
            return Err(Error::Format);
        }
        if settings.version < 4 {
            settings.per_host_enabled = settings.per_host != 1;
        }
        settings.version = VERSION;
        settings.validate().map_err(|_| Error::Format)?;
        Ok(settings)
    }

    fn validate(&self) -> Result<(), Error> {
        if self.version != VERSION {
            return Err(Error::Format);
        }
        if !(1..=256).contains(&self.jobs)
            || !(1..=256).contains(&self.per_host)
            || !(1..=16).contains(&self.connections)
        {
            return Err(Error::Limits);
        }
        if self
            .network
            .into_iter()
            .zip([3600, 3600, 100, 86400])
            .any(|(n, max)| !(1..=max).contains(&n))
        {
            return Err(Error::Policy);
        }
        if self.jobs * self.connections > 256 {
            return Err(Error::Total);
        }
        Ok(())
    }

    pub(crate) fn directory(&self) -> &str {
        &self.directory
    }

    pub fn destination(&self, state: &Path) -> Result<Option<PathBuf>, cli::Error> {
        if self.directory.is_empty() {
            return Ok(None);
        }
        let path = Path::new(&self.directory);
        #[cfg(windows)]
        if !matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), std::path::Prefix::Disk(_)))
        {
            return Err(cli::Error::Directory);
        }
        if self.directory.len() > 8192
            || !path.is_absolute()
            || self.directory.chars().any(char::is_control)
            || path.components().any(|c| c == Component::ParentDir)
        {
            return Err(cli::Error::Directory);
        }
        let mut checked = PathBuf::new();
        for component in path.components() {
            #[cfg(windows)]
            if let Component::Normal(name) = component
                && name.as_encoded_bytes().contains(&b':')
            {
                return Err(cli::Error::Directory);
            }
            checked.push(component);
            if matches!(component, Component::Normal(_))
                && !checked.symlink_metadata().is_ok_and(|m| m.is_dir())
            {
                return Err(cli::Error::Directory);
            }
        }
        let directory = checked.canonicalize().map_err(|_| cli::Error::Directory)?;
        if directory.starts_with(state.canonicalize().map_err(|_| cli::Error::Directory)?) {
            return Err(cli::Error::Directory);
        }
        Ok(Some(directory))
    }

    fn read(state: &Path) -> Result<Self, Error> {
        match state.symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Ok(m) if m.is_dir() => (),
            _ => return Err(Error::Storage),
        }
        let path = state.join(FILE);
        match path.symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Ok(m) if m.is_file() && m.len() <= MAX_BYTES => (),
            _ => return Err(Error::Storage),
        }
        Self::decode(&bounded(&path).map_err(|_| Error::Storage)?)
    }

    fn import(path: &Path) -> Result<Self, Error> {
        if !path.is_absolute() || !path.symlink_metadata().is_ok_and(|m| m.is_file()) {
            return Err(Error::Backup);
        }
        let data = bounded(path).map_err(|_| Error::Backup)?;
        if data.len() as u64 > MAX_BYTES {
            return Err(Error::Backup);
        }
        Self::decode(&data)
    }

    fn export(&self, path: &Path) -> Result<(), Error> {
        self.validate()?;
        let parent = path.parent().ok_or(Error::Backup)?;
        if !path.is_absolute()
            || path.file_name().is_none()
            || path.symlink_metadata().is_ok_and(|m| !m.is_file())
            || !parent.symlink_metadata().is_ok_and(|m| m.is_dir())
        {
            return Err(Error::Backup);
        }
        let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|_| Error::Backup)?;
        serde_json::to_writer_pretty(&mut file, self).map_err(|_| Error::Backup)?;
        file.as_file().sync_all().map_err(|_| Error::Backup)?;
        file.persist_noclobber(path).map_err(|_| Error::Backup)?;
        Ok(())
    }

    fn save(&self, state: &Path) -> Result<(), Error> {
        self.validate()?;
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder
            .recursive(true)
            .create(state)
            .map_err(|_| Error::Storage)?;
        Self::read(state)?;
        self.destination(state).map_err(|_| Error::Directory)?;
        let mut file = tempfile::NamedTempFile::new_in(state).map_err(|_| Error::Storage)?;
        serde_json::to_writer_pretty(&mut file, self).map_err(|_| Error::Storage)?;
        file.as_file().sync_all().map_err(|_| Error::Storage)?;
        file.persist(state.join(FILE)).map_err(|_| Error::Storage)?;
        Ok(())
    }
}

fn bounded(path: &Path) -> io::Result<Vec<u8>> {
    let mut data = Vec::new();
    fs::File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut data)?;
    Ok(data)
}

#[derive(Clone)]
pub enum Msg {
    Light(bool),
    Extract(bool),
    Jobs(String),
    Host(String),
    HostLimit(bool),
    Connections(String),
    Directory(String),
    Bandwidth(String),
    Network(usize, String),
    Path(String),
    YtDlp(String),
    Ffmpeg(String),
    Ffprobe(String),
    AutoAnalyze(bool),
    Import,
    Export,
    Reset,
    Save,
    Revert,
    Applied(Result<(), cli::Error>),
}

pub struct Settings {
    pub light: bool,
    extract: bool,
    jobs: String,
    per_host: String,
    per_host_enabled: bool,
    connections: String,
    directory: String,
    bandwidth: String,
    network: [String; 4],
    path: String,
    ytdlp: String,
    ffmpeg: String,
    ffprobe: String,
    auto_analyze_paste: Paste,
    notice: Option<Result<&'static str, Error>>,
}

impl Settings {
    pub fn auto_analyze_paste(&self) -> bool {
        self.auto_analyze_paste.into()
    }

    pub fn load(cli: &mut Cli) -> Self {
        let notice = match Defaults::read(&cli.state) {
            Ok(values) => {
                cli.defaults = values;
                None
            }
            Err(error) => Some(Err(error)),
        };
        let mut settings = Self::from(&cli.defaults);
        settings.notice = notice;
        settings
    }

    fn from(defaults: &Defaults) -> Self {
        let [jobs, per_host, connections] = defaults.limits();
        Self {
            light: defaults.light,
            extract: defaults.extract,
            jobs,
            per_host,
            per_host_enabled: defaults.per_host_enabled,
            connections,
            directory: defaults.directory.clone(),
            bandwidth: show_rate(defaults.bandwidth),
            network: defaults.network.map(|n| n.to_string()),
            path: String::new(),
            ytdlp: defaults.ytdlp_path.clone(),
            ffmpeg: defaults.ffmpeg_path.clone(),
            ffprobe: defaults.ffprobe_path.clone(),
            auto_analyze_paste: defaults.auto_analyze_paste,
            notice: None,
        }
    }

    fn fill(&mut self, defaults: &Defaults, notice: &'static str) {
        let path = std::mem::take(&mut self.path);
        *self = Self::from(defaults);
        self.path = path;
        self.notice = Some(Ok(notice));
    }

    fn values(&self) -> Result<Defaults, Error> {
        let values = Defaults {
            version: VERSION,
            light: self.light,
            extract: self.extract,
            jobs: self.jobs.parse().map_err(|_| Error::Limits)?,
            per_host: self.per_host.parse().map_err(|_| Error::Limits)?,
            per_host_enabled: self.per_host_enabled,
            connections: self.connections.parse().map_err(|_| Error::Limits)?,
            directory: self.directory.clone(),
            bandwidth: rate(&self.bandwidth)?,
            network: self.network.each_ref().map(|s| s.parse().unwrap_or(0)),
            ytdlp_path: self.ytdlp.trim().to_owned(),
            ffmpeg_path: self.ffmpeg.trim().to_owned(),
            ffprobe_path: self.ffprobe.trim().to_owned(),
            auto_analyze_paste: self.auto_analyze_paste,
        };
        values.validate()?;
        Ok(values)
    }

    fn apply(&self, cli: &mut Cli) -> Result<(), Error> {
        let values = self.values()?;
        values.save(&cli.state)?;
        cli.defaults = values;
        Ok(())
    }

    fn backup(&mut self, msg: &Msg, defaults: &Defaults) {
        let path = PathBuf::from(self.path.trim());
        match msg {
            Msg::Import => match Defaults::import(&path) {
                Ok(values) => self.fill(&values, "Imported. Review and save to apply."),
                Err(error) => self.notice = Some(Err(error)),
            },
            Msg::Export => {
                self.notice = Some(defaults.export(&path).map(|()| "Saved settings exported."));
            }
            _ => self.fill(&Defaults::default(), "Defaults restored. Save to apply."),
        }
    }
}

impl App {
    pub fn update_settings(&mut self, msg: Msg) -> Task<Message> {
        let s = &mut self.settings;
        s.notice = None;
        match msg {
            Msg::Bandwidth(value) => s.bandwidth = value,
            Msg::Path(value) => s.path = value,
            Msg::YtDlp(value) => s.ytdlp = value,
            Msg::Ffmpeg(value) => s.ffmpeg = value,
            Msg::Ffprobe(value) => s.ffprobe = value,
            Msg::AutoAnalyze(value) => s.auto_analyze_paste = value.into(),
            Msg::Import | Msg::Export | Msg::Reset => s.backup(&msg, &self.cli.defaults),
            Msg::Applied(result) => {
                let ok = result.is_ok();
                s.notice = Some(result.map(|()| "Settings saved.").map_err(|_| Error::Apply));
                if ok {
                    return self.update_media(crate::media::Msg::CheckTools);
                }
            }
            Msg::Save => {
                if let Err(error) = s.apply(&mut self.cli) {
                    s.notice = Some(Err(error));
                    return Task::none();
                }
                let cli = self.cli.clone();
                return Task::perform(async move { cli.limit().await }, |r| {
                    Message::Settings(Msg::Applied(r))
                });
            }
            Msg::Network(i, value) => {
                if let Some(v) = s.network.get_mut(i) {
                    *v = value;
                }
            }
            Msg::Light(light) => s.light = light,
            Msg::Extract(value) => s.extract = value,
            Msg::Jobs(value) => s.jobs = value,
            Msg::Host(value) => s.per_host = value,
            Msg::HostLimit(value) => s.per_host_enabled = value,
            Msg::Connections(value) => s.connections = value,
            Msg::Directory(value) => s.directory = value,
            Msg::Revert => *s = Settings::from(&self.cli.defaults),
        }
        Task::none()
    }

    pub fn settings(&self) -> Element<'_, Message> {
        let s = &self.settings;
        let field = |label: &'static str, value: &str, edit: fn(String) -> Msg| {
            column![text(label), text_input("", value).on_input(edit)]
                .spacing(6)
                .width(Fill)
        };
        let group = |title: &'static str, body: Element<'static, Msg>, hint: &'static str| {
            container(column![text(title).size(18), body, text(hint).size(14)].spacing(10))
                .padding(16)
                .style(container::rounded_box)
        };
        let queue = column![
            row![
                field("Parallel jobs (1–256)", &s.jobs, Msg::Jobs),
                field("Per host (1–256)", &s.per_host, Msg::Host),
                field(
                    "Connections per job (1–16)",
                    &s.connections,
                    Msg::Connections
                ),
            ]
            .spacing(16),
            checkbox(s.per_host_enabled)
                .label("Limit downloads per host")
                .on_toggle(Msg::HostLimit),
        ]
        .spacing(10);
        let network = field("Global bandwidth limit", &s.bandwidth, Msg::Bandwidth);
        let files = column![
            text_input("Working directory", &s.directory).on_input(Msg::Directory),
            checkbox(s.extract)
                .label("Automatically extract archives after download")
                .on_toggle(Msg::Extract),
            checkbox(s.auto_analyze_paste.into())
                .label("Add links automatically when a single link is pasted into LinkGrabber (resolves online)")
                .on_toggle(Msg::AutoAnalyze),
            text_input("Explicit yt-dlp path (optional)", &s.ytdlp).on_input(Msg::YtDlp),
            text_input("Explicit ffmpeg path (optional)", &s.ffmpeg).on_input(Msg::Ffmpeg),
            text_input("Explicit ffprobe path (optional)", &s.ffprobe).on_input(Msg::Ffprobe),
        ]
        .spacing(10);
        let backup = column![
            text_input("Absolute path to a settings JSON file", &s.path).on_input(Msg::Path),
            row![
                button("Import")
                    .style(button::secondary)
                    .on_press(Msg::Import),
                button("Export saved")
                    .style(button::secondary)
                    .on_press(Msg::Export),
                button("Reset to defaults")
                    .style(button::secondary)
                    .on_press(Msg::Reset),
            ]
            .spacing(10),
        ]
        .spacing(10);
        let mut form = column![
            row![
                text("Settings").size(22).width(Fill),
                checkbox(s.light).label("Light theme").on_toggle(Msg::Light)
            ]
            .align_y(Center),
            group("Queue", queue.into(), "Applies to the next queue start. Jobs × connections must not exceed 256."),
            group("Network", network.into(), "Bytes per second, such as 512KiB or 5MB. Zero means unlimited. Saving applies it to the CLI immediately, including running transfers."),
            group("Timeouts and retries",row![field("Connect (s)",&s.network[0],|v|Msg::Network(0,v)),field("Stall (s)",&s.network[1],|v|Msg::Network(1,v)),field("Attempts",&s.network[2],|v|Msg::Network(2,v)),field("Retry window (s)",&s.network[3],|v|Msg::Network(3,v))].spacing(12).into(),"Applies at the next foreground or background batch."),
            group("Downloads", files.into(), "Default directory: an existing absolute path or blank. Only newly queued, unpackaged links use it."),
            group("Backup", backup.into(), "Import and reset only fill the form; save to apply. Export needs a new file and writes the last saved settings."),
            row![
                button("Save settings").on_press(Msg::Save),
                button("Revert")
                    .style(button::secondary)
                    .on_press(Msg::Revert)
            ]
            .spacing(10),
        ]
        .spacing(14)
        .padding([0, 14]);
        if let Some(result) = &s.notice {
            form = form.push(match result {
                Ok(notice) => text(*notice),
                Err(error) => text(error.to_string()).style(text::danger),
            });
        }
        Element::from(scrollable(form)).map(Message::Settings)
    }
}

#[cfg(test)]
#[test]
fn custom_network_limits_reach_queue_and_reject_bad_imports() {
    let mut defaults = Defaults {
        network: [15, 45, 4, 90],
        ..Defaults::default()
    };
    assert!(defaults.validate().is_ok());
    assert!(
        defaults
            .start_args()
            .join(" ")
            .ends_with("--connect-timeout 15 --stall-timeout 45 --retries 4 --retry-window 90")
    );
    defaults.network[2] = 101;
    assert!(defaults.validate().is_err());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_apply_only_after_valid_save_and_restore_on_revert() {
        let dir = tempfile::tempdir().unwrap();
        let cli = Cli::isolated(dir.path());
        let (mut app, _) = crate::App::boot(cli.clone());
        let _ = app.update_settings(Msg::Light(true));
        let _ = app.update_settings(Msg::Extract(true));
        let _ = app.update_settings(Msg::Jobs("8".into()));
        let _ = app.update_settings(Msg::Host("2".into()));
        let _ = app.update_settings(Msg::HostLimit(true));
        let _ = app.update_settings(Msg::Connections("bad".into()));
        let _ = app.update_settings(Msg::Save);
        assert_eq!(app.cli.defaults, Defaults::default());
        let _ = app.update_settings(Msg::Connections("4".into()));
        let _ = app.update_settings(Msg::Save);
        let _ = app.update_settings(Msg::Light(false));
        let _ = app.update_settings(Msg::Revert);
        assert!(app.settings.light);
        let (restored, _) = crate::App::boot(cli);
        assert!(restored.settings.light);
        assert_eq!(
            restored.cli.defaults.start_args(),
            [
                "start",
                "--jobs",
                "8",
                "--per-host",
                "2",
                "--connections",
                "4",
                "--extract"
            ]
        );
    }

    #[test]
    fn saves_versioned_defaults_and_replaces_only_the_settings_file() {
        let temp = tempfile::tempdir().unwrap();
        let state = temp.path().join("private state");
        let initial = Defaults::read(&state).unwrap();
        assert!(!initial.light && !initial.extract);
        assert_eq!(
            initial.start_args(),
            ["start", "--jobs", "3", "--connections", "1"]
        );
        assert_eq!(initial.destination(&state), Ok(None));
        initial.save(&state).unwrap();
        let previous = fs::File::open(state.join(FILE)).unwrap();
        let edited = Defaults {
            light: true,
            extract: true,
            jobs: 16,
            per_host: 4,
            per_host_enabled: true,
            connections: 16,
            ..Defaults::default()
        };
        edited.save(&state).unwrap();
        assert_eq!(
            serde_json::from_reader::<_, Defaults>(previous).unwrap(),
            initial
        );
        let loaded = Defaults::read(&state).unwrap();
        assert_eq!(loaded, edited);
        assert_eq!(
            loaded.start_args(),
            [
                "start",
                "--jobs",
                "16",
                "--per-host",
                "4",
                "--connections",
                "16",
                "--extract"
            ]
        );
        assert_eq!(fs::read_dir(state).unwrap().count(), 1);
    }

    #[test]
    fn invalid_limits_never_replace_saved_values() {
        let temp = tempfile::tempdir().unwrap();
        let saved = Defaults::default();
        saved.save(temp.path()).unwrap();
        for (jobs, per_host, connections) in [
            (0, 1, 1),
            (1, 0, 1),
            (1, 1, 0),
            (257, 1, 1),
            (1, 257, 1),
            (1, 1, 17),
            (17, 1, 16),
        ] {
            let bad = Defaults {
                jobs,
                per_host,
                connections,
                ..Defaults::default()
            };
            assert!(bad.save(temp.path()).is_err());
        }
        assert_eq!(Defaults::read(temp.path()).unwrap(), saved);
    }

    #[test]
    fn preserves_unrecognized_or_damaged_settings() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join(FILE);
        let future = Defaults {
            version: VERSION + 1,
            ..Defaults::default()
        };
        for data in [
            serde_json::to_vec(&future).unwrap(),
            b"{".to_vec(),
            vec![b' '; 32769],
        ] {
            fs::write(&file, &data).unwrap();
            assert!(Defaults::read(temp.path()).is_err());
            assert!(Defaults::default().save(temp.path()).is_err());
            assert_eq!(fs::read(&file).unwrap(), data);
        }
    }

    #[test]
    fn rejects_relative_missing_traversal_and_private_destinations() {
        let temp = tempfile::tempdir().unwrap();
        let state = temp.path().join("state");
        let child = state.join("data");
        fs::create_dir_all(&child).unwrap();
        for path in [
            PathBuf::from("relative"),
            temp.path().join("missing"),
            state.join(".."),
            state.clone(),
            child,
        ] {
            let values = Defaults {
                directory: path.display().to_string(),
                ..Defaults::default()
            };
            assert_eq!(values.destination(&state), Err(cli::Error::Directory));
            assert!(matches!(values.save(&state), Err(Error::Directory)));
        }
    }

    #[test]
    fn migrates_version_one_and_keeps_shared_daemon_fields() {
        let temp = tempfile::tempdir().unwrap();
        let old =
            r#"{"version":1,"light":true,"jobs":4,"per_host":2,"connections":3,"directory":""}"#;
        fs::write(temp.path().join(FILE), old).unwrap();
        let loaded = Defaults::read(temp.path()).unwrap();
        assert_eq!(loaded.version, VERSION);
        assert_eq!(
            (loaded.jobs, loaded.per_host, loaded.connections),
            (4, 2, 3)
        );
        assert!(loaded.light && !loaded.extract && loaded.bandwidth == 0);
        assert!(loaded.per_host_enabled);
        let forced =
            r#"{"version":3,"light":false,"jobs":3,"per_host":1,"connections":1,"directory":""}"#;
        let other = tempfile::tempdir().unwrap();
        fs::write(other.path().join(FILE), forced).unwrap();
        let unlimited = Defaults::read(other.path()).unwrap();
        assert!(!unlimited.per_host_enabled);
        assert!(!unlimited.start_args().contains(&"--per-host".to_owned()));
        loaded.save(temp.path()).unwrap();
        let saved: serde_json::Value =
            serde_json::from_slice(&fs::read(temp.path().join(FILE)).unwrap()).unwrap();
        for key in ["jobs", "per_host", "connections", "extract", "bandwidth"] {
            assert!(saved.get(key).is_some(), "{key}");
        }
        assert_eq!(saved["version"], VERSION);
    }

    #[test]
    fn parses_and_formats_bandwidth() {
        for (input, bytes, shown) in [
            ("0", 0, "0"),
            ("512KiB", 524_288, "512KiB"),
            (" 5 MB/s ", 5_000_000, "5MB"),
            ("1500", 1500, "1500"),
        ] {
            assert_eq!(rate(input).unwrap(), bytes);
            assert_eq!(show_rate(bytes), shown);
            assert_eq!(rate(&show_rate(bytes)).unwrap(), bytes);
        }
        for bad in [
            "",
            "-1",
            "5 parsecs",
            "99999999999999999999",
            "18446744073709551615GiB",
        ] {
            assert!(matches!(rate(bad), Err(Error::Bandwidth)));
        }
    }

    #[test]
    fn import_export_and_reset_only_change_the_form_until_saved() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let cli = Cli::isolated(&root);
        let (mut app, _) = crate::App::boot(cli.clone());
        let _ = app.update_settings(Msg::Jobs("6".into()));
        let _ = app.update_settings(Msg::Bandwidth("2MiB".into()));
        let _ = app.update_settings(Msg::Save);
        assert_eq!(app.cli.defaults.bandwidth, 2 << 20);
        assert_eq!(app.cli.defaults.limit_args(), ["limit", "2097152"]);
        let backup = root.join("backup.json");
        app.cli
            .defaults
            .export(&root.join("existing.json"))
            .unwrap();
        assert!(
            app.cli
                .defaults
                .export(&root.join("existing.json"))
                .is_err()
        );
        let _ = app.update_settings(Msg::Path(backup.display().to_string()));
        let _ = app.update_settings(Msg::Export);
        assert!(matches!(app.settings.notice, Some(Ok(_))));
        let _ = app.update_settings(Msg::Reset);
        assert_eq!(app.settings.values().unwrap(), Defaults::default());
        assert_eq!(app.cli.defaults.jobs, 6);
        let _ = app.update_settings(Msg::Import);
        assert_eq!(app.settings.values().unwrap(), app.cli.defaults);
        assert_eq!(app.settings.bandwidth, "2MiB");
        for bad in [
            b"{".to_vec(),
            b"{\"version\":9}".to_vec(),
            vec![b' '; 40_000],
        ] {
            fs::write(&backup, bad).unwrap();
            let _ = app.update_settings(Msg::Import);
            assert!(matches!(app.settings.notice, Some(Err(_))));
        }
        for path in ["relative.json", "/", ""] {
            let _ = app.update_settings(Msg::Path(path.into()));
            let _ = app.update_settings(Msg::Export);
            assert!(matches!(app.settings.notice, Some(Err(Error::Backup))));
        }
        let _ = app.update_settings(Msg::Bandwidth("fast".into()));
        let _ = app.update_settings(Msg::Save);
        assert!(matches!(app.settings.notice, Some(Err(Error::Bandwidth))));
        let (restored, _) = crate::App::boot(cli);
        assert_eq!(restored.cli.defaults.bandwidth, 2 << 20);
    }

    #[cfg(unix)]
    #[test]
    fn rechecks_destination_and_refuses_symlinked_settings() {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let state = root.join("state");
        let folder = root.join("downloads");
        fs::create_dir_all(folder.join("sub")).unwrap();
        let saved = Defaults {
            directory: folder.join("sub").display().to_string(),
            ..Defaults::default()
        };
        saved.save(&state).unwrap();
        let target = root.join("target");
        fs::rename(&folder, &target).unwrap();
        symlink(&target, &folder).unwrap();
        assert_eq!(
            Defaults::read(&state).unwrap().destination(&state),
            Err(cli::Error::Directory)
        );
        let file = state.join(FILE);
        let other = root.join("other");
        fs::rename(&file, &other).unwrap();
        symlink(&other, &file).unwrap();
        assert!(matches!(Defaults::read(&state), Err(Error::Storage)));
        assert!(Defaults::default().save(&state).is_err());
        assert!(file.is_symlink());
    }
}
