use http::{
    HeaderValue, Request, Response, StatusCode,
    header::{ETAG, IF_RANGE, RANGE},
};
use jd_download::{
    atomic::{self, Target},
    ranges::ByteRange,
    rollback::AppendTransaction,
    simulation::{
        Error, Expected, Fault, Fragmented, MAX_BYTES, MAX_FAULTS, MAX_STEPS, Script, Step, wire,
    },
    validators::{Decision, Validator, ValidatorError},
};
use jd_form::{cancel::CancelToken, limits::Limits};
use std::fs;
use std::io::{self, ErrorKind, Read, Seek, Write};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn check_error<T>(result: io::Result<T>, kind: ErrorKind, expected: &Error) {
    let failure = result.err();
    let error = failure.as_ref();
    assert_eq!(error.map(io::Error::kind), Some(kind));
    assert_eq!(
        error
            .and_then(io::Error::get_ref)
            .and_then(|e| e.downcast_ref::<Error>()),
        Some(expected)
    );
}

#[test]
fn mismatches_preserve_the_step_but_transport_errors_consume_it() -> Result {
    let expected = Expected::Range(
        ByteRange::OpenEnded(3),
        Some(HeaderValue::from_static("\"a\"")),
    );
    let mut script = Script::new([
        Step::fail(expected, ErrorKind::TimedOut),
        Step::fail(Expected::Full, ErrorKind::ConnectionRefused),
    ])?;
    let get = Request::get("/")
        .header(RANGE, "bytes=3-")
        .header(IF_RANGE, "\"a\"")
        .body(())?;
    let mut post = get.clone();
    *post.method_mut() = http::Method::POST;
    check_error(script.fetch(&post), ErrorKind::InvalidInput, &Error::Method);
    for (name, value, error) in [
        (RANGE, "bytes=2-", Error::Range),
        (IF_RANGE, "\"b\"", Error::IfRange),
    ] {
        let mut invalid = get.clone();
        invalid.headers_mut().remove(&name);
        check_error(script.fetch(&invalid), ErrorKind::InvalidInput, &error);
        invalid.headers_mut().insert(name.clone(), value.parse()?);
        check_error(script.fetch(&invalid), ErrorKind::InvalidInput, &error);
        let mut duplicate = get.clone();
        duplicate
            .headers_mut()
            .append(name.clone(), get.headers()[&name].clone());
        check_error(script.fetch(&duplicate), ErrorKind::InvalidInput, &error);
    }
    assert_eq!(script.remaining(), 2);
    check_error(
        script.fetch(&get),
        ErrorKind::TimedOut,
        &Error::Injected(ErrorKind::TimedOut),
    );
    assert_eq!(script.finish(), Err(Error::Pending(1)));
    check_error(script.fetch(&get), ErrorKind::InvalidInput, &Error::Range);
    let stray = Request::get("/").header(IF_RANGE, "\"a\"").body(())?;
    check_error(
        script.fetch(&stray),
        ErrorKind::InvalidInput,
        &Error::IfRange,
    );
    let full = Request::new(());
    check_error(
        script.fetch(&full),
        ErrorKind::ConnectionRefused,
        &Error::Injected(ErrorKind::ConnectionRefused),
    );
    script.finish()?;
    check_error(
        script.fetch(&full),
        ErrorKind::UnexpectedEof,
        &Error::Exhausted,
    );
    Ok(())
}

#[test]
fn rejects_unreachable_faults_and_stops_collecting_unbounded_inputs() -> Result {
    assert!(matches!(Fragmented::new([], 0, []), Err(Error::ZeroWidth)));
    for faults in [
        vec![Fault::Interrupt(4)],
        vec![Fault::Interrupt(2), Fault::Interrupt(1)],
        vec![Fault::Truncate(1), Fault::Interrupt(1)],
        vec![Fault::Fail(1, ErrorKind::Interrupted)],
        vec![Fault::Cancel(2, CancelToken::default()), Fault::Truncate(3)],
    ] {
        assert!(matches!(
            Fragmented::new(b"abc", 1, faults),
            Err(Error::InvalidFault)
        ));
    }
    let interrupts = || std::iter::repeat_with(|| Fault::Interrupt(0));
    Fragmented::new([], 1, interrupts().take(MAX_FAULTS))?;
    assert!(matches!(
        Fragmented::new([], 1, interrupts()),
        Err(Error::TooManyFaults)
    ));
    let failures = || std::iter::repeat_with(|| Step::fail(Expected::Full, ErrorKind::TimedOut));
    assert_eq!(
        Script::new(failures().take(MAX_STEPS))?.remaining(),
        MAX_STEPS
    );
    assert!(matches!(Script::new(failures()), Err(Error::TooManySteps)));
    let body = Fragmented::new(vec![0; MAX_BYTES], 1, [])?;
    let mut response = Response::new(body);
    response.headers_mut().insert(ETAG, "\"v\"".parse()?);
    assert!(matches!(
        Script::new([Step::reply(Expected::Full, response)]),
        Err(Error::TooManyBytes)
    ));
    Ok(())
}

#[test]
fn every_split_respects_fragment_caps_and_delivers_each_interrupt_once() -> Result {
    let bytes: Vec<_> = (0..=63).collect();
    for width in [1, 3, 16, usize::MAX] {
        for capacity in [1, 5, 65] {
            for at in 0..=bytes.len() {
                let mut body =
                    Fragmented::new(&bytes, width, [Fault::Interrupt(at), Fault::Interrupt(at)])?;
                let mut out = Vec::new();
                let mut buf = vec![0; capacity];
                let mut interrupts = 0;
                loop {
                    assert_eq!(body.read(&mut [])?, 0);
                    match body.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            assert!(n <= width);
                            out.extend_from_slice(&buf[..n]);
                        }
                        Err(e) if e.kind() == ErrorKind::Interrupted => {
                            assert_eq!(out.len(), at);
                            interrupts += 1;
                            assert!(interrupts <= 2);
                        }
                        Err(e) => return Err(e.into()),
                    }
                }
                assert_eq!(interrupts, 2);
                assert_eq!(out, bytes);
                assert_eq!(body.read(&mut buf)?, 0);
            }
        }
    }
    Ok(())
}

#[test]
fn terminal_events_never_leak_the_suffix() -> Result {
    for at in 0..=6 {
        let token = CancelToken::default();
        for fault in [
            Fault::Truncate(at),
            Fault::Fail(at, ErrorKind::ConnectionReset),
            Fault::Cancel(at, token.clone()),
        ] {
            let mut body = Fragmented::new(b"abcdef", 4, [fault.clone()])?;
            let mut prefix = vec![0; at];
            body.read_exact(&mut prefix)?;
            assert_eq!(prefix, &b"abcdef"[..at]);
            assert_eq!(body.read(&mut [])?, 0);
            assert_eq!(
                token.is_cancelled(),
                at != 0 && matches!(fault, Fault::Cancel(..))
            );
            for _ in 0..2 {
                let next = body.read(&mut [0; 8]);
                match fault {
                    Fault::Truncate(_) => assert_eq!(next?, 0),
                    Fault::Fail(_, kind) => check_error(next, kind, &Error::Injected(kind)),
                    Fault::Cancel(..) => {
                        check_error(next, ErrorKind::Other, &Error::Cancelled);
                        assert!(token.is_cancelled());
                    }
                    Fault::Interrupt(_) => unreachable!(),
                }
            }
        }
    }
    Ok(())
}

#[test]
fn partial_transfer_aborts_to_checkpoint_then_retries_the_same_range() -> Result {
    let range = ByteRange::closed(3, 7)?;
    let first = Response::builder().header(ETAG, "\"v1\"").body(())?;
    let saved = Validator::capture(first.status(), first.headers())?;
    let mut request = Request::get("/file").body(())?;
    range.apply(&http::Method::GET, request.headers_mut())?;
    saved.attach(&mut request)?;
    let reply = |status: u16, tag: &str, faults: Vec<Fault>| -> Result<Step> {
        let response = Response::builder()
            .status(status)
            .header(ETAG, tag)
            .header("content-range", "bytes 3-7/8")
            .header("content-length", 5)
            .body(Fragmented::new(b"defgh", 3, faults)?)?;
        Ok(Step::reply(
            Expected::Range(range, Some(saved.if_range()?)),
            response,
        ))
    };
    let mut script = Script::new([
        reply(
            206,
            "\"v1\"",
            vec![Fault::Fail(2, ErrorKind::ConnectionReset)],
        )?,
        reply(206, "\"v1\"", vec![Fault::Interrupt(1)])?,
        reply(206, "\"v2\"", vec![])?,
        reply(412, "\"v2\"", vec![])?,
    ])?;
    let mut file = tempfile::tempfile()?;
    file.write_all(b"abc")?;
    let mut tx = AppendTransaction::begin(file, 3)?;
    let mut broken = script.fetch(&request)?;
    assert_eq!(
        saved.check(broken.status(), broken.headers())?,
        Decision::Matched
    );
    check_error(
        io::copy(broken.body_mut(), &mut tx),
        ErrorKind::ConnectionReset,
        &Error::Injected(ErrorKind::ConnectionReset),
    );
    assert_eq!(tx.offset(), 5);
    let file = tx.abort()?;
    assert_eq!(file.metadata()?.len(), 3);
    let mut retry = AppendTransaction::begin(file, 3)?;
    let mut good = script.fetch(&request)?;
    assert_eq!(io::copy(good.body_mut(), &mut retry)?, 5);
    let mut file = retry.commit(8)?;
    file.rewind()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    assert_eq!(bytes, b"abcdefgh");
    let changed = script.fetch(&request)?;
    assert_eq!(
        saved.check(changed.status(), changed.headers()),
        Err(ValidatorError::Changed)
    );
    let rejected = script.fetch(&request)?;
    assert_eq!(
        saved.check(rejected.status(), rejected.headers())?,
        Decision::Restart(StatusCode::PRECONDITION_FAILED)
    );
    script.finish()?;
    Ok(())
}

#[test]
fn aggregate_budget_includes_later_bodies_and_expected_validators() -> Result {
    let full = || -> Result<Step> {
        Ok(Step::reply(
            Expected::Full,
            Response::new(Fragmented::new(vec![0; MAX_BYTES / 2], 256, [])?),
        ))
    };
    let conditional = Step::fail(
        Expected::Range(
            ByteRange::OpenEnded(1),
            Some(HeaderValue::from_static("\"x\"")),
        ),
        ErrorKind::TimedOut,
    );
    assert!(matches!(
        Script::new([full()?, full()?, conditional]),
        Err(Error::TooManyBytes)
    ));
    let mut exact = Script::new([full()?, full()?])?;
    let mut first = exact.fetch(&Request::new(()))?;
    let mut second = exact.fetch(&Request::new(()))?;
    exact.finish()?;
    assert_eq!(
        io::copy(second.body_mut(), &mut io::sink())?,
        (MAX_BYTES / 2) as u64
    );
    assert_eq!(
        io::copy(first.body_mut(), &mut io::sink())?,
        (MAX_BYTES / 2) as u64
    );
    Ok(())
}

#[test]
fn unconditional_range_accepts_only_the_canonical_single_field() -> Result {
    let body = Fragmented::new(b"abc", 2, [])?;
    let mut script = Script::new([Step::reply(
        Expected::Range(ByteRange::suffix(3)?, None),
        Response::new(body),
    )])?;
    let request = Request::get("/").header(RANGE, "bytes=-03").body(())?;
    check_error(
        script.fetch(&request),
        ErrorKind::InvalidInput,
        &Error::Range,
    );
    let mut request = Request::get("/")
        .header(RANGE, "bytes=-3")
        .header(IF_RANGE, "\"x\"")
        .body(())?;
    check_error(
        script.fetch(&request),
        ErrorKind::InvalidInput,
        &Error::IfRange,
    );
    request.headers_mut().remove(IF_RANGE);
    let response = script.fetch(&request)?;
    assert_eq!(response.status(), StatusCode::OK);
    script.finish()?;
    Ok(())
}

const LIMITS: Limits = Limits {
    head: 1024,
    encoded: 1024,
    decoded: 1024,
    ratio: 32,
};

fn full(status: u16, bytes: &[u8], faults: impl IntoIterator<Item = Fault>) -> Result<Step> {
    let response = Response::builder()
        .status(status)
        .header("content-length", bytes.len())
        .body(Fragmented::new(bytes, 2, faults)?)?;
    Ok(Step::reply(Expected::Full, response))
}

fn target(dir: &tempfile::TempDir) -> Result<Target<'_>> {
    Ok(Target {
        dir: dir.path(),
        name: "artifact.bin",
        length: 6,
        digest: "bef57ec7f53a6d40beb640a780a639c83bc29ac8a9816f1fc6c5c6dcd93c4721".parse()?,
    })
}

#[test]
fn atomic_publication_only_after_successful_retry_and_never_overwrites() -> Result {
    let dir = tempfile::tempdir()?;
    let target = target(&dir)?;
    let file = dir.path().join(target.name);
    let token = CancelToken::default();
    let mut script = Script::new([
        full(503, b"abcdef", [])?,
        full(200, b"abcdeg", [])?,
        full(200, b"abcdef", [Fault::Fail(5, ErrorKind::ConnectionReset)])?,
        full(200, b"abcdef", [Fault::Interrupt(0), Fault::Interrupt(3)])?,
        full(200, b"abcdef", [])?,
    ])?;
    let mut attempt = || -> Result<_> {
        let response = script.fetch(&Request::new(()))?;
        Ok(atomic::download(
            &mut wire(response)?,
            target,
            LIMITS,
            &token,
        ))
    };
    assert!(matches!(attempt()?, Err(atomic::Error::Status(503))));
    assert_eq!(fs::read_dir(dir.path())?.count(), 0);
    assert!(matches!(attempt()?, Err(atomic::Error::Verify(_))));
    assert_eq!(fs::read_dir(dir.path())?.count(), 0);
    assert!(matches!(attempt()?, Err(atomic::Error::Replay(_))));
    assert_eq!(fs::read_dir(dir.path())?.count(), 0);
    assert_eq!(attempt()??.written, 6);
    assert_eq!(fs::read(&file)?, b"abcdef");
    fs::write(&file, b"protected")?;
    assert!(matches!(attempt()?, Err(atomic::Error::Publish(_))));
    assert_eq!(fs::read(file)?, b"protected");
    assert_eq!(fs::read_dir(dir.path())?.count(), 1);
    script.finish()?;
    Ok(())
}

#[test]
fn truncation_and_cancellation_clean_up_at_every_body_boundary() -> Result {
    let dir = tempfile::tempdir()?;
    let target = target(&dir)?;
    for at in 0..=6 {
        let token = CancelToken::default();
        let mut script = Script::new([
            full(200, b"abcdef", [Fault::Cancel(at, token.clone())])?,
            full(200, b"abcdef", [Fault::Truncate(at)])?,
        ])?;
        let mut input = wire(script.fetch(&Request::new(()))?)?;
        assert!(matches!(
            atomic::download(&mut input, target, LIMITS, &token),
            Err(atomic::Error::Cancelled)
        ));
        assert_eq!(fs::read_dir(dir.path())?.count(), 0);
        let mut input = wire(script.fetch(&Request::new(()))?)?;
        let outcome = atomic::download(&mut input, target, LIMITS, &CancelToken::default());
        if at < 6 {
            assert!(matches!(outcome, Err(atomic::Error::Replay(_))));
            assert_eq!(fs::read_dir(dir.path())?.count(), 0);
        } else {
            assert_eq!(outcome?.written, 6);
            assert_eq!(fs::read(dir.path().join(target.name))?, b"abcdef");
        }
        script.finish()?;
    }
    Ok(())
}

#[test]
fn wire_preserves_duplicate_fields_and_raw_octets_but_rejects_http2() -> Result {
    let response = Response::builder()
        .header("x-test", "abc")
        .header("x-test", HeaderValue::from_bytes(&[0xff])?)
        .body(Fragmented::new([0, 255], 1, [])?)?;
    let mut bytes = Vec::new();
    wire(response)?.read_to_end(&mut bytes)?;
    assert_eq!(
        bytes,
        b"HTTP/1.1 200 OK\r\nx-test: abc\r\nx-test: \xff\r\n\r\n\0\xff"
    );
    let response = Response::builder()
        .version(http::Version::HTTP_2)
        .body(Fragmented::new([], 1, [])?)?;
    assert!(matches!(wire(response), Err(Error::UnsupportedVersion)));
    Ok(())
}

#[test]
fn chunked_transfer_requires_complete_trailers_even_after_digest_matches() -> Result {
    let dir = tempfile::tempdir()?;
    let target = target(&dir)?;
    let payload = b"2\r\nab\r\n4\r\ncdef\r\n0\r\nX-Complete: yes\r\n\r\n";
    let response = |fault| -> Result<Step> {
        let reply = Response::builder()
            .header("transfer-encoding", "chunked")
            .body(Fragmented::new(payload, 3, [fault])?)?;
        Ok(Step::reply(Expected::Full, reply))
    };
    let mut script = Script::new([
        response(Fault::Truncate(payload.len() - 4))?,
        response(Fault::Interrupt(payload.len() - 4))?,
    ])?;
    let token = CancelToken::default();
    let mut short = wire(script.fetch(&Request::new(()))?)?;
    assert!(matches!(
        atomic::download(&mut short, target, LIMITS, &token),
        Err(atomic::Error::Replay(_))
    ));
    assert_eq!(fs::read_dir(dir.path())?.count(), 0);
    let mut retry = wire(script.fetch(&Request::new(()))?)?;
    let receipt = atomic::download(&mut retry, target, LIMITS, &token)?;
    assert_eq!(receipt.trailers.get("X-Complete"), Some("yes"));
    assert_eq!(fs::read(dir.path().join(target.name))?, b"abcdef");
    script.finish()?;
    Ok(())
}
