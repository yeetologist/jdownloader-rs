use regex::bytes::Regex;
use std::io::{self, BufRead, ErrorKind, Read};
use std::sync::LazyLock;

enum State {
    Size,
    Data(usize),
    Cr,
    Lf,
    Done,
    Failed(ErrorKind),
}

pub struct ChunkReader<R> {
    inner: R,
    state: State,
    line: Vec<u8>,
    max_line: usize,
    budget: usize,
}

fn size(line: &[u8]) -> Option<usize> {
    let end = line.iter().take_while(|b| b.is_ascii_hexdigit()).count();
    let (digits, extensions) = line.split_at(end);
    let value = usize::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()?;
    if !extensions.is_empty() {
        static EXTENSIONS: LazyLock<Result<Regex, regex::Error>> = LazyLock::new(|| {
            let token = r"[!#$%&'*+.^_`|~0-9A-Za-z-]+";
            let quoted = r#""(?:[\t !\x23-\x5b\x5d-\x7e\x80-\xff]|\\[\t -\x7e\x80-\xff])*""#;
            Regex::new(&format!(
                r"(?-u)\A(?:[ \t]*;[ \t]*{token}(?:[ \t]*=[ \t]*(?:{token}|{quoted}))?)+\z"
            ))
        });
        if !EXTENSIONS.as_ref().ok()?.is_match(extensions) {
            return None;
        }
    }
    Some(value)
}

impl<R: BufRead> ChunkReader<R> {
    pub fn new(inner: R, max_line: usize, max_decoded: usize) -> Self {
        Self {
            inner,
            state: State::Size,
            line: Vec::new(),
            max_line,
            budget: max_decoded,
        }
    }

    pub fn into_inner(self) -> R {
        self.inner
    }

    fn fail(&mut self, kind: ErrorKind) -> io::Error {
        self.state = State::Failed(kind);
        kind.into()
    }

    fn framing(&mut self, byte: u8) -> Option<State> {
        match self.state {
            State::Cr if byte == b'\r' => Some(State::Lf),
            State::Lf if byte == b'\n' => Some(State::Size),
            State::Size if self.line.len() < self.max_line => {
                if byte == b'\n' {
                    let count = size(self.line.strip_suffix(b"\r")?)?;
                    self.budget = self.budget.checked_sub(count)?;
                    self.line.clear();
                    return Some(if count == 0 {
                        State::Done
                    } else {
                        State::Data(count)
                    });
                }
                if self.line.last() == Some(&b'\r') {
                    return None;
                }
                self.line.push(byte);
                (self.line.len() < self.max_line).then_some(State::Size)
            }
            _ => None,
        }
    }
}

impl<R: BufRead> Read for ChunkReader<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        loop {
            match self.state {
                State::Done => return Ok(0),
                State::Failed(kind) => return Err(kind.into()),
                _ => {}
            }
            let input = match self.inner.fill_buf() {
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                result => result?,
            };
            let Some(&byte) = input.first() else {
                return Err(self.fail(ErrorKind::UnexpectedEof));
            };
            if let State::Data(left) = self.state {
                let n = left.min(input.len()).min(out.len());
                out[..n].copy_from_slice(&input[..n]);
                self.inner.consume(n);
                self.state = if n == left {
                    State::Cr
                } else {
                    State::Data(left - n)
                };
                return Ok(n);
            }
            self.inner.consume(1);
            self.state = self
                .framing(byte)
                .ok_or_else(|| self.fail(ErrorKind::InvalidData))?;
        }
    }
}
