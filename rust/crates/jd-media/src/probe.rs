use crate::process::{Error as ProcessError, RunSpec, run_command, validate_path};
use jd_form::cancel::CancelToken;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{ffi::OsString, path::Path, time::Duration};
use thiserror::Error;

const PROBE_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Error)]
pub enum Error {
    #[error(transparent)]
    Process(#[from] ProcessError),
    #[error("ffprobe returned invalid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("media file failed verification: {0}")]
    VerificationFailed(String),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct StreamProbe {
    pub index: u32,
    pub codec_type: String,
    pub codec_name: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub sample_rate_hz: Option<u32>,
    pub channels: Option<u32>,
    pub language: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProbeReport {
    pub format_name: String,
    pub duration_millis: Option<u64>,
    pub size_bytes: Option<u64>,
    pub bit_rate: Option<u64>,
    pub streams: Vec<StreamProbe>,
}

impl ProbeReport {
    #[must_use]
    pub fn video_stream(&self) -> Option<&StreamProbe> {
        self.streams.iter().find(|s| s.codec_type == "video")
    }

    #[must_use]
    pub fn audio_stream(&self) -> Option<&StreamProbe> {
        self.streams.iter().find(|s| s.codec_type == "audio")
    }

    #[must_use]
    pub fn has_video(&self) -> bool {
        self.video_stream().is_some()
    }

    #[must_use]
    pub fn has_audio(&self) -> bool {
        self.audio_stream().is_some()
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct VerificationExpectation {
    pub require_video: bool,
    pub require_audio: bool,
    pub min_duration_millis: Option<u64>,
    pub min_height: Option<u32>,
}

pub async fn probe_file(
    ffprobe_path: &Path,
    media_path: &Path,
    token: &CancelToken,
) -> Result<ProbeReport, Error> {
    validate_path(media_path)?;
    let args = vec![
        OsString::from("-v"),
        OsString::from("error"),
        OsString::from("-show_format"),
        OsString::from("-show_streams"),
        OsString::from("-of"),
        OsString::from("json"),
        OsString::from("--"),
        media_path.as_os_str().to_os_string(),
    ];
    let spec = RunSpec::new(ffprobe_path.to_path_buf(), args, PROBE_TIMEOUT);
    let output = run_command(&spec, token).await?;
    parse_probe_json(&output.stdout)
}

pub fn parse_probe_json(raw: &str) -> Result<ProbeReport, Error> {
    let val: Value = serde_json::from_str(raw)?;
    let format = val.get("format");
    let format_name = format
        .and_then(|f| f.get("format_name"))
        .and_then(Value::as_str)
        .unwrap_or("unknown")
        .to_owned();
    let duration_millis = format
        .and_then(|f| f.get("duration"))
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|d| d.is_finite() && *d >= 0.0)
        .map(|d| {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let ms = (d * 1000.0).round() as u64;
            ms
        });
    let size_bytes = format
        .and_then(|f| f.get("size"))
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<u64>().ok());
    let bit_rate = format
        .and_then(|f| f.get("bit_rate"))
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<u64>().ok());
    let mut streams = Vec::new();
    if let Some(arr) = val.get("streams").and_then(Value::as_array) {
        for item in arr {
            let index = item
                .get("index")
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok())
                .unwrap_or(0);
            let codec_type = item
                .get("codec_type")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_owned();
            let codec_name = item
                .get("codec_name")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let width = item
                .get("width")
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok());
            let height = item
                .get("height")
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok());
            let sample_rate_hz = item
                .get("sample_rate")
                .and_then(Value::as_str)
                .and_then(|s| s.parse::<u32>().ok());
            let channels = item
                .get("channels")
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok());
            let language = item
                .get("tags")
                .and_then(|t| t.get("language"))
                .and_then(Value::as_str)
                .map(str::to_owned);
            streams.push(StreamProbe {
                index,
                codec_type,
                codec_name,
                width,
                height,
                sample_rate_hz,
                channels,
                language,
            });
        }
    }
    Ok(ProbeReport {
        format_name,
        duration_millis,
        size_bytes,
        bit_rate,
        streams,
    })
}

pub async fn verify_media(
    ffprobe_path: &Path,
    media_path: &Path,
    expected: &VerificationExpectation,
    token: &CancelToken,
) -> Result<ProbeReport, Error> {
    let report = probe_file(ffprobe_path, media_path, token).await?;
    validate_probe(&report, expected)?;
    Ok(report)
}

pub fn validate_probe(
    report: &ProbeReport,
    expected: &VerificationExpectation,
) -> Result<(), Error> {
    if report.streams.is_empty() {
        return Err(Error::VerificationFailed(
            "no readable media streams found".to_owned(),
        ));
    }
    if expected.require_video && !report.has_video() {
        return Err(Error::VerificationFailed(
            "expected a video stream but none was found".to_owned(),
        ));
    }
    if expected.require_audio && !report.has_audio() {
        return Err(Error::VerificationFailed(
            "expected an audio stream but none was found".to_owned(),
        ));
    }
    if let Some(min_ms) = expected.min_duration_millis {
        let actual = report.duration_millis.unwrap_or(0);
        if actual < min_ms {
            return Err(Error::VerificationFailed(format!(
                "duration {actual}ms is shorter than minimum {min_ms}ms"
            )));
        }
    }
    if let Some(min_h) = expected.min_height {
        let actual_h = report.video_stream().and_then(|v| v.height).unwrap_or(0);
        if actual_h < min_h {
            return Err(Error::VerificationFailed(format!(
                "video height {actual_h}p is below required {min_h}p"
            )));
        }
    }
    Ok(())
}
