use brotli_decompressor::{BrotliDecompressStream, BrotliResult, BrotliState, StandardAlloc};
use std::io::{self, BufRead, ErrorKind, Read};

pub struct BrReader<R> {
    inner: R,
    decoder: BrotliState<StandardAlloc, StandardAlloc, StandardAlloc>,
    status: BrotliResult,
    remaining: usize,
}

impl<R: BufRead> BrReader<R> {
    #[must_use]
    pub fn new(inner: R, max_output: usize) -> Self {
        Self {
            inner,
            decoder: BrotliState::new_strict(
                StandardAlloc::default(),
                StandardAlloc::default(),
                StandardAlloc::default(),
            ),
            status: BrotliResult::NeedsMoreInput,
            remaining: max_output,
        }
    }

    fn decode(&mut self, output: &mut [u8]) -> io::Result<usize> {
        loop {
            let input = match self.status {
                BrotliResult::NeedsMoreInput => {
                    let input = self.inner.fill_buf()?;
                    if input.is_empty() {
                        return Err(io::Error::new(
                            ErrorKind::UnexpectedEof,
                            "truncated brotli stream",
                        ));
                    }
                    input
                }
                BrotliResult::NeedsMoreOutput => &[][..],
                BrotliResult::ResultSuccess => {
                    if self.inner.fill_buf()?.is_empty() {
                        return Ok(0);
                    }
                    return Err(io::Error::new(
                        ErrorKind::InvalidData,
                        "trailing brotli data",
                    ));
                }
                BrotliResult::ResultFailure => {
                    return Err(io::Error::new(
                        ErrorKind::InvalidData,
                        "malformed brotli stream",
                    ));
                }
            };
            let mut consumed = 0;
            let mut written = 0;
            self.status = BrotliDecompressStream(
                &mut input.len().min(65536),
                &mut consumed,
                input,
                &mut output.len(),
                &mut written,
                output,
                &mut 0,
                &mut self.decoder,
            );
            if consumed != 0 {
                self.inner.consume(consumed);
            }
            if written != 0 {
                return Ok(written);
            }
        }
    }
}

impl<R: BufRead> Read for BrReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if self.remaining == 0 {
            if self.decode(&mut [0])? == 0 {
                return Ok(0);
            }
            self.status = BrotliResult::ResultFailure;
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "brotli output exceeds limit",
            ));
        }
        let len = buf.len().min(self.remaining);
        let written = self.decode(&mut buf[..len])?;
        self.remaining -= written;
        Ok(written)
    }
}
