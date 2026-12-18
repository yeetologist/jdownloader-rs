use std::io::{self, BufRead, ErrorKind, Read};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    fn retry<T>(&self, mut operation: impl FnMut() -> io::Result<T>) -> io::Result<T> {
        loop {
            if self.is_cancelled() {
                return Err(io::Error::other("read cancelled"));
            }
            match operation() {
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                result => return result,
            }
        }
    }
}

pub struct Cancellable<R> {
    inner: R,
    token: CancelToken,
    preview: Vec<u8>,
}

impl<R> Cancellable<R> {
    pub fn new(inner: R, token: CancelToken) -> Self {
        Self {
            inner,
            token,
            preview: Vec::new(),
        }
    }

    pub fn into_inner(self) -> R {
        self.inner
    }
}

impl<R: Read> Read for Cancellable<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.token.retry(|| self.inner.read(buf))
    }
}

impl<R: BufRead> BufRead for Cancellable<R> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        self.token.retry(|| {
            let bytes = self.inner.fill_buf()?;
            self.preview.clear();
            self.preview
                .extend_from_slice(&bytes[..bytes.len().min(8192)]);
            Ok(())
        })?;
        Ok(&self.preview)
    }

    fn consume(&mut self, amt: usize) {
        self.inner.consume(amt);
    }
}
