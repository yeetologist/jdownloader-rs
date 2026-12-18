use brotli_decompressor::{
    BrotliDecoderErrorCode, BrotliDecompressStream, BrotliResult, BrotliState, StandardAlloc,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Empty,
    Malformed,
    LimitExceeded,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Empty => "empty brotli stream",
            Self::Malformed => "malformed brotli stream",
            Self::LimitExceeded => "brotli output exceeds limit",
        })
    }
}

impl std::error::Error for Error {}

pub fn decode(input: &[u8], max_output: usize) -> Result<Vec<u8>, Error> {
    if input.is_empty() {
        return Err(Error::Empty);
    }
    inflate(input, max_output, true)
}

fn inflate(input: &[u8], max_output: usize, retry: bool) -> Result<Vec<u8>, Error> {
    let mut state = BrotliState::new_strict(
        StandardAlloc::default(),
        StandardAlloc::default(),
        StandardAlloc::default(),
    );
    let mut output = Vec::new();
    let mut buffer = [0u8; 4096];
    let mut available_in = input.len();
    let mut input_offset = 0;
    let mut total = 0;
    loop {
        let mut available_out = buffer.len();
        let mut output_offset = 0;
        let result = BrotliDecompressStream(
            &mut available_in,
            &mut input_offset,
            input,
            &mut available_out,
            &mut output_offset,
            &mut buffer,
            &mut total,
            &mut state,
        );
        if output_offset > max_output.saturating_sub(output.len()) {
            return Err(Error::LimitExceeded);
        }
        output.extend_from_slice(&buffer[..output_offset]);
        if retry
            && matches!(
                state.error_code,
                BrotliDecoderErrorCode::BROTLI_DECODER_ERROR_FORMAT_PADDING_1
            )
            && state.is_metadata != 0
            && state.is_last_metablock == 0
            && state.meta_block_remaining_len > 0
            && let Some(index) = input_offset.checked_sub(1)
            && let Some(&byte) = input.get(index)
            && byte & 0xc0 == 0x40
            && let Some(start) = index.checked_sub(1)
            && input.get(start).is_some_and(|b| b & 0x3f == 0x16)
            && usize::from(u16::from_le_bytes([input[start], byte]) >> 6 & 0xff) + 1
                == usize::try_from(state.meta_block_remaining_len).map_err(|_| Error::Malformed)?
        {
            let mut aligned = input.to_vec();
            aligned[index] &= !0x40;
            drop(state);
            drop(output);
            return inflate(&aligned, max_output, false);
        }
        match result {
            BrotliResult::NeedsMoreOutput => {}
            BrotliResult::ResultSuccess if available_in == 0 => return Ok(output),
            _ => return Err(Error::Malformed),
        }
    }
}
