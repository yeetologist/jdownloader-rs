use jd_form::streamhead::{Error, read};
use std::io::{BufRead, BufReader, Read};

struct Chunks {
    parts: Vec<Vec<u8>>,
    reads: usize,
}

impl Read for Chunks {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        self.reads += 1;
        if self.parts.is_empty() {
            return Ok(0);
        }
        let part = &mut self.parts[0];
        let count = part.len().min(out.len());
        out[..count].copy_from_slice(&part[..count]);
        part.drain(..count);
        if part.is_empty() {
            self.parts.remove(0);
        }
        Ok(count)
    }
}

fn chunked(parts: &[&[u8]]) -> BufReader<Chunks> {
    BufReader::with_capacity(
        64,
        Chunks {
            parts: parts.iter().map(|part| part.to_vec()).collect(),
            reads: 0,
        },
    )
}

fn rest<R: BufRead>(reader: &mut R) -> Vec<u8> {
    let mut body = Vec::new();
    reader.read_to_end(&mut body).ok();
    body
}

#[test]
fn crlf_head_preserves_prefetched_body() {
    let mut reader = &b"HTTP/1.1 200 OK\r\nA: b\r\n\r\nbody\r\n\r\nmore"[..];
    let head = read(&mut reader, 1024);
    assert_eq!(head.ok(), Some(b"HTTP/1.1 200 OK\r\nA: b\r\n\r\n".to_vec()));
    assert_eq!(reader, b"body\r\n\r\nmore");
}

#[test]
fn lf_and_mixed_terminators() {
    let mut reader = &b"HTTP/1.0 204 No\nX: y\n\nrest"[..];
    assert_eq!(
        read(&mut reader, 64).ok(),
        Some(b"HTTP/1.0 204 No\nX: y\n\n".to_vec())
    );
    assert_eq!(reader, b"rest");
    let mut mixed = &b"HTTP/1.1 200 OK\r\n\nz"[..];
    assert_eq!(
        read(&mut mixed, 64).ok(),
        Some(b"HTTP/1.1 200 OK\r\n\n".to_vec())
    );
    assert_eq!(mixed, b"z");
}

#[test]
fn empty_headers_and_empty_values() {
    let mut reader = &b"HTTP/1.1 200 OK\r\n\r\n"[..];
    assert_eq!(
        read(&mut reader, 64).ok(),
        Some(b"HTTP/1.1 200 OK\r\n\r\n".to_vec())
    );
    assert_eq!(reader, b"");
    let mut blank = &b"HTTP/1.1 200 OK\r\nX:\r\n\r\n"[..];
    assert_eq!(
        read(&mut blank, 64).ok(),
        Some(b"HTTP/1.1 200 OK\r\nX:\r\n\r\n".to_vec())
    );
}

#[test]
fn fragmented_stream_one_byte_at_a_time() {
    let text = b"HTTP/1.1 302 Found\r\nLocation: http://a.invalid/\r\n\r\nBODY";
    let parts: Vec<&[u8]> = text.chunks(1).collect();
    let mut reader = chunked(&parts);
    assert_eq!(
        read(&mut reader, 256).ok(),
        Some(text[..text.len() - 4].to_vec())
    );
    assert_eq!(rest(&mut reader), b"BODY");
}

#[test]
fn terminator_split_across_fragments() {
    let mut reader = chunked(&[b"HTTP/1.1 200 OK\r", b"\nA: b\r\n\r", b"\nxy", b"z"]);
    assert_eq!(
        read(&mut reader, 256).ok(),
        Some(b"HTTP/1.1 200 OK\r\nA: b\r\n\r\n".to_vec())
    );
    assert_eq!(rest(&mut reader), b"xyz");
}

#[test]
fn does_not_read_past_head() {
    let mut reader = chunked(&[b"HTTP/1.1 200 OK\r\n\r\n", b"later"]);
    assert!(read(&mut reader, 64).is_ok());
    assert_eq!(reader.get_ref().reads, 1);
    assert_eq!(reader.get_ref().parts.len(), 1);
}

#[test]
fn truncated_streams() {
    for input in [
        &b""[..],
        b"HTTP/1.1 200 OK",
        b"HTTP/1.1 200 OK\r\n",
        b"HTTP/1.1 200 OK\r\nA: b\r\n\r",
    ] {
        let mut reader = input;
        assert_eq!(read(&mut reader, 64), Err(Error::Truncated));
    }
}

#[test]
fn missing_status_line() {
    for input in [&b"\r\n\r\n"[..], b"\n"] {
        let mut reader = input;
        assert_eq!(read(&mut reader, 64), Err(Error::MissingStatus));
    }
}

#[test]
fn limit_is_inclusive_of_terminator() {
    let text = b"HTTP/1.1 200 OK\r\n\r\nbody";
    let mut exact = &text[..];
    assert!(read(&mut exact, 19).is_ok());
    assert_eq!(exact, b"body");
    let mut small = &text[..];
    assert_eq!(read(&mut small, 18), Err(Error::TooLarge));
    let mut zero = &text[..];
    assert_eq!(read(&mut zero, 0), Err(Error::TooLarge));
}

#[test]
fn limit_stops_unbounded_stream() {
    let mut reader = std::io::repeat(b'a').take(1 << 20);
    let mut buffered = BufReader::new(&mut reader);
    assert_eq!(read(&mut buffered, 100), Err(Error::TooLarge));
}

#[test]
fn errors_display() {
    let error: Box<dyn std::error::Error> = Box::new(Error::TooLarge);
    assert_ne!(error.to_string(), "");
    let io = Error::Io(std::io::ErrorKind::Other);
    assert_ne!(io.to_string(), "");
}
