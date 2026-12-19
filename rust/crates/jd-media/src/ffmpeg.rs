use crate::{
    process::{Error as ProcessError, RunSpec, run_streaming, validate_arg, validate_path},
    tools::GpuCapabilities,
};
use jd_form::cancel::CancelToken;
use serde::{Deserialize, Serialize};
use std::{ffi::OsString, path::Path, time::Duration};
use thiserror::Error;

const DEFAULT_FFMPEG_TIMEOUT: Duration = Duration::from_secs(3600);

#[derive(Debug, Error)]
pub enum Error {
    #[error(transparent)]
    Process(#[from] ProcessError),
    #[error("invalid ffmpeg option: {0}")]
    InvalidOption(String),
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct FfmpegProgress {
    pub out_time_millis: Option<u64>,
    pub total_size_bytes: Option<u64>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct MetadataTags {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub comment: Option<String>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct TranscodeOptions {
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub audio_bitrate: Option<String>,
    pub use_gpu: bool,
}

pub async fn merge_streams<F>(
    ffmpeg_path: &Path,
    video_in: &Path,
    audio_in: &Path,
    output: &Path,
    token: &CancelToken,
    on_progress: F,
) -> Result<(), Error>
where
    F: FnMut(FfmpegProgress) + Send,
{
    validate_path(video_in)?;
    validate_path(audio_in)?;
    validate_path(output)?;
    let args = vec![
        OsString::from("-hide_banner"),
        OsString::from("-loglevel"),
        OsString::from("error"),
        OsString::from("-n"),
        OsString::from("-i"),
        video_in.as_os_str().to_os_string(),
        OsString::from("-i"),
        audio_in.as_os_str().to_os_string(),
        OsString::from("-map"),
        OsString::from("0:v:0"),
        OsString::from("-map"),
        OsString::from("1:a:0"),
        OsString::from("-c"),
        OsString::from("copy"),
        OsString::from("-progress"),
        OsString::from("pipe:1"),
        output.as_os_str().to_os_string(),
    ];
    run_ffmpeg(ffmpeg_path, args, token, on_progress).await
}

pub async fn remux_copy<F>(
    ffmpeg_path: &Path,
    input: &Path,
    output: &Path,
    token: &CancelToken,
    on_progress: F,
) -> Result<(), Error>
where
    F: FnMut(FfmpegProgress) + Send,
{
    validate_path(input)?;
    validate_path(output)?;
    let args = vec![
        OsString::from("-hide_banner"),
        OsString::from("-loglevel"),
        OsString::from("error"),
        OsString::from("-n"),
        OsString::from("-i"),
        input.as_os_str().to_os_string(),
        OsString::from("-c"),
        OsString::from("copy"),
        OsString::from("-progress"),
        OsString::from("pipe:1"),
        output.as_os_str().to_os_string(),
    ];
    run_ffmpeg(ffmpeg_path, args, token, on_progress).await
}

pub async fn download_hls<F>(
    ffmpeg_path: &Path,
    hls_url: &str,
    referer: Option<&str>,
    output: &Path,
    token: &CancelToken,
    on_progress: F,
) -> Result<(), Error>
where
    F: FnMut(FfmpegProgress) + Send,
{
    if !(hls_url.starts_with("https://") || hls_url.starts_with("http://127.0.0.1:"))
        || hls_url.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(Error::InvalidOption("invalid HLS URL".to_owned()));
    }
    validate_path(output)?;
    let mut args = vec![
        OsString::from("-hide_banner"),
        OsString::from("-loglevel"),
        OsString::from("error"),
        OsString::from("-y"),
    ];
    if let Some(r) = referer {
        if r.chars().any(char::is_control) {
            return Err(Error::InvalidOption("invalid referer header".to_owned()));
        }
        args.push(OsString::from("-headers"));
        args.push(OsString::from(format!("Referer: {r}\r\n")));
    }
    args.extend([
        OsString::from("-i"),
        OsString::from(hls_url),
        OsString::from("-c"),
        OsString::from("copy"),
        OsString::from("-movflags"),
        OsString::from("+faststart"),
        OsString::from("-f"),
        OsString::from("mp4"),
        OsString::from("-progress"),
        OsString::from("pipe:1"),
        output.as_os_str().to_os_string(),
    ]);
    run_ffmpeg(ffmpeg_path, args, token, on_progress).await
}

pub async fn extract_audio<F>(
    ffmpeg_path: &Path,
    input: &Path,
    output: &Path,
    audio_codec: Option<&str>,
    bitrate: Option<&str>,
    token: &CancelToken,
    on_progress: F,
) -> Result<(), Error>
where
    F: FnMut(FfmpegProgress) + Send,
{
    validate_path(input)?;
    validate_path(output)?;
    let mut args = vec![
        OsString::from("-hide_banner"),
        OsString::from("-loglevel"),
        OsString::from("error"),
        OsString::from("-n"),
        OsString::from("-i"),
        input.as_os_str().to_os_string(),
        OsString::from("-vn"),
    ];
    let codec = audio_codec.unwrap_or("copy");
    validate_arg(codec)?;
    args.push(OsString::from("-c:a"));
    args.push(OsString::from(codec));
    if let Some(br) = bitrate {
        validate_arg(br)?;
        args.push(OsString::from("-b:a"));
        args.push(OsString::from(br));
    }
    args.push(OsString::from("-progress"));
    args.push(OsString::from("pipe:1"));
    args.push(output.as_os_str().to_os_string());
    run_ffmpeg(ffmpeg_path, args, token, on_progress).await
}

pub async fn set_metadata<F>(
    ffmpeg_path: &Path,
    input: &Path,
    output: &Path,
    tags: &MetadataTags,
    token: &CancelToken,
    on_progress: F,
) -> Result<(), Error>
where
    F: FnMut(FfmpegProgress) + Send,
{
    validate_path(input)?;
    validate_path(output)?;
    let mut args = vec![
        OsString::from("-hide_banner"),
        OsString::from("-loglevel"),
        OsString::from("error"),
        OsString::from("-n"),
        OsString::from("-i"),
        input.as_os_str().to_os_string(),
        OsString::from("-c"),
        OsString::from("copy"),
    ];
    for (k, v) in [
        ("title", &tags.title),
        ("artist", &tags.artist),
        ("album", &tags.album),
        ("comment", &tags.comment),
    ] {
        if let Some(val) = v {
            validate_arg(val)?;
            args.push(OsString::from("-metadata"));
            args.push(OsString::from(format!("{k}={val}")));
        }
    }
    args.push(OsString::from("-progress"));
    args.push(OsString::from("pipe:1"));
    args.push(output.as_os_str().to_os_string());
    run_ffmpeg(ffmpeg_path, args, token, on_progress).await
}

pub async fn convert_media<F>(
    ffmpeg_path: &Path,
    input: &Path,
    output: &Path,
    opts: &TranscodeOptions,
    gpu: &GpuCapabilities,
    token: &CancelToken,
    mut on_progress: F,
) -> Result<bool, Error>
where
    F: FnMut(FfmpegProgress) + Send,
{
    validate_path(input)?;
    validate_path(output)?;
    if opts.use_gpu
        && let Some(hw_encoder) = gpu.preferred_h264_encoder()
    {
        let hw_args = build_convert_args(input, output, Some(hw_encoder), opts)?;
        if run_ffmpeg(ffmpeg_path, hw_args, token, &mut on_progress)
            .await
            .is_ok()
        {
            return Ok(true);
        }
        let _ = std::fs::remove_file(output);
    }
    let sw_args = build_convert_args(input, output, opts.video_codec.as_deref(), opts)?;
    run_ffmpeg(ffmpeg_path, sw_args, token, on_progress).await?;
    Ok(false)
}

fn build_convert_args(
    input: &Path,
    output: &Path,
    vcodec: Option<&str>,
    opts: &TranscodeOptions,
) -> Result<Vec<OsString>, Error> {
    let mut args = vec![
        OsString::from("-hide_banner"),
        OsString::from("-loglevel"),
        OsString::from("error"),
        OsString::from("-n"),
        OsString::from("-i"),
        input.as_os_str().to_os_string(),
    ];
    if let Some(vc) = vcodec {
        validate_arg(vc)?;
        args.push(OsString::from("-c:v"));
        args.push(OsString::from(vc));
    }
    if let Some(ac) = &opts.audio_codec {
        validate_arg(ac)?;
        args.push(OsString::from("-c:a"));
        args.push(OsString::from(ac));
    }
    if let Some(br) = &opts.audio_bitrate {
        validate_arg(br)?;
        args.push(OsString::from("-b:a"));
        args.push(OsString::from(br));
    }
    args.push(OsString::from("-progress"));
    args.push(OsString::from("pipe:1"));
    args.push(output.as_os_str().to_os_string());
    Ok(args)
}

async fn run_ffmpeg<F>(
    ffmpeg_path: &Path,
    args: Vec<OsString>,
    token: &CancelToken,
    mut on_progress: F,
) -> Result<(), Error>
where
    F: FnMut(FfmpegProgress) + Send,
{
    let spec = RunSpec::new(ffmpeg_path.to_path_buf(), args, DEFAULT_FFMPEG_TIMEOUT);
    let mut current = FfmpegProgress::default();
    run_streaming(&spec, token, |line| {
        if let Some(val) = line.strip_prefix("out_time_us=") {
            if let Ok(us) = val.trim().parse::<u64>() {
                current.out_time_millis = Some(us / 1000);
            }
        } else if let Some(val) = line.strip_prefix("total_size=") {
            if let Ok(bytes) = val.trim().parse::<u64>() {
                current.total_size_bytes = Some(bytes);
            }
        } else if line.starts_with("progress=") {
            on_progress(current);
        }
    })
    .await?;
    Ok(())
}
