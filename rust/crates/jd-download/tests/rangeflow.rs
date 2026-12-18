use http::{HeaderMap, HeaderValue, Method, Response, StatusCode, header::*};
use jd_download::{
    checkpoint::{JobId, Repository},
    contentrange::{Decision, Error as RangeError, ParseError, Request},
    integrity,
    ranges::ByteRange,
    resume::{Error, Plan, Tail},
    validators::{self, Validator, ValidatorError},
    writecancel,
};
use jd_form::{cancel::CancelToken, length};
use std::io::{Read, Seek, Write};
use tempfile::{tempdir, tempfile};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;
const ROWS: &str = include_str!("../../../fixtures/rangeflow.jsonl");
const TAG: &str = "\"v1\"";

struct Case<'a> {
    name: &'a str,
    response: Response<&'a [u8]>,
    java_range: &'a str,
    request: &'a str,
    outcome: &'a str,
}

impl<'a> Case<'a> {
    fn parse(line: &'a str) -> Result<Self> {
        let fields = line
            .strip_prefix("[\"")
            .and_then(|s| s.strip_suffix("\"]"))
            .ok_or("invalid row")?;
        let columns: Vec<_> = fields.split("\",\"").collect();
        let &[name, status, range, length, extra, body, java_range, result] = columns.as_slice()
        else {
            return Err("expected eight strings".into());
        };
        let (request, outcome) = result.split_once(':').ok_or("missing chunk result")?;
        let mut builder = Response::builder().status(status.parse::<u16>()?);
        for (key, values) in [(CONTENT_RANGE, range), (CONTENT_LENGTH, length)] {
            for value in values.split(';').filter(|v| !v.is_empty()) {
                builder = builder.header(&key, value);
            }
        }
        if extra != "missing" {
            builder = builder.header(ETAG, if extra == "changed" { "\"v2\"" } else { TAG });
        }
        builder = match extra {
            "gzip" => builder.header(CONTENT_ENCODING, "gzip"),
            "chunked" => builder.header(TRANSFER_ENCODING, "chunked"),
            "multipart" => builder.header(CONTENT_TYPE, "multipart/byteranges"),
            "" | "changed" | "missing" => builder,
            _ => return Err("unknown header variant".into()),
        };
        Ok(Self {
            name,
            response: builder.body(body.as_bytes())?,
            java_range,
            request,
            outcome,
        })
    }

    fn java_valid(&self) -> bool {
        let expected = match self.name {
            "ignored" | "inside" | "at-end" | "no-fields" | "no-range-short" | "wrong-start"
            | "wrong-total" | "unsatisfied" => "RANGE:0:false",
            "truncated" => "NONE:3:false",
            "empty" => "DOWNLOADING:0:false",
            "short-range" => "NONE:3:true",
            "outside" | "surplus" if self.request == "bytes=4-" => "NONE:5:true",
            _ => "NONE:4:true",
        };
        assert_eq!(self.outcome, expected, "{}", self.name);
        self.outcome.ends_with(":true")
    }

    fn compare_headers(&self, validator: &Validator) -> Result {
        let open = self.request == "bytes=4-";
        let range = if open {
            ByteRange::OpenEnded(4)
        } else {
            ByteRange::closed(4, 7)?
        };
        let mut headers = HeaderMap::new();
        range.apply(&Method::GET, &mut headers)?;
        assert_eq!(headers[RANGE], self.request);
        let status = self.response.status();
        let headers = self.response.headers();
        let value = headers
            .get(CONTENT_RANGE)
            .map(HeaderValue::to_str)
            .transpose()?;
        let parsed = length::range(i32::from(status.as_u16()), value)?;
        let expected = match (self.name, open) {
            ("no-range", true) => "4:7:8".into(),
            ("no-range", false) => "4:7:-1".into(),
            ("no-range-short", true) => "4:6:7".into(),
            _ => parsed.map_or_else(|| String::from("none"), |[a, b, n]| format!("{a}:{b}:{n}")),
        };
        assert_eq!(expected, self.java_range, "{}", self.name);
        let request = Request {
            start: 4,
            end_inclusive: (!open).then_some(7),
            expected_total: Some(8),
        };
        let decision = request.decide(status, headers);
        let matched = validator.check(status, headers);
        let append = matches!(matched, Ok(validators::Decision::Matched))
            && matches!(decision, Ok(Decision::Append(_)));
        assert_eq!(
            append,
            matches!(
                self.name,
                "exact" | "stream" | "truncated" | "empty" | "surplus" | "corrupt"
            ),
            "{}",
            self.name
        );
        match self.name {
            "inside" => assert_eq!(decision, Err(RangeError::StillSatisfiable)),
            "at-end" => assert_eq!(
                decision,
                Err(RangeError::TotalMismatch {
                    expected: 8,
                    reported: Some(4)
                })
            ),
            "ignored" => assert_eq!(decision, Ok(Decision::Restart { length: Some(8) })),
            _ => (),
        }
        if let Ok(Decision::Append(segment)) = decision {
            assert_eq!(
                (segment.offset(), segment.next_offset(), segment.total()),
                (4, 8, Some(8))
            );
            let delivered = segment.check_delivered(self.response.body().len().try_into()?);
            assert_eq!(
                delivered.is_ok(),
                !matches!(self.name, "truncated" | "empty" | "surplus")
            );
        }
        Ok(())
    }
}

fn expected_error(name: &str, error: &Error) -> bool {
    match (name, error) {
        ("ignored" | "ok-range", Error::Restart(StatusCode::OK))
        | ("precondition", Error::Restart(StatusCode::PRECONDITION_FAILED))
        | ("inside" | "at-end", Error::Restart(StatusCode::RANGE_NOT_SATISFIABLE))
        | (
            "unavailable",
            Error::Validator(ValidatorError::UnexpectedStatus(StatusCode::SERVICE_UNAVAILABLE)),
        )
        | ("changed", Error::Validator(ValidatorError::Changed))
        | ("missing-tag", Error::Validator(ValidatorError::Missing(_)))
        | ("corrupt", Error::Verify(integrity::Error::Mismatch { .. })) => true,
        ("surplus", Error::Copy(e)) => matches!(e.kind, writecancel::Failure::Limit),
        (name, Error::Range(e)) => matches!(
            (name, e),
            (
                "no-range" | "no-fields" | "no-range-short",
                RangeError::MissingRange
            ) | ("unknown" | "wrong-total", RangeError::TotalMismatch { .. })
                | (
                    "missing-end" | "braces" | "wrong-unit",
                    RangeError::Range(ParseError::Syntax)
                )
                | ("wrong-start", RangeError::StartMismatch { .. })
                | ("short-range", RangeError::EndMismatch { .. })
                | ("reversed", RangeError::Range(ParseError::Reversed))
                | ("outside", RangeError::Range(ParseError::OutsideTotal))
                | ("unsatisfied", RangeError::UnexpectedRange)
                | ("duplicate" | "duplicate-length", RangeError::Repeated(_))
                | ("length", RangeError::LengthMismatch { .. })
                | ("ambiguous", RangeError::AmbiguousLength)
                | ("encoded", RangeError::UnsupportedCoding(_))
                | ("multipart", RangeError::Multipart)
                | ("truncated" | "empty", RangeError::DeliveryMismatch { .. })
        ),
        _ => false,
    }
}

#[tokio::test]
async fn replay_reused_chunks_against_resume() -> Result {
    let dir = tempdir()?;
    let repo = Repository::create(dir.path().join("range.db")).await?;
    let mut headers = HeaderMap::new();
    headers.insert(ETAG, HeaderValue::from_static(TAG));
    let validator = Validator::capture(StatusCode::OK, &headers)?;
    let (mut open, mut verified, mut stricter, mut both_stopped) = (0, 0, 0, 0);
    for (index, line) in ROWS.lines().enumerate() {
        let case = Case::parse(line)?;
        case.compare_headers(&validator)?;
        let valid = case.java_valid();
        if case.request == "bytes=4-" {
            open += 1;
            continue;
        }
        let job = JobId(index.try_into()?);
        let initial = repo.insert(job, 8).await?;
        let saved = repo.advance(job, initial.generation, 4).await?;
        let mut file = tempfile()?;
        file.write_all(b"abcd")?;
        file.sync_all()?;
        let plan = Plan {
            job,
            validator: validator.clone(),
            segment_size: 4,
            digest: "9c56cc51b374c3ba189210d5b6d4bf57790d351c96c47c02190ecf1e430635ab".parse()?,
        };
        let mut response = Some(case.response);
        let result = plan
            .run(
                &repo,
                file,
                Tail::Reject,
                &CancelToken::default(),
                |request| {
                    assert_eq!(request.headers()[RANGE], case.request);
                    assert_eq!(request.headers()[IF_RANGE], TAG);
                    Ok(response.take().expect("only one segment"))
                },
            )
            .await;
        assert!(response.is_none());
        let checkpoint = repo.read(job).await?.ok_or("lost checkpoint")?;
        let (mut file, expected) = match result {
            Ok(done) => {
                assert!(matches!(case.name, "exact" | "stream"));
                assert_eq!(case.outcome, "NONE:4:true");
                assert_eq!(checkpoint.prefix, 8);
                verified += 1;
                (done.file, b"abcdefgh".as_slice())
            }
            Err(failure) => {
                assert!(
                    expected_error(case.name, &failure.error),
                    "{}: {:?}",
                    case.name,
                    failure.error
                );
                assert_eq!(checkpoint, saved);
                if valid {
                    stricter += 1;
                } else {
                    both_stopped += 1;
                }
                (failure.file, b"abcd".as_slice())
            }
        };
        file.rewind()?;
        let mut actual = Vec::new();
        file.read_to_end(&mut actual)?;
        assert_eq!(actual, expected, "{}", case.name);
    }
    assert_eq!((open, verified, stricter, both_stopped), (33, 2, 21, 10));
    Ok(())
}
