use super::*;
use std::{
    collections::HashSet,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    process::Command,
};

const CASES: &[(&str, &str, &str, &str)] = &[
    (
        "https://video.mediaset.it/video/show1.html",
        "video.mediaset.it",
        "https://video.mediaset.it/video/show1.html",
        "2020-03-02_video_mediaset_it_Show.mp4",
    ),
    (
        "https://my.hidrive.com/lnk/X2",
        "hidrive.com",
        "hidrive.com://X2",
        "A B.zip",
    ),
    (
        "http://www.fileshare.ro/e3",
        "fileshare.ro",
        "fileshare.ro://e3",
        "Notes.txt",
    ),
    (
        "https://fileim.com/file/a4.html",
        "fileim.com",
        "fileim.com://a4",
        "Image.jpg",
    ),
    (
        "https://filehost.ro/5",
        "filehost.ro",
        "filehost.ro://5",
        "Data.zip",
    ),
    (
        "https://solidfiles.com/e/Ab6",
        "solidfiles.com",
        "solidfiles.com://Ab6",
        "A_B.zip",
    ),
    (
        "https://download.gg/iframe-7_1234567890abcdef",
        "download.gg",
        "download.gg://7_1234567890abcdef",
        "Form.zip",
    ),
    (
        "https://dlive.tv/p/dlive-user+Z8",
        "dlive.tv",
        "dlive.tv://user+Z8",
        "user_2020-01-01_Show.mp4",
    ),
    (
        "https://commons.wikimedia.org/wiki/File:Bird.jpg",
        "commons.wikimedia.org",
        "https://commons.wikimedia.org/wiki/File:Bird.jpg",
        "Bird.jpg",
    ),
    (
        "https://docdro.id/A-10/test",
        "docdroid.net",
        "A-10",
        "Document.pdf",
    ),
    (
        "https://zaycev.net/pages/1/11.shtml",
        "zaycev.net",
        "zaycev.net://11",
        "Track.mp3",
    ),
    (
        "https://iycdn.com/down-12.html",
        "iycdn.com",
        "iycdn.com://12",
        "Files.zip",
    ),
    (
        "https://fast.wistia.net/embed/iframe/a13",
        "wistia.com",
        "wistia.com://a13",
        "A_B.mp4",
    ),
    (
        "https://facecast.net/w/A14",
        "facecast.net",
        "facecast.net://A14",
        "2020-01-01_Event.mp4",
    ),
    (
        "https://download.hyperfileshare.com/download.php?code=a15",
        "hyperfileshare.com",
        "hyperfilesharecom://a15",
        "Archive.zip",
    ),
    (
        "https://anime-ultime.net/ddl/16/orig/name",
        "anime-ultime.net",
        "alimeultimenet://file/16",
        "Series.mkv",
    ),
];
fn url(i: usize) -> Url {
    Url::parse(CASES[i].0).unwrap()
}
#[test]
fn links() {
    assert_eq!(ALL_DOMAINS.iter().collect::<HashSet<_>>().len(), 20);
    for (i, &(raw, site, id, _)) in CASES.iter().enumerate() {
        let expected = match i {
            5 => "https://www.solidfiles.com/v/Ab6",
            6 => "https://download.gg/file-7_1234567890abcdef",
            11 => "https://www.iycdn.com/file-12.html",
            15 => "https://www.anime-ultime.net/info-0-1/16",
            _ => raw,
        };
        assert!(is_file(raw), "{raw}");
        assert_eq!(canonical(raw).unwrap(), expected);
        assert_eq!(link_id(raw).unwrap(), id);
        assert_eq!(link_id(expected).unwrap(), id);
        assert_eq!(site_host(raw), Some(site));
        assert!(!is_file(&raw.replace("://", "://user@")));
    }
    for raw in [
        "https://fast.wistia.com/embed/medias/A.jsonp",
        "https://ksmedia-gmbh.wistia.com/medias/B",
        "https://commons.m.wikimedia.org/wiki/File:A",
        "https://es.wikipedia.org/wiki/Page/media/File:A",
        "https://www.hidrive.strato.com/wgetABC",
        "https://video.mediaset.it/player/playerIFrame.shtml?id=42",
        "https://hyperfileshare.com/d/ab",
        "https://docdroid.net/abc",
    ] {
        assert!(is_file(raw), "{raw}");
    }
    assert_eq!(
        link_id("https://my.hidrive.com/share/a#file_id=b.1").unwrap(),
        "hidrive.com://ab.1"
    );
    for raw in [
        "https://fileshare.ro/e1",
        "https://evilfileim.com/file/a.html",
        "https://my.hidrive.com/share/a",
        "https://download.gg/file-1_abc",
        "https://fast.wistia.com:90/embed/medias/a",
        "https://x.facecast.net/v/A",
        "https://filehost.ro/1/a",
    ] {
        assert_eq!(canonical(raw), Err(Error::InvalidUrl));
    }
}
type Step = (&'static str, &'static str);
const LANDINGS: &[Step] = &[
    (
        "GET /html/metainfo.sjson?id=1",
        r#"{"title":"Show","production-date":"02/03/2020"}"#,
    ),
    (
        "POST /api/sharelink/info",
        r#"{"name":"A%20B.zip","size":4,"download_code":"go"}"#,
    ),
    (
        "GET /e3",
        r#"<title>FileShare Download Notes.txt</title><br>4 B, 2 download-uri<a href="/download/file">"#,
    ),
    (
        "GET /file/a4.html",
        r#"<span id="FileName" title="Image.jpg"><form><input name="download_mip" value="1"><input name="download_args" value="key"><input name="download_fonlycode" value="f"><input name="download_filesize" value="4"></form>download.fid=4;"#,
    ),
    (
        "GET /5",
        r#"<title>Download Data.zip</title><br>4 B, 3 download-uri<a href="https://s.filehost.ro/download/file">"#,
    ),
    (
        "GET /v/Ab6",
        r#"<h1 class="node-name">A B.zip</h1>{"size":4}<a class="direct-download regular-download" href="https://s1.solidfilesusercontent.com/data">"#,
    ),
    (
        "GET /file-7_1234567890abcdef",
        r#"<div class="name">Form.zip</div><div class="file-size">4 B</div><form method="POST" action="download/data"><input type="hidden" name="key" value="abc"></form>"#,
    ),
    (
        "POST / ",
        r#"{"data":{"pastBroadcastV2":{"title":"Show","creator":{"username":"user"},"createdAt":"1577880000000","playbackUrl":"https://dlive.tv/master.m3u8"}}}"#,
    ),
    (
        "GET /w/api.php?action=query&format=json&prop=imageinfo&titles=File%3ABird.jpg",
        r#"{"query":{"pages":{"1":{"imageinfo":[{"size":4,"url":"https://upload.wikimedia.org/data"}]}}}}"#,
    ),
    (
        "GET /api/document/A-10",
        r#"{"data":{"filename":"Document.pdf","allow_download":true,"links":[{"rel":"download","uri":"https://www.docdroid.net/data"}]}}"#,
    ),
    (
        "GET /pages/1/11.shtml",
        r#"<img alt="Track" placeholder="/track.svg"><meta content="4 B" itemProp="contentSize">"#,
    ),
    (
        "GET /file-12.html",
        r#"[url=https://www.iycdn.com/file-12.html]Files.zip[/url]>文件大小:4 B<a href="/down-12.html">"#,
    ),
    (
        "GET /embed/medias/a13.jsonp",
        r#"window.media={"media":{"name":"A/B","assets":[{"type":"hls","size":99,"url":"https://fast.wistia.net/x.m3u8"},{"type":"original","size":4,"url":"https://embed.wistia.com/a.bin"}]}};"#,
    ),
    (
        "GET /ajaj/get_servers?_t=",
        r#"[{"src":"api.facecast.net"}]"#,
    ),
    (
        "GET /download.php?code=a15 ",
        r#"<title>Download Archive.zip</title>File size:<strong>4 B</strong><a href="download.php?code=a15&sid=ab&s=1">"#,
    ),
    (
        "GET /info-0-1/16",
        r"<h1>Series</h1>Taille : 4 B<br />Conteneur : mkv",
    ),
];
const MEDIA: &[&str] = &[
    "GET /show.mp4",
    "GET /api/sharelink/download?id=X2&download_code=go",
    "GET /download/file",
    "GET /download/path/key/Image_jpg",
    "GET /download/file",
    "GET /data",
    "POST /download/data",
    "",
    "GET /data",
    "GET /data",
    "GET /track.mp3",
    "GET /dl2.php?id=12",
    "GET /a.bin",
    "",
    "GET /download.php?code=a15&sid=ab&s=2",
    "GET /video.mkv",
];
const ERRORS: &[(usize, &str, Error)] = &[
    (1, "403", Error::NotFound),
    (2, "> Acest fisier nu exista", Error::NotFound),
    (3, "Another Download Is Progressing", delay(300)),
    (
        4,
        ">Pentru a putea downloada va rugam sa va autentificati",
        Error::AccountRequired,
    ),
    (5, "g-recaptcha", Error::CaptchaRequired),
    (6, "429", delay(300)),
    (7, r#"{"errors":[{}]}"#, Error::NotFound),
    (
        8,
        r#"{"query":{"pages":{"-1":{"missing":""}}}}"#,
        Error::NotFound,
    ),
    (9, r#"{"data":{"allow_download":false}}"#, Error::Restricted),
    (10, ">Данная композиция заблокирована", Error::NotFound),
    (11, "imagecode.php", Error::CaptchaRequired),
    (
        12,
        r#"{"media":{"assets":[{"type":"hls","size":8}]}}"#,
        Error::Unsupported,
    ),
    (14, ">Servers Maintenance<", delay(10800)),
    (15, ">0 vostfr streaming<", Error::NotFound),
];
fn serve(listener: &TcpListener, (prefix, body): Step) {
    let (mut stream, _) = listener.accept().unwrap();
    let mut reader = BufReader::new(&stream);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    assert!(line.starts_with(prefix), "{line:?} expected {prefix}");
    let mut headers = String::new();
    while !headers.ends_with("\r\n\r\n") {
        assert_ne!(reader.read_line(&mut headers).unwrap(), 0);
    }
    let lower = headers.to_ascii_lowercase();
    let len = lower
        .lines()
        .find_map(|l| l.strip_prefix("content-length: "))
        .and_then(|s| s.parse().ok())
        .unwrap_or_default();
    let mut data = vec![0; len];
    reader.read_exact(&mut data).unwrap();
    match prefix {
        "POST /download/data" => assert_eq!(data, b"key=abc"),
        "POST /api/sharelink/info" => assert!(data.starts_with(b"id=X2&fields=name")),
        "POST / " => assert!(String::from_utf8(data).unwrap().contains("user+Z8")),
        "POST /ddl/authorized_download.php" => assert_eq!(data, b"idfile=16&type=orig"),
        "POST /ajax.php" => assert_eq!(data, b"action=load_down_addr2&file_id=12"),
        _ => (),
    }
    let (code, mime, payload) = match body {
        "folder" => (
            "206 Partial Content\r\nContent-Range: bytes 0-0/4\r\nContent-Disposition: attachment; filename=\"safe:name.txt\"",
            "application/octet-stream",
            "f",
        ),
        "probe" => {
            assert!(lower.contains("range: bytes=0-0"));
            (
                "206 Partial Content\r\nContent-Range: bytes 0-0/400",
                "application/octet-stream",
                "f",
            )
        }
        "media" => ("200 OK", "application/octet-stream", "file"),
        "403" => ("403 Forbidden", "text/html", "denied"),
        "404" => ("404 Not Found", "text/html", "missing"),
        "429" => ("429 Too Many Requests", "text/html", "wait"),
        "redirect" => (
            "302 Found\r\nLocation: https://other.invalid/data",
            "text/html",
            "redirect",
        ),
        _ => ("200 OK", "text/html", body),
    };
    write!(stream,"HTTP/1.1 {code}\r\nContent-Type: {mime}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{payload}",payload.len()).unwrap();
}
fn server(listener: &TcpListener) {
    let send = |step| serve(listener, step);
    for (i, &step) in LANDINGS.iter().enumerate() {
        send((step.0, "404"));
        for download in [false, true] {
            send(step);
            match i {
                0 => {
                    send((
                        "GET /player/js/mediaset/Configuration.js",
                        "var CDN_SELECTOR_URL = 'mediaset.net';",
                    ));
                    send((
                        "GET /GetCdn.aspx?format=json&streamid=1",
                        r#"{"videoList":["https://video.mediaset.it/low.mp4","https://video.mediaset.it/show.mp4"]}"#,
                    ));
                    send((MEDIA[i], "probe"));
                }
                3 if download => {
                    send((
                        "GET /ajax/download/getdownservers.ashx?type=0",
                        r#"[{"domain":"s.fileim.com"}]"#,
                    ));
                    send(("GET /ajax/download/setperdown.ashx?mip=1&args=key", "path"));
                }
                10 if download => {
                    send((
                        "POST /api/external/track/filezmeta/",
                        r#"{"tracks":[{"download":"song"}]}"#,
                    ));
                    send((
                        "GET /api/external/track/download/song",
                        "https://cdn.zaycev.net/track.mp3",
                    ));
                }
                11 if download => {
                    send(("GET /down-12.html", "url: 'ajax.php'"));
                    send((
                        "POST /ajax.php",
                        r#"<a href="/dl.php?id=12"><a href="/dl2.php?id=12">"#,
                    ));
                    send(("GET /dl.php?id=12", "404"));
                }
                13 => send((
                    "GET /eventdata?code=A14&ref=&_=",
                    r#"{"date_plan_start_ts":1577880000,"name":"Event"}"#,
                )),
                14 if download => send((
                    "GET /download.php?code=a15&sid=ab&s=1",
                    r#"href="download.php?code=a15&sid=ab&s=2""#,
                )),
                15 if download => {
                    send(("POST /ddl/authorized_download.php", r#"{"wait":0}"#));
                    send((
                        "POST /ddl/authorized_download.php",
                        r#"{"link":"/video.mkv"}"#,
                    ));
                }
                _ => (),
            }
        }
        if !MEDIA[i].is_empty() {
            send((MEDIA[i], "media"));
        }
    }
    for &(i, body, _) in ERRORS {
        send((LANDINGS[i].0, body));
    }
    alternate_routes(listener);
    send(LANDINGS[5]);
    send((MEDIA[5], "redirect"));
    send((MEDIA[5], "<html>login</html>"));
}
const FOLDER_FILE: &str = "GET /api/file?attachment=true&pid=b.1&access_token=token";
fn alternate_routes(listener: &TcpListener) {
    for _ in 0..2 {
        serve(
            listener,
            (
                "GET /api/share/info?id=a",
                r#"{"has_password":false,"readable":true}"#,
            ),
        );
        serve(
            listener,
            ("POST /api/share/token", r#"{"access_token":"token"}"#),
        );
        serve(listener, (FOLDER_FILE, "folder"));
    }
    serve(listener, (FOLDER_FILE, "media"));
    serve(
        listener,
        (
            LANDINGS[7].0,
            r#"{"data":{"pastBroadcastV2":{"playbackUrl":"https://dlive.tv/show.mp4"}}}"#,
        ),
    );
    serve(listener, ("GET /show.mp4", "media"));
    serve(listener, LANDINGS[13]);
    serve(
        listener,
        (
            "GET /eventdata?code=A14",
            r#"{"date_plan_start_ts":4102444800}"#,
        ),
    );
}
fn alternatives(cancel: &CancelToken, client: &Client) {
    let folder = Url::parse("https://my.hidrive.com/share/a#file_id=b.1").unwrap();
    let info = check(&folder, cancel).unwrap();
    assert_eq!(info.name, "safe_name.txt");
    assert_eq!(info.size, Some(4));
    for u in [folder, url(7)] {
        let file = File::resolve(&u, cancel).unwrap();
        let mut bytes = Vec::new();
        file.get(client, &HeaderMap::new())
            .unwrap()
            .into_body()
            .read_to_end(&mut bytes)
            .unwrap();
        assert_eq!(bytes, b"file");
    }
    assert!(matches!(
        File::resolve(&url(13), cancel),
        Err(Error::RateLimited(Some(_)))
    ));
}
fn downloads() {
    let cancel = CancelToken::default();
    let client = Client::new().unwrap();
    for (i, &(_, site, id, name)) in CASES.iter().enumerate() {
        let u = url(i);
        assert_eq!(File::check(&u, &cancel), Err(Error::NotFound), "{site}");
        let info = check(&u, &cancel).unwrap();
        assert_eq!(info.name, name, "{site}");
        assert_eq!(info.site, site);
        assert_eq!(info.id, id);
        let result = File::resolve(&u, &cancel);
        if matches!(i, 7 | 13) {
            assert_eq!(result.err(), Some(Error::Unsupported));
            continue;
        }
        let file = result.unwrap();
        assert_eq!(file.name(), name);
        assert_eq!(file.id(), id);
        assert_eq!(file.size(), info.size);
        if i != 9 {
            assert_eq!(info.size, Some(if i == 0 { 400 } else { 4 }), "{site}");
        }
        assert_eq!(file.max_chunks(999), info.max_chunks);
        assert_eq!(file.resumable(), info.resumable);
        let mut bytes = Vec::new();
        file.get(&client, &HeaderMap::new())
            .unwrap()
            .into_body()
            .read_to_end(&mut bytes)
            .unwrap();
        assert_eq!(bytes, b"file");
    }
    for &(i, _, error) in ERRORS {
        assert_eq!(File::open(&url(i), &cancel).err(), Some(error), "case {i}");
    }
    alternatives(&cancel, &client);
    let file = File::open(&url(5), &cancel).unwrap();
    for e in [Error::InvalidUrl, Error::Protocol, Error::Cancelled] {
        if e == Error::Cancelled {
            cancel.cancel();
        }
        let err = file.get(&client, &HeaderMap::new()).err().unwrap();
        assert_eq!(err.get_ref().unwrap().downcast_ref::<Error>(), Some(&e));
    }
}
#[test]
fn loopback() {
    const CHILD: &str = "JD_WAVE7C_TEST_CHILD";
    if std::env::var_os(CHILD).is_some() {
        assert!(std::env::var(LOOPBACK_VAR).unwrap().parse::<u16>().unwrap() > 0);
        downloads();
        return;
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let thread = std::thread::spawn(move || server(&listener));
    let result = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "hosts_wave7_c::tests::loopback", "--nocapture"])
        .env("TZ", "UTC")
        .env(CHILD, "1")
        .env(LOOPBACK_VAR, port.to_string())
        .status()
        .unwrap();
    assert!(result.success());
    thread.join().unwrap();
}
