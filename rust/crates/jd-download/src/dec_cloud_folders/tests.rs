use super::*;
use crate::probe::{Body, Response};
use std::{
    collections::{HashSet, VecDeque},
    io,
    sync::Mutex,
};

struct Replay<'a>(Mutex<VecDeque<(&'a str, &'a str)>>);
impl Replay<'_> {
    fn reply(&self, u: &Url, body: &str) -> io::Result<Response> {
        let (expected, answer) = self
            .0
            .lock()
            .map_err(|_| io::Error::other("lock"))?
            .pop_front()
            .ok_or_else(|| io::Error::other("unexpected request"))?;
        assert!(format!("{u} {body}").contains(expected), "{u} {body}");
        let mut res = http::Response::builder();
        if let Some(location) = answer.strip_prefix("redirect ") {
            res = res.status(302).header("location", location);
        }
        res.body(Box::new(io::Cursor::new(answer.as_bytes().to_vec())) as Body)
            .map_err(io::Error::other)
    }
}
impl Api for Replay<'_> {
    fn get(&self, u: &Url, _: &HeaderMap, _: Option<HeaderValue>) -> io::Result<Response> {
        self.reply(u, "")
    }
    fn post(
        &self,
        u: &Url,
        _: &HeaderMap,
        body: String,
        _: Option<HeaderValue>,
    ) -> io::Result<Response> {
        self.reply(u, &body)
    }
}
fn replay(raw: &str, steps: &[(&str, &str)], options: &Options) -> Result<Output> {
    let api = Replay(Mutex::new(steps.iter().copied().collect()));
    let out = run(
        &Url::parse(raw).map_err(|_| Error::InvalidUrl)?,
        options,
        &CancelToken::default(),
        &api,
    );
    assert!(api.0.lock().map_err(|_| Error::Io)?.is_empty());
    out
}
fn check(raw: &str, steps: &[(&str, &str)]) -> Result<Output> {
    replay(raw, steps, &Options::default())
}

#[test]
fn domains_and_keys() -> Result<()> {
    assert_eq!(
        ALL_DOMAINS.len(),
        ALL_DOMAINS.iter().collect::<HashSet<_>>().len()
    );
    for bad in [
        "https://box.com/s/x",
        "https://dropbox.com.invalid/sh/a",
        "https://evil@mega.nz/folder/abc",
        "https://terabox.fun/sl/x",
        "https://cloud.mail.ru/",
        "https://pc.cd/abc/def",
    ] {
        assert!(!is_container(
            &Url::parse(bad).map_err(|_| Error::Protocol)?
        ));
    }
    let old = parse("https://mega.co.nz/#F!abcdefgh!AAAAAAAAAAAAAAAAAAAAAA!child")?;
    assert_eq!(
        link_id(&old).as_deref(),
        Some("https://mega.nz/folder/abcdefgh#AAAAAAAAAAAAAAAAAAAAAA/folder/child")
    );
    assert_eq!(
        check("https://pc.cd/Abc", &[])?.items[0].url.as_str(),
        "https://u.pcloud.com/publink/show?code=Abc"
    );
    Ok(())
}

#[test]
fn java_cipher_vectors() -> Result<()> {
    for u in [
        "mega://fenc?-UNvkrlnjkQqkHRVf7-be60HZ_Jfv-o4oke6FXzJ-r5a--xbGh31odHqFCIM8R0y",
        "mega://fenc2?pMlQdixUvCb813NyIJw56Tvz0otVAiYrryTEg3woJwu1uk59MLo2vO7wfj1BlYMm",
    ] {
        assert_eq!(
            check(u, &[])?.items[0].url.fragment(),
            Some("F!abcdefgh!AAAAAAAAAAAAAAAAAAAAAA")
        );
    }
    let rewrite = check(
        "https://mega.nz/file/abcdefgh#AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        &[],
    )?;
    assert_eq!(
        rewrite.items[0].url.as_str(),
        "https://mega.nz/#!abcdefgh!AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
    );
    let nodes = r#"[{"f":[
 {"h":"root","t":1,"k":"root:ZulL1O-KLDuITPpZyjQrLg","a":"7MeQuF9H6qgM1SB9phMMSspPoBDkZOaDmWcPA6LjWRg"},
 {"h":"dir","p":"root","t":1,"k":"root:ZulL1O-KLDuITPpZyjQrLg","a":"5jHH-GTrs8PxrgXCYqLvvamxfHtD09en3LIXybLlRFs"},
 {"h":"file","p":"dir","s":3,"t":0,"k":"root:ZulL1O-KLDuITPpZyjQrLmbpS9Tviiw7iEz6Wco0Ky4","a":"gR7OGxssKQcS3sM7a6S9XLpArCMwcTMugdTmOtCv7UM"}]}]"#;
    let output = check(
        "https://mega.nz/folder/abcdefgh#AAAAAAAAAAAAAAAAAAAAAA",
        &[("cs?id=1&n=abcdefgh", nodes)],
    )?;
    assert_eq!(output.package.as_deref(), Some("Root"));
    assert_eq!(output.items[0].name.as_deref(), Some("A.txt"));
    assert_eq!(output.items[0].subdir.as_deref(), Some("Root/Dir"));
    assert_eq!(output.items[0].size, Some(3));
    assert_eq!(
        output.items[0].url.fragment(),
        Some("AAAAAAAAAAAAAAAAAAAAAA/file/file")
    );
    Ok(())
}

#[test]
fn nested_folders() -> Result<()> {
    let v = r#"{"result":0,"metadata":{"isfolder":true,"name":"Root","contents":[{"isfolder":true,"name":"Photos","contents":[{"fileid":2,"name":"pic.jpg","size":44}]}]}}"#;
    let out = check(
        "https://e1.pcloud.link/#page=publink&code=Abc",
        &[("eapi.pcloud.com/showpublink?code=Abc", v)],
    )?;
    assert_eq!(out.items[0].subdir.as_deref(), Some("Root/Photos"));
    let out = check(
        "https://icedrive.net/s/Abc",
        &[
            ("/s/Abc", "Filename</p><p>Root</p>downloadFolderZip(10)"),
            (
                "folderId=10",
                r#"{"data":[{"isFolder":1,"filename":"Sub","id":"11"}]}"#,
            ),
            (
                "folderId=11",
                r#"{"data":[{"filename":"file","filesize":22,"id":12}]}"#,
            ),
        ],
    )?;
    assert_eq!(out.items[0].subdir.as_deref(), Some("Root/Sub"));
    assert_eq!(out.items[0].url.path(), "/file/12");
    Ok(())
}

#[test]
fn paging_and_limits() -> Result<()> {
    let y = "https://disk.yandex.ru/public?hash=abc%3A%2Ftest";
    let steps = [
        (
            "public_key=abc&path=%2Ftest&offset=0",
            r#"{"name":"test","_embedded":{"total":2,"items":[{"name":"a","path":"/test/a","size":4}]}}"#,
        ),
        (
            "offset=1",
            r#"{"name":"test","_embedded":{"total":2,"items":[{"name":"b","path":"/test/b"}]}}"#,
        ),
    ];
    assert_eq!(check(y, &steps)?.items.len(), 2);
    for options in [
        Options {
            max_pages: 1,
            ..Options::default()
        },
        Options {
            max_items: 1,
            ..Options::default()
        },
    ] {
        assert_eq!(replay(y, &steps[..1], &options)?.items.len(), 1);
    }
    let out = check(
        "https://1drv.ms/f/abc",
        &[
            (
                "1drv.ms",
                "redirect https://onedrive.live.com/?cid=AB&id=AB!1&authkey=t",
            ),
            ("onedrive.live.com/?cid=AB&id=AB!1&authkey=t", ""),
            ("drives/ab/items/AB!1", r#"{"name":"root","folder":{}}"#),
            (
                "children?authKey=t",
                r#"{"value":[{"name":"dir","id":"AB!2","folder":{}}],"@odata.nextLink":"/more"}"#,
            ),
            (
                "/more",
                r#"{"value":[{"name":"file","webUrl":"https://onedrive.live.com/file","size":12}]}"#,
            ),
        ],
    )?;
    assert_eq!(out.items.len(), 2);
    assert_eq!(param(&out.items[0].url, "authkey").as_deref(), Some("t"));
    Ok(())
}

#[test]
fn pages_and_tokens() -> Result<()> {
    let out = check(
        "https://x.box.net/shared/01234567890123456789",
        &[(
            "app.box.com/s/",
            r#"<script>Box.postStreamData = {"/app-api/enduserapp/shared-folder":{"currentFolderName":"test","items":[{"name":"file","type":"file","itemSize":42,"id":23}]}};</script>"#,
        )],
    )?;
    assert_eq!(out.items[0].size, Some(42));
    let out = check(
        "https://www.dropbox.com/scl/fo/abc/hash?rlkey=xyz",
        &[
            (
                "rlkey=xyz",
                r#"{"entries":[{"href":"/scl/fi/abc/a","filename":"a","bytes":2}],"next_request_voucher":"more"}"#,
            ),
            (
                "voucher=more",
                r#"{"entries":[{"href":"/scl/fi/abc/b","filename":"b","bytes":3}]}"#,
            ),
        ],
    )?;
    assert_eq!(param(&out.items[1].url, "rlkey").as_deref(), Some("xyz"));
    let out = check(
        "https://x.stackstorage.com/s/Qwerty",
        &[
            ("/s/Qwerty", r#"<meta name="csrf-token" content="x">"#),
            (
                "offset=0",
                r#"{"nodes":[{"fileId":4,"fileSize":5,"path":"/root/test"}]}"#,
            ),
        ],
    )?;
    assert_eq!(out.items[0].subdir.as_deref(), Some("root"));
    Ok(())
}

#[test]
fn mail_and_tera() -> Result<()> {
    let out = check(
        "https://cloud.mail.ru/public/abc/xyz",
        &[
            ("limit=0", r#"{"body":{"count":{"files":1}}}"#),
            (
                "limit=1",
                r#"{"body":{"name":"root","list":[{"kind":"file","name":"a b","weblink":"abc/xyz/a b","size":22}]}}"#,
            ),
        ],
    )?;
    assert_eq!(out.items[0].url.path(), "/public/abc/xyz/a%20b");
    let out = check(
        "https://terabox.fun/sl/abcdefgh",
        &[
            ("/sl/", "redirect https://terabox.com/s/1abc"),
            ("/s/1abc", ""),
        ],
    )?;
    let files = replay(
        out.items[0].url.as_str(),
        &[
            ("shorturl=1abc", r#"{"errno":-9}"#),
            ("pwd=abc", r#"{"errno":0}"#),
            (
                "page=1",
                r#"{"errno":0,"list":[{"path":"/root/a","fs_id":234,"server_filename":"a","size":12}]}"#,
            ),
        ],
        &Options {
            password: Some("abc".into()),
            ..Options::default()
        },
    )?;
    assert_eq!(files.items[0].size, Some(12));
    Ok(())
}

#[test]
fn errors_and_cancellation() -> Result<()> {
    assert_eq!(
        check(
            "https://allsync.com/s/X?path=%2F",
            &[("/s/X", r#"<input name="password">"#)]
        ),
        Err(Error::PasswordRequired)
    );
    for (body, error) in [
        (r#"{"errno":-62}"#, Error::CaptchaRequired),
        (r#"{"errno":-6}"#, Error::AccountRequired),
        (r#"{"errno":-20}"#, Error::RateLimited(None)),
        (r#"{"errno":-1}"#, Error::NotFound),
    ] {
        assert_eq!(
            check("https://terabox.com/s/key", &[("shorturl=key", body)]),
            Err(error)
        );
    }
    let cancel = CancelToken::default();
    cancel.cancel();
    assert_eq!(
        crawl(&parse("https://pc.cd/Abc")?, &Options::default(), &cancel),
        Err(Error::Cancelled)
    );
    Ok(())
}

#[test]
fn dav_children() -> Result<()> {
    let share = parse("https://allsync.com/s/abc?path=%2Fdir")?;
    let mut list = List {
        options: &Options::default(),
        pages: 0,
        title: None,
        items: vec![],
    };
    super::dav::parse_listing(
        &share,
        "/dir",
        r#"<d:multistatus xmlns:d="DAV:"><d:response><d:href>/public.php/webdav/dir/</d:href></d:response><d:response><d:href>/public.php/webdav/dir/a%20b</d:href><d:getcontentlength>8</d:getcontentlength></d:response><d:response><d:href>/public.php/webdav/dir/sub/</d:href><d:collection/></d:response></d:multistatus>"#,
        &mut list,
    )?;
    assert_eq!(list.items.len(), 2);
    assert_eq!(list.items[0].size, Some(8));
    assert_eq!(param(&list.items[0].url, "files").as_deref(), Some("a b"));
    assert_eq!(
        param(&list.items[1].url, "path").as_deref(),
        Some("/dir/sub")
    );
    Ok(())
}
