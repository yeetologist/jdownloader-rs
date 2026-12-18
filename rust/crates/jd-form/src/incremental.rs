use crate::{
    bodymode::Mode, brreader::BrReader, chunkreader::ChunkReader, deflatereader::DeflateReader,
    fixedreader::FixedReader, gzipreader::GzipReader, limits::Limits, redirect::Method,
    response::Response, responseheaders::ResponseHeaders, streaming, trailers, transfer,
};
use std::io::{self, BufRead, BufReader, Read, Write};

#[derive(Debug)]
pub enum Error {
    Replay(streaming::Error),
    Transfer(transfer::Error),
    Trailer(trailers::Error),
    Input(io::Error),
    ExcessData,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Replay(e) => e.fmt(f),
            Self::Transfer(e) => e.fmt(f),
            Self::Trailer(e) => e.fmt(f),
            Self::Input(e) => e.fmt(f),
            Self::ExcessData => f.write_str("unexpected data after compressed stream"),
        }
    }
}
impl std::error::Error for Error {}

#[derive(Debug)]
pub struct Receipt {
    pub head: Response,
    pub mode: Mode,
    pub trailers: ResponseHeaders,
    pub encoded: u64,
    pub written: u64,
}

fn decode<R: Read, W: Write>(
    reader: R,
    writer: &mut W,
    encoding: &str,
    limits: Limits,
) -> Result<(u64, u64), Error> {
    let cap = (limits.encoded as u64).saturating_add(1);
    let mut input = BufReader::new(reader.take(cap));
    let max = limits.output_limit(limits.encoded);
    let max = if matches!(encoding, "" | "identity" | "none") {
        max.min(limits.encoded)
    } else {
        max
    };
    let mut copy = |mut source: &mut dyn Read| {
        transfer::copy(&mut source, writer, max as u64).map_err(Error::Transfer)
    };
    let written = match encoding {
        "" | "identity" | "none" => copy(&mut input)?,
        "gzip" | "x-gzip" => copy(&mut GzipReader::new(&mut input, max))?,
        "deflate" | "x-deflate" => copy(&mut DeflateReader::new(&mut input, max))?,
        "br" => copy(&mut BrReader::new(&mut input, max))?,
        _ => return Err(Error::Replay(streaming::Error::Encoding)),
    };
    if !input.fill_buf().map_err(Error::Input)?.is_empty() {
        return Err(Error::ExcessData);
    }
    let encoded = cap - input.get_ref().limit();
    limits
        .check(
            0,
            usize::try_from(encoded).map_err(|_| Error::ExcessData)?,
            usize::try_from(written).map_err(|_| Error::ExcessData)?,
        )
        .map_err(|e| Error::Replay(streaming::Error::Limit(e)))?;
    Ok((encoded, written))
}

pub fn replay<R: BufRead, W: Write>(
    reader: &mut R,
    writer: &mut W,
    method: Method,
    limits: Limits,
) -> Result<Receipt, Error> {
    let (head, headers, mode, _) =
        streaming::head(reader, method, limits).map_err(Error::Replay)?;
    let mut trailers = ResponseHeaders::default();
    let encoding = match headers.all("Content-Encoding") {
        _ if mode == Mode::Empty => String::new(),
        [] => String::new(),
        [s] => s.to_ascii_lowercase(),
        _ => return Err(Error::Replay(streaming::Error::Encoding)),
    };
    let (encoded, written) = match mode {
        Mode::Empty => (0, 0),
        Mode::Fixed(n) if n > limits.encoded as u64 => {
            return Err(Error::Replay(streaming::Error::Framing));
        }
        Mode::Fixed(n) => decode(
            FixedReader::new(reader, n),
            writer,
            &encoding,
            Limits {
                encoded: usize::try_from(n).map_err(|_| Error::ExcessData)?,
                ..limits
            },
        )?,
        Mode::UntilEof => decode(reader, writer, &encoding, limits)?,
        Mode::Chunked => {
            let wire = reader.by_ref().take(limits.encoded as u64);
            let mut chunks = ChunkReader::new(wire, limits.head, limits.encoded);
            let counts = decode(&mut chunks, writer, &encoding, limits)?;
            trailers =
                trailers::read(&mut chunks.into_inner(), limits.head).map_err(Error::Trailer)?;
            counts
        }
    };
    Ok(Receipt {
        head,
        mode,
        trailers,
        encoded,
        written,
    })
}
