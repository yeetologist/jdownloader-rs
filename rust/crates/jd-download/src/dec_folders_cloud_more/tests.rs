use super::*;
use crate::hostweb::fixture::Fixture;
use std::{collections::HashSet, fmt::Write as _, fs};

fn url(raw: &str) -> Result<Url> {
    Url::parse(raw).map_err(|_| Error::InvalidUrl)
}

fn replay(raw: &str, steps: &[(&str, &str)], options: &Options) -> Result<Output> {
    let dir = tempfile::tempdir().map_err(|_| Error::Io)?;
    let mut routes = String::new();
    fs::write(dir.path().join("accepted"), r#"{"IsSuccess":true}"#).map_err(|_| Error::Io)?;
    fs::write(dir.path().join("verify"), r#"{"errno":0}"#).map_err(|_| Error::Io)?;
    for (i, (route, response)) in steps.iter().enumerate() {
        let target = if let Some(reply) = response.strip_prefix("status ") {
            reply.to_owned()
        } else {
            fs::write(dir.path().join(i.to_string()), response).map_err(|_| Error::Io)?;
            format!("200 text/html {i}")
        };
        writeln!(routes, "{route} -> {target}").map_err(|_| Error::Io)?;
    }
    fs::write(dir.path().join("routes.txt"), routes).map_err(|_| Error::Io)?;
    let api = Fixture::new(dir.path().to_path_buf());
    let out = execute(&api, &url(raw)?, options, &CancelToken::default())?;
    assert_eq!(out.partial, None);
    Ok(out)
}

fn check(raw: &str, steps: &[(&str, &str)]) -> Result<Output> {
    replay(raw, steps, &Options::default())
}

#[test]
fn domains_and_identity() -> Result<()> {
    assert_eq!(
        ALL_DOMAINS.iter().collect::<HashSet<_>>().len(),
        ALL_DOMAINS.len()
    );
    for s in [
        "https://fake.cloudup.com/c1234567890",
        "http://cloudup.com/c1234567890",
        "https://www.go.microsoft.com/fwlink/?linkid=4",
        "https://evil@data.hu/dir/ab",
        "https://ipfs.io/ipfs/bad0",
        "https://download.ru/folders/short",
        "https://ctfile.com.evil/d/1-2",
        "https://foo.microsoft.com/en-us/download/details.aspx?id=2",
    ] {
        assert!(!is_container(&url(s)?), "{s}");
    }
    assert_eq!(
        link_id(&url("ipfs://bafy/test")?).as_deref(),
        Some("https://ipfs.io/ipfs/bafy/test")
    );
    assert_eq!(
        site_host(&url("https://www3.adrive.com/public/foo?path=sub")?),
        Some("adrive.com")
    );
    assert_eq!(
        site_host(&url("https://yun.baidu.com/e/abc")?),
        Some("pan.baidu.com")
    );
    assert_eq!(
        canonical(&url(&format!(
            "https://chomikujpagedecrypt.pl/result/{}",
            STANDARD.encode("http://chomikuj.pl/a,2")
        ))?),
        Some(url("https://chomikuj.pl/a,2")?)
    );
    Ok(())
}

#[test]
fn account_cancel_and_status() -> Result<()> {
    for raw in [
        "https://alldebrid.fr/getMagnet/45",
        "https://torbox.app/download?id=1&type=torrents&name=test",
    ] {
        assert_eq!(check(raw, &[]), Err(Error::AccountRequired));
    }
    let u = "https://bigfile.cc/en/abc";
    let cancel = CancelToken::default();
    cancel.cancel();
    assert_eq!(
        crawl(&url(u)?, &Options::default(), &cancel),
        Err(Error::Cancelled)
    );
    assert_eq!(check(u, &[]), Err(Error::NotFound));
    assert_eq!(
        check(u, &[("GET /en/abc", "g-recaptcha")]),
        Err(Error::CaptchaRequired)
    );
    assert!(matches!(
        check(u, &[("GET /en/abc", "status 429 text/html media:0")]),
        Err(Error::RateLimited(_))
    ));
    Ok(())
}

#[test]
fn microsoft_variants() -> Result<()> {
    let u = "http://microsoft.com/de-de/download/confirmation.aspx?id=123";
    let details = "GET /en-us/download/details.aspx q:id=123";
    let out = check(
        u,
        &[(
            details,
            r#"<script>window.__DLCDetails__={"dlcDetailsView":{"downloadTitle":"Tools","downloadFile":[{"name":"one.zip","size":"10","url":"https://download.microsoft.com/download/one"}]}}</script>"#,
        )],
    )?;
    assert_eq!(out.package.as_deref(), Some("Tools"));
    assert_eq!(out.items[0].size, Some(10));
    let old = check(
        u,
        &[
            (details, "legacy"),
            (
                "GET /en-us/download/confirmation.aspx",
                r#"<div class="chooseFile jsOff"><tr><span class="file-name-view1">old.exe</span><a href="https://download.microsoft.com/download/old"></a></tr></div>"#,
            ),
        ],
    )?;
    assert_eq!(old.items[0].name.as_deref(), Some("old.exe"));
    let link = check(
        "http://go.microsoft.com/fwlink/?LinkID=88",
        &[(
            "GET /fwlink/",
            "status 302 text/html redirect:https://example.org/result",
        )],
    )?;
    assert_eq!(link.items[0].url.host_str(), Some("example.org"));
    Ok(())
}

#[test]
fn indexes() -> Result<()> {
    let ipfs = check(
        "https://ipfs.video/ipfs/bafy?filename=x%20y",
        &[(
            "GET /ipfs/bafy/",
            r#"<title>Index of /ipfs/bafy</title><b>bafy</b><a href="/ipfs/bafz?filename=z"></a><a href="/ipfs/bafw?filename=x%20y"></a>"#,
        )],
    )?;
    assert_eq!(ipfs.items.len(), 1);
    assert_eq!(ipfs.items[0].url.as_str(), "https://ipfs.io/ipfs/bafw/");
    let nzb = check(
        "https://nzbindex.com/search/?q=one",
        &[(
            "GET /search/json q:q=one",
            r#"{"results":[{"complete":false},{"name":"[A] one yEnc","id":3}]}"#,
        )],
    )?;
    assert_eq!(nzb.items[0].url.path(), "/download/3/A-one.nzb");
    let direct = check("https://nzbindex.com/collection/5/s.nzb", &[])?;
    assert_eq!(direct.items[0].url.path(), "/download/5/s.nzb");
    Ok(())
}

#[test]
fn folder_apis() -> Result<()> {
    let block = check(
        "https://blockfilestore.com/folder/a-b",
        &[(
            "GET /api/folder/get-public-folder q:originalFolderId=a-b",
            r#"{"result":{"detail":{"name":"Root"},"items":[{"id":"aa","isFolder":true},{"id":"cc","name":"f","size":15}]}}"#,
        )],
    )?;
    assert_eq!(block.items[0].url.path(), "/folder/aa");
    assert_eq!(block.items[1].subdir.as_deref(), Some("Root"));
    let down = check(
        "https://download.ru/folders/1234abcd",
        &[(
            "GET /folders/1234abcd.json",
            r#"{"object":{"name":"D"},"contents":[{"id":"f","name":"hi","size":22}]}"#,
        )],
    )?;
    assert_eq!(down.items[0].size, Some(22));
    let dato = check(
        "https://datoid.sk/slozka/a/slug",
        &[(
            "GET /v1/getfilesoffolder",
            r#"{"file_urls":["https://datoid.cz/test"]}"#,
        )],
    )?;
    assert_eq!(dato.package.as_deref(), Some("slug"));
    Ok(())
}

#[test]
fn protected_pagination() -> Result<()> {
    let u = "https://uxlo.com/folder/abc/folder/q";
    let steps = [
        (
            "GET /api/v1/file-folders/abc/folder/q q:page=2 q:password=p",
            r#"{"pagination":{"pages":2},"subfolders":[{"folder_share_key":"abc","key":"def"}]}"#,
        ),
        (
            "GET /api/v1/file-folders/abc/folder/q q:password=p",
            r#"{"pagination":{"pages":2},"data":{"name":"Child","breadcrumbs":[{"name":"Parent"}]},"files":[{"folder_share_key":"abc","key":"f","name":"f"}]}"#,
        ),
    ];
    let mut opts = Options {
        password: Some("p".to_owned()),
        ..Options::default()
    };
    let out = replay(u, &steps, &opts)?;
    assert_eq!(out.items.len(), 2);
    assert_eq!(out.items[1].subdir.as_deref(), Some("Parent/Child"));
    assert_eq!(out.items[1].password.as_deref(), Some("p"));
    opts.max_pages = 1;
    assert_eq!(replay(u, &steps, &opts)?.items.len(), 1);
    opts.max_pages = 3;
    opts.max_items = 1;
    assert_eq!(replay(u, &steps, &opts)?.items.len(), 1);
    assert_eq!(
        check(
            "https://ctdisk.com/dir/1-2",
            &[("GET /getdir.php", r#"{"code":423}"#)]
        ),
        Err(Error::PasswordRequired)
    );
    let ct = replay(
        "https://ctdisk.com/dir/1-2",
        &[
            (
                "GET /getdir.php q:d=1-2 q:passcode=p",
                r#"{"code":200,"file":{"folder_name":"D","url":"/list"}}"#,
            ),
            (
                "GET /list q:iDisplayStart=0",
                r#"{"aaData":[["value=\"f6\"","<a>file</a>","3 KB"]],"iTotalRecords":1}"#,
            ),
        ],
        &opts,
    )?;
    assert_eq!(ct.items[0].url.path(), "/fs/1-6");
    Ok(())
}

#[test]
fn guest_and_amazon() -> Result<()> {
    let guest = check(
        "https://cloud.1und1.de/ngcloud/external?loginName=l&guestToken=t",
        &[
            ("GET /ngcloud/external", r#"{"version":"1"}"#),
            ("GET /restfs/guest/l/share/external/shareinfo", "{}"),
            (
                "GET /ngcloud/restfs/guest/l/share/t/resourceAlias/ROOT",
                r#"{"ui:fs":{"name":"Root","children":[{"ui:fs":{"resourceType":"container","resourceURI":"../resource/3"}}]}}"#,
            ),
            (
                "GET /ngcloud/restfs/guest/l/share/t/resource/3",
                r#"{"ui:fs":{"name":"Sub","children":[{"ui:fs":{"resourceType":"file","name":"f"},"ui:link":{"downloadURI":"https://example.org/f"}}]}}"#,
            ),
        ],
    )?;
    assert_eq!(guest.items[0].subdir.as_deref(), Some("Root"));
    let amazon = check(
        "https://amazon.de/clouddrive/share/abc",
        &[
            (
                "GET /drive/v1/shares/abc",
                r#"{"nodeInfo":{"kind":"FOLDER","id":"2"}}"#,
            ),
            (
                "GET /drive/v1/nodes/2/children q:offset=0",
                r#"{"data":[{"name":"sub","kind":"FOLDER","id":"x"},{"kind":"FILE","name":"a","tempLink":"https://example.org/a","contentProperties":{"size":55}}]}"#,
            ),
        ],
    )?;
    assert!(amazon.items[0].url.as_str().contains("subfolderpath="));
    assert_eq!(amazon.items[1].size, Some(55));
    Ok(())
}

#[test]
fn html_folders() -> Result<()> {
    let adrive = check(
        "http://adrive.com/public/abc",
        &[
            (
                "GET /public/abc",
                r#"<iframe src="https://www3.adrive.com/public/view/abc.html">"#,
            ),
            (
                "GET /public/view/abc.html",
                r#"<table><tr><td class="name"><a href="https://download.adrive.com/f">X &amp; Y</a></td><td class="size">1 KB</td></tr></table>"#,
            ),
        ],
    )?;
    assert_eq!(adrive.items[0].name.as_deref(), Some("X & Y"));
    let big = check(
        "https://bigfile.cc/en/abc",
        &[(
            "GET /en/abc",
            r#"<tr><td class="urlfile">a</td><td style="font-size:70%;">3 KB</td><a data-link="https://example.org/d/2"></a></tr>"#,
        )],
    )?;
    assert_eq!(big.items[0].size, Some(3000));
    let hu = check(
        "https://data.hu/dir/abc",
        &[
            ("GET /dir/abc q:page=2", "https://data.hu/get/3/f"),
            (
                "GET /dir/abc",
                r#"<a href="https://data.hu/dir/sub"></a><a class="next_page_link" href="?page=2">"#,
            ),
        ],
    )?;
    assert_eq!(hu.items.len(), 2);
    let df = check(
        "https://dfiles.eu/folders/abc",
        &[
            (
                "GET /de/folders/abc q:format=text",
                "https://dfiles.eu/files/f",
            ),
            ("GET /de/folders/abc", "Dateien festlegen: <b>Docs</b>"),
        ],
    )?;
    assert_eq!(df.package.as_deref(), Some("Docs"));
    Ok(())
}

#[test]
fn embedded_media() -> Result<()> {
    let songs = check(
        "https://baseshare.com/mixtapes/embed/id/12",
        &[
            ("GET /mixtapes/embed/id/12", "artist/mixtapes/name/12/"),
            (
                "GET /artist/mixtapes/name/12/",
                "<h1>A</h1><h2>B</h2>updateSong('https://baseshare.com/uploads/a.mp3','/uploads/waves/a.png','A','Title',1);",
            ),
        ],
    )?;
    assert_eq!(songs.items[0].url.path(), "/artist/songs/a-title/1/");
    let cloud = check(
        "https://cloudup.com/c1234567890",
        &[
            (
                "GET /c1234567890",
                r#"JSON.parse(decodeURIComponent('{"title":"Video Stream - Test","items":["f1"]}'))"#,
            ),
            (
                "GET /f1",
                r#"JSON.parse(decodeURIComponent('{"oembed_html":"<iframe src=\"https://example.org/movie\">"}'))"#,
            ),
        ],
    )?;
    assert_eq!(cloud.items[0].url.path(), "/movie");
    Ok(())
}

#[test]
fn polish_folders() -> Result<()> {
    let free = check(
        "https://m.freedisc.pl/user,d-2",
        &[
            (
                "GET /directory/directory_data/get_tree/user",
                r#"{"response":{"data":{"1":{"1":{"id":1,"parent_id":1,"name":"Root"},"2":{"id":2,"parent_id":1,"name":"Sub"}}}}}"#,
            ),
            (
                "GET /directory/directory_data/get/user/2",
                r#"{"response":{"data":{"data":{"4":{"type":"f","id":4,"name":"Test","name_url":"Test-mp3"}}}}}"#,
            ),
        ],
    )?;
    assert_eq!(free.items[0].subdir.as_deref(), Some("Root/Sub"));
    assert_eq!(free.items[0].name.as_deref(), Some("Test.mp3"));
    let folder = check(
        "https://chomikuj.pl/user/dir",
        &[
            (
                "GET /user/dir",
                r#"<input name="FolderId" value="4"><input name="ChomikName" value="user"><input name="__RequestVerificationToken" value="tok">"#,
            ),
            (
                "POST /action/Files/FilesList q:pageNr=1 q:folderId=4",
                r#"<li class="fileItemContainer" rel="4"><a href="/user/dir/a" data-title="a"></a></li>"#,
            ),
        ],
    )?;
    assert_eq!(folder.items[0].name.as_deref(), Some("a"));
    Ok(())
}

#[test]
fn baidu_shares() -> Result<()> {
    let out = check(
        "https://yun.baidu.com/s/abc",
        &[
            ("GET /", ""),
            (
                "GET /s/abc",
                r#"setData({"file_list":[{"isdir":1,"server_filename":"dir","path":"/dir"}]});"#,
            ),
        ],
    )?;
    assert_eq!(out.items[0].url.fragment(), Some("list/path=%2Fdir"));
    let opts = Options {
        password: Some("pin".to_owned()),
        ..Options::default()
    };
    let out = replay(
        "https://pan.baidu.com/share/init?surl=z",
        &[
            ("GET /share/init", ""),
            (
                "POST /share/verify q:pwd=pin",
                "status 200 application/json verify set-cookie:BDCLND=abc",
            ),
            (
                "GET /s/1z c:BDCLND=abc",
                r#"locals.mset({"file_list":{"list":[{"server_filename":"a","path":"/sharelink9-1/dir/a","fs_id":123,"size":42}]}});"#,
            ),
        ],
        &opts,
    )?;
    assert_eq!(out.items[0].subdir.as_deref(), Some("dir"));
    Ok(())
}

#[test]
fn access_and_aliases() -> Result<()> {
    assert_eq!(
        check(
            "https://download.ru/folders/12345678",
            &[("GET /folders/12345678.json", "status 403 text/html media:0")]
        ),
        Err(Error::AccountRequired)
    );
    assert_eq!(
        check(
            "https://blockfilestore.com/folder/abc",
            &[(
                "GET /api/folder/get-public-folder",
                r#"{"result":{"items":[]}}"#
            )]
        ),
        Err(Error::NotFound)
    );
    assert_eq!(
        check(
            "https://copycase.com/folder/x",
            &[("GET /api/v1/file-folders/x", "status 403 text/html media:0")]
        ),
        Err(Error::PasswordRequired)
    );
    let out = check(
        "https://pornoid.sk/slozka/q/name",
        &[(
            "GET /v1/getfilesoffolder",
            r#"{"file_urls":["https://pornoid.sk/test"]}"#,
        )],
    )?;
    assert_eq!(out.items[0].url.host_str(), Some("pornoid.sk"));
    let opts = Options {
        password: Some("p&1".to_owned()),
        ..Options::default()
    };
    let out = replay(
        "https://www.chomikuj.pl//user/dir",
        &[
            (
                "GET /user/dir c:ok=1",
                r#"<div id="foldersList"><a href="/user/dir/sub" rel="3" title="sub"></a></div>"#,
            ),
            (
                "GET /user/dir",
                r#"<form id="LoginToFolder" action="/auth"><input name="token" value="xyz"></form>"#,
            ),
            (
                "POST /auth q:token=xyz q:Password=p&1 q:Remember=False",
                "status 200 application/json accepted set-cookie:ok=1",
            ),
        ],
        &opts,
    )?;
    assert_eq!(out.items[0].url.path(), "/user/dir/sub");
    Ok(())
}

#[test]
fn baidu_directory_and_feed() -> Result<()> {
    let out = check(
        "https://pan.baidu.com/e/abc#list/path=%2FSub",
        &[
            ("GET /", ""),
            (
                "GET /e/abc",
                r#"window.yunData = {"saasShareInfo":{"uk":"2","shareid":"3","file_list":{"list":[]}}};"#,
            ),
            (
                "GET /share/list q:dir=/Sub q:uk=2 q:shareid=3 q:page=1",
                r#"{"list":[{"server_filename":".zip","fs_id":"f","path":"/Sub/.zip","size":31}]}"#,
            ),
        ],
    )?;
    assert_eq!(out.items[0].name.as_deref(), Some("abc_3.zip"));
    assert_eq!(out.package.as_deref(), Some("Sub"));
    let feed = check(
        "https://pan.baidu.com/share/home?uk=5",
        &[
            ("GET /", ""),
            ("GET /share/home", ""),
            (
                "GET /pcloud/feed/getsharelist q:query_uk=5 q:start=0",
                r#"{"records":[{"shorturl":"a","shareid":1,"filelist":[{"server_filename":"f","fs_id":9,"dlink":"https://example.org/f"}]}]}"#,
            ),
        ],
    )?;
    assert_eq!(feed.items[0].url.host_str(), Some("example.org"));
    Ok(())
}
