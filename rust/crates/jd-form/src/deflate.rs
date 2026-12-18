use flate2::{Decompress, FlushDecompress, Status};
use std::fmt;

const CHUNK: usize = 32 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Truncated,
    Malformed,
    OutputLimit,
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Truncated => "unexpected end of deflate input",
            Self::Malformed => "malformed deflate data",
            Self::OutputLimit => "deflate output exceeds limit",
        })
    }
}

impl std::error::Error for Error {}

#[must_use]
pub fn is_zlib(cmf: u8, flg: u8) -> bool {
    cmf & 0x0f == 8 && cmf >> 4 <= 7 && (u16::from(cmf) << 8 | u16::from(flg)) % 31 == 0
}

pub fn decode(input: &[u8], max_output: usize) -> Result<Vec<u8>, Error> {
    let [cmf, flg, ..] = *input else {
        return Err(Error::Truncated);
    };
    let zlib = is_zlib(cmf, flg);
    if zlib && flg & 0x20 != 0 {
        return if input.len() < 6 {
            Err(Error::Truncated)
        } else {
            Ok(Vec::new())
        };
    }
    inflate(Decompress::new(zlib), input, max_output)
}

fn inflate(mut state: Decompress, input: &[u8], max_output: usize) -> Result<Vec<u8>, Error> {
    let mut output = Vec::new();
    let mut buffer = vec![0; CHUNK];
    loop {
        let consumed = usize::try_from(state.total_in()).map_err(|_| Error::Malformed)?;
        let rest = input.get(consumed..).ok_or(Error::Malformed)?;
        let before_out = state.total_out();
        let status = state
            .decompress(rest, &mut buffer, FlushDecompress::None)
            .map_err(|_| Error::Malformed)?;
        let produced =
            usize::try_from(state.total_out() - before_out).map_err(|_| Error::Malformed)?;
        let advanced = state.total_in() - u64::try_from(consumed).map_err(|_| Error::Malformed)?;
        if produced > max_output - output.len() {
            return Err(Error::OutputLimit);
        }
        output.extend_from_slice(buffer.get(..produced).ok_or(Error::Malformed)?);
        match status {
            Status::StreamEnd => return Ok(output),
            _ if produced == 0 && advanced == 0 => return Err(Error::Truncated),
            _ => {}
        }
    }
}
