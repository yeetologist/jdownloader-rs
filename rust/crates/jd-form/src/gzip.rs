use flate2::{Crc, Decompress, FlushDecompress, Status};
use std::fmt;

const BUFFER: usize = 512;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Eof,
    UnexpectedEnd,
    NotGzip,
    UnsupportedMethod,
    CorruptHeader,
    CorruptTrailer,
    Corrupt,
    Deflate(String),
    Limit,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Eof => "unexpected end of gzip stream",
            Self::UnexpectedEnd => "Unexpected end of ZLIB input stream",
            Self::NotGzip => "Not in GZIP format",
            Self::UnsupportedMethod => "Unsupported compression method",
            Self::CorruptHeader => "Corrupt GZIP header",
            Self::CorruptTrailer => "Corrupt GZIP trailer",
            Self::Deflate(message) => message,
            Self::Corrupt => "invalid deflate data",
            Self::Limit => "decoded output exceeds limit",
        })
    }
}

impl std::error::Error for Error {}

fn byte(input: &[u8], pos: &mut usize) -> Result<u8, Error> {
    let value = *input.get(*pos).ok_or(Error::Eof)?;
    *pos += 1;
    Ok(value)
}

fn short(input: &[u8], pos: &mut usize) -> Result<u16, Error> {
    let low = byte(input, pos)?;
    Ok(u16::from_le_bytes([low, byte(input, pos)?]))
}

fn word(input: &[u8], pos: &mut usize) -> Result<u32, Error> {
    let low = u32::from(short(input, pos)?);
    Ok(low | u32::from(short(input, pos)?) << 16)
}

fn delta(after: u64, before: u64) -> Result<usize, Error> {
    usize::try_from(after - before).map_err(|_| Error::Corrupt)
}

fn skip_zero(input: &[u8], pos: &mut usize) -> Result<(), Error> {
    while byte(input, pos)? != 0 {}
    Ok(())
}

fn header(input: &[u8], start: usize) -> Result<usize, Error> {
    let mut pos = start;
    if short(input, &mut pos)? != 0x8b1f {
        return Err(Error::NotGzip);
    }
    if byte(input, &mut pos)? != 8 {
        return Err(Error::UnsupportedMethod);
    }
    let flags = byte(input, &mut pos)?;
    for _ in 0..6 {
        byte(input, &mut pos)?;
    }
    if flags & 4 != 0 {
        let length = short(input, &mut pos)?;
        for _ in 0..length {
            byte(input, &mut pos)?;
        }
    }
    if flags & 8 != 0 {
        skip_zero(input, &mut pos)?;
    }
    if flags & 16 != 0 {
        skip_zero(input, &mut pos)?;
    }
    if flags & 2 != 0 {
        let mut crc = Crc::new();
        crc.update(&input[start..pos]);
        if u32::from(short(input, &mut pos)?) != crc.sum() & 0xffff {
            return Err(Error::CorruptHeader);
        }
    }
    Ok(pos)
}

struct Member {
    end: usize,
    crc: u32,
    size: u32,
}

fn inflate(
    input: &[u8],
    start: usize,
    buffer_end: &mut usize,
    output: &mut Vec<u8>,
    max_output: usize,
) -> Result<Member, Error> {
    let mut inflater = Decompress::new(false);
    let mut crc = Crc::new();
    let mut scratch = [0u8; 4096];
    let mut pos = start;
    loop {
        let (before_in, before_out) = (inflater.total_in(), inflater.total_out());
        let status = inflater
            .decompress(
                &input[pos..*buffer_end],
                &mut scratch,
                FlushDecompress::None,
            )
            .map_err(|e| {
                e.message()
                    .map_or(Error::Corrupt, |s| Error::Deflate(s.to_owned()))
            })?;
        let consumed = delta(inflater.total_in(), before_in)?;
        let produced = delta(inflater.total_out(), before_out)?;
        pos += consumed;
        if produced > max_output.saturating_sub(output.len()) {
            return Err(Error::Limit);
        }
        output.extend_from_slice(&scratch[..produced]);
        crc.update(&scratch[..produced]);
        if status == Status::StreamEnd {
            return Ok(Member {
                end: pos,
                crc: crc.sum(),
                size: u32::try_from(inflater.total_out() & 0xffff_ffff)
                    .map_err(|_| Error::Corrupt)?,
            });
        }
        if produced == 0 && pos == *buffer_end {
            if *buffer_end >= input.len() {
                return Err(Error::UnexpectedEnd);
            }
            *buffer_end = input.len().min(*buffer_end + BUFFER);
        } else if produced == 0 && consumed == 0 {
            return Err(Error::Corrupt);
        }
    }
}

pub fn decode(input: &[u8], max_output: usize) -> Result<Vec<u8>, Error> {
    let mut output = Vec::new();
    let mut start = header(input, 0)?;
    let mut buffer_end = start;
    loop {
        let member = inflate(input, start, &mut buffer_end, &mut output, max_output)?;
        let mut pos = member.end;
        let crc = word(input, &mut pos)?;
        let size = word(input, &mut pos)?;
        if crc != member.crc || size != member.size {
            return Err(Error::CorruptTrailer);
        }
        buffer_end = buffer_end.max(pos);
        if pos >= input.len() {
            return Ok(output);
        }
        match header(input, pos) {
            Ok(next) => {
                start = next;
                buffer_end = buffer_end.max(next);
            }
            Err(_) => return Ok(output),
        }
    }
}
