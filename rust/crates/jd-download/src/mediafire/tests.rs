use super::*;
use crate::probe::Response;
use http::{HeaderMap, HeaderValue, header};
use std::{
    collections::VecDeque,
    io::{self, Cursor, Read},
    sync::Mutex,
};

struct Script {
    responses: Mutex<VecDeque<io::Result<Response>>>,
}

impl Script {
    fn new(items: Vec<Response>) -> Self {
        Self {
            responses: Mutex::new(items.into_iter().map(Ok).collect()),
        }
    }
}

impl Api for Script {
    fn get(
        &self,
        _url: &Url,
        _headers: &HeaderMap,
        _cookie: Option<HeaderValue>,
        _referer: Option<&str>,
    ) -> io::Result<Response> {
        self.responses
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Err(io::Error::other("unexpected GET")))
    }
}

fn resp(status: u16, content_type: &str, body: &[u8]) -> Response {
    http::Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type)
        .body(Box::new(Cursor::new(body.to_vec())) as Box<dyn Read + Send>)
        .unwrap()
}

fn u(raw: &str) -> Url {
    Url::parse(raw).unwrap()
}

#[test]
fn url_parsing_aliases_and_lookalikes() {
    let f1 = u("https://www.mediafire.com/file/abcdefghijklmno/synth.bin/file");
    let f2 = u("https://mfi.re/download/abcdefghijklmno");
    let f3 = u("https://mediafire.com/?abcdefghijklmno");
    let f4 = u("https://download1234.mediafire.com/tok000/abcdefghijklmno/synth.bin");
    assert!(is_file(&f1) && is_file(&f2) && is_file(&f3) && is_file(&f4));
    assert_eq!(
        link_id(&f1).as_deref(),
        Some("mediafire.com://abcdefghijklmno")
    );
    assert_eq!(link_id(&f1), link_id(&f2));
    assert_eq!(link_id(&f1), link_id(&f3));
    assert_eq!(link_id(&f1), link_id(&f4));

    let fld = u("https://www.mediafire.com/folder/folder1234567/SynthFolder");
    let fld2 = u("https://mfi.re/?folder1234567");
    assert!(is_folder(&fld) && is_folder(&fld2));
    assert_eq!(
        link_id(&fld).as_deref(),
        Some("mediafire.com://folder/folder1234567")
    );
    assert_eq!(link_id(&fld), link_id(&fld2));

    let multi = u("https://www.mediafire.com/folder/abcdefghijklmno,folder1234567/shared");
    assert!(is_folder(&multi));

    for bad in [
        "http://www.mediafire.com/file/abcdefghijklmno/synth.bin",
        "https://mediafire.com.evil.test/file/abcdefghijklmno/synth.bin",
        "https://user@mediafire.com/file/abcdefghijklmno/synth.bin",
        "https://www.mediafire.com:8443/file/abcdefghijklmno/synth.bin",
        "https://www.mediafire.com/file/short",
    ] {
        assert!(!is_supported(&u(bad)), "should reject {bad}");
    }
}

#[test]
fn file_resolve_scrambled_url_and_renewal() {
    let info = br#"{"response":{"result":"Success","file_info":{"quickkey":"abcdefghijklmno","filename":"synth.bin","size":"11","hash":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","privacy":"public","password_protected":"no"}}}"#;
    let scrambled = base64::engine::general_purpose::STANDARD
        .encode("https://download100.mediafire.com/oldtok/abcdefghijklmno/synth.bin");
    let page1 = format!(
        r#"<html><body><div class="passwordPrompt"></div><a data-scrambled-url="{scrambled}">Download</a></body></html>"#
    );
    let page2 = br#"<html><body><a href="https://download100.mediafire.com/newtok/abcdefghijklmno/synth.bin" id="downloadButton">Download</a></body></html>"#;
    let script = Script::new(vec![
        resp(200, "application/json", info),
        resp(200, "text/html", page1.as_bytes()),
        resp(403, "text/html", b"expired"),
        resp(200, "text/html", page2),
        resp(200, "application/octet-stream", b"hello-mfire"),
    ]);
    let file = File::resolve_with(
        &script,
        &u("https://www.mediafire.com/file/abcdefghijklmno/synth.bin"),
        None,
    )
    .unwrap();
    assert_eq!(file.name(), Some("synth.bin"));
    assert_eq!(file.size(), Some(11));
    assert_eq!(file.max_chunks(20), 15);
    assert_eq!(
        file.sha256(),
        Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
    );

    let mut response = file.get_with(&script, &HeaderMap::new()).unwrap();
    let mut out = Vec::new();
    response.body_mut().read_to_end(&mut out).unwrap();
    assert_eq!(out, b"hello-mfire");
}

#[test]
fn restrictions_malware_captcha_limit_private_deleted() {
    let deleted = br#"{"response":{"result":"Success","file_info":{"quickkey":"abcdefghijklmno","filename":"del.bin","size":"10","privacy":"public","delete_date":"2025-01-01 00:00:00"}}}"#;
    let s1 = Script::new(vec![resp(200, "application/json", deleted)]);
    assert_eq!(
        check_with(
            &s1,
            &u("https://www.mediafire.com/file/abcdefghijklmno"),
            None
        )
        .err(),
        Some(Error::Missing)
    );

    let ok_info = br#"{"response":{"result":"Success","file_info":{"quickkey":"abcdefghijklmno","filename":"a.bin","size":"10","privacy":"public","password_protected":"no"}}}"#;
    let s2 = Script::new(vec![
        resp(200, "application/json", ok_info),
        resp(
            200,
            "text/html",
            b"<div class=\"MalwareAdvisory\">bad</div>",
        ),
    ]);
    assert_eq!(
        File::resolve_with(
            &s2,
            &u("https://www.mediafire.com/file/abcdefghijklmno"),
            None
        )
        .err(),
        Some(Error::Malware)
    );

    let s3 = Script::new(vec![
        resp(200, "application/json", ok_info),
        resp(200, "text/html", b"<form name=\"form_captcha\"></form>"),
    ]);
    assert_eq!(
        File::resolve_with(
            &s3,
            &u("https://www.mediafire.com/file/abcdefghijklmno"),
            None
        )
        .err(),
        Some(Error::Captcha)
    );

    let s4 = Script::new(vec![
        resp(200, "application/json", ok_info),
        resp(
            200,
            "text/html",
            b"<script>var limitReachedTTL = 120;</script>",
        ),
    ]);
    assert_eq!(
        File::resolve_with(
            &s4,
            &u("https://www.mediafire.com/file/abcdefghijklmno"),
            None
        )
        .err(),
        Some(Error::RateLimited(120))
    );
}

#[test]
fn folder_crawl_pagination_nested_and_partial_failure() {
    let root_info = br#"{"response":{"result":"Success","folder_info":{"name":"RootMF","file_count":"2","folder_count":"2"}}}"#;
    let files_p1 = br#"{"response":{"result":"Success","folder_content":{"more_chunks":"yes","files":[{"quickkey":"fileaaaaaaaaaaa","filename":"a.bin","size":"10","privacy":"public","password_protected":"no"}]}}}"#;
    let files_p2 = br#"{"response":{"result":"Success","folder_content":{"more_chunks":"no","files":[{"quickkey":"fileaaaaaaaaaaa","filename":"a.bin","size":"10","privacy":"public"},{"quickkey":"filebbbbbbbbbbb","filename":"b.bin","size":"20","privacy":"public"}]}}}"#;
    let folders_p1 = br#"{"response":{"result":"Success","folder_content":{"more_chunks":"no","folders":[{"folderkey":"subok12345678","name":"SubOk"},{"folderkey":"subbd12345678","name":"SubBad"}]}}}"#;
    let sub_ok_info = br#"{"response":{"result":"Success","folder_info":{"name":"SubOk","file_count":"1","folder_count":"0"}}}"#;
    let sub_ok_files = br#"{"response":{"result":"Success","folder_content":{"more_chunks":"no","files":[{"quickkey":"fileccccccccccc","filename":"c.bin","size":"30","privacy":"public"}]}}}"#;
    let sub_bad_err = br#"{"response":{"result":"Error","error":114,"message":"private"}}"#;
    let script = Script::new(vec![
        resp(200, "application/json", root_info),
        resp(200, "application/json", files_p1),
        resp(200, "application/json", files_p2),
        resp(200, "application/json", folders_p1),
        resp(200, "application/json", sub_ok_info),
        resp(200, "application/json", sub_ok_files),
        resp(200, "application/json", sub_bad_err),
    ]);
    let res = collect_with(
        &script,
        &u("https://www.mediafire.com/folder/root123456789"),
        None,
    )
    .unwrap();
    assert_eq!(res.entries.len(), 3);
    assert_eq!(res.entries[0].folder, vec!["RootMF"]);
    assert_eq!(res.entries[2].folder, vec!["RootMF", "SubOk"]);
    assert_eq!(res.failures.len(), 1);
    assert_eq!(res.failures[0].1, Error::Missing);
}
