use crate::{App, Message};
use iced::{
    Alignment::Center,
    Element, Fill, Task,
    widget::{button, checkbox, column, container, pick_list, row, scrollable, text, text_input},
};
use serde::Deserialize;
use std::{collections::BTreeMap, path::PathBuf};

pub const QUALITY_OPTIONS: &[&str] = &[
    "best",
    "8k",
    "4k",
    "1440p",
    "1080p",
    "720p",
    "480p",
    "360p",
    "lowest",
    "compat_mp4",
    "audio_only",
];

pub const AUDIO_OPTIONS: &[&str] = &[
    "original", "mp3_320", "mp3_192", "mp3_128", "aac", "opus", "flac", "wav",
];

pub const COLLISION_OPTIONS: &[&str] = &["ask", "fail", "skip", "rename", "verify"];

#[derive(Clone, Debug, Deserialize)]
pub struct ToolInfoDto {
    pub available: bool,
    pub path: Option<PathBuf>,
    pub source: Option<String>,
    pub version: Option<String>,
    pub diagnostic: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct GpuDto {
    pub backends: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ToolSuiteDto {
    pub ytdlp: ToolInfoDto,
    pub ffmpeg: ToolInfoDto,
    pub ffprobe: ToolInfoDto,
    #[serde(default)]
    pub gpu: GpuDto,
}

#[derive(Clone, Debug, Deserialize)]
pub struct MediaFormatDto {
    pub height: Option<u32>,
    pub filesize: Option<u64>,
    pub filesize_approx: Option<u64>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct MediaInfoDto {
    pub extractor: String,
    pub media_id: String,
    pub public_url: String,
    pub title: String,
    pub uploader: Option<String>,
    pub duration_secs: Option<u64>,
    #[serde(default)]
    pub formats: Vec<MediaFormatDto>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PlaylistEntryDto {
    pub index: u32,
    pub extractor: String,
    pub media_id: String,
    pub public_url: String,
    pub title: String,
    pub duration_secs: Option<u64>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PlaylistInfoDto {
    pub title: String,
    #[serde(default)]
    pub entries: Vec<PlaylistEntryDto>,
}

#[derive(Clone, Debug)]
pub struct MediaEntry {
    pub extractor: String,
    pub media_id: String,
    pub public_url: String,
    pub title: String,
    pub uploader: Option<String>,
    pub duration_secs: Option<u64>,
    pub format_summary: String,
    pub quality: String,
    pub audio: String,
    pub subtitles: String,
    pub collision: String,
    pub package: String,
    pub selected: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct QueuedMediaDto {
    pub job_id: u64,
    pub extractor: String,
    pub media_id: String,
    pub public_url: String,
    pub title: String,
    pub duration_secs: Option<u64>,
    pub variant_key: String,
    pub playlist_id: Option<String>,
    pub playlist_index: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct MediaAddSpec {
    pub url: String,
    pub output_dir: String,
    pub quality: String,
    pub audio: String,
    pub subtitles: String,
    pub collision: String,
    pub package: String,
    pub playlist: bool,
    pub confirm_large: bool,
}

#[derive(Clone)]
pub enum Msg {
    UrlChanged(String),
    Analyze,
    AnalyzePlaylist,
    Inspected(Result<Box<MediaInfoDto>, String>),
    PlaylistInspected(Result<Box<PlaylistInfoDto>, String>),
    Toggle(usize, bool),
    SetQuality(usize, String),
    SetAudio(usize, String),
    BulkQuality(String),
    BulkAudio(String),
    BulkCollision(String),
    BulkSubtitles(String),
    BulkPackage(String),
    ApplyBulk,
    QueueSelected,
    Queued(Result<usize, String>),
    ClearEntries,
    CheckTools,
    ToolsChecked(Result<Box<ToolSuiteDto>, String>),
    RefreshQueued,
    QueuedListed(Result<Vec<QueuedMediaDto>, String>),
}

pub struct State {
    pub url: String,
    pub entries: Vec<MediaEntry>,
    pub bulk_quality: String,
    pub bulk_audio: String,
    pub bulk_collision: String,
    pub bulk_subtitles: String,
    pub bulk_package: String,
    pub mixed_prompt: bool,
    pub busy: bool,
    pub status: Option<String>,
    pub error: Option<String>,
    pub tools: Option<ToolSuiteDto>,
    pub queued_media: BTreeMap<u64, QueuedMediaDto>,
    pub last_auto_url: String,
}

impl Default for State {
    fn default() -> Self {
        Self {
            url: String::new(),
            entries: Vec::new(),
            bulk_quality: "best".to_owned(),
            bulk_audio: "original".to_owned(),
            bulk_collision: "ask".to_owned(),
            bulk_subtitles: String::new(),
            bulk_package: String::new(),
            mixed_prompt: false,
            busy: false,
            status: None,
            error: None,
            tools: None,
            queued_media: BTreeMap::new(),
            last_auto_url: String::new(),
        }
    }
}

impl State {
    pub fn is_mixed_playlist_url(raw: &str) -> bool {
        raw.contains("list=") && raw.contains("v=")
    }

    pub fn should_auto_analyze(&self, raw: &str, enabled: bool) -> bool {
        if !enabled || self.busy {
            return false;
        }
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed == self.last_auto_url {
            return false;
        }
        reqwest::Url::parse(trimmed)
            .is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.has_host())
    }

    pub fn tool_summary(&self) -> (&'static str, bool) {
        let Some(suite) = &self.tools else {
            return ("Media tools", true);
        };
        if suite.ytdlp.available && suite.ffmpeg.available && suite.ffprobe.available {
            ("Media: ready", true)
        } else {
            ("Media: missing tools", false)
        }
    }

    pub fn apply_queued_list(&mut self, items: Vec<QueuedMediaDto>) {
        self.queued_media = items.into_iter().map(|item| (item.job_id, item)).collect();
    }

    pub fn entry_from_info(info: MediaInfoDto, default_quality: &str) -> MediaEntry {
        let best_h = info
            .formats
            .iter()
            .filter_map(|f| f.height)
            .max()
            .map_or_else(|| "audio/other".to_owned(), |h| format!("{h}p"));
        let est = info
            .formats
            .iter()
            .filter_map(|f| f.filesize.or(f.filesize_approx))
            .max()
            .map_or_else(|| "size unknown".to_owned(), format_bytes);
        let summary = format!("{} formats, max {best_h}, {est}", info.formats.len());
        MediaEntry {
            extractor: info.extractor,
            media_id: info.media_id,
            public_url: info.public_url,
            title: info.title,
            uploader: info.uploader,
            duration_secs: info.duration_secs,
            format_summary: summary,
            quality: default_quality.to_owned(),
            audio: "original".to_owned(),
            subtitles: String::new(),
            collision: "ask".to_owned(),
            package: String::new(),
            selected: true,
        }
    }

    fn apply_inspected(&mut self, res: Result<Box<MediaInfoDto>, String>) {
        self.busy = false;
        match res {
            Ok(info) => {
                let entry = Self::entry_from_info(*info, &self.bulk_quality);
                if !self
                    .entries
                    .iter()
                    .any(|e| e.extractor == entry.extractor && e.media_id == entry.media_id)
                {
                    self.entries.push(entry);
                }
                self.error = None;
                self.status = Some("Media analyzed and ready to queue.".to_owned());
            }
            Err(err) => self.error = Some(err),
        }
    }

    fn apply_playlist(&mut self, res: Result<Box<PlaylistInfoDto>, String>) {
        self.busy = false;
        match res {
            Ok(pl) => {
                let count = pl.entries.len();
                for item in pl.entries {
                    if !self
                        .entries
                        .iter()
                        .any(|e| e.extractor == item.extractor && e.media_id == item.media_id)
                    {
                        self.entries.push(MediaEntry {
                            extractor: item.extractor,
                            media_id: item.media_id,
                            public_url: item.public_url,
                            title: format!("{:03} - {}", item.index, item.title),
                            uploader: None,
                            duration_secs: item.duration_secs,
                            format_summary: format!("Playlist: {}", pl.title),
                            quality: self.bulk_quality.clone(),
                            audio: self.bulk_audio.clone(),
                            subtitles: self.bulk_subtitles.clone(),
                            collision: self.bulk_collision.clone(),
                            package: pl.title.clone(),
                            selected: true,
                        });
                    }
                }
                self.error = None;
                self.status = Some(format!("Loaded {count} playlist item(s)."));
            }
            Err(err) => self.error = Some(err),
        }
    }

    fn apply_bulk(&mut self) {
        for entry in &mut self.entries {
            if entry.selected {
                entry.quality.clone_from(&self.bulk_quality);
                entry.audio.clone_from(&self.bulk_audio);
                entry.collision.clone_from(&self.bulk_collision);
                entry.subtitles.clone_from(&self.bulk_subtitles);
                if !self.bulk_package.trim().is_empty() {
                    entry.package.clone_from(&self.bulk_package);
                }
            }
        }
        self.status = Some("Applied bulk media settings to selected entries.".to_owned());
    }
}

fn format_bytes(bytes: u64) -> String {
    const GIB: u64 = 1 << 30;
    const MIB: u64 = 1 << 20;
    const KIB: u64 = 1 << 10;
    if bytes >= GIB {
        format!("{}.{} GiB", bytes / GIB, (bytes % GIB) * 10 / GIB)
    } else if bytes >= MIB {
        format!("{}.{} MiB", bytes / MIB, (bytes % MIB) * 10 / MIB)
    } else if bytes >= KIB {
        format!("{}.{} KiB", bytes / KIB, (bytes % KIB) * 10 / KIB)
    } else {
        format!("{bytes} B")
    }
}

pub fn format_duration_display(secs: Option<u64>) -> String {
    format_duration(secs)
}

fn format_duration(secs: Option<u64>) -> String {
    let Some(s) = secs else {
        return "--:--".to_owned();
    };
    let h = s / 3600;
    let m = (s % 3600) / 60;
    let rem = s % 60;
    if h > 0 {
        format!("{h}:{m:02}:{rem:02}")
    } else {
        format!("{m:02}:{rem:02}")
    }
}

impl App {
    pub(crate) fn update_media(&mut self, msg: Msg) -> Task<Message> {
        match msg {
            Msg::UrlChanged(v) => {
                self.media.mixed_prompt = State::is_mixed_playlist_url(&v);
                let auto = self
                    .media
                    .should_auto_analyze(&v, self.settings.auto_analyze_paste());
                self.media.url = v;
                if auto {
                    self.media.last_auto_url = self.media.url.trim().to_owned();
                    return self.start_media_inspect(false);
                }
            }
            Msg::Analyze => return self.start_media_inspect(false),
            Msg::AnalyzePlaylist => return self.start_media_inspect(true),
            Msg::Inspected(res) => self.media.apply_inspected(res),
            Msg::PlaylistInspected(res) => self.media.apply_playlist(res),
            Msg::Toggle(idx, val) => {
                if let Some(entry) = self.media.entries.get_mut(idx) {
                    entry.selected = val;
                }
            }
            Msg::SetQuality(idx, q) => {
                if let Some(entry) = self.media.entries.get_mut(idx) {
                    entry.quality = q;
                }
            }
            Msg::SetAudio(idx, a) => {
                if let Some(entry) = self.media.entries.get_mut(idx) {
                    entry.audio = a;
                }
            }
            Msg::BulkQuality(q) => self.media.bulk_quality = q,
            Msg::BulkAudio(a) => self.media.bulk_audio = a,
            Msg::BulkCollision(c) => self.media.bulk_collision = c,
            Msg::BulkSubtitles(s) => self.media.bulk_subtitles = s,
            Msg::BulkPackage(p) => self.media.bulk_package = p,
            Msg::ApplyBulk => self.media.apply_bulk(),
            Msg::QueueSelected => return self.queue_selected_media(),
            Msg::Queued(res) => {
                self.media.busy = false;
                match res {
                    Ok(count) => {
                        self.media.entries.retain(|e| !e.selected);
                        self.media.error = None;
                        self.media.status = Some(format!("Queued {count} media job(s)."));
                        return self.refresh();
                    }
                    Err(err) => self.media.error = Some(err),
                }
            }
            Msg::ClearEntries => {
                self.media.entries.clear();
                self.media.status = None;
                self.media.error = None;
            }
            Msg::CheckTools => {
                let cli = self.cli.clone();
                return Task::perform(
                    async move {
                        let raw = cli.tools_doctor().await.map_err(|e| e.to_string())?;
                        serde_json::from_str::<ToolSuiteDto>(&raw)
                            .map(Box::new)
                            .map_err(|e| e.to_string())
                    },
                    |r| Message::Media(Msg::ToolsChecked(r)),
                );
            }
            Msg::ToolsChecked(res) => match res {
                Ok(suite) => {
                    self.media.tools = Some(*suite);
                    self.media.error = None;
                }
                Err(err) => self.media.error = Some(err),
            },
            Msg::RefreshQueued => {
                let cli = self.cli.clone();
                return Task::perform(
                    async move {
                        let raw = cli.media_list().await.map_err(|e| e.to_string())?;
                        serde_json::from_str::<Vec<QueuedMediaDto>>(&raw).map_err(|e| e.to_string())
                    },
                    |r| Message::Media(Msg::QueuedListed(r)),
                );
            }
            Msg::QueuedListed(Ok(items)) => self.media.apply_queued_list(items),
            Msg::QueuedListed(Err(_)) => (),
        }
        Task::none()
    }

    fn start_media_inspect(&mut self, as_playlist: bool) -> Task<Message> {
        let url = self.media.url.trim().to_owned();
        if url.is_empty() {
            self.media.error = Some("Enter a public media URL to analyze.".to_owned());
            return Task::none();
        }
        self.media.busy = true;
        self.media.error = None;
        self.media.status = Some("Analyzing media with yt-dlp...".to_owned());
        let cli = self.cli.clone();
        if as_playlist {
            Task::perform(
                async move {
                    let raw = cli
                        .media_playlist(&url, None, true)
                        .await
                        .map_err(|e| e.to_string())?;
                    serde_json::from_str::<PlaylistInfoDto>(&raw)
                        .map(Box::new)
                        .map_err(|e| e.to_string())
                },
                |r| Message::Media(Msg::PlaylistInspected(r)),
            )
        } else {
            Task::perform(
                async move {
                    let raw = cli.media_inspect(&url).await.map_err(|e| e.to_string())?;
                    serde_json::from_str::<MediaInfoDto>(&raw)
                        .map(Box::new)
                        .map_err(|e| e.to_string())
                },
                |r| Message::Media(Msg::Inspected(r)),
            )
        }
    }

    fn queue_selected_media(&mut self) -> Task<Message> {
        let out_dir = self.settings.download_directory();
        if out_dir.trim().is_empty() {
            self.media.error =
                Some("Set a default download directory in Settings before queueing.".to_owned());
            return Task::none();
        }
        let specs: Vec<MediaAddSpec> = self
            .media
            .entries
            .iter()
            .filter(|e| e.selected)
            .map(|e| MediaAddSpec {
                url: e.public_url.clone(),
                output_dir: out_dir.clone(),
                quality: e.quality.clone(),
                audio: e.audio.clone(),
                subtitles: e.subtitles.clone(),
                collision: e.collision.clone(),
                package: e.package.clone(),
                playlist: false,
                confirm_large: false,
            })
            .collect();
        if specs.is_empty() {
            self.media.error = Some("Select at least one media entry to queue.".to_owned());
            return Task::none();
        }
        self.media.busy = true;
        let cli = self.cli.clone();
        Task::perform(
            async move {
                let mut count = 0usize;
                for spec in specs {
                    cli.media_add(&spec).await.map_err(|e| e.to_string())?;
                    count += 1;
                }
                Ok(count)
            },
            |r| Message::Media(Msg::Queued(r)),
        )
    }

    pub(crate) fn media_grabber(&self) -> Element<'_, Message> {
        let m = &self.media;
        let mut bar = row![
            text_input("Paste media or playlist URL (yt-dlp)", &m.url)
                .on_input(|v| Message::Media(Msg::UrlChanged(v)))
                .width(Fill),
            button("Analyze Media")
                .on_press_maybe((!m.busy).then_some(Message::Media(Msg::Analyze))),
            button("Analyze Playlist")
                .on_press_maybe((!m.busy).then_some(Message::Media(Msg::AnalyzePlaylist))),
        ]
        .spacing(8)
        .align_y(Center);
        if m.mixed_prompt {
            bar = bar.push(text("Mixed video+playlist URL (default: single)").size(12));
        }

        let bulk_bar = row![
            pick_list(QUALITY_OPTIONS, Some(m.bulk_quality.as_str()), |v| {
                Message::Media(Msg::BulkQuality(v.to_owned()))
            }),
            pick_list(AUDIO_OPTIONS, Some(m.bulk_audio.as_str()), |v| {
                Message::Media(Msg::BulkAudio(v.to_owned()))
            }),
            pick_list(COLLISION_OPTIONS, Some(m.bulk_collision.as_str()), |v| {
                Message::Media(Msg::BulkCollision(v.to_owned()))
            }),
            text_input("Subtitles (e.g. en,de)", &m.bulk_subtitles)
                .on_input(|v| Message::Media(Msg::BulkSubtitles(v)))
                .width(150),
            text_input("Package", &m.bulk_package)
                .on_input(|v| Message::Media(Msg::BulkPackage(v)))
                .width(140),
            button("Apply to selected").on_press(Message::Media(Msg::ApplyBulk)),
            button("Queue selected").on_press_maybe(
                (!m.busy && !m.entries.is_empty()).then_some(Message::Media(Msg::QueueSelected))
            ),
            button("Clear").on_press(Message::Media(Msg::ClearEntries)),
        ]
        .spacing(8)
        .align_y(Center)
        .wrap();

        let mut list = column![].spacing(6);
        for (idx, entry) in m.entries.iter().enumerate() {
            let author = entry.uploader.as_deref().unwrap_or(&entry.extractor);
            let line = row![
                checkbox(entry.selected).on_toggle(move |v| Message::Media(Msg::Toggle(idx, v))),
                column![
                    text(format!(
                        "{} [{}]",
                        entry.title,
                        format_duration(entry.duration_secs)
                    ))
                    .size(14),
                    text(format!("{author} • {}", entry.format_summary)).size(12),
                ]
                .width(Fill),
                pick_list(QUALITY_OPTIONS, Some(entry.quality.as_str()), move |v| {
                    Message::Media(Msg::SetQuality(idx, v.to_owned()))
                }),
                pick_list(AUDIO_OPTIONS, Some(entry.audio.as_str()), move |v| {
                    Message::Media(Msg::SetAudio(idx, v.to_owned()))
                }),
            ]
            .spacing(8)
            .align_y(Center);
            list = list.push(container(line).style(container::bordered_box).padding(8));
        }

        let mut panel = column![
            text("Media Grabber (yt-dlp + FFmpeg)").size(16),
            bar,
            bulk_bar
        ]
        .spacing(8);
        if let Some(status) = &m.status {
            panel = panel.push(text(status).size(13));
        }
        if let Some(err) = &m.error {
            panel = panel.push(
                container(text(err).size(13))
                    .style(container::danger)
                    .padding(6),
            );
        }
        panel = panel.push(scrollable(list).height(180));
        container(panel)
            .style(container::bordered_box)
            .padding(12)
            .width(Fill)
            .into()
    }

    pub(crate) fn media_tools_panel(&self) -> Element<'_, Message> {
        let mut col = column![
            row![
                text("Media Tools (yt-dlp / FFmpeg / FFprobe)").size(16),
                button("Test & Diagnose Tools").on_press(Message::Media(Msg::CheckTools)),
            ]
            .spacing(12)
            .align_y(Center),
        ]
        .spacing(8);
        if let Some(suite) = &self.media.tools {
            for (name, info) in [
                ("yt-dlp", &suite.ytdlp),
                ("ffmpeg", &suite.ffmpeg),
                ("ffprobe", &suite.ffprobe),
            ] {
                let state = if info.available {
                    "Available"
                } else {
                    "Missing"
                };
                let ver = info.version.as_deref().unwrap_or("-");
                let src = info.source.as_deref().unwrap_or("-");
                let path = info
                    .path
                    .as_ref()
                    .map_or_else(|| "-".to_owned(), |p| p.display().to_string());
                col = col.push(
                    text(format!(
                        "{name}: {state} | version={ver} | source={src} | {path}"
                    ))
                    .size(13),
                );
                if let Some(diag) = &info.diagnostic {
                    col = col.push(text(format!("  {diag}")).size(12));
                }
            }
            if !suite.gpu.backends.is_empty() {
                col = col.push(
                    text(format!(
                        "GPU transcode encoders: {}",
                        suite.gpu.backends.join(", ")
                    ))
                    .size(13),
                );
            }
        } else {
            col = col.push(
                text("Click 'Test & Diagnose Tools' to verify yt-dlp, FFmpeg and FFprobe.")
                    .size(13),
            );
        }
        container(col)
            .style(container::bordered_box)
            .padding(12)
            .width(Fill)
            .into()
    }
}

pub fn format_media_add_args(spec: &MediaAddSpec) -> Vec<String> {
    let mut args = vec![
        "media".to_owned(),
        "add".to_owned(),
        spec.url.clone(),
        "--output-dir".to_owned(),
        spec.output_dir.clone(),
        "--quality".to_owned(),
        spec.quality.clone(),
        "--audio".to_owned(),
        spec.audio.clone(),
        "--collision".to_owned(),
        spec.collision.clone(),
        "--json".to_owned(),
    ];
    if !spec.subtitles.trim().is_empty() {
        args.push("--subtitles".to_owned());
        args.push(spec.subtitles.trim().to_owned());
    }
    if !spec.package.trim().is_empty() {
        args.push("--package".to_owned());
        args.push(spec.package.trim().to_owned());
    }
    if spec.playlist {
        args.push("--playlist".to_owned());
    }
    if spec.confirm_large {
        args.push("--confirm-large".to_owned());
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_url_and_bulk_edit_behavior() {
        assert!(State::is_mixed_playlist_url(
            "https://www.youtube.com/watch?v=abc&list=PL1"
        ));
        assert!(!State::is_mixed_playlist_url(
            "https://www.youtube.com/watch?v=abc"
        ));
        let mut state = State::default();
        state.apply_inspected(Ok(Box::new(MediaInfoDto {
            extractor: "Synthetic".to_owned(),
            media_id: "m1".to_owned(),
            public_url: "https://example.org/m1".to_owned(),
            title: "Clip".to_owned(),
            uploader: Some("Author".to_owned()),
            duration_secs: Some(95),
            formats: vec![MediaFormatDto {
                height: Some(1080),
                filesize: Some(2 * 1024 * 1024),
                filesize_approx: None,
            }],
        })));
        assert_eq!(state.entries.len(), 1);
        assert!(state.entries[0].format_summary.contains("1080p"));
        state.bulk_quality = "720p".to_owned();
        state.bulk_audio = "mp3_320".to_owned();
        state.apply_bulk();
        assert_eq!(state.entries[0].quality, "720p");
        assert_eq!(state.entries[0].audio, "mp3_320");
    }

    #[test]
    fn auto_analyze_tool_summary_and_queued_media_mapping() {
        let mut state = State::default();
        assert_eq!(state.tool_summary(), ("Media tools", true));
        assert!(!state.should_auto_analyze("https://example.invalid/watch?v=1", false));
        assert!(state.should_auto_analyze("https://example.invalid/watch?v=1", true));
        assert!(!state.should_auto_analyze("not-a-url", true));
        state.last_auto_url = "https://example.invalid/watch?v=1".to_owned();
        assert!(!state.should_auto_analyze("https://example.invalid/watch?v=1", true));

        state.tools = Some(ToolSuiteDto {
            ytdlp: ToolInfoDto {
                available: false,
                path: None,
                source: None,
                version: None,
                diagnostic: Some("missing".to_owned()),
            },
            ffmpeg: ToolInfoDto {
                available: true,
                path: None,
                source: None,
                version: None,
                diagnostic: None,
            },
            ffprobe: ToolInfoDto {
                available: true,
                path: None,
                source: None,
                version: None,
                diagnostic: None,
            },
            gpu: GpuDto::default(),
        });
        assert_eq!(state.tool_summary(), ("Media: missing tools", false));

        state.apply_queued_list(vec![QueuedMediaDto {
            job_id: 7,
            extractor: "generic".to_owned(),
            media_id: "clip7".to_owned(),
            public_url: "http://127.0.0.1:9/clip7.mp4".to_owned(),
            title: "Demo Clip".to_owned(),
            duration_secs: Some(65),
            variant_key: "best|original".to_owned(),
            playlist_id: Some("PL1".to_owned()),
            playlist_index: Some(2),
        }]);
        assert_eq!(
            state.queued_media.get(&7).map(|m| m.title.as_str()),
            Some("Demo Clip")
        );
        assert_eq!(format_duration_display(Some(65)), "01:05");
    }
}

#[cfg(test)]
mod cli_integration_tests {
    use super::*;
    use crate::{cli::Cli, model::Command};
    use std::{
        fs,
        io::{Read, Write},
        net::TcpListener,
        path::Path,
        process::Command as OsCommand,
        sync::Arc,
        thread,
    };
    use tempfile::TempDir;

    fn spawn_synthetic_mp4_server(dir: &Path) -> Option<u16> {
        let src = dir.join("src.mp4");
        let generated = OsCommand::new("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=1:size=320x240:rate=25",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=1",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-shortest",
            ])
            .arg(&src)
            .status();
        assert!(
            generated
                .as_ref()
                .is_ok_and(std::process::ExitStatus::success)
        );
        let listener = TcpListener::bind("127.0.0.1:0").ok()?;
        let port = listener.local_addr().ok()?.port();
        let data = Arc::new(fs::read(&src).unwrap_or_default());
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let data = Arc::clone(&data);
                thread::spawn(move || {
                    let mut s = stream;
                    let mut buf = [0u8; 2048];
                    let _ = s.read(&mut buf);
                    let hdr = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: video/mp4\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        data.len()
                    );
                    let _ = s.write_all(hdr.as_bytes());
                    let _ = s.write_all(&data);
                });
            }
        });
        Some(port)
    }

    #[test]
    #[ignore = "requires JD_DESKTOP_TEST_CLI pointing at a built jd-cli"]
    fn desktop_media_end_to_end_via_cli() {
        let Ok(bin) = std::env::var("JD_DESKTOP_TEST_CLI") else {
            return;
        };
        let Ok(tmp) = TempDir::new() else {
            return;
        };
        let state = tmp.path().join("state");
        let downloads = tmp.path().join("downloads");
        assert!(fs::create_dir_all(&state).is_ok());
        assert!(fs::create_dir_all(&downloads).is_ok());
        let Some(port) = spawn_synthetic_mp4_server(tmp.path()) else {
            return;
        };
        let cli = Cli::with_program(PathBuf::from(bin), state);
        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return;
        };
        rt.block_on(async {
            let doctor_raw = cli.tools_doctor().await;
            assert!(doctor_raw.is_ok());
            let Ok(doctor_raw) = doctor_raw else { return };
            let suite: Result<ToolSuiteDto, _> = serde_json::from_str(&doctor_raw);
            assert!(
                suite
                    .as_ref()
                    .is_ok_and(|s| s.ytdlp.available && s.ffmpeg.available && s.ffprobe.available)
            );
            let url = format!("http://127.0.0.1:{port}/desktop-clip.mp4");
            let inspect_raw = cli.media_inspect(&url).await;
            assert!(inspect_raw.is_ok());
            let Ok(inspect_raw) = inspect_raw else { return };
            let Ok(info) = serde_json::from_str::<MediaInfoDto>(&inspect_raw) else {
                return;
            };
            let entry = State::entry_from_info(info, "best");
            let spec = MediaAddSpec {
                url: entry.public_url,
                output_dir: downloads.to_string_lossy().into_owned(),
                quality: entry.quality,
                audio: entry.audio,
                subtitles: String::new(),
                collision: "fail".to_owned(),
                package: "DesktopMedia".to_owned(),
                playlist: false,
                confirm_large: false,
            };
            assert!(cli.media_add(&spec).await.is_ok());
            let listed_raw = cli.media_list().await;
            assert!(listed_raw.is_ok());
            let listed: Vec<QueuedMediaDto> =
                serde_json::from_str(&listed_raw.unwrap_or_default()).unwrap_or_default();
            assert_eq!(listed.len(), 1);
            assert_eq!(listed[0].job_id, 1);
            assert!(cli.run(Command::Start, String::new()).await.is_ok());
            assert!(downloads.join("desktop-clip.mp4").is_file());
            let history = cli.history().await;
            assert!(
                history
                    .as_ref()
                    .is_ok_and(|h| h.iter().any(|j| j.state == "Completed"))
            );
        });
    }

    #[test]
    #[ignore = "requires JD_DESKTOP_TEST_CLI pointing at a built jd-cli"]
    fn desktop_missing_tools_reports_doctor_and_preserves_native_download() {
        let Ok(bin) = std::env::var("JD_DESKTOP_TEST_CLI") else {
            return;
        };
        let Ok(tmp) = TempDir::new() else {
            return;
        };
        let state = tmp.path().join("state");
        let downloads = tmp.path().join("downloads");
        assert!(fs::create_dir_all(&state).is_ok());
        assert!(fs::create_dir_all(&downloads).is_ok());
        let settings_json = serde_json::json!({
            "version": 3,
            "extract": false,
            "jobs": 1,
            "per_host": 1,
            "connections": 1,
            "directory": downloads.to_string_lossy(),
            "bandwidth": 0,
            "network": [10, 30, 3, 5],
            "ytdlp_path": "/nonexistent/desktop-ytdlp",
            "ffmpeg_path": "/nonexistent/desktop-ffmpeg",
            "ffprobe_path": "/nonexistent/desktop-ffprobe",
            "auto_analyze_paste": false
        });
        assert!(
            fs::write(
                state.join("desktop-settings.json"),
                settings_json.to_string()
            )
            .is_ok()
        );

        let payload = b"desktop-native-survives-missing-media-tools".to_vec();
        let Ok(listener) = TcpListener::bind("127.0.0.1:0") else {
            return;
        };
        let Ok(addr) = listener.local_addr() else {
            return;
        };
        let body = Arc::new(payload.clone());
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let body = Arc::clone(&body);
                thread::spawn(move || {
                    let mut s = stream;
                    let mut buf = [0u8; 1024];
                    let _ = s.read(&mut buf);
                    let hdr = format!(
                        "HTTP/1.1 200 OK
Content-Type: application/octet-stream
Content-Length: {}
Connection: close

",
                        body.len()
                    );
                    let _ = s.write_all(hdr.as_bytes());
                    let _ = s.write_all(&body);
                });
            }
        });

        let cli = Cli::with_program(PathBuf::from(bin), state);
        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return;
        };
        rt.block_on(async {
            let doctor_raw = cli.tools_doctor().await.unwrap_or_default();
            let suite: Result<ToolSuiteDto, _> = serde_json::from_str(&doctor_raw);
            assert!(
                suite.as_ref().is_ok_and(|s| !s.ytdlp.available
                    && !s.ffmpeg.available
                    && !s.ffprobe.available)
            );
            let url = format!("http://127.0.0.1:{}/native.bin", addr.port());
            let dest = downloads.join("native.bin");
            let dest_str = dest.to_string_lossy().into_owned();
            assert!(
                cli.call(
                    &["add", &url, "--output", &dest_str],
                    None,
                    crate::cli::Error::Promote,
                )
                .await
                .is_ok()
            );
            assert!(cli.run(Command::Start, String::new()).await.is_ok());
            assert_eq!(fs::read(&dest).unwrap_or_default(), payload);
        });
    }

    #[test]
    #[ignore = "requires JD_DESKTOP_TEST_CLI pointing at a built jd-cli"]
    fn desktop_mixed_links_and_live_queue_controls_via_cli() {
        let Ok(bin) = std::env::var("JD_DESKTOP_TEST_CLI") else {
            return;
        };
        let Ok(tmp) = TempDir::new() else {
            return;
        };
        let state = tmp.path().join("state");
        let downloads = tmp.path().join("downloads");
        assert!(fs::create_dir_all(&state).is_ok());
        assert!(fs::create_dir_all(&downloads).is_ok());
        let Some(media_port) = spawn_synthetic_mp4_server(tmp.path()) else {
            return;
        };
        let native_payload = b"mixed-native-file-bytes-9876543210".to_vec();
        let Ok(listener) = TcpListener::bind("127.0.0.1:0") else {
            return;
        };
        let Ok(native_port) = listener.local_addr().map(|a| a.port()) else {
            return;
        };
        let body = Arc::new(native_payload.clone());
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let body = Arc::clone(&body);
                thread::spawn(move || {
                    let mut s = stream;
                    let mut buf = [0u8; 1024];
                    let _ = s.read(&mut buf);
                    let hdr = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = s.write_all(hdr.as_bytes());
                    let _ = s.write_all(&body);
                });
            }
        });

        let cli = Cli::with_program(PathBuf::from(bin), state);
        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return;
        };
        rt.block_on(async {
            let status_empty = cli
                .queue_command(&["status".to_owned(), "--json".to_owned()])
                .await;
            assert!(status_empty.is_ok());

            let native_url = format!("http://127.0.0.1:{native_port}/mixed.bin");
            let native_dest = downloads.join("mixed.bin");
            let native_dest_str = native_dest.to_string_lossy().into_owned();
            assert!(
                cli.call(
                    &["add", &native_url, "--output", &native_dest_str],
                    None,
                    crate::cli::Error::Promote,
                )
                .await
                .is_ok()
            );

            let media_url = format!("http://127.0.0.1:{media_port}/mixed-clip.mp4");
            let spec = MediaAddSpec {
                url: media_url,
                output_dir: downloads.to_string_lossy().into_owned(),
                quality: "best".to_owned(),
                audio: "original".to_owned(),
                subtitles: String::new(),
                collision: "fail".to_owned(),
                package: "MixedPkg".to_owned(),
                playlist: false,
                confirm_large: false,
            };
            assert!(cli.media_add(&spec).await.is_ok());

            assert!(
                cli.queue_command(&["priority".to_owned(), "2".to_owned(), "3".to_owned()])
                    .await
                    .is_ok()
            );
            assert!(
                cli.queue_command(&["stop-mark".to_owned(), "job".to_owned(), "2".to_owned()])
                    .await
                    .is_ok()
            );
            assert!(cli.queue_command(&["pause".to_owned()]).await.is_ok());
            assert!(cli.queue_command(&["resume".to_owned()]).await.is_ok());
            let qstatus = cli
                .queue_command(&["status".to_owned(), "--json".to_owned()])
                .await
                .unwrap_or_default();
            let qjson: serde_json::Value =
                serde_json::from_str(&qstatus).unwrap_or(serde_json::Value::Null);
            assert_eq!(qjson["initialized"], serde_json::json!(true));
            assert!(qjson["pending_commands"].as_u64().is_some_and(|n| n >= 4));

            assert!(cli.run(Command::Start, String::new()).await.is_ok());
            assert_eq!(fs::read(&native_dest).unwrap_or_default(), native_payload);
            assert!(downloads.join("mixed-clip.mp4").is_file());
        });
    }
}
