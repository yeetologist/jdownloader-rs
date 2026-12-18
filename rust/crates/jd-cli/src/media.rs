use crate::Error;
use jd_download::{
    catalog::{Catalog, Job, MediaJobRecord, MediaJobSpec, State},
    checkpoint::JobId,
    monitor::Monitor,
    packages::{Package, Packages},
    signals::{self, Signal},
};
use jd_form::cancel::CancelToken;
use jd_media::{
    ffmpeg::{self, MetadataTags, TranscodeOptions},
    metadata::{
        TemplateConfig, TemplateContext, contain_path, inspect_media, render_relative_path,
    },
    playlist::{MixedUrlPolicy, PlaylistOrder, PlaylistRequest, inspect_playlist},
    probe::probe_file,
    select::{AudioFormat, MediaPreferences, QualityPreset, SubtitleOptions},
    tools::{ToolOverrides, ToolSuite, default_managed_dir, discover_suite},
    transfer::{CollisionPolicy, StageProgress, TransferRequest, run_transfer},
};
use serde::{Deserialize, Serialize};
use std::{
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::sync::Semaphore;

#[derive(Clone, Debug, Default, Deserialize)]
struct SettingsToolPaths {
    #[serde(rename = "ytdlp_path")]
    ytdlp: Option<String>,
    #[serde(rename = "ffmpeg_path")]
    ffmpeg: Option<String>,
    #[serde(rename = "ffprobe_path")]
    ffprobe: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StoredMediaPrefs {
    pub preferences: MediaPreferences,
    pub template: Option<String>,
    pub collision: CollisionPolicy,
    pub destination_root: PathBuf,
    pub uploader: Option<String>,
    pub ext: String,
    pub playlist_title: Option<String>,
    pub estimated_bytes: Option<u64>,
}

#[derive(Clone, Debug)]
pub enum MediaCommand {
    ToolsStatus {
        json: bool,
    },
    ToolsDoctor {
        json: bool,
    },
    Inspect {
        url: String,
        json: bool,
    },
    Formats {
        url: String,
        json: bool,
    },
    Probe {
        path: PathBuf,
        json: bool,
    },
    List {
        json: bool,
    },
    Playlist {
        url: String,
        range: Option<String>,
        max_items: usize,
        filter: Option<String>,
        reverse: bool,
        confirm_large: bool,
        single: bool,
        json: bool,
    },
    Add(AddMediaArgs),
    Local(LocalMediaOp),
}

#[derive(Clone, Debug)]
pub struct AddMediaArgs {
    pub url: String,
    pub output_dir: PathBuf,
    pub quality: QualityPreset,
    pub audio: AudioFormat,
    pub subtitles: SubtitleOptions,
    pub playlist: bool,
    pub range: Option<String>,
    pub confirm_large: bool,
    pub template: Option<String>,
    pub collision: CollisionPolicy,
    pub package: Option<String>,
    pub json: bool,
}

#[derive(Clone, Debug)]
pub enum LocalMediaOp {
    Inspect {
        input: PathBuf,
        json: bool,
    },
    Remux {
        input: PathBuf,
        output: PathBuf,
    },
    Extract {
        input: PathBuf,
        output: PathBuf,
        codec: Option<String>,
        bitrate: Option<String>,
    },
    Merge {
        video: PathBuf,
        audio: PathBuf,
        output: PathBuf,
    },
    Metadata {
        input: PathBuf,
        output: PathBuf,
        tags: MetadataTags,
    },
    Convert {
        input: PathBuf,
        output: PathBuf,
        opts: TranscodeOptions,
    },
}

pub struct MediaExecutionGates {
    pub remux: Semaphore,
    pub transcode: Semaphore,
}

impl Default for MediaExecutionGates {
    fn default() -> Self {
        Self {
            remux: Semaphore::new(2),
            transcode: Semaphore::new(1),
        }
    }
}

pub fn load_tool_overrides(root: &Path) -> ToolOverrides {
    let from_file: SettingsToolPaths = fs::read_to_string(root.join("desktop-settings.json"))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    let pick = |env_key: &str, cfg_val: Option<String>| -> Option<PathBuf> {
        env::var_os(env_key)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| cfg_val.filter(|s| !s.trim().is_empty()).map(PathBuf::from))
    };
    ToolOverrides {
        ytdlp: pick("JD_YTDLP", from_file.ytdlp),
        ffmpeg: pick("JD_FFMPEG", from_file.ffmpeg),
        ffprobe: pick("JD_FFPROBE", from_file.ffprobe),
        managed_dir: Some(default_managed_dir(root)),
    }
}

pub fn parse_command(
    args: &mut impl Iterator<Item = OsString>,
) -> Result<Option<(Option<PathBuf>, MediaCommand)>, Error> {
    let collected: Vec<OsString> = args.collect();
    let mut idx = 0;
    let mut state = None;
    if collected.get(idx).and_then(|s| s.to_str()) == Some("--state") {
        idx += 1;
        let dir = collected.get(idx).ok_or(Error::Usage)?;
        state = Some(PathBuf::from(dir));
        idx += 1;
    }
    let Some(first) = collected.get(idx).and_then(|s| s.to_str()) else {
        return Ok(None);
    };
    match first {
        "tools" => parse_tools(&collected[idx + 1..]).map(|cmd| Some((state, cmd))),
        "media" => parse_media(&collected[idx + 1..]).map(|cmd| Some((state, cmd))),
        _ => Ok(None),
    }
}

fn parse_tools(rest: &[OsString]) -> Result<MediaCommand, Error> {
    let sub = rest.first().and_then(|s| s.to_str()).ok_or(Error::Usage)?;
    let json = rest.iter().any(|a| a == "--json");
    match sub {
        "status" => Ok(MediaCommand::ToolsStatus { json }),
        "doctor" => Ok(MediaCommand::ToolsDoctor { json }),
        _ => Err(Error::Usage),
    }
}

fn parse_media(rest: &[OsString]) -> Result<MediaCommand, Error> {
    let sub = rest.first().and_then(|s| s.to_str()).ok_or(Error::Usage)?;
    let tail = &rest[1..];
    let json = tail.iter().any(|a| a == "--json");
    match sub {
        "inspect" => {
            let url = first_positional(tail).ok_or(Error::Usage)?;
            Ok(MediaCommand::Inspect { url, json })
        }
        "formats" => {
            let url = first_positional(tail).ok_or(Error::Usage)?;
            Ok(MediaCommand::Formats { url, json })
        }
        "probe" => {
            let path = PathBuf::from(first_positional(tail).ok_or(Error::Usage)?);
            Ok(MediaCommand::Probe { path, json })
        }
        "list" => Ok(MediaCommand::List { json }),
        "playlist" => parse_playlist_cmd(tail, json),
        "add" => parse_add_cmd(tail, json),
        "local" => parse_local_cmd(tail, json),
        _ => Err(Error::Usage),
    }
}

fn first_positional(args: &[OsString]) -> Option<String> {
    args.first()
        .and_then(|s| s.to_str())
        .filter(|s| !s.starts_with('-'))
        .map(str::to_owned)
}

fn flag_value(args: &[OsString], flag: &str) -> Option<String> {
    let mut i = 0;
    while i < args.len() {
        if args[i] == flag {
            return args.get(i + 1).and_then(|v| v.to_str()).map(str::to_owned);
        }
        i += 1;
    }
    None
}

fn parse_playlist_cmd(tail: &[OsString], json: bool) -> Result<MediaCommand, Error> {
    let url = first_positional(tail).ok_or(Error::Usage)?;
    let range = flag_value(tail, "--range");
    let max_items = flag_value(tail, "--max")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(200);
    let filter = flag_value(tail, "--filter");
    let reverse = tail.iter().any(|a| a == "--reverse");
    let confirm_large = tail.iter().any(|a| a == "--confirm-large");
    let single = tail.iter().any(|a| a == "--single");
    Ok(MediaCommand::Playlist {
        url,
        range,
        max_items,
        filter,
        reverse,
        confirm_large,
        single,
        json,
    })
}

pub(crate) fn subtitles(raw: &str) -> SubtitleOptions {
    let languages: Vec<String> = raw
        .split(',')
        .map(|x| x.trim().to_owned())
        .filter(|x| !x.is_empty())
        .collect();
    SubtitleOptions {
        enabled: !languages.is_empty(),
        languages,
        ..SubtitleOptions::default()
    }
}

fn parse_add_cmd(tail: &[OsString], json: bool) -> Result<MediaCommand, Error> {
    let url = first_positional(tail).ok_or(Error::Usage)?;
    let output_dir = PathBuf::from(flag_value(tail, "--output-dir").ok_or(Error::Usage)?);
    let quality = flag_value(tail, "--quality")
        .and_then(|v| QualityPreset::parse_label(&v))
        .unwrap_or_default();
    let audio = flag_value(tail, "--audio")
        .and_then(|v| AudioFormat::parse_label(&v))
        .unwrap_or_default();
    let sub_langs: Vec<String> =
        flag_value(tail, "--subtitles").map_or_else(Vec::new, |s| subtitles(&s).languages);
    let subtitles = SubtitleOptions {
        enabled: !sub_langs.is_empty(),
        languages: sub_langs,
        include_auto: tail.iter().any(|a| a == "--auto-subs"),
        embed: tail.iter().any(|a| a == "--embed-subs"),
        convert_format: flag_value(tail, "--convert-subs"),
    };
    let collision = flag_value(tail, "--collision")
        .and_then(|v| CollisionPolicy::parse_label(&v))
        .unwrap_or(CollisionPolicy::Fail);
    Ok(MediaCommand::Add(AddMediaArgs {
        url,
        output_dir,
        quality,
        audio,
        subtitles,
        playlist: tail.iter().any(|a| a == "--playlist"),
        range: flag_value(tail, "--range"),
        confirm_large: tail.iter().any(|a| a == "--confirm-large"),
        template: flag_value(tail, "--template"),
        collision,
        package: flag_value(tail, "--package"),
        json,
    }))
}

fn parse_local_cmd(tail: &[OsString], json: bool) -> Result<MediaCommand, Error> {
    let op = tail.first().and_then(|s| s.to_str()).ok_or(Error::Usage)?;
    let args = &tail[1..];
    let local = match op {
        "inspect" => LocalMediaOp::Inspect {
            input: PathBuf::from(first_positional(args).ok_or(Error::Usage)?),
            json,
        },
        "remux" => LocalMediaOp::Remux {
            input: PathBuf::from(flag_value(args, "--input").ok_or(Error::Usage)?),
            output: PathBuf::from(flag_value(args, "--output").ok_or(Error::Usage)?),
        },
        "extract" => LocalMediaOp::Extract {
            input: PathBuf::from(flag_value(args, "--input").ok_or(Error::Usage)?),
            output: PathBuf::from(flag_value(args, "--output").ok_or(Error::Usage)?),
            codec: flag_value(args, "--codec"),
            bitrate: flag_value(args, "--bitrate"),
        },
        "merge" => LocalMediaOp::Merge {
            video: PathBuf::from(flag_value(args, "--video").ok_or(Error::Usage)?),
            audio: PathBuf::from(flag_value(args, "--audio").ok_or(Error::Usage)?),
            output: PathBuf::from(flag_value(args, "--output").ok_or(Error::Usage)?),
        },
        "metadata" => LocalMediaOp::Metadata {
            input: PathBuf::from(flag_value(args, "--input").ok_or(Error::Usage)?),
            output: PathBuf::from(flag_value(args, "--output").ok_or(Error::Usage)?),
            tags: MetadataTags {
                title: flag_value(args, "--title"),
                artist: flag_value(args, "--artist"),
                album: flag_value(args, "--album"),
                comment: flag_value(args, "--comment"),
            },
        },
        "convert" => LocalMediaOp::Convert {
            input: PathBuf::from(flag_value(args, "--input").ok_or(Error::Usage)?),
            output: PathBuf::from(flag_value(args, "--output").ok_or(Error::Usage)?),
            opts: TranscodeOptions {
                video_codec: flag_value(args, "--vcodec"),
                audio_codec: flag_value(args, "--acodec"),
                audio_bitrate: flag_value(args, "--abitrate"),
                use_gpu: args.iter().any(|a| a == "--gpu"),
            },
        },
        _ => return Err(Error::Usage),
    };
    Ok(MediaCommand::Local(local))
}

pub async fn run_command(root: &Path, cmd: MediaCommand) -> Result<(), Error> {
    let token = CancelToken::default();
    let overrides = load_tool_overrides(root);
    let suite = discover_suite(&overrides, &token).await;
    match cmd {
        MediaCommand::ToolsStatus { json } | MediaCommand::ToolsDoctor { json } => {
            print_tool_suite(&suite, json)
        }
        MediaCommand::Inspect { url, json } => run_inspect(&suite, &url, json, &token).await,
        MediaCommand::Formats { url, json } => run_formats(&suite, &url, json, &token).await,
        MediaCommand::Probe { path, json } => run_probe(&suite, &path, json, &token).await,
        MediaCommand::List { json } => run_list_media(root, json).await,
        MediaCommand::Playlist {
            url,
            range,
            max_items,
            filter,
            reverse,
            confirm_large,
            single,
            json,
        } => {
            let req = PlaylistRequest {
                range,
                max_items,
                confirmed_large: confirm_large,
                order: if reverse {
                    PlaylistOrder::Reverse
                } else {
                    PlaylistOrder::Forward
                },
                title_filter: filter,
                mixed_policy: if single {
                    MixedUrlPolicy::SingleVideo
                } else {
                    MixedUrlPolicy::FullPlaylist
                },
                ..PlaylistRequest::default()
            };
            run_playlist(&suite, &url, &req, json, &token).await
        }
        MediaCommand::Add(add_args) => run_add_media(root, &suite, add_args, &token).await,
        MediaCommand::Local(op) => run_local(&suite, op, &token).await,
    }
}

fn print_tool_suite(suite: &ToolSuite, json: bool) -> Result<(), Error> {
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(suite).map_err(|e| Error::Media(e.to_string()))?
        );
        return Ok(());
    }
    for info in [&suite.ytdlp, &suite.ffmpeg, &suite.ffprobe] {
        let status = if info.available { "ok" } else { "missing" };
        let version = info.version.as_deref().unwrap_or("-");
        let path = info
            .path
            .as_ref()
            .map_or_else(|| "-".to_owned(), |p| p.display().to_string());
        println!(
            "{} {status} version={version} path={path}",
            info.kind.display_name()
        );
        if let Some(diag) = &info.diagnostic {
            println!("  diagnostic: {diag}");
        }
    }
    if !suite.gpu.backends.is_empty() {
        println!("gpu encoders: {:?}", suite.gpu.backends);
    }
    Ok(())
}

async fn run_inspect(
    suite: &ToolSuite,
    url: &str,
    json: bool,
    token: &CancelToken,
) -> Result<(), Error> {
    let ytdlp = suite
        .ytdlp
        .path
        .as_deref()
        .filter(|_| suite.ytdlp.available)
        .ok_or_else(|| Error::Media("yt-dlp is not available".to_owned()))?;
    let info = inspect_media(ytdlp, url, token)
        .await
        .map_err(|e| Error::Media(e.to_string()))?;
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&info).map_err(|e| Error::Media(e.to_string()))?
        );
    } else {
        println!("{} [{}] {}", info.extractor, info.media_id, info.title);
        println!(
            "duration={}s formats={} subtitles={}",
            info.duration_secs.unwrap_or(0),
            info.formats.len(),
            info.subtitles.len()
        );
    }
    Ok(())
}

async fn run_formats(
    suite: &ToolSuite,
    url: &str,
    json: bool,
    token: &CancelToken,
) -> Result<(), Error> {
    let ytdlp = suite
        .ytdlp
        .path
        .as_deref()
        .filter(|_| suite.ytdlp.available)
        .ok_or_else(|| Error::Media("yt-dlp is not available".to_owned()))?;
    let info = inspect_media(ytdlp, url, token)
        .await
        .map_err(|e| Error::Media(e.to_string()))?;
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&info.formats).map_err(|e| Error::Media(e.to_string()))?
        );
    } else {
        for fmt in &info.formats {
            let res = match (fmt.width, fmt.height) {
                (Some(w), Some(h)) => format!("{w}x{h}"),
                _ => "audio/other".to_owned(),
            };
            println!(
                "{}\t{}\t{}\tbytes={}",
                fmt.format_id,
                fmt.ext,
                res,
                fmt.estimated_bytes()
                    .map_or_else(|| "-".to_owned(), |b| b.to_string())
            );
        }
    }
    Ok(())
}

async fn run_probe(
    suite: &ToolSuite,
    path: &Path,
    json: bool,
    token: &CancelToken,
) -> Result<(), Error> {
    let ffprobe = suite
        .ffprobe
        .path
        .as_deref()
        .filter(|_| suite.ffprobe.available)
        .ok_or_else(|| Error::Media("ffprobe is not available".to_owned()))?;
    let report = probe_file(ffprobe, path, token)
        .await
        .map_err(|e| Error::Media(e.to_string()))?;
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).map_err(|e| Error::Media(e.to_string()))?
        );
    } else {
        println!(
            "format={} duration_ms={} streams={}",
            report.format_name,
            report.duration_millis.unwrap_or(0),
            report.streams.len()
        );
    }
    Ok(())
}

async fn run_playlist(
    suite: &ToolSuite,
    url: &str,
    req: &PlaylistRequest,
    json: bool,
    token: &CancelToken,
) -> Result<(), Error> {
    let ytdlp = suite
        .ytdlp
        .path
        .as_deref()
        .filter(|_| suite.ytdlp.available)
        .ok_or_else(|| Error::Media("yt-dlp is not available".to_owned()))?;
    let info = inspect_playlist(ytdlp, url, req, token)
        .await
        .map_err(|e| Error::Media(e.to_string()))?;
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&info).map_err(|e| Error::Media(e.to_string()))?
        );
    } else {
        println!(
            "{} [{}] {} ({} entries)",
            info.extractor,
            info.playlist_id,
            info.title,
            info.entries.len()
        );
        for entry in &info.entries {
            println!("{:03}\t{}\t{}", entry.index, entry.media_id, entry.title);
        }
    }
    Ok(())
}

async fn run_list_media(root: &Path, json: bool) -> Result<(), Error> {
    let db = root.join("catalog.db");
    if !db.exists() {
        if json {
            println!("[]");
        }
        return Ok(());
    }
    let catalog = Catalog::open(&db).await?;
    let records = catalog.list_media().await?;
    if json {
        let items: Vec<serde_json::Value> = records
            .iter()
            .map(|r| {
                serde_json::json!({
                    "job_id": r.job.0,
                    "extractor": r.spec.extractor,
                    "media_id": r.spec.media_id,
                    "public_url": r.spec.public_url,
                    "title": r.spec.title,
                    "duration_secs": r.spec.duration_secs,
                    "variant_key": r.spec.variant_key,
                    "playlist_id": r.spec.playlist_id,
                    "playlist_index": r.spec.playlist_index,
                })
            })
            .collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&items).map_err(|e| Error::Media(e.to_string()))?
        );
    } else {
        for r in &records {
            println!(
                "{}\t{}\t{}\t{}\t{}",
                r.job.0, r.spec.extractor, r.spec.media_id, r.spec.variant_key, r.spec.title
            );
        }
    }
    Ok(())
}

pub(crate) async fn run_add_media(
    root: &Path,
    suite: &ToolSuite,
    args: AddMediaArgs,
    token: &CancelToken,
) -> Result<(), Error> {
    let ytdlp = suite
        .ytdlp
        .path
        .as_deref()
        .filter(|_| suite.ytdlp.available)
        .ok_or_else(|| Error::Media("yt-dlp is not available".to_owned()))?;
    fs::create_dir_all(root)?;
    let abs_out = if args.output_dir.is_absolute() {
        args.output_dir.clone()
    } else {
        env::current_dir()?.join(&args.output_dir)
    };
    fs::create_dir_all(&abs_out)?;
    let catalog = Catalog::open(&root.join("catalog.db")).await?;
    let pkg_store = Packages::open(&root.join("packages.db")).await?;
    let prefs = MediaPreferences {
        quality: args.quality.clone(),
        audio_format: args.audio.clone(),
        subtitles: args.subtitles.clone(),
        ..MediaPreferences::default()
    };
    let added_jobs = if args.playlist {
        add_playlist_jobs(ytdlp, &catalog, &pkg_store, &abs_out, &prefs, &args, token).await?
    } else {
        add_single_job(ytdlp, &catalog, &pkg_store, &abs_out, &prefs, &args, token).await?
    };
    if args.json {
        let summary: Vec<serde_json::Value> = added_jobs
            .iter()
            .map(|j| serde_json::json!({"id": j.id.0, "output": j.output}))
            .collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&summary).map_err(|e| Error::Media(e.to_string()))?
        );
    } else {
        for job in &added_jobs {
            println!("{} {}", job.id.0, job.output.display());
        }
    }
    Ok(())
}

async fn add_playlist_jobs(
    ytdlp: &Path,
    catalog: &Catalog,
    pkg_store: &Packages,
    abs_out: &Path,
    prefs: &MediaPreferences,
    args: &AddMediaArgs,
    token: &CancelToken,
) -> Result<Vec<Job>, Error> {
    let req = PlaylistRequest {
        range: args.range.clone(),
        confirmed_large: args.confirm_large,
        mixed_policy: MixedUrlPolicy::FullPlaylist,
        ..PlaylistRequest::default()
    };
    let pl = inspect_playlist(ytdlp, &args.url, &req, token)
        .await
        .map_err(|e| Error::Media(e.to_string()))?;
    let pkg_name = args.package.clone().unwrap_or_else(|| pl.title.clone());
    let mut added = Vec::new();
    for entry in pl.entries {
        let ext = default_ext(prefs);
        let ctx = TemplateContext {
            title: entry.title.clone(),
            ext: ext.clone(),
            artist: entry.uploader.clone(),
            extractor: entry.extractor.clone(),
            media_id: entry.media_id.clone(),
            playlist_title: Some(pl.title.clone()),
            playlist_index: Some(entry.index),
            is_audio_only: prefs.is_audio_only(),
        };
        let rel = render_relative_path(&TemplateConfig::default(), &ctx, args.template.as_deref())
            .map_err(|e| Error::Media(e.to_string()))?;
        let dest = contain_path(abs_out, &rel).map_err(|e| Error::Media(e.to_string()))?;
        let stored = StoredMediaPrefs {
            preferences: prefs.clone(),
            template: args.template.clone(),
            collision: args.collision,
            destination_root: abs_out.to_path_buf(),
            uploader: entry.uploader,
            ext,
            playlist_title: Some(pl.title.clone()),
            estimated_bytes: None,
        };
        let spec = MediaJobSpec {
            extractor: entry.extractor,
            media_id: entry.media_id,
            public_url: entry.public_url,
            title: entry.title,
            duration_secs: entry.duration_secs,
            variant_key: prefs.variant_key(),
            playlist_id: Some(pl.playlist_id.clone()),
            playlist_index: Some(entry.index),
            preferences_json: serde_json::to_string(&stored)
                .map_err(|e| Error::Media(e.to_string()))?,
        };
        if let Ok(job) = catalog.add_media(&spec, &dest).await {
            let _ = bind_package(pkg_store, &pkg_name, abs_out, job.id).await;
            added.push(job);
        }
    }
    Ok(added)
}

async fn add_single_job(
    ytdlp: &Path,
    catalog: &Catalog,
    pkg_store: &Packages,
    abs_out: &Path,
    prefs: &MediaPreferences,
    args: &AddMediaArgs,
    token: &CancelToken,
) -> Result<Vec<Job>, Error> {
    let info = inspect_media(ytdlp, &args.url, token)
        .await
        .map_err(|e| Error::Media(e.to_string()))?;
    let ext = info.ext.clone().unwrap_or_else(|| default_ext(prefs));
    let ctx = TemplateContext {
        title: info.title.clone(),
        ext: ext.clone(),
        artist: info.uploader.clone().or_else(|| info.channel.clone()),
        extractor: info.extractor.clone(),
        media_id: info.media_id.clone(),
        playlist_title: None,
        playlist_index: None,
        is_audio_only: prefs.is_audio_only(),
    };
    let rel = render_relative_path(&TemplateConfig::default(), &ctx, args.template.as_deref())
        .map_err(|e| Error::Media(e.to_string()))?;
    let dest = contain_path(abs_out, &rel).map_err(|e| Error::Media(e.to_string()))?;
    let est = info
        .formats
        .iter()
        .filter_map(jd_media::metadata::MediaFormat::estimated_bytes)
        .max();
    let stored = StoredMediaPrefs {
        preferences: prefs.clone(),
        template: args.template.clone(),
        collision: args.collision,
        destination_root: abs_out.to_path_buf(),
        uploader: info.uploader.or(info.channel),
        ext,
        playlist_title: None,
        estimated_bytes: est,
    };
    let spec = MediaJobSpec {
        extractor: info.extractor,
        media_id: info.media_id,
        public_url: info.public_url,
        title: info.title,
        duration_secs: info.duration_secs,
        variant_key: prefs.variant_key(),
        playlist_id: None,
        playlist_index: None,
        preferences_json: serde_json::to_string(&stored)
            .map_err(|e| Error::Media(e.to_string()))?,
    };
    let job = catalog.add_media(&spec, &dest).await?;
    if let Some(pkg) = &args.package {
        let _ = bind_package(pkg_store, pkg, abs_out, job.id).await;
    }
    Ok(vec![job])
}

async fn bind_package(store: &Packages, name: &str, dir: &Path, id: JobId) -> Result<(), Error> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let pkg = Package {
        name: trimmed.to_owned(),
        folder: dir.to_path_buf(),
        priority: 0,
    };
    let _ = store.add(&pkg).await;
    store.bind(id, trimmed).await?;
    Ok(())
}

fn default_ext(prefs: &MediaPreferences) -> String {
    if prefs.is_audio_only() {
        match prefs.audio_format {
            AudioFormat::Mp3320 | AudioFormat::Mp3192 | AudioFormat::Mp3128 => "mp3".to_owned(),
            AudioFormat::Aac | AudioFormat::Original | AudioFormat::Custom(_) => "m4a".to_owned(),
            AudioFormat::Opus => "opus".to_owned(),
            AudioFormat::Flac => "flac".to_owned(),
            AudioFormat::Wav => "wav".to_owned(),
        }
    } else {
        "mp4".to_owned()
    }
}

async fn run_local(suite: &ToolSuite, op: LocalMediaOp, token: &CancelToken) -> Result<(), Error> {
    if let LocalMediaOp::Inspect { input, json } = op {
        return run_probe(suite, &input, json, token).await;
    }
    let ffmpeg_path = suite
        .ffmpeg
        .path
        .as_deref()
        .filter(|_| suite.ffmpeg.available)
        .ok_or_else(|| Error::Media("ffmpeg is not available".to_owned()))?;
    match op {
        LocalMediaOp::Remux { input, output } => {
            ffmpeg::remux_copy(ffmpeg_path, &input, &output, token, |_| {})
                .await
                .map_err(|e| Error::Media(e.to_string()))?;
            println!("Remuxed {}", output.display());
        }
        LocalMediaOp::Extract {
            input,
            output,
            codec,
            bitrate,
        } => {
            ffmpeg::extract_audio(
                ffmpeg_path,
                &input,
                &output,
                codec.as_deref(),
                bitrate.as_deref(),
                token,
                |_| {},
            )
            .await
            .map_err(|e| Error::Media(e.to_string()))?;
            println!("Extracted {}", output.display());
        }
        LocalMediaOp::Merge {
            video,
            audio,
            output,
        } => {
            ffmpeg::merge_streams(ffmpeg_path, &video, &audio, &output, token, |_| {})
                .await
                .map_err(|e| Error::Media(e.to_string()))?;
            println!("Merged {}", output.display());
        }
        LocalMediaOp::Metadata {
            input,
            output,
            tags,
        } => {
            ffmpeg::set_metadata(ffmpeg_path, &input, &output, &tags, token, |_| {})
                .await
                .map_err(|e| Error::Media(e.to_string()))?;
            println!("Updated metadata {}", output.display());
        }
        LocalMediaOp::Convert {
            input,
            output,
            opts,
        } => {
            let gpu_used = ffmpeg::convert_media(
                ffmpeg_path,
                &input,
                &output,
                &opts,
                &suite.gpu,
                token,
                |_| {},
            )
            .await
            .map_err(|e| Error::Media(e.to_string()))?;
            println!("Converted {} (gpu={gpu_used})", output.display());
        }
        LocalMediaOp::Inspect { .. } => {}
    }
    Ok(())
}

fn read_rate_file(path: &Path) -> Option<u64> {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .filter(|r| *r > 0)
}

fn effective_rate_limit(root: &Path, job_id: JobId, active_slots: usize) -> Option<u64> {
    let job_rate = read_rate_file(&root.join(format!("bandwidth-{}", job_id.0)));
    let global_share = read_rate_file(&root.join("bandwidth"))
        .map(|g| (g / (active_slots.max(1) as u64)).max(1024));
    match (job_rate, global_share) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

pub struct MediaRunEnv<'a> {
    pub root: &'a Path,
    pub dir: &'a Path,
    pub monitor: &'a Monitor,
    pub active_slots: usize,
    pub gates: &'a Arc<MediaExecutionGates>,
}

pub fn execute_media_job(
    env: &MediaRunEnv<'_>,
    job: &Job,
    media: &MediaJobRecord,
    token: &CancelToken,
) -> Result<PathBuf, Error> {
    let root = env.root;
    let dir = env.dir;
    let monitor = env.monitor;
    let active_slots = env.active_slots;
    let gates = env.gates;
    let stored: StoredMediaPrefs = serde_json::from_str(&media.spec.preferences_json)
        .map_err(|e| Error::Media(e.to_string()))?;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let job_token = token.clone();
    let watch_token = job_token.clone();
    let signal_dir = dir.to_path_buf();
    let root_buf = root.to_path_buf();
    let job_id = job.id;
    let monitor_clone = monitor.clone();
    let per_job_rate = effective_rate_limit(root, job_id, active_slots);
    let gates = Arc::clone(gates);
    rt.block_on(async move {
        let watcher = tokio::spawn(async move {
            loop {
                if watch_token.is_cancelled() {
                    break;
                }
                if let Ok(Some(Signal::Pause | Signal::Cancel)) = signals::pending(&signal_dir) {
                    watch_token.cancel();
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        });
        let overrides = load_tool_overrides(&root_buf);
        let suite = discover_suite(&overrides, &job_token).await;
        let _permit = if stored.preferences.is_audio_only() {
            gates.transcode.acquire().await.ok()
        } else {
            gates.remux.acquire().await.ok()
        };
        let req = TransferRequest {
            job_tag: format!("job-{}", job_id.0),
            public_url: media.spec.public_url.clone(),
            destination_root: stored.destination_root,
            staging_root: root_buf.join("media-staging"),
            preferences: stored.preferences.clone(),
            template_config: TemplateConfig::default(),
            template_context: TemplateContext {
                title: media.spec.title.clone(),
                ext: stored.ext,
                artist: stored.uploader,
                extractor: media.spec.extractor.clone(),
                media_id: media.spec.media_id.clone(),
                playlist_title: stored.playlist_title,
                playlist_index: media.spec.playlist_index,
                is_audio_only: stored.preferences.is_audio_only(),
            },
            custom_template: stored.template,
            collision: stored.collision,
            estimated_stream_bytes: stored.estimated_bytes,
            shared_reserved_bytes: 0,
            limit_rate_bps: per_job_rate,
            max_retries: 2,
            retry_cooldown: Duration::from_secs(2),
            concurrent_fragments: 1,
            require_verification: suite.ffprobe.available,
        };
        let outcome = run_transfer(&suite, &req, &job_token, |progress: StageProgress| {
            let _ = monitor_clone.update(
                job_id,
                State::Running,
                progress.downloaded_bytes.unwrap_or(0),
                progress.total_bytes,
            );
        })
        .await;
        watcher.abort();
        outcome
            .map(|o| o.published_path)
            .map_err(|e| Error::Media(e.to_string()))
    })
}
