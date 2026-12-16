use std::fmt;
use std::io::{BufRead, ErrorKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Truncated,
    TooLarge,
    MissingStatus,
    Io(ErrorKind),
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => formatter.write_str("response head truncated"),
            Self::TooLarge => formatter.write_str("response head exceeds limit"),
            Self::MissingStatus => formatter.write_str("response head has no status line"),
            Self::Io(kind) => write!(formatter, "response head read failed: {kind}"),
        }
    }
}

impl std::error::Error for Error {}

pub fn read<R: BufRead>(reader: &mut R, max_head: usize) -> Result<Vec<u8>, Error> {
    let mut head = Vec::new();
    let mut line_start = 0;
    loop {
        let buffer = match reader.fill_buf() {
            Ok(buffer) => buffer,
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => return Err(Error::Io(error.kind())),
        };
        if buffer.is_empty() {
            return Err(Error::Truncated);
        }
        let mut used = 0;
        let mut done = false;
        for &byte in buffer {
            if head.len() >= max_head {
                break;
            }
            head.push(byte);
            used += 1;
            if byte == b'\n' {
                let line = &head[line_start..head.len() - 1];
                if line.is_empty() || line == b"\r" {
                    done = true;
                    break;
                }
                line_start = head.len();
            }
        }
        reader.consume(used);
        if done {
            return if line_start == 0 {
                Err(Error::MissingStatus)
            } else {
                Ok(head)
            };
        }
        if head.len() >= max_head {
            return Err(Error::TooLarge);
        }
    }
}
