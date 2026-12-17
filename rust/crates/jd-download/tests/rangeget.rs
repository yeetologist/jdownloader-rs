use http::{
    HeaderMap, HeaderValue, Response, StatusCode,
    header::{CONTENT_RANGE, ETAG, IF_RANGE, RANGE},
};
use jd_download::{
    checkpoint::JobId,
    destination::Root,
    publish::Collision,
    rangeget::{self, Input},
    validators::Validator,
};
use jd_form::cancel::CancelToken;
use sha2::{Digest as _, Sha256};
use std::{
    fs,
    io::{self, Cursor, Read},
};

#[tokio::test]
async fn reopen_only_reuses_confirmed_segments_of_the_same_resource()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let root = Root::approve_trusted(dir.path())?;
    let token = CancelToken::default();
    let data = vec![42; 1_048_579];
    let digest: [u8; 32] = Sha256::digest(&data).into();
    let input = |tag| -> Result<Input<'_>, Box<dyn std::error::Error>> {
        let mut headers = HeaderMap::new();
        headers.insert(ETAG, HeaderValue::from_static(tag));
        Ok(Input {
            job: JobId(1),
            dir: dir.path(),
            total: data.len() as u64,
            digest: digest.into(),
            validator: Validator::capture(StatusCode::OK, &headers)?,
            reservation: root.reserve("out", Collision::Fail)?,
            token: &token,
            checks: jd_download::expect::Checks::default(),
        })
    };
    let reply = |start: usize, end: usize| {
        Response::builder()
            .status(206)
            .header(ETAG, "\"v1\"")
            .header(CONTENT_RANGE, format!("bytes {start}-{end}/{}", data.len()))
            .body(Box::new(Cursor::new(data[start..=end].to_vec())) as Box<dyn Read + Send>)
            .map_err(io::Error::other)
    };
    let first = rangeget::run(input("\"v1\"")?, |headers| {
        assert_eq!(headers[IF_RANGE], "\"v1\"");
        if headers[RANGE] == "bytes=0-1048575" {
            reply(0, 1_048_575)
        } else {
            Err(io::ErrorKind::ConnectionReset.into())
        }
    })
    .await;
    assert!(matches!(first, Err(rangeget::Error::Fetch)));
    assert!(!root.path().join("out").exists());
    let changed = rangeget::run(input("\"v2\"")?, |_| Err(io::ErrorKind::Other.into())).await;
    assert!(matches!(changed, Err(rangeget::Error::Changed)));
    let result = rangeget::run(input("\"v1\"")?, |headers| {
        assert_eq!(headers[RANGE], "bytes=1048576-1048578");
        reply(1_048_576, 1_048_578)
    })
    .await?;
    result.cleanup?;
    assert_eq!(fs::read(result.path)?, data);
    assert!(!dir.path().join("range").exists());
    Ok(())
}
