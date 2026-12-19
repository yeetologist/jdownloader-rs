use super::*;
use crate::probe::Response;
use http::{HeaderMap, HeaderValue, StatusCode, header};
use std::{
    collections::VecDeque,
    io::{self, Cursor, Read},
    sync::Mutex,
};

struct Script {
    responses: Mutex<VecDeque<io::Result<Response>>>,
    seen: Mutex<Vec<String>>,
}

impl Script {
    fn new(items: Vec<Response>) -> Self {
        Self {
            responses: Mutex::new(items.into_iter().map(Ok).collect()),
            seen: Mutex::new(Vec::new()),
        }
    }

    fn urls(&self) -> Vec<String> {
        self.seen.lock().unwrap().clone()
    }
}

impl Api for Script {
    fn get(
        &self,
        url: &Url,
        _headers: &HeaderMap,
        _cookie: Option<HeaderValue>,
        _referer: Option<&str>,
    ) -> io::Result<Response> {
        self.seen.lock().unwrap().push(format!("GET {url}"));
        self.responses
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Err(io::Error::other("unexpected GET")))
    }

    fn post(
        &self,
        url: &Url,
        _headers: &HeaderMap,
        _body: String,
        _cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        self.seen.lock().unwrap().push(format!("POST {url}"));
        self.responses
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Err(io::Error::other("unexpected POST")))
    }
}

fn resp(status: u16, content_type: &str, body: &[u8]) -> Response {
    http::Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type)
        .body(Box::new(Cursor::new(body.to_vec())) as Box<dyn Read + Send>)
        .unwrap()
}

fn redir(location: &str) -> Response {
    http::Response::builder()
        .status(StatusCode::FOUND)
        .header(header::LOCATION, location)
        .body(Box::new(Cursor::new(Vec::new())) as Box<dyn Read + Send>)
        .unwrap()
}

fn u(raw: &str) -> Url {
    Url::parse(raw).unwrap()
}

#[test]
fn url_parsing_aliases_resource_keys_and_lookalikes() {
    let f1 = u(
        "https://drive.google.com/file/d/SynthDriveFile01/view?usp=sharing&resourcekey=0-RkAlpha123",
    );
    let f2 = u(
        "https://drive.google.com/uc?id=SynthDriveFile01&export=download&resourcekey=0-RkAlpha123",
    );
    let f3 = u("https://drive.usercontent.google.com/download?id=SynthDriveFile01&export=download");
    assert!(is_file(&f1) && is_file(&f2) && is_file(&f3));
    assert_eq!(
        link_id(&f1).as_deref(),
        Some("drive.google.com://SynthDriveFile01")
    );
    assert_eq!(link_id(&f1), link_id(&f2));
    assert_eq!(link_id(&f1), link_id(&f3));
    assert_eq!(
        canonical(&f1).unwrap().as_str(),
        "https://drive.google.com/file/d/SynthDriveFile01?resourcekey=0-RkAlpha123"
    );

    let sub = u(
        "https://drive.google.com/drive/u/0/folders/RootFolder0001/SubFolder0002?resourcekey=0-RkSub",
    );
    assert!(is_folder(&sub));
    assert_eq!(
        link_id(&sub).as_deref(),
        Some("drive.google.com://folder/SubFolder0002")
    );
    assert_eq!(
        canonical(&sub).unwrap().as_str(),
        "https://drive.google.com/drive/folders/SubFolder0002?resourcekey=0-RkSub"
    );

    let open = u("https://drive.google.com/open?id=SynthOpen00001&resourcekey=0-RkOpen");
    assert!(is_folder(&open));
    assert_eq!(
        link_id(&open).as_deref(),
        Some("drive.google.com://open/SynthOpen00001")
    );

    for bad in [
        "http://drive.google.com/file/d/SynthDriveFile01/view",
        "https://drive.google.com.evil.test/file/d/SynthDriveFile01/view",
        "https://user@drive.google.com/file/d/SynthDriveFile01/view",
        "https://drive.google.com:8443/file/d/SynthDriveFile01/view",
        "https://drive.google.com/file/d/short/view",
        "https://drive.google.com/drive/my-drive",
    ] {
        assert!(!is_supported(&u(bad)), "should reject {bad}");
    }
}

#[test]
fn quick_linkcheck_confirm_form_and_renewal() {
    let quick_json = br#")]}'
{"fileName":"synth.bin","sizeBytes":12,"downloadUrl":"https://drive.usercontent.google.com/download?id=SynthDriveFile01&export=download","scanResult":"CLEAN_FILE"}"#;
    let confirm_html = br#"<html><body><form id="download-form" action="https://drive.usercontent.google.com/download" method="get"><input type="hidden" name="id" value="SynthDriveFile01"><input type="hidden" name="export" value="download"><input type="hidden" name="confirm" value="t"></form></body></html>"#;
    let script = Script::new(vec![
        resp(200, "application/json", quick_json),
        resp(200, "text/html", confirm_html),
        resp(200, "application/octet-stream", b"hello-gdrive"),
    ]);
    let file = File::resolve_with(
        &script,
        &u("https://drive.google.com/file/d/SynthDriveFile01/view?resourcekey=0-RkTest"),
        None,
    )
    .unwrap();
    assert_eq!(file.name(), Some("synth.bin"));
    assert_eq!(file.size(), Some(12));
    assert_eq!(file.max_chunks(10), 6);
    assert!(file.is_resumable());

    let mut response = file.get_with(&script, &HeaderMap::new()).unwrap();
    let mut out = Vec::new();
    response.body_mut().read_to_end(&mut out).unwrap();
    assert_eq!(out, b"hello-gdrive");
    assert!(script.urls()[0].contains("resourcekey=0-RkTest"));
    assert!(script.urls()[2].contains("confirm=t"));
}

#[test]
fn expired_direct_url_renews_once_and_never_saves_html_error() {
    let quick1 = br#")]}'
{"fileName":"renew.bin","sizeBytes":5,"downloadUrl":"https://drive.usercontent.google.com/download?id=SynthRenew0001&token=old","scanResult":"CLEAN_FILE"}"#;
    let quick2 = br#")]}'
{"fileName":"renew.bin","sizeBytes":5,"downloadUrl":"https://drive.usercontent.google.com/download?id=SynthRenew0001&token=new","scanResult":"CLEAN_FILE"}"#;
    let script = Script::new(vec![
        resp(200, "application/json", quick1),
        resp(403, "text/html", b"<html>expired</html>"),
        resp(200, "application/json", quick2),
        resp(200, "application/octet-stream", b"fresh"),
    ]);
    let file = File::resolve_with(
        &script,
        &u("https://drive.google.com/file/d/SynthRenew0001/view"),
        None,
    )
    .unwrap();
    let mut response = file.get_with(&script, &HeaderMap::new()).unwrap();
    let mut out = Vec::new();
    response.body_mut().read_to_end(&mut out).unwrap();
    assert_eq!(out, b"fresh");
}

#[test]
fn restrictions_quota_private_infected_captcha_missing() {
    let quota = br#")]}'
{"fileName":"q.bin","sizeBytes":100,"scanResult":"ERROR","disposition":"QUOTA_EXCEEDED"}"#;
    let s1 = Script::new(vec![resp(200, "application/json", quota)]);
    assert_eq!(
        File::resolve_with(
            &s1,
            &u("https://drive.google.com/file/d/SynthQuota0001/view"),
            None
        )
        .err(),
        Some(Error::Quota(DEFAULT_QUOTA_WAIT_SECS))
    );

    let infected = br#")]}'
{"fileName":"v.bin","sizeBytes":100,"scanResult":"ERROR","disposition":"FILE_INFECTED_NOT_OWNER"}"#;
    let s2 = Script::new(vec![resp(200, "application/json", infected)]);
    assert_eq!(
        File::resolve_with(
            &s2,
            &u("https://drive.google.com/file/d/SynthVirus0001/view"),
            None
        )
        .err(),
        Some(Error::Infected)
    );

    let s3 = Script::new(vec![
        resp(404, "text/html", b""),
        redir("https://accounts.google.com/ServiceLogin"),
    ]);
    assert_eq!(
        File::resolve_with(
            &s3,
            &u("https://drive.google.com/file/d/SynthPriv00001/view"),
            None
        )
        .err(),
        Some(Error::Private)
    );

    let s4 = Script::new(vec![resp(
        429,
        "text/html",
        b"<div class='g-recaptcha'></div>",
    )]);
    assert_eq!(
        File::resolve_with(
            &s4,
            &u("https://drive.google.com/file/d/SynthCap000001/view"),
            None
        )
        .err(),
        Some(Error::Captcha)
    );
}

#[test]
fn folder_crawl_pagination_nested_dedup_and_partial_failure() {
    let root_html = br#"<html><head><title>Root Pack - Google Drive</title></head><body>"AIzaSySynthKey123456","AIzaSyOtherVal123456",null</body></html>"#;
    let page1 = br#"{"nextPageToken":"tok2","items":[{"kind":"drive#file","id":"SynthFile00001","title":"a.bin","fileSize":"10","md5Checksum":"0123456789abcdef0123456789abcdef","resourceKey":"0-RkA","capabilities":{"canDownload":true}},{"kind":"drive#file","id":"SynthSubOk0001","title":"SubOk","mimeType":"application/vnd.google-apps.folder"},{"kind":"drive#file","id":"SynthSubBad001","title":"SubBad","mimeType":"application/vnd.google-apps.folder"}]}"#;
    let page2 = br#"{"items":[{"kind":"drive#file","id":"SynthFile00001","title":"a.bin","fileSize":"10"},{"kind":"drive#file","id":"SynthFile00002","title":"b.bin","fileSize":"20"}]}"#;
    let sub_ok_html = br#"<html><head><title>SubOk - Google Drive</title></head><body>"AIzaSySynthKey123456","AIzaSyOtherVal123456",null</body></html>"#;
    let sub_ok_items = br#"{"items":[{"kind":"drive#file","id":"SynthFile00003","title":"c.bin","fileSize":"30","shortcutDetails":{"targetId":"SynthTarget003","targetMimeType":"application/octet-stream"}}]}"#;
    let script = Script::new(vec![
        resp(200, "text/html", root_html),
        resp(200, "application/json", page1),
        resp(200, "application/json", page2),
        resp(200, "text/html", sub_ok_html),
        resp(200, "application/json", sub_ok_items),
        resp(403, "text/html", b"forbidden"),
    ]);
    let res = collect_with(
        &script,
        &u("https://drive.google.com/drive/folders/SynthRoot00001"),
        None,
    )
    .unwrap();
    assert_eq!(res.entries.len(), 3);
    assert_eq!(res.entries[0].folder, vec!["Root Pack"]);
    assert_eq!(
        res.entries[0].stored.as_str(),
        "https://drive.google.com/file/d/SynthFile00001?resourcekey=0-RkA"
    );
    assert_eq!(res.entries[2].folder, vec!["Root Pack", "SubOk"]);
    assert_eq!(
        res.entries[2].stored.as_str(),
        "https://drive.google.com/file/d/SynthTarget003"
    );
    assert_eq!(res.failures.len(), 1);
    assert_eq!(res.failures[0].1, Error::Private);
}
