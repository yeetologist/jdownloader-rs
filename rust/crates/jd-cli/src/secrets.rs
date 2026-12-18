use jd_download::cyberfile::Passwords;
use std::{
    ffi::OsString,
    io::{self, BufRead, Read},
    sync::OnceLock,
};

pub const FLAG: &str = "--cyberfile-passwords-stdin";
const MAX_LINES: usize = 4096;
const MAX_LINE: u64 = 8192;

static BOOK: OnceLock<Passwords> = OnceLock::new();

pub fn take(mut args: Vec<OsString>) -> io::Result<Vec<OsString>> {
    let at = if args.first().is_some_and(|a| a == "--state") {
        2
    } else {
        0
    };
    if args.get(at).is_some_and(|a| a == FLAG) {
        args.remove(at);
        let book = read(&mut io::stdin().lock())?;
        let _ = BOOK.set(book);
    }
    Ok(args)
}

fn read(input: &mut impl BufRead) -> io::Result<Passwords> {
    let mut block = Vec::new();
    for _ in 0..MAX_LINES {
        let mut line = String::new();
        let read = input.by_ref().take(MAX_LINE).read_line(&mut line)?;
        if read == 0 || line.trim().is_empty() {
            return Passwords::read_lines(block.as_slice());
        }
        if !line.ends_with('\n') {
            return Err(io::Error::other("password line too long"));
        }
        block.extend_from_slice(line.as_bytes());
    }
    Err(io::Error::other("too many password lines"))
}

pub fn book() -> &'static Passwords {
    BOOK.get_or_init(Passwords::default)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use url::Url;

    #[test]
    fn preamble_stops_at_blank_line_and_keeps_scope() {
        let mut input = Cursor::new(
            "{\"url\":\"https://cyberfile.su/folder/0123456789abcdef0123456789abcdef\",\"password\":\"s3cret\"}\n\nhttps://example.test/a\n",
        );
        let book = read(&mut input).unwrap();
        let folder =
            Url::parse("https://www.cyberfile.me/folder/0123456789ABCDEF0123456789abcdef").unwrap();
        assert!(book.get(&folder).is_some());
        assert!(
            book.get(
                &Url::parse("https://cyberfile.me/folder/00000000000000000000000000000000")
                    .unwrap()
            )
            .is_none()
        );
        assert!(
            book.get(
                &Url::parse("https://example.test/folder/0123456789abcdef0123456789abcdef")
                    .unwrap()
            )
            .is_none()
        );
        let mut rest = String::new();
        input.read_to_string(&mut rest).unwrap();
        assert_eq!(rest, "https://example.test/a\n");
        assert!(!format!("{book:?}").contains("s3cret"));
    }

    #[test]
    fn rejects_unscoped_or_oversized_lines() {
        assert!(
            read(&mut Cursor::new(
                "{\"url\":\"https://example.test/x\",\"password\":\"p\"}\n"
            ))
            .is_err()
        );
        let long = format!("{}\n", "x".repeat(9000));
        assert!(read(&mut Cursor::new(long)).is_err());
    }
}
