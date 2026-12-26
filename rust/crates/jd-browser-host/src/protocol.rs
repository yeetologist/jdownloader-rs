use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};

pub const PROTOCOL_VERSION: u8 = 1;
pub const MAX_INBOUND_BYTES: usize = 256 * 1024;
pub const MAX_OUTBOUND_BYTES: usize = 512 * 1024;
pub const MAX_ITEMS_PER_REQUEST: usize = 500;
pub const MAX_URL_LENGTH: usize = 4096;
pub const MAX_PACKAGE_LENGTH: usize = 160;
pub const MAX_FILENAME_LENGTH: usize = 255;
pub const MAX_DESCRIPTION_LENGTH: usize = 512;
pub const MAX_ID_LENGTH: usize = 64;

#[derive(Debug, thiserror::Error)]
pub enum FrameError {
    #[error("native messaging frame is empty")]
    Empty,
    #[error("native messaging frame size {size} exceeds limit {limit}")]
    Oversized { size: usize, limit: usize },
    #[error("native messaging frame ended unexpectedly")]
    Truncated,
    #[error("native messaging frame is not valid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("I/O error while processing native messaging frame: {0}")]
    Io(#[from] io::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Intent {
    Download,
    Media,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    Linkgrabber,
    Queue,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubmittedLink {
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransferHandoff {
    pub browser_download_id: u64,
    pub confirmed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_size: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum ControlAction {
    Pause {
        job_id: u64,
    },
    Resume {
        job_id: u64,
    },
    Cancel {
        job_id: u64,
    },
    DaemonStop,
    PromoteLinks {
        selection: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        package: Option<String>,
    },
    RemoveLinks {
        selection: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum RequestOp {
    Ping,
    Status,
    SubmitLinks {
        items: Vec<SubmittedLink>,
        intent: Intent,
        target: Target,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        package: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        page_url: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        handoff: Option<TransferHandoff>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attention_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        job_id: Option<u64>,
    },
    Control {
        command: ControlAction,
    },
    AttentionList,
    AttentionNavigate {
        attention_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        job_id: Option<u64>,
        confirmed: bool,
    },
    AttentionRetry {
        attention_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        job_id: Option<u64>,
        confirmed: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequestEnvelope {
    pub version: u8,
    pub id: String,
    pub request: RequestOp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    InvalidRequest,
    UnsupportedVersion,
    UnauthorizedCaller,
    CapabilityUnavailable,
    HandoffUnconfirmed,
    ReplayDetected,
    CrossJobMismatch,
    HostUnavailable,
    CommandFailed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    Linkgrabber,
    DirectQueue,
    DaemonControl,
    JobControl,
    MediaPipeline,
    TransferHandoff,
    AttentionWorkflow,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    pub supported: Vec<Capability>,
    pub unavailable: Vec<Capability>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemRejection {
    pub url: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubmitOutcome {
    pub accepted: bool,
    pub accepted_count: usize,
    pub duplicate_count: usize,
    pub intent: Intent,
    pub target: Target,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rejected: Vec<ItemRejection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handoff_download_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobSummary {
    pub id: u64,
    pub state: String,
    pub output: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrabbedLink {
    pub id: u64,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusReport {
    pub daemon_state: String,
    pub jobs: Vec<JobSummary>,
    pub grabbed_links: Vec<GrabbedLink>,
    pub raw_status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlOutcome {
    pub applied: bool,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttentionEntry {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job_id: Option<u64>,
    pub provider: String,
    pub source_url: String,
    pub detection: String,
    pub workflow: String,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limitation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttentionReport {
    pub pending: usize,
    pub downloads: usize,
    pub links: usize,
    pub items: Vec<AttentionEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NavigationTarget {
    pub attention_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job_id: Option<u64>,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limitation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ResponsePayload {
    Pong {
        host_version: String,
        capabilities: Capabilities,
    },
    Submitted(SubmitOutcome),
    Status(StatusReport),
    Controlled(ControlOutcome),
    Attention(AttentionReport),
    Navigation(NavigationTarget),
    Error {
        code: ErrorCode,
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResponseEnvelope {
    pub version: u8,
    pub id: String,
    pub ok: bool,
    pub payload: ResponsePayload,
}

impl ResponseEnvelope {
    #[must_use]
    pub fn ok(id: String, payload: ResponsePayload) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            id,
            ok: true,
            payload,
        }
    }

    #[must_use]
    pub fn err(id: String, code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            id,
            ok: false,
            payload: ResponsePayload::Error {
                code,
                message: message.into(),
            },
        }
    }
}

pub fn read_frame<R: Read>(reader: &mut R) -> Result<Option<RequestEnvelope>, FrameError> {
    let mut header = [0_u8; 4];
    let mut read_total = 0_usize;
    while read_total < header.len() {
        let count = reader.read(&mut header[read_total..])?;
        if count == 0 {
            if read_total == 0 {
                return Ok(None);
            }
            return Err(FrameError::Truncated);
        }
        read_total += count;
    }
    let len = usize::try_from(u32::from_le_bytes(header)).map_err(|_| FrameError::Oversized {
        size: usize::MAX,
        limit: MAX_INBOUND_BYTES,
    })?;
    if len == 0 {
        return Err(FrameError::Empty);
    }
    if len > MAX_INBOUND_BYTES {
        return Err(FrameError::Oversized {
            size: len,
            limit: MAX_INBOUND_BYTES,
        });
    }
    let mut payload = vec![0_u8; len];
    reader.read_exact(&mut payload).map_err(|error| {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            FrameError::Truncated
        } else {
            FrameError::Io(error)
        }
    })?;
    let envelope = serde_json::from_slice::<RequestEnvelope>(&payload)?;
    Ok(Some(envelope))
}

pub fn write_frame<W: Write>(
    writer: &mut W,
    response: &ResponseEnvelope,
) -> Result<(), FrameError> {
    let bytes = serde_json::to_vec(response)?;
    if bytes.is_empty() {
        return Err(FrameError::Empty);
    }
    if bytes.len() > MAX_OUTBOUND_BYTES {
        return Err(FrameError::Oversized {
            size: bytes.len(),
            limit: MAX_OUTBOUND_BYTES,
        });
    }
    let len = u32::try_from(bytes.len()).map_err(|_| FrameError::Oversized {
        size: bytes.len(),
        limit: MAX_OUTBOUND_BYTES,
    })?;
    writer.write_all(&len.to_le_bytes())?;
    writer.write_all(&bytes)?;
    writer.flush()?;
    Ok(())
}
