use jd_form::cancel::CancelToken;
use jd_media::{
    ffmpeg::{self, MetadataTags, TranscodeOptions},
    metadata::{
        SCHEMA_VERSION, TemplateConfig, TemplateContext, contain_path, inspect_media,
        parse_sanitized_media, render_filename, render_relative_path,
    },
    playlist::{
        Error as PlaylistError, MixedUrlPolicy, PlaylistOrder, PlaylistRequest,
        dedup_playlist_entries, parse_playlist_json, parse_range,
    },
    probe::{VerificationExpectation, probe_file, verify_media},
    process::{RunSpec, redact_sensitive, run_command, validate_public_url},
    routing::{RouteDecision, RouteMode, classify_url, is_mixed_video_and_playlist},
    select::{AudioFormat, MediaPreferences, QualityPreset, StreamPreference},
    thumb::ThumbnailCache,
    tools::{
        ToolKind, ToolOverrides, discover_suite, install_managed_binary, probe_tool,
        remove_managed_binary, rollback_managed_binary, sha256_file_hex,
    },
    transfer::{
        CollisionPolicy, Error as TransferError, TransferRequest, TransferStage,
        estimate_peak_disk_bytes, parse_progress_line, run_transfer,
    },
};
use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tempfile::TempDir;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use url::Url;

async fn generate_synthetic_mp4(ffmpeg_path: &Path, out: &Path) {
    let args = vec![
        OsString::from("-hide_banner"),
        OsString::from("-loglevel"),
        OsString::from("error"),
        OsString::from("-y"),
        OsString::from("-f"),
        OsString::from("lavfi"),
        OsString::from("-i"),
        OsString::from("testsrc=duration=2:size=320x240:rate=25"),
        OsString::from("-f"),
        OsString::from("lavfi"),
        OsString::from("-i"),
        OsString::from("sine=frequency=440:duration=2"),
        OsString::from("-c:v"),
        OsString::from("libx264"),
        OsString::from("-pix_fmt"),
        OsString::from("yuv420p"),
        OsString::from("-c:a"),
        OsString::from("aac"),
        OsString::from("-shortest"),
        out.as_os_str().to_os_string(),
    ];
    let spec = RunSpec::new(ffmpeg_path.to_path_buf(), args, Duration::from_secs(30));
    let res = run_command(&spec, &CancelToken::default()).await;
    assert!(res.is_ok(), "ffmpeg synthetic mp4 failed: {res:?}");
}

async fn generate_synthetic_hls(ffmpeg_path: &Path, dir: &Path) {
    let m3u8 = dir.join("stream.m3u8");
    let seg_pattern = dir.join("seg_%03d.ts");
    let args = vec![
        OsString::from("-hide_banner"),
        OsString::from("-loglevel"),
        OsString::from("error"),
        OsString::from("-y"),
        OsString::from("-f"),
        OsString::from("lavfi"),
        OsString::from("-i"),
        OsString::from("testsrc=duration=2:size=320x240:rate=25"),
        OsString::from("-f"),
        OsString::from("lavfi"),
        OsString::from("-i"),
        OsString::from("sine=frequency=880:duration=2"),
        OsString::from("-c:v"),
        OsString::from("libx264"),
        OsString::from("-pix_fmt"),
        OsString::from("yuv420p"),
        OsString::from("-c:a"),
        OsString::from("aac"),
        OsString::from("-hls_time"),
        OsString::from("1"),
        OsString::from("-hls_list_size"),
        OsString::from("0"),
        OsString::from("-hls_segment_filename"),
        seg_pattern.as_os_str().to_os_string(),
        m3u8.as_os_str().to_os_string(),
    ];
    let spec = RunSpec::new(ffmpeg_path.to_path_buf(), args, Duration::from_secs(30));
    let res = run_command(&spec, &CancelToken::default()).await;
    assert!(res.is_ok(), "ffmpeg synthetic hls failed: {res:?}");
}

async fn spawn_static_server(
    files: HashMap<String, (String, Vec<u8>)>,
) -> (u16, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.ok();
    assert!(listener.is_some());
    let Some(listener) = listener else {
        return (0, tokio::spawn(async {}));
    };
    let port = listener.local_addr().map_or(0, |a| a.port());
    let files = Arc::new(files);
    let handle = tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let files = Arc::clone(&files);
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let Ok(n) = stream.read(&mut buf).await else {
                    return;
                };
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/");
                if let Some((ctype, body)) = files.get(path) {
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(header.as_bytes()).await;
                    let _ = stream.write_all(body).await;
                } else {
                    let _ = stream
                        .write_all(
                            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        )
                        .await;
                }
            });
        }
    });
    (port, handle)
}

fn base_transfer_req(
    job_tag: &str,
    url: String,
    dest_root: PathBuf,
    stage_root: PathBuf,
    title: &str,
) -> TransferRequest {
    TransferRequest {
        job_tag: job_tag.to_owned(),
        public_url: url,
        destination_root: dest_root,
        staging_root: stage_root,
        preferences: MediaPreferences::default(),
        template_config: TemplateConfig::default(),
        template_context: TemplateContext {
            title: title.to_owned(),
            ext: "mp4".to_owned(),
            artist: Some("Tester".to_owned()),
            extractor: "generic".to_owned(),
            media_id: "video".to_owned(),
            playlist_title: None,
            playlist_index: None,
            is_audio_only: false,
        },
        custom_template: None,
        collision: CollisionPolicy::Fail,
        estimated_stream_bytes: Some(50_000),
        shared_reserved_bytes: 0,
        limit_rate_bps: None,
        max_retries: 0,
        retry_cooldown: Duration::from_millis(50),
        concurrent_fragments: 1,
        require_verification: true,
    }
}

#[test]
fn routing_preserves_native_and_routes_media() {
    let gofile = Url::parse("https://gofile.io/d/abc123").ok();
    let bunkr = Url::parse("https://bunkr.si/f/xyz").ok();
    let direct = Url::parse("https://example.org/files/archive.7z").ok();
    let yt = Url::parse("https://www.youtube.com/watch?v=abc12345678").ok();
    let yt_mixed = Url::parse("https://www.youtube.com/watch?v=abc12345678&list=PL123").ok();
    let hls = Url::parse("https://cdn.example.org/live/master.m3u8").ok();
    let dash = Url::parse("https://cdn.example.org/vod/manifest.mpd").ok();
    let unknown = Url::parse("https://example.org/page/123").ok();

    assert_eq!(
        gofile.as_ref().map(|u| classify_url(u, RouteMode::Auto)),
        Some(RouteDecision::NativeGoFile)
    );
    assert_eq!(
        bunkr.as_ref().map(|u| classify_url(u, RouteMode::Auto)),
        Some(RouteDecision::NativeBunkr)
    );
    assert_eq!(
        direct.as_ref().map(|u| classify_url(u, RouteMode::Auto)),
        Some(RouteDecision::NativeDirect)
    );
    assert_eq!(
        yt.as_ref().map(|u| classify_url(u, RouteMode::Auto)),
        Some(RouteDecision::MediaSite)
    );
    assert_eq!(
        yt_mixed.as_ref().map(|u| classify_url(u, RouteMode::Auto)),
        Some(RouteDecision::MediaPlaylist)
    );
    assert!(yt_mixed.as_ref().is_some_and(is_mixed_video_and_playlist));
    assert_eq!(
        hls.as_ref().map(|u| classify_url(u, RouteMode::Auto)),
        Some(RouteDecision::MediaManifest)
    );
    assert_eq!(
        dash.as_ref().map(|u| classify_url(u, RouteMode::Auto)),
        Some(RouteDecision::MediaManifest)
    );
    assert_eq!(
        unknown.as_ref().map(|u| classify_url(u, RouteMode::Auto)),
        Some(RouteDecision::Unknown)
    );
    assert_eq!(
        unknown.as_ref().map(|u| classify_url(u, RouteMode::Media)),
        Some(RouteDecision::MediaSite)
    );
    assert_eq!(
        yt.as_ref().map(|u| classify_url(u, RouteMode::Native)),
        Some(RouteDecision::NativeDirect)
    );
}

#[test]
fn url_validation_and_redaction() {
    assert!(validate_public_url("https://example.org/video").is_ok());
    assert!(validate_public_url("file:///etc/passwd").is_err());
    assert!(validate_public_url("https://user:pass@example.org/v").is_err());
    assert!(validate_public_url("--exec-cmd").is_err());
    let redacted = redact_sensitive(
        "failed fetching https://cdn.example.org/v.mp4?token=secret123&expire=999 Authorization: Bearer abc",
    );
    assert!(!redacted.contains("secret123"));
    assert!(redacted.contains("redacted=1"));
    assert!(redacted.contains("[REDACTED]"));
}

#[test]
fn metadata_sanitization_and_templates() {
    let raw = r#"{
        "id": "vid42",
        "extractor_key": "SyntheticTube",
        "webpage_url": "https://example.org/watch/vid42",
        "title": "Demo: Video / Test?",
        "uploader": "Creator*Name",
        "duration": 125.4,
        "formats": [
            {
                "format_id": "137",
                "ext": "mp4",
                "vcodec": "avc1",
                "acodec": "none",
                "width": 1920,
                "height": 1080,
                "url": "https://signed.example.org/secret?sig=DO_NOT_STORE",
                "http_headers": {"Cookie": "session=secret"}
            }
        ],
        "subtitles": {"en": [{"ext": "vtt"}]}
    }"#;
    let info = parse_sanitized_media(raw, "https://example.org/watch/vid42");
    assert!(info.is_ok());
    let Ok(info) = info else { return };
    assert_eq!(info.schema_version, SCHEMA_VERSION);
    let serialized = serde_json::to_string(&info).unwrap_or_default();
    assert!(!serialized.contains("DO_NOT_STORE"));
    assert!(!serialized.contains("session=secret"));
    assert_eq!(info.formats.len(), 1);
    assert_eq!(info.subtitles.len(), 1);

    let cfg = TemplateConfig {
        folder_template: Some("{artist}/{playlist}".to_owned()),
        ..TemplateConfig::default()
    };
    let ctx = TemplateContext {
        title: info.title,
        ext: "mp4".to_owned(),
        artist: info.uploader,
        extractor: info.extractor,
        media_id: info.media_id,
        playlist_title: Some("My Playlist".to_owned()),
        playlist_index: Some(7),
        is_audio_only: false,
    };
    let name = render_filename(&cfg, &ctx, None);
    assert_eq!(name.ok().as_deref(), Some("007 - Demo_ Video _ Test_.mp4"));
    let rel = render_relative_path(&cfg, &ctx, None);
    assert!(rel.is_ok());
    let Ok(rel) = rel else { return };
    let root = PathBuf::from("/tmp/jd-root");
    assert!(contain_path(&root, &rel).is_ok());
    assert!(contain_path(&root, Path::new("../escape.mp4")).is_err());
}

#[test]
fn quality_selection_and_playlist_helpers() {
    let mut prefs = MediaPreferences {
        quality: QualityPreset::Max1080p,
        ..MediaPreferences::default()
    };
    assert!(
        prefs
            .format_selector()
            .as_ref()
            .is_ok_and(|s| s.contains("height<=1080"))
    );
    prefs.quality = QualityPreset::CompatMp4;
    assert!(
        prefs
            .format_selector()
            .as_ref()
            .is_ok_and(|s| s.contains("avc1") && s.contains("mp4a"))
    );
    prefs.quality = QualityPreset::AudioOnly;
    prefs.audio_format = AudioFormat::Mp3320;
    let args = prefs.build_ytdlp_args(true);
    assert!(args.is_ok());
    let Ok(args) = args else { return };
    let joined: Vec<String> = args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert!(joined.contains(&"320K".to_owned()));
    assert!(joined.contains(&"--embed-thumbnail".to_owned()));
    assert!(!joined.contains(&"--write-subs".to_owned()));

    prefs.streams = StreamPreference {
        exact_video_id: Some("137".to_owned()),
        exact_audio_id: Some("140".to_owned()),
        ..StreamPreference::default()
    };
    assert_eq!(prefs.format_selector().ok().as_deref(), Some("137+140"));
    assert_eq!(parse_range("1-3,5,3").ok(), Some(vec![1, 2, 3, 5]));
    assert!(parse_range("0-2").is_err());
    assert!(parse_range("5-2").is_err());

    let raw_pl = r#"{
        "id": "PL99",
        "extractor_key": "Synthetic",
        "title": "Test Playlist",
        "playlist_count": 2,
        "entries": [
            {"id": "a1", "title": "First", "url": "https://example.org/a1"},
            {"id": "a2", "title": "Second", "url": "https://example.org/a2"}
        ]
    }"#;
    let Some(url) = Url::parse("https://example.org/playlist/PL99").ok() else {
        return;
    };
    let Ok(parsed) = parse_playlist_json(raw_pl, &url) else {
        panic!("expected playlist parse");
    };
    let mut known = HashSet::new();
    known.insert("Synthetic:a1:best".to_owned());
    let deduped = dedup_playlist_entries(parsed.entries, "best", &known);
    assert_eq!(deduped.len(), 1);
    assert_eq!(deduped[0].media_id, "a2");
}

#[test]
fn progress_parsing_and_disk_and_thumbs() {
    let p = parse_progress_line("JD_PROGRESS|1024|4096|NA|512.4|6.2|1|4");
    assert!(p.is_some());
    let Some(p) = p else { return };
    assert_eq!(p.stage, Some(TransferStage::Downloading));
    assert_eq!(p.downloaded_bytes, Some(1024));
    assert_eq!(p.total_bytes, Some(4096));
    assert_eq!(p.speed_bps, Some(512));
    assert_eq!(p.eta_secs, Some(6));
    assert_eq!(p.fragment_index, Some(1));
    assert_eq!(p.fragment_count, Some(4));

    let unknown_total = parse_progress_line("JD_PROGRESS|500|NA|NA|100|NA|NA|NA");
    assert_eq!(unknown_total.and_then(|u| u.total_bytes), None);
    assert_eq!(estimate_peak_disk_bytes(Some(1000), true, 500), 2750);
    assert_eq!(estimate_peak_disk_bytes(Some(1000), false, 500), 1600);

    let Some(dir) = TempDir::new().ok() else {
        return;
    };
    let cache = ThumbnailCache::new(dir.path().join("thumbs"), 2, 1024 * 1024);
    assert!(cache.put("k1", "jpg", b"aaa").is_ok());
    assert!(cache.put("k2", "jpg", b"bbb").is_ok());
    assert!(cache.put("k3", "jpg", b"ccc").is_ok());
    let count = fs::read_dir(cache.dir()).map_or(0, Iterator::count);
    assert!(count <= 2);
}

#[test]
fn managed_tool_install_rollback_and_active_guard() {
    let Some(dir) = TempDir::new().ok() else {
        return;
    };
    let managed = dir.path().join("managed");
    let src1 = dir.path().join("bin1");
    let src2 = dir.path().join("bin2");
    assert!(fs::write(&src1, b"#!/bin/sh\necho 2026.01.01\n").is_ok());
    assert!(fs::write(&src2, b"#!/bin/sh\necho 2026.02.02\n").is_ok());
    let h1 = sha256_file_hex(&src1).unwrap_or_default();
    let h2 = sha256_file_hex(&src2).unwrap_or_default();

    assert!(install_managed_binary(&managed, ToolKind::YtDlp, &src1, &h1, 1).is_err());
    assert!(install_managed_binary(&managed, ToolKind::YtDlp, &src1, "deadbeef", 0).is_err());
    assert!(install_managed_binary(&managed, ToolKind::YtDlp, &src1, &h1, 0).is_ok());
    assert!(install_managed_binary(&managed, ToolKind::YtDlp, &src2, &h2, 0).is_ok());
    assert!(rollback_managed_binary(&managed, ToolKind::YtDlp, 0).is_ok());
    let content = fs::read(managed.join(ToolKind::YtDlp.binary_name())).unwrap_or_default();
    assert!(String::from_utf8_lossy(&content).contains("2026.01.01"));
    assert_eq!(
        remove_managed_binary(&managed, ToolKind::YtDlp, 0).ok(),
        Some(true)
    );
}

#[tokio::test]
async fn real_ffmpeg_and_ffprobe_local_operations() {
    let token = CancelToken::default();
    let suite = discover_suite(&ToolOverrides::default(), &token).await;
    assert!(suite.ffmpeg.available);
    assert!(suite.ffprobe.available);
    let missing = probe_tool(
        ToolKind::Ffprobe,
        Some(Path::new("/nonexistent/ffprobe-missing")),
        None,
        &token,
    )
    .await;
    assert!(!missing.available && missing.diagnostic.is_some());

    let (Some(ffmpeg_path), Some(ffprobe_path)) =
        (suite.ffmpeg.path.as_deref(), suite.ffprobe.path.as_deref())
    else {
        return;
    };
    let Some(tmp) = TempDir::new().ok() else {
        return;
    };
    let mp4_path = tmp.path().join("synthetic.mp4");
    generate_synthetic_mp4(ffmpeg_path, &mp4_path).await;

    let report = probe_file(ffprobe_path, &mp4_path, &token).await;
    assert!(
        report
            .as_ref()
            .is_ok_and(|r| r.has_video() && r.has_audio())
    );
    assert!(
        verify_media(
            ffprobe_path,
            &mp4_path,
            &VerificationExpectation {
                require_video: true,
                require_audio: true,
                min_duration_millis: Some(1000),
                min_height: Some(240),
            },
            &token
        )
        .await
        .is_ok()
    );
    assert!(
        verify_media(
            ffprobe_path,
            &mp4_path,
            &VerificationExpectation {
                require_video: true,
                require_audio: true,
                min_duration_millis: Some(1000),
                min_height: Some(1080),
            },
            &token
        )
        .await
        .is_err()
    );

    let corrupt = tmp.path().join("corrupt.mp4");
    assert!(fs::write(&corrupt, b"not media").is_ok());
    assert!(probe_file(ffprobe_path, &corrupt, &token).await.is_err());
    verify_ffmpeg_local_transforms(
        ffmpeg_path,
        ffprobe_path,
        &mp4_path,
        tmp.path(),
        &suite.gpu,
        &token,
    )
    .await;
}

async fn verify_ffmpeg_local_transforms(
    ffmpeg_path: &Path,
    ffprobe_path: &Path,
    mp4_path: &Path,
    dir: &Path,
    gpu: &jd_media::tools::GpuCapabilities,
    token: &CancelToken,
) {
    let mkv_out = dir.join("remuxed.mkv");
    assert!(
        ffmpeg::remux_copy(ffmpeg_path, mp4_path, &mkv_out, token, |_| {})
            .await
            .is_ok()
    );
    let audio_out = dir.join("extracted.m4a");
    assert!(
        ffmpeg::extract_audio(
            ffmpeg_path,
            mp4_path,
            &audio_out,
            Some("copy"),
            None,
            token,
            |_| {}
        )
        .await
        .is_ok()
    );
    assert!(
        probe_file(ffprobe_path, &audio_out, token)
            .await
            .as_ref()
            .is_ok_and(|p| p.has_audio() && !p.has_video())
    );
    let tagged_out = dir.join("tagged.mp4");
    assert!(
        ffmpeg::set_metadata(
            ffmpeg_path,
            mp4_path,
            &tagged_out,
            &MetadataTags {
                title: Some("Synthetic Title".to_owned()),
                artist: Some("JD Test".to_owned()),
                album: None,
                comment: None,
            },
            token,
            |_| {}
        )
        .await
        .is_ok()
    );
    let converted_out = dir.join("converted.mkv");
    let used_gpu = ffmpeg::convert_media(
        ffmpeg_path,
        mp4_path,
        &converted_out,
        &TranscodeOptions {
            video_codec: Some("libx264".to_owned()),
            audio_codec: Some("aac".to_owned()),
            audio_bitrate: Some("96k".to_owned()),
            use_gpu: false,
        },
        gpu,
        token,
        |_| {},
    )
    .await;
    assert_eq!(used_gpu.ok(), Some(false));
}

#[tokio::test]
async fn real_ytdlp_loopback_mp4_hls_collisions_and_cancel() {
    let token = CancelToken::default();
    let suite = discover_suite(&ToolOverrides::default(), &token).await;
    let (Some(ffmpeg_path), Some(ytdlp_path)) =
        (suite.ffmpeg.path.as_deref(), suite.ytdlp.path.as_deref())
    else {
        return;
    };
    let Some(tmp) = TempDir::new().ok() else {
        return;
    };
    let mp4_path = tmp.path().join("synthetic.mp4");
    generate_synthetic_mp4(ffmpeg_path, &mp4_path).await;
    let hls_dir = tmp.path().join("hls");
    assert!(fs::create_dir_all(&hls_dir).is_ok());
    generate_synthetic_hls(ffmpeg_path, &hls_dir).await;

    let mut files = HashMap::new();
    files.insert(
        "/video.mp4".to_owned(),
        (
            "video/mp4".to_owned(),
            fs::read(&mp4_path).unwrap_or_default(),
        ),
    );
    if let Ok(entries) = fs::read_dir(&hls_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let ctype = if Path::new(&name)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("m3u8"))
            {
                "application/vnd.apple.mpegurl"
            } else {
                "video/mp2t"
            };
            files.insert(
                format!("/hls/{name}"),
                (ctype.to_owned(), fs::read(entry.path()).unwrap_or_default()),
            );
        }
    }
    let (port, server) = spawn_static_server(files).await;
    let direct_url = format!("http://127.0.0.1:{port}/video.mp4");
    let hls_url = format!("http://127.0.0.1:{port}/hls/stream.m3u8");
    assert!(inspect_media(ytdlp_path, &direct_url, &token).await.is_ok());

    let dest_root = tmp.path().join("dest");
    let stage_root = tmp.path().join("stage");
    let req = base_transfer_req(
        "job-mp4",
        direct_url,
        dest_root.clone(),
        stage_root.clone(),
        "Synthetic Clip",
    );
    let mut saw_stages = Vec::new();
    let outcome = run_transfer(&suite, &req, &token, |p| {
        if let Some(s) = p.stage {
            saw_stages.push(s);
        }
    })
    .await;
    assert!(
        outcome
            .as_ref()
            .is_ok_and(|o| o.verified && o.published_path.is_file())
    );
    assert!(saw_stages.contains(&TransferStage::Verifying));
    assert!(saw_stages.contains(&TransferStage::Completed));

    verify_collision_and_missing_probe(&suite, &req, &token).await;
    let hls_req = base_transfer_req("job-hls", hls_url, dest_root, stage_root, "Synthetic HLS");
    assert!(
        run_transfer(&suite, &hls_req, &token, |_| {})
            .await
            .as_ref()
            .is_ok_and(|o| o.verified && o.published_path.is_file())
    );
    verify_active_cancel_and_mixed_playlist(ytdlp_path, &token).await;
    server.abort();
}

async fn verify_collision_and_missing_probe(
    suite: &jd_media::tools::ToolSuite,
    req: &TransferRequest,
    token: &CancelToken,
) {
    assert!(matches!(
        run_transfer(suite, req, token, |_| {}).await,
        Err(TransferError::Collision(CollisionPolicy::Fail))
    ));
    let mut ask_req = req.clone();
    ask_req.collision = CollisionPolicy::Ask;
    assert!(matches!(
        run_transfer(suite, &ask_req, token, |_| {}).await,
        Err(TransferError::CollisionAsk(_))
    ));
    let mut skip_req = req.clone();
    skip_req.collision = CollisionPolicy::Skip;
    assert!(
        run_transfer(suite, &skip_req, token, |_| {})
            .await
            .as_ref()
            .is_ok_and(|o| o.skipped_existing)
    );
    let mut verify_req = req.clone();
    verify_req.collision = CollisionPolicy::Verify;
    assert!(
        run_transfer(suite, &verify_req, token, |_| {})
            .await
            .as_ref()
            .is_ok_and(|o| o.skipped_existing && o.verified)
    );
    let mut rename_req = req.clone();
    "job-rename".clone_into(&mut rename_req.job_tag);
    rename_req.collision = CollisionPolicy::Rename;
    assert!(
        run_transfer(suite, &rename_req, token, |_| {})
            .await
            .is_ok()
    );

    let mut no_probe_suite = suite.clone();
    no_probe_suite.ffprobe.available = false;
    assert!(matches!(
        run_transfer(&no_probe_suite, &rename_req, token, |_| {}).await,
        Err(TransferError::MissingFfprobe)
    ));
}

async fn verify_active_cancel_and_mixed_playlist(ytdlp_path: &Path, token: &CancelToken) {
    let active_cancel = CancelToken::default();
    let cancel_trigger = active_cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        cancel_trigger.cancel();
    });
    let sleep_spec = RunSpec::new(
        PathBuf::from("sleep"),
        vec![OsString::from("10")],
        Duration::from_secs(5),
    );
    let cancelled = run_command(&sleep_spec, &active_cancel).await;
    assert!(cancelled.is_err());

    let mixed_err = jd_media::playlist::inspect_playlist(
        ytdlp_path,
        "https://www.youtube.com/watch?v=abc12345678&list=PL123",
        &PlaylistRequest {
            mixed_policy: MixedUrlPolicy::AskDefaultSingle,
            order: PlaylistOrder::Forward,
            ..PlaylistRequest::default()
        },
        token,
    )
    .await;
    assert!(matches!(mixed_err, Err(PlaylistError::MixedUrlAsk)));
}
