use crate::gzip::Error;
use flate2::bufread::MultiGzDecoder;
use std::io::{self, BufRead, Read};

pub struct GzipReader<R: BufRead> {
    decoder: MultiGzDecoder<R>,
    remaining: usize,
    exceeded: bool,
}

impl<R: BufRead> GzipReader<R> {
    pub fn new(inner: R, max_output: usize) -> Self {
        Self {
            decoder: MultiGzDecoder::new(inner),
            remaining: max_output,
            exceeded: false,
        }
    }
}

impl<R: BufRead> Read for GzipReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if self.remaining == 0 {
            if !self.exceeded && self.decoder.read(&mut [0])? == 0 {
                return Ok(0);
            }
            self.exceeded = true;
            return Err(io::Error::new(io::ErrorKind::InvalidData, Error::Limit));
        }
        let len = self.remaining.min(buf.len());
        let n = self.decoder.read(&mut buf[..len])?;
        self.remaining -= n;
        Ok(n)
    }
}
