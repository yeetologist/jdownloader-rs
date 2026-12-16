use std::io::{self, ErrorKind, Read, Take};

pub struct FixedReader<R> {
    inner: Take<R>,
}

impl<R: Read> FixedReader<R> {
    #[must_use]
    pub fn new(inner: R, length: u64) -> Self {
        Self {
            inner: inner.take(length),
        }
    }

    #[must_use]
    pub fn remaining(&self) -> u64 {
        self.inner.limit()
    }

    #[must_use]
    pub fn into_inner(self) -> R {
        self.inner.into_inner()
    }
}

impl<R: Read> Read for FixedReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() || self.remaining() == 0 {
            return Ok(0);
        }
        loop {
            match self.inner.read(buf) {
                Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                result => return result,
            }
        }
    }
}
