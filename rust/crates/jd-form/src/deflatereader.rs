use crate::deflate::{Error, is_zlib};
use flate2::{Decompress, FlushDecompress, Status};
use std::io::{self, BufRead, ErrorKind, Read};

pub struct DeflateReader<R> {
    inner: R,
    prefix: [u8; 2],
    filled: usize,
    decoder: Option<Decompress>,
    remaining: usize,
    end: Option<Result<(), Error>>,
}

fn invalid(error: Error) -> io::Error {
    let kind = match error {
        Error::Truncated => ErrorKind::UnexpectedEof,
        Error::Malformed | Error::OutputLimit => ErrorKind::InvalidData,
    };
    io::Error::new(kind, error)
}

impl<R: BufRead> DeflateReader<R> {
    #[must_use]
    pub fn new(inner: R, max_output: usize) -> Self {
        Self {
            inner,
            prefix: [0; 2],
            filled: 0,
            decoder: None,
            remaining: max_output,
            end: None,
        }
    }

    fn fail(&mut self, error: Error) -> io::Error {
        self.end = Some(Err(error));
        invalid(error)
    }
}

impl<R: BufRead> Read for DeflateReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if let Some(end) = self.end {
            return end.map(|()| 0).map_err(invalid);
        }
        while self.filled < 2 {
            let n = self.inner.read(&mut self.prefix[self.filled..])?;
            if n == 0 {
                return Err(self.fail(Error::Truncated));
            }
            self.filled += n;
        }
        let decoder = self
            .decoder
            .get_or_insert_with(|| Decompress::new(is_zlib(self.prefix[0], self.prefix[1])));
        let size = buf.len().min(self.remaining);
        let mut probe = [0];
        let output = if size == 0 {
            &mut probe[..]
        } else {
            &mut buf[..size]
        };
        loop {
            let before = decoder.total_in();
            let start = decoder.total_out();
            let input = match before {
                0 => &self.prefix[..],
                1 => &self.prefix[1..],
                _ => self.inner.fill_buf()?,
            };
            let status = decoder.decompress(input, output, FlushDecompress::None);
            let consumed = usize::try_from(decoder.total_in() - before)
                .map_err(|_| invalid(Error::Malformed))?;
            let written = usize::try_from(decoder.total_out() - start)
                .map_err(|_| invalid(Error::Malformed))?;
            if before >= 2 {
                self.inner.consume(consumed);
            }
            match status {
                Ok(Status::StreamEnd) => self.end = Some(Ok(())),
                Err(e) if e.needs_dictionary().is_some() => self.end = Some(Ok(())),
                Err(_) => return Err(self.fail(Error::Malformed)),
                Ok(_) if consumed == 0 && written == 0 => return Err(self.fail(Error::Truncated)),
                Ok(_) => {}
            }
            if written > self.remaining {
                return Err(self.fail(Error::OutputLimit));
            }
            if written != 0 || self.end.is_some() {
                self.remaining -= written;
                return Ok(written);
            }
        }
    }
}
