use jd_download::atomic::{self, Target};
use jd_form::{cancel::CancelToken, limits::Limits};
use std::{
    fs,
    io::{BufReader, Read},
    path::Path,
};

type Result = std::result::Result<(), Box<dyn std::error::Error>>;
const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
const LIMITS: Limits = Limits {
    head: 1024,
    encoded: 1024,
    decoded: 1024,
    ratio: 32,
};
const GOOD: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabc";
fn target(dir: &Path) -> std::result::Result<Target<'_>, Box<dyn std::error::Error>> {
    Ok(Target {
        dir,
        name: "out.bin",
        length: 3,
        digest: ABC.parse()?,
    })
}

#[test]
fn verified_output_preserves_next_response_and_collision() -> Result {
    let dir = tempfile::tempdir()?;
    let wire=b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1\r\na\r\n2\r\nbc\r\n0\r\nX-End: true\r\n\r\nNEXT";
    for width in [1, 7, 1024] {
        let mut input = BufReader::with_capacity(width, wire.as_slice());
        let token = CancelToken::default();
        let receipt = atomic::download(&mut input, target(dir.path())?, LIMITS, &token)?;
        assert_eq!(receipt.written, 3);
        assert_eq!(receipt.trailers.get("X-End"), Some("true"));
        let mut suffix = String::new();
        input.read_to_string(&mut suffix)?;
        assert_eq!(suffix, "NEXT");
        let file = dir.path().join("out.bin");
        assert_eq!(fs::read(&file)?, b"abc");
        fs::write(&file, b"existing")?;
        assert!(atomic::download(&mut &GOOD[..], target(dir.path())?, LIMITS, &token).is_err());
        assert_eq!(fs::read(&file)?, b"existing");
        fs::remove_file(file)?;
        assert_eq!(fs::read_dir(dir.path())?.count(), 0);
    }
    Ok(())
}

#[test]
fn never_publish_after_failed_replay_or_verification() -> Result {
    let dir = tempfile::tempdir()?;
    for mut wire in [
 b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n0\r\nContent-Length: 3\r\n\r\n".as_slice(),
 b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nabc",
 b"HTTP/1.1 404 Missing\r\nContent-Length: 3\r\n\r\nabc",
 b"HTTP/1.1 206 Partial Content\r\nContent-Length: 3\r\n\r\nabc",
 b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabd",
 b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nab",
 b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nabcd",
 ] {
 assert!(atomic::download(&mut wire,target(dir.path())?,LIMITS,&CancelToken::default()).is_err());
 assert_eq!(fs::read_dir(dir.path())?.count(),0);
 }
    let token = CancelToken::default();
    token.cancel();
    let mut wire = GOOD;
    assert!(atomic::download(&mut wire, target(dir.path())?, LIMITS, &token).is_err());
    assert_eq!(wire, GOOD);
    assert_eq!(fs::read_dir(dir.path())?.count(), 0);
    Ok(())
}

#[test]
fn cancellation_at_the_end_of_the_body_prevents_publication() -> Result {
    struct CancelAtEof<'a>(&'a [u8], CancelToken);
    impl Read for CancelAtEof<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let n = self.0.read(buf)?;
            if n == 0 {
                self.1.cancel();
            }
            Ok(n)
        }
    }
    let dir = tempfile::tempdir()?;
    let token = CancelToken::default();
    let stream = CancelAtEof(b"HTTP/1.0 200 OK\r\n\r\nabc", token.clone());
    let mut reader = BufReader::with_capacity(1, stream);
    assert!(matches!(
        atomic::download(&mut reader, target(dir.path())?, LIMITS, &token),
        Err(atomic::Error::Cancelled)
    ));
    assert_eq!(fs::read_dir(dir.path())?.count(), 0);
    Ok(())
}
