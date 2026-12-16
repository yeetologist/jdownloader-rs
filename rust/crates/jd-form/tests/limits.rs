use jd_form::limits::{Error, Limits, collect};
use std::io::{self, Cursor, Read};

const LIMITS: Limits = Limits {
    head: 10,
    encoded: 100,
    decoded: 1000,
    ratio: 5,
};

#[test]
fn accepts_values_at_each_limit() {
    assert!(LIMITS.check(10, 100, 500).is_ok());
    assert!(LIMITS.check(0, 0, 0).is_ok());
}

#[test]
fn rejects_each_limit_by_one() {
    assert!(matches!(
        LIMITS.check(11, 0, 0),
        Err(Error::Head {
            size: 11,
            limit: 10
        })
    ));
    assert!(matches!(
        LIMITS.check(0, 101, 0),
        Err(Error::Encoded {
            size: 101,
            limit: 100
        })
    ));
    assert!(matches!(
        LIMITS.check(0, 100, 501),
        Err(Error::Ratio {
            decoded: 501,
            limit: 500
        })
    ));
    let wide = Limits {
        ratio: 100,
        ..LIMITS
    };
    assert!(matches!(
        wide.check(0, 100, 1001),
        Err(Error::Decoded {
            size: 1001,
            limit: 1000
        })
    ));
}

#[test]
fn zero_encoded_permits_no_output() {
    assert_eq!(LIMITS.output_limit(0), 0);
    assert!(matches!(
        LIMITS.check(0, 0, 1),
        Err(Error::Ratio {
            decoded: 1,
            limit: 0
        })
    ));
}

#[test]
fn zero_limits_reject_any_bytes() {
    let zero = Limits {
        head: 0,
        encoded: 0,
        decoded: 0,
        ratio: 0,
    };
    assert!(zero.check(0, 0, 0).is_ok());
    assert!(zero.check(1, 0, 0).is_err());
    assert!(zero.check(0, 1, 0).is_err());
    assert!(zero.check(0, 0, 1).is_err());
    assert_eq!(zero.output_limit(usize::MAX), 0);
}

#[test]
fn maximum_values_do_not_overflow() {
    let max = Limits {
        head: usize::MAX,
        encoded: usize::MAX,
        decoded: usize::MAX,
        ratio: usize::MAX,
    };
    assert!(max.check(usize::MAX, usize::MAX, usize::MAX).is_ok());
    assert_eq!(max.output_limit(usize::MAX), usize::MAX);
    assert_eq!(max.output_limit(2), usize::MAX);
    assert_eq!(LIMITS.output_limit(usize::MAX), 1000);
    assert_eq!(LIMITS.output_limit(7), 35);
    assert!(LIMITS.check(usize::MAX, usize::MAX, usize::MAX).is_err());
}

#[test]
fn collects_up_to_limit() {
    let data = vec![7u8; 20_000];
    assert_eq!(collect(Cursor::new(&data), 20_000).unwrap(), data);
    assert_eq!(collect(Cursor::new(&data), usize::MAX).unwrap(), data);
    assert_eq!(
        collect(Cursor::new(Vec::new()), 0).unwrap(),
        Vec::<u8>::new()
    );
}

#[test]
fn rejects_body_over_limit() {
    let data = vec![1u8; 20_001];
    assert!(matches!(
        collect(Cursor::new(&data), 20_000),
        Err(Error::Body { limit: 20_000 })
    ));
    assert!(matches!(
        collect(Cursor::new(b"x"), 0),
        Err(Error::Body { limit: 0 })
    ));
}

struct Endless;

impl Read for Endless {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        buf.fill(0);
        Ok(buf.len())
    }
}

#[test]
fn stops_endless_reader() {
    assert!(matches!(collect(Endless, 1 << 16), Err(Error::Body { .. })));
}

struct Failing;

impl Read for Failing {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::other("synthetic"))
    }
}

#[test]
fn reports_read_errors() {
    let error = collect(Failing, 10).unwrap_err();
    assert!(matches!(error, Error::Io(_)));
    assert!(std::error::Error::source(&error).is_some());
    assert_ne!(error.to_string(), "");
}
