pub mod allowlist;
pub mod bridge;
pub mod protocol;
pub mod templates;
pub mod validate;

use bridge::Bridge;
use protocol::{ErrorCode, FrameError, ResponseEnvelope, read_frame, write_frame};
use std::io::{Read, Write};

pub fn serve_stream<R: Read, W: Write>(
    reader: &mut R,
    writer: &mut W,
    bridge: &Bridge,
) -> Result<(), FrameError> {
    loop {
        match read_frame(reader) {
            Ok(Some(request)) => {
                let response = bridge.handle(request);
                write_frame(writer, &response)?;
            }
            Ok(None) => return Ok(()),
            Err(
                error @ (FrameError::Empty | FrameError::Oversized { .. } | FrameError::Truncated),
            ) => {
                let response = ResponseEnvelope::err(
                    String::new(),
                    ErrorCode::InvalidRequest,
                    error.to_string(),
                );
                let _ = write_frame(writer, &response);
                return Err(error);
            }
            Err(FrameError::Json(json_error)) => {
                let response = ResponseEnvelope::err(
                    String::new(),
                    ErrorCode::InvalidRequest,
                    format!("invalid JSON request: {json_error}"),
                );
                write_frame(writer, &response)?;
            }
            Err(FrameError::Io(io_error)) => return Err(FrameError::Io(io_error)),
        }
    }
}
