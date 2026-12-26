use super::*;
use std::{
    collections::{HashSet, VecDeque},
    io::Read,
    sync::Mutex,
};

struct Mock(Mutex<VecDeque<Response>>);

fn response(status: u16, mime: &str, body: &str) -> Response {
    let reader: crate::probe::Body = Box::new(io::Cursor::new(body.as_bytes().to_vec()));
    http::Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, mime)
        .body(reader)
        .unwrap()
}

impl Mock {
    fn pages(bodies: &[&str]) -> Self {
        Self(Mutex::new(
            bodies
                .iter()
                .map(|b| response(200, "text/html", b))
                .collect(),
        ))
    }
    fn reply(&self) -> io::Result<Response> {
        self.0
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| io::Error::other("unexpected request"))
    }
}

impl Api for Mock {
    fn get(&self, url: &Url, _: &HeaderMap, cookie: Option<HeaderValue>) -> io::Result<Response> {
        match url.path() {
            "/files/123/data.html" => assert_eq!(cookie.unwrap(), "lng=eng"),
            "/api/download/abc/presign" => assert_eq!(url.query(), Some("key=a%2Fb")),
            "/api/transfer/downloads/link" => assert_eq!(
                url.query(),
                Some("transferId=abc&userSecret=sec&preview=false&fileId=x")
            ),
            _ => {}
        }
        self.reply()
    }
    fn post(
        &self,
        url: &Url,
        h: &HeaderMap,
        body: String,
        _: Option<HeaderValue>,
    ) -> io::Result<Response> {
        match url.path() {
            "/ajax/generate_download/" => {
                assert_eq!(h["x-requested-with"], "XMLHttpRequest");
                assert_eq!(body, "csrf_test_name=abc&slug=abc&token=test%2Btoken");
            }
            "/action.php" => assert!(
                rx!(
                    r"^type=download-token&url=abc&value=&method=regular&captchatoken=[a-z0-9]{32}$"
                )
                .is_match(&body)
            ),
            "/cs" => {
                let cmd: Value = serde_json::from_str(&body).unwrap();
                assert!(matches!(cmd[0]["a"].as_str(), Some("xi" | "f" | "g")));
            }
            "/account" => assert_eq!(body, "{}"),
            _ => return Err(io::Error::other("unexpected post")),
        }
        self.reply()
    }
}

const PUT: rest::Put = |url, h, body| {
    assert_eq!(
        url.as_str(),
        "https://transfer.eu-central-1.fromsmash.co/transfer/abc/urls?version=07-2020"
    );
    assert_eq!(h[header::AUTHORIZATION], "Bearer sample");
    assert_eq!(body, json!({"files":[{"id":"id-1"}]}));
    Ok(
        json!({"transfer":{"files":[{"path":"dir/data","size":4,"url":"https://cdn.fromsmash.co/data"}]}}),
    )
};

struct Case {
    url: &'static str,
    pages: &'static [&'static str],
    media: &'static str,
}

const CASES: &[Case] = &[
    Case {
        url: "upload.ee/files/123/data.html",
        pages: &[
            r#"File: <b>data</b> Size: 4 B<br /> "https://a.upload.ee/download/123/key/data""#,
        ],
        media: "a.upload.ee/download/123/key/data",
    },
    Case {
        url: "uploadfiles.io/abc",
        pages: &[
            r#"<b class="file-name">data</b>File Size: 4 B<input name="csrf_test_name" value="abc">"#,
            r#""https:\/\/cdn.ufile.io\/data""#,
        ],
        media: "cdn.ufile.io/data",
    },
    Case {
        url: "fileditchfiles.me/b/abc/data",
        pages: &[
            r#"<span class="size">4 B</span> var u = ["https://","fileditch.com/data"].join("")"#,
        ],
        media: "fileditch.com/data",
    },
    Case {
        url: "files.fm/down.php?i=abc&n=data",
        pages: &[
            "home",
            r#"var arrDisplayNames = ["data"]; arrSizesInBytes = [4];"#,
        ],
        media: "files.fm/down.php?i=abc",
    },
    Case {
        url: "filemail.com/d/abc",
        pages: &[
            r#"{"transfer":{"isexpired":false,"files":[{"filename":"data","filesize":4,"downloadurl":"https://d.filemail.com/data"}]}}"#,
        ],
        media: "d.filemail.com/data",
    },
    Case {
        url: "jumpshare.com/share/abc?b=xyz",
        pages: &[
            r#"<li data-id="bad" data-gridname="wrong"><li data-id="abc" data-gridname="data" data-size="4">"https://a.jumpshare.com/download/data""#,
        ],
        media: "a.jumpshare.com/download/data",
    },
    Case {
        url: "sendgb.com/en/download/abc",
        pages: &[
            r#"{"ok":true,"is_unlocked":true,"files":[{"name":"data","size":4,"key":"a/b"}]}"#,
            r#"{"ok":true,"url":"https://cdn.sendgb.com/data"}"#,
        ],
        media: "cdn.sendgb.com/data",
    },
    Case {
        url: "transfernow.net/en/dltransfer?utm_source=abc&utm_medium=sec",
        pages: &[
            r#"{"status":"ENABLED","files":[{"name":"data","size":4,"id":"x"}]}"#,
            r#"{"url":"https://cdn.transfernow.net/data"}"#,
        ],
        media: "cdn.transfernow.net/data",
    },
    Case {
        url: "fromsmash.com/abc#fileid=id-1",
        pages: &[r#"{"account":{"token":{"token":"sample"}}}"#],
        media: "cdn.fromsmash.co/data",
    },
    Case {
        url: "easyupload.io/abc",
        pages: &[
            r#"<h4>data</h4> Size: 4 B | url: "https://a.easyupload.io/action.php""#,
            r#"{"download_link":"https://a.easyupload.io/data"}"#,
        ],
        media: "a.easyupload.io/data",
    },
    Case {
        url: "dropmefiles.com/abc",
        pages: &[
            r#"<a class="download_btn dragout start_dl_btn" data-downloadurl="binary:data:https://a.dropmefiles.com/data"><div class="fileSize">4 B</div>"#,
        ],
        media: "a.dropmefiles.com/data",
    },
    Case {
        url: "transfer.it/t/abcdefghijkl",
        pages: &[
            "[{}]",
            r#"[{"f":[{"t":1},{"t":0,"h":"data","s":4}]}]"#,
            r#"[{"g":"https://dl.mega.co.nz/data","s":4}]"#,
        ],
        media: "dl.mega.co.nz/data",
    },
    Case {
        url: "12.gigafile.nu/1001-abc",
        pages: &[
            r#"var file = "1001-abc"; var files = [{"file":"1001-abc","size":4}]; <span class="matomete_file_name">data</span>"#,
        ],
        media: "12.gigafile.nu/download.php?file=1001-abc",
    },
    Case {
        url: "modsfire.com/abc",
        pages: &[r#"<div class="name-file">data - 4 B</div><a href="/download/abc">"#],
        media: "modsfire.com/d/abc",
    },
];

fn https(s: &str) -> Url {
    Url::parse(&format!("https://{s}")).unwrap()
}

#[test]
fn all_hosts_check_resolve_fetch_and_reject_errors() {
    let mut hosts = HashSet::new();
    for case in CASES {
        let url = https(case.url);
        let host = site_host(&url).unwrap();

        assert!(hosts.insert(host));
        let cancel = CancelToken::default();
        let (item, _, _) =
            inspect(&Mock::pages(case.pages), &url, &cancel, false, None, PUT).unwrap();
        assert_eq!((item.name.as_str(), item.size), ("data", Some(4)), "{host}");
        let api = Mock::pages(case.pages);
        let token = (host == "ufile.io").then_some("test+token");
        let file = File::resolve_with(&api, &url, &cancel, token, PUT)
            .unwrap_or_else(|e| panic!("{host} {e}"));
        assert_eq!(file.media, https(case.media));
        assert!(file.resumable());
        assert_eq!(file.name(), "data");
        assert_eq!(file.size(), Some(4));
        assert_ne!(file.id(), "");
        assert_eq!(
            file.max_chunks(100),
            match host {
                "ufile.io" | "modsfire.com" | "easyupload.io" | "files.fm" => 1,
                "transfer.it" => 5,
                _ => MAX_CHUNKS,
            }
        );
        assert!(api.0.lock().unwrap().is_empty());
        api.0
            .lock()
            .unwrap()
            .push_back(response(206, "application/octet-stream", "data"));
        let mut bytes = Vec::new();
        file.fetch(&api, &HeaderMap::new())
            .unwrap()
            .into_body()
            .read_to_end(&mut bytes)
            .unwrap();
        assert_eq!(bytes, b"data");
        assert!(
            file.fetch(&Mock::pages(&["<html>error"]), &HeaderMap::new())
                .is_err()
        );
        for (status, error) in [
            (404, Error::Missing),
            (429, Error::Unavailable(300)),
            (401, Error::Private),
        ] {
            let api = Mock(Mutex::new([response(status, "text/html", "")].into()));
            assert_eq!(
                File::resolve_with(&api, &url, &cancel, None, PUT).err(),
                Some(error),
                "{host}"
            );
        }
        let mut bad = url.clone();
        bad.set_host(Some(&format!("{host}.example"))).unwrap();
        assert!(!is_file(&bad));
        assert_eq!(check_media(host, &bad), Err(Error::Invalid));
        bad = url.clone();
        bad.set_scheme("http").unwrap();
        assert_eq!(check_media(host, &bad), Err(Error::Invalid));
        assert_eq!(canonical(&bad), canonical(&url));
        cancel.cancel();
        assert!(file.fetch(&api, &HeaderMap::new()).is_err());
    }
    assert_eq!(hosts.len(), 14);
}

#[test]
fn aliases_and_invalid_shapes() {
    assert_eq!(ALL_DOMAINS.iter().collect::<HashSet<_>>().len(), 24);
    for d in &ALL_DOMAINS[3..12] {
        for path in ["file.php?f=/abc/data", "s/abc/data?fdrh=k", "abcdefgh"] {
            assert_eq!(
                site_host(&https(&format!("{d}/{path}"))),
                Some("fileditchfiles.st")
            );
        }
    }
    for (left, right) in [
        ("sendgb.com/upload/?utm_source=abc", "sendgb.com/abc"),
        ("files.fm/down.php?i=abc&n=a", "files.fm/f/abc"),
        ("ufile.io/abc", "foo.uploadfiles.io/abc"),
        ("jumpshare.com/v/abc", "jumpshare.com/s/abc"),
        (
            "transfernow.net/dl/a/b",
            "transfernow.net/en/dltransfer?utm_source=a&utm_medium=b",
        ),
    ] {
        assert_eq!(link_id(&https(left)), link_id(&https(right)));
        assert!(is_file(&https(left)));
    }
    assert_eq!(
        canonical(&https("files.fm/down.php?i=abc&n=data")),
        Some(https("files.fm/f/abc"))
    );
    assert_eq!(site_host(&https("fil.email/abc")), Some("filemail.com"));
    for s in [
        "user@upload.ee/files/12/data.html",
        "ufile.io/a",
        "jumpshare.com/b/id",
        "transfer.it/t/short",
        "files.fm/u/a",
        "fromsmash.com/folder",
        "gigafile.nu/1-a",
        "modsfire.com:7000/abc",
        "fileditch.com/foo",
        "dropmefiles.com/xx",
    ] {
        assert!(!is_file(&https(s)), "{s}");
    }
}

#[test]
fn specific_restrictions() {
    for (url, body, expected) in [
        ("ufile.io/abc", r#"class="download""#, Error::Captcha),
        ("ufile.io/abc", ">Premium Access Only", Error::Private),
        ("easyupload.io/abc", "| Password Protected", Error::Private),
        (
            "fileditch.com/abcdefgh",
            "name=\"pow_challenge\"",
            Error::Captcha,
        ),
        ("modsfire.com/abc", "no link", Error::Missing),
        (
            "upload.ee/files/1/a.html",
            "File was deleted by user",
            Error::Missing,
        ),
        (
            "filemail.com/d/abc",
            r#"{"transfer":{"isexpired":true}}"#,
            Error::Missing,
        ),
        (
            "dropmefiles.com/abc",
            "download when uploaded",
            Error::Unavailable(60),
        ),
        (
            "sendgb.com/abc",
            r#"{"ok":true,"files":[{},{}]}"#,
            Error::Unsupported,
        ),
        (
            "transfernow.net/dl/abc",
            r#"{"status":"DISABLED"}"#,
            Error::Missing,
        ),
        (
            "transfer.it/t/abcdefghijkl",
            "[-17]",
            Error::Unavailable(3600),
        ),
        ("transfer.it/t/abcdefghijkl", "[-14]", Error::Private),
        (
            "jumpshare.com/s/abc",
            r#""https://badjumpshare.com/download/data""#,
            Error::Invalid,
        ),
    ] {
        assert_eq!(
            File::resolve_with(
                &Mock::pages(&[body]),
                &https(url),
                &CancelToken::default(),
                None,
                PUT
            )
            .err(),
            Some(expected),
            "{url}"
        );
    }
}

fn redirect(target: &str) -> Response {
    let mut r = response(302, "text/html", "");
    r.headers_mut()
        .insert(header::LOCATION, HeaderValue::from_str(target).unwrap());
    r
}

#[test]
fn short_mail_and_archive() {
    let api = Mock::pages(&[
        r#"{"transfer":{"files":[{},{}],"message":"docs","size":15,"compressedfileurl":"https://d.filemail.com/all"}}"#,
    ]);
    api.0
        .lock()
        .unwrap()
        .push_front(redirect("https://www.filemail.com/d/transfer"));
    let file = File::resolve_with(
        &api,
        &https("fil.email/short"),
        &CancelToken::default(),
        None,
        PUT,
    )
    .unwrap();
    assert_eq!(file.id(), "transfer");
    assert_eq!(file.name(), "transfer_docs.zip");
    assert_eq!(file.size(), Some(15));
}

#[test]
fn rejects_redirects_before_following_them() {
    let case = &CASES[0];
    let api = Mock::pages(case.pages);
    let file =
        File::resolve_with(&api, &https(case.url), &CancelToken::default(), None, PUT).unwrap();
    for target in [
        "https://upload.ee.example/path",
        "https://a.upload.ee:8443/data",
        "http://upload.ee/data",
        "https://a@upload.ee/data",
        "https://modsfire.com/data",
    ] {
        api.0.lock().unwrap().push_back(redirect(target));
        assert_eq!(
            file.download(&api, &HeaderMap::new()).err(),
            Some(Error::Invalid)
        );
    }
}

#[test]
fn private_thumbnail_and_torrent_fallbacks() {
    let url = https("files.fm/f/abc");
    let api = Mock::pages(&["home", "unknown"]);
    api.0.lock().unwrap().extend([
        redirect("/private"),
        response(200, "text/html", "private"),
        response(206, "image/jpeg", "img"),
    ]);
    let file = File::resolve_with(&api, &url, &CancelToken::default(), None, PUT).unwrap();
    assert_eq!(file.media.path(), "/thumb_show.php");
    let api = Mock::pages(&[
        "home",
        r#"new WebTorrentDownloadForm( 'abc' );objMainShareParams = {"one_file":{"item_info":{"file_name":"photo.jpg"}}};"#,
        "no direct download",
    ]);
    let file = File::resolve_with(&api, &url, &CancelToken::default(), None, PUT).unwrap();
    assert_eq!(file.name(), "photo.jpg.torrent");
    assert_eq!(file.media.path(), "/torrent/get_torrent.php");
}
