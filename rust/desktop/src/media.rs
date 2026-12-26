use crate::{App, Message};
use iced::{
    Alignment::Center,
    Element, Fill, Task,
    widget::{button, column, container, row, text},
};
use serde::Deserialize;
use std::{collections::BTreeMap, path::PathBuf};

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

#[derive(Clone)]
pub enum Msg {
    CheckTools,
    ToolsChecked(Result<Box<ToolSuiteDto>, String>),
    RefreshQueued,
    QueuedListed(Result<Vec<QueuedMediaDto>, String>),
}

#[derive(Default)]
pub struct State {
    pub busy: bool,
    pub error: Option<String>,
    pub tools: Option<ToolSuiteDto>,
    pub queued_media: BTreeMap<u64, QueuedMediaDto>,
    pub last_auto_url: String,
}

impl State {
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

#[cfg(test)]
mod tests {
    use super::*;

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

    #[derive(Clone, Debug, Deserialize)]
    struct MediaInfoDto {
        public_url: String,
    }

    struct MediaEntry {
        public_url: String,
        quality: String,
        audio: String,
    }

    #[derive(Clone, Debug)]
    struct MediaAddSpec {
        url: String,
        output_dir: String,
        quality: String,
        audio: String,
        subtitles: String,
        collision: String,
        package: String,
        playlist: bool,
        confirm_large: bool,
    }

    fn entry_from_info(info: MediaInfoDto, default_quality: &str) -> MediaEntry {
        MediaEntry {
            public_url: info.public_url,
            quality: default_quality.to_owned(),
            audio: "original".to_owned(),
        }
    }

    fn format_media_add_args(spec: &MediaAddSpec) -> Vec<String> {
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

    async fn media_inspect(cli: &Cli, url: &str) -> Result<String, crate::cli::Error> {
        cli.call(
            &["media", "inspect", url, "--json"],
            None,
            crate::cli::Error::Grab,
        )
        .await
    }

    async fn media_add(cli: &Cli, spec: &MediaAddSpec) -> Result<String, crate::cli::Error> {
        let owned = format_media_add_args(spec);
        let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
        cli.call(&refs, None, crate::cli::Error::Promote).await
    }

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
            let inspect_raw = media_inspect(&cli, &url).await;
            assert!(inspect_raw.is_ok());
            let Ok(inspect_raw) = inspect_raw else { return };
            let Ok(info) = serde_json::from_str::<MediaInfoDto>(&inspect_raw) else {
                return;
            };
            let entry = entry_from_info(info, "best");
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
            assert!(media_add(&cli, &spec).await.is_ok());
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
            assert!(media_add(&cli, &spec).await.is_ok());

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
