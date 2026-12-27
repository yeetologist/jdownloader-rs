use super::{
    ALL_DOMAINS, Api, CancelToken, Error, File, HeaderMap, HeaderValue, Response, Url, canonical,
    check_with, header, is_file, link_id, site_host,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::{
    collections::HashSet,
    io::{self, Read},
};

type Test = Result<(), Box<dyn std::error::Error>>;
const DIRECT: &str = "k.youku.com/player/getFlvPath/sid/123/fileid/01AB-2/key/x";
const TAGGED: &str = "hentai.animestigma.com/embed?fn=Clip#hentai.animestigma.com-direct";

fn url(raw: &str) -> Result<Url, url::ParseError> {
    Url::parse(&format!("https://{raw}"))
}

#[test]
fn domains_and_identities() -> Test {
    let mut seen = HashSet::new();
    for &domain in ALL_DOMAINS {
        assert!(seen.insert(domain));
        assert_eq!(domain, domain.to_ascii_lowercase());
        assert!(!crate::providers::is_media_site(domain));
        assert_eq!(
            crate::providers::host_provider(domain),
            Some(crate::collection::ProviderKind::Hosts),
            "{domain}"
        );
    }
    assert_eq!(seen.len(), 33);
    for (input, canonical_path, id) in [
        (
            "waaw.tv/watch_video.php?v=Ab1",
            "hqq.watch/player/embed_player.php?vid=Ab1",
            "hqq.tv://Ab1",
        ),
        (
            "de.videosection.com/embed/77",
            "videosection.com/video/77",
            "videosection.com://77",
        ),
        (
            "trendyporn.com/embed/6",
            "www.trendyporn.com/video/-6.html",
            "trendyporn.com://6",
        ),
        (
            "peeplayer.com/v/A1",
            "peestream.com/e/A1",
            "peestream.com://A1",
        ),
        (
            "vixeo.io/v/123456abcdef",
            "vixeo.io/e/123456abcdef",
            "vixeo.io://123456abcdef",
        ),
        (
            "muchoporno.xxx/ver/a-b/",
            "muchoporno.xxx/videos/a-b/",
            "muchoporno.xxx://a-b",
        ),
        (
            "feimaoyun.com/a/s/b5",
            "www.feemoo.com/a/s/b5",
            "feemoo.com://b5",
        ),
        (
            "servus.com/at/page/ab-1/title",
            "servus.com/at/page/ab-1/title",
            "servustv.com://AB-1",
        ),
        (
            "pm-wissen.com/de/p/title/a2",
            "pm-wissen.com/de/p/title/a2",
            "pm-wissen.com://A2",
        ),
        (DIRECT, DIRECT, "youku.com://01AB-2"),
        (TAGGED, TAGGED, "hentai.animestigma.com://embed"),
    ] {
        let u = Url::parse(&format!("http://{input}"))?;
        let target = url(canonical_path)?;
        assert_eq!(canonical(&u).as_ref(), Some(&target));
        assert_eq!(canonical(&target).as_ref(), Some(&target));
        assert_eq!(link_id(&u).as_deref(), Some(id));
        assert_eq!(link_id(&u), link_id(&target));
        assert_eq!(site_host(&u), id.split("://").next());
    }
    for alias in [
        "upload18.com",
        "upload18.org",
        "playrandom.click",
        "playfree.cyou",
        "playfree.sbs",
    ] {
        assert_eq!(
            canonical(&url(&format!("a.{alias}/play/index/123456abcdef"))?),
            Some(url("upload18.to/play/index/123456abcdef")?)
        );
    }
    Ok(())
}

#[test]
fn reject_unrelated_paths_and_authorities() -> Test {
    for raw in [
        "vixeo.io/e/short",
        "evilvixeo.io/e/0123456789ab",
        "vixeo.io.evil.test/e/0123456789ab",
        "user@porn.com/videos/title-1",
        "tranny.one:444/view/1",
        "en.wickedsick.tv/video/1",
        "manyvids.com/Profile/1",
        "feemoo.com/file-x.html",
        "hentai.animestigma.com/embed",
        "evil.test/a#hentai.animestigma.com-direct",
        "waaw.tv/watch_video.php?v=a&v=b",
        "v.youku.com/v_show/id_1.html",
        "k.youku.com/playlist/m3u8?psid=a",
        "peestream.com/e/ab/c",
        "upload18.to/play/index/0123456789abc",
        "streamcl.click/play/abc",
        "trendyporn.com/video/abc.html",
    ] {
        assert!(!is_file(&url(raw)?), "{raw}");
    }
    Ok(())
}

struct Mock<'a> {
    body: &'a str,
    media: &'a str,
    status: u16,
}

fn response(code: u16, mime: &str, body: &str) -> io::Result<Response> {
    http::Response::builder()
        .status(code)
        .header(header::CONTENT_TYPE, mime)
        .header(header::CONTENT_LENGTH, body.len())
        .header(header::SET_COOKIE, "session=abc; Path=/; Secure")
        .body(Box::new(io::Cursor::new(body.as_bytes().to_vec())) as crate::probe::Body)
        .map_err(io::Error::other)
}

impl Api for Mock<'_> {
    fn get(
        &self,
        url: &Url,
        headers: &HeaderMap,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        if self.status == 302 {
            let mut result = response(302, "text/html", "")?;
            result.headers_mut().insert(
                header::LOCATION,
                HeaderValue::from_str(self.body).map_err(io::Error::other)?,
            );
            return Ok(result);
        }
        if self.status != 200 {
            return response(self.status, "text/html", self.body);
        }
        if url.as_str().strip_prefix("https://") == Some(self.media) {
            if url.host_str() == Some("tranny.one") {
                assert_eq!(cookie, Some(HeaderValue::from_static("session=abc")));
            }
            if let Some(range) = headers.get(header::RANGE) {
                assert_eq!(range, "bytes=0-0");
            }
            return response(200, "video/mp4", "data");
        }
        match url.path() {
            "/vercel/videos/12/private" => response(
                200,
                "application/json",
                r#"{"data":{"filepath":"https://manyvids.com/original","transcodedFilepath":"https://cdn.manyvids.com/clip?sig=ok"}}"#,
            ),
            "/frame" => {
                assert_eq!(headers["sec-fetch-dest"], "iframe");
                response(
                    200,
                    "text/html",
                    r#"<title>Player</title>window.PLAYER_CONFIG = {"m3u8":"https://cdn.upload18.to/hls"};"#,
                )
            }
            "/tv" => {
                assert_eq!(
                    url.query(),
                    Some("videoId=AB&deviceGroup=group_5&locale=at&tenant=stv&playerMode=modal")
                );
                response(200, "application/json", self.body)
            }
            "/videos/embed/3" => response(
                200,
                "text/html",
                r#"name:"720p",url:"https://cdn.porn.com/clip.mp4""#,
            ),
            _ => response(200, "text/html", self.body),
        }
    }
    fn post(
        &self,
        url: &Url,
        headers: &HeaderMap,
        body: String,
        _: Option<HeaderValue>,
    ) -> io::Result<Response> {
        if url.path() == "/stream/play" {
            assert_eq!(headers["x-requested-with"], "XMLHttpRequest");
            assert_eq!(
                headers[header::REFERER],
                "https://streamcl.click/play/xyz.html"
            );
            assert_eq!(body, "slug=xyz");
        } else {
            assert_eq!(url.path(), "/index.php/down/new_detailv2");
            assert_eq!(body, "code=42");
        }
        response(self.status, "application/json", self.body)
    }
}

fn progressive(input: &str, body: &str, media: &str, name: &str) -> Test {
    let mock = Mock {
        body,
        media,
        status: 200,
    };
    let cancel = CancelToken::default();
    let u = url(input)?;
    let info = check_with(&mock, &u, &cancel)?;
    assert_eq!(info.name, name, "{input}");
    assert!(info.available);
    if !matches!(
        site_host(&u),
        Some("manyvids.com" | "hentai.animestigma.com")
    ) {
        assert_eq!(info.size, Some(4));
    }
    let file = File::resolve_with(&mock, &u, &cancel)?;
    assert_eq!(file.name(), name);
    assert_eq!(file.url, url(media)?);
    assert_eq!(Some(file.id()), link_id(&u).as_deref());
    assert!(file.resumable());
    assert_eq!(file.max_chunks(0), 1);
    assert_eq!(
        file.max_chunks(3),
        if matches!(file.host, "porn.com" | "hentai.animestigma.com") {
            1
        } else {
            3
        }
    );
    let mut bytes = Vec::new();
    file.fetch(&mock, &HeaderMap::new())?
        .into_body()
        .read_to_end(&mut bytes)?;
    assert_eq!(bytes, b"data");
    cancel.cancel();
    assert!(file.fetch(&mock, &HeaderMap::new()).is_err());
    Ok(())
}

#[test]
fn progressive_players() -> Test {
    progressive(DIRECT, "", DIRECT, "01AB-2.mp4")?;
    progressive(
        "porn.com/videos/embed/3",
        "<title>Clip - PORN.COM</title>",
        "cdn.porn.com/clip.mp4",
        "Clip.720p.mp4",
    )?;
    progressive(
        "trendyporn.com/video/a-clip-4.html",
        r#"sources: [{"label":360,"src":"https://trendyporn.com/low"},{"label":"720p","src":"https://trendyporn.com/best"},{"label":"1080p","src":"https://trendyporn.com/master.m3u8"}]"#,
        "trendyporn.com/best",
        "a clip.mp4",
    )?;
    progressive(
        "wickedsick.tv/en/video/2",
        r#"<title>A &amp; B - Wicked Sick</title><source src="https://wickedsick.tv/file" type="video/mp4">"#,
        "wickedsick.tv/file",
        "A & B.mp4",
    )?;
    progressive(
        "tranny.one/view/3",
        r#"data-title="Clip" data-videolink="https://tranny.one/file""#,
        "tranny.one/file",
        "Clip.mp4",
    )?;
    progressive(
        TAGGED,
        r#"<source src="https://cdn.animestigma.com/m" type="video/mp4">"#,
        "cdn.animestigma.com/m",
        "Clip.mp4",
    )?;
    progressive(
        "manyvids.com/Video/12/name",
        r#"{"statusCode":200,"data":{"title":"Title","model":{"displayName":"Model"},"price":{"free":true}}}"#,
        "cdn.manyvids.com/clip?sig=ok",
        "Model_Title.mp4",
    )?;
    progressive(
        "servustv.com/shows/videos/ab",
        r#"{"title":"Show","label":"TV","chapter":"episode 4","videoUrl":"https://cdn.redbull.com/movie.mp4"}"#,
        "cdn.redbull.com/movie.mp4",
        "TV_Show_4.mp4",
    )?;
    progressive(
        "videosection.com/embed/4",
        r#"<meta itemprop="name" content="Clip"><link itemprop="contentUrl" href="https://videosection.com/file.mp4">"#,
        "videosection.com/file.mp4",
        "Clip.mp4",
    )?;
    Ok(())
}

#[test]
fn localized_serve_players() -> Test {
    for (domain, path) in [
        ("drpornofilme.com", "filme"),
        ("filmikiporno.tv", "filmy"),
        ("heureporno.com", "videos"),
        ("muchoporno.xxx", "ver"),
        ("pornodoido.com", "video"),
        ("serviporno.com", "video"),
        ("koloporno.com", "filmy"),
    ] {
        let media = format!("cdn.{domain}/file.mp4?key=abc&sig=xyz");
        progressive(
            &format!("{domain}/{path}/my-clip/"),
            &format!(
                "<meta content='Clip' property='og:title'/>url: 'https://cdn.{domain}/file.mp4?key=abc&amp;sig=xyz'"
            ),
            &media,
            "Clip.mp4",
        )?;
    }
    Ok(())
}

fn config(hex: &str, mp4: bool) -> String {
    let data = serde_json::json!({"title":"Player","size":4,"isMp4":mp4,"source":hex});
    format!(
        r#"<div id="streamsonic-player-root" data-config="{}">"#,
        STANDARD.encode(data.to_string())
    )
}

#[test]
fn vixeo_config() -> Test {
    let hex = "https://cdn.vixeo.io/movie"
        .bytes()
        .rev()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join("|");
    progressive(
        "vixeo.io/v/aBcd12345678",
        &config(&hex, true),
        "cdn.vixeo.io/movie",
        "Player.mp4",
    )?;
    for (src, err) in [("abc", Error::Invalid), ("zz", Error::Invalid)] {
        failure("vixeo.io/e/aBcd12345678", &config(src, true), 200, err)?;
    }
    Ok(())
}

fn failure(input: &str, body: &str, status: u16, error: Error) -> Test {
    let mock = Mock {
        body,
        status,
        media: "",
    };
    let u = url(input)?;
    assert_eq!(
        File::resolve_with(&mock, &u, &CancelToken::default()).err(),
        Some(error),
        "{input}"
    );
    Ok(())
}

#[test]
fn restricted_metadata() -> Test {
    for (input, body, name, error) in [
        (
            "waaw.tv/watch_video.php?v=Ab1",
            "<title>Player</title>;eval(function(w,i,s,e",
            "Player.mp4",
            Error::Captcha,
        ),
        (
            "upload18.org/play/index/1234567890ab",
            r#"<iframe id="u18f" src="https://playfree.sbs/frame">"#,
            "Player.mp4",
            Error::Unsupported,
        ),
        (
            "peeplayer.com/e/Ab",
            r#"var MSG_ID = 1; var INFO_TITLE = "A\u0020B"; var STOK="test";"#,
            "A B.mp4",
            Error::Unsupported,
        ),
        (
            "servus.com/v/ab",
            r#"{"title":"News","videoUrl":"https://redbull.tv/master.m3u8"}"#,
            "ServusTV_News.mp4",
            Error::Unsupported,
        ),
        (
            "streamcl.click/play/xyz.html",
            r#"{"name":"Clip","data":"synthetic"}"#,
            "Clip.mp4",
            Error::Unsupported,
        ),
        (
            "feimaoyun.com/file-42.html",
            r#"{"status":1,"data":{"file_name":"archive.zip","file_origin_size":"123"}}"#,
            "archive.zip",
            Error::Private,
        ),
        (
            "videosection.com/video/123",
            r#"<link itemprop="contentUrl" href="https://videosection.com/file.m3u8">"#,
            "123.mp4",
            Error::Unsupported,
        ),
        (
            "vixeo.io/e/aBcd12345678",
            &config("", false),
            "Player.mp4",
            Error::Unsupported,
        ),
    ] {
        let mock = Mock {
            body,
            media: "",
            status: 200,
        };
        let info = check_with(&mock, &url(input)?, &CancelToken::default())?;
        assert_eq!(info.name, name);
        if name == "archive.zip" {
            assert_eq!(info.size, Some(123));
        }
        failure(input, body, 200, error)?;
        failure(input, "", 404, Error::Missing)?;
    }
    failure(
        "pl.youku.com/playlist/m3u8?psid=1234567890abcdef1234567890abcdef&t=1",
        "",
        200,
        Error::Unsupported,
    )?;
    Ok(())
}

#[test]
fn rejected_players_and_media() -> Test {
    for (body, status, error) in [
        ("g-recaptcha", 403, Error::Captcha),
        ("video is private", 200, Error::Private),
        ("", 429, Error::Unavailable(300)),
        ("", 404, Error::Missing),
        ("", 451, Error::GeoBlocked),
        (
            "data-videolink='http://tranny.one/file'",
            200,
            Error::Invalid,
        ),
        (
            "data-videolink='https://tranny.one.invalid/file'",
            200,
            Error::Invalid,
        ),
        (
            "data-videolink='https://wickedsick.tv/file'",
            200,
            Error::Invalid,
        ),
        (
            "data-videolink='https://u@tranny.one/file'",
            200,
            Error::Invalid,
        ),
        (
            "data-videolink='https://tranny.one:88/file'",
            200,
            Error::Invalid,
        ),
    ] {
        failure("tranny.one/view/3", body, status, error)?;
    }
    failure(
        "servustv.com/v/ab",
        r#"{"playabilityErrors":["VIDEO_GEO_BLOCKED"]}"#,
        200,
        Error::GeoBlocked,
    )?;
    failure(
        "servustv.com/v/ab",
        r#"{"playabilityErrors":["NOT_YET_AVAILABLE"]}"#,
        200,
        Error::Unavailable(3600),
    )?;
    failure(
        "manyvids.com/Video/12",
        r#"{"statusCode":200,"data":{"price":{"free":false}}}"#,
        200,
        Error::Private,
    )?;
    failure("feemoo.com/s/42", r#"{"status":0}"#, 200, Error::Missing)?;
    failure(
        "upload18.to/play/index/1234567890ab",
        r#"<iframe id="u18f" src="https://upload18.to.evil.test/frame">"#,
        200,
        Error::Invalid,
    )?;
    let mock = Mock {
        body: "<html>error",
        media: "",
        status: 200,
    };
    let file = File::resolve_with(&mock, &url(DIRECT)?, &CancelToken::default())?;
    assert_eq!(
        file.download(&mock, &HeaderMap::new()).err(),
        Some(Error::Invalid)
    );
    for (body, error) in [
        ("  <!doctype html>", Error::Invalid),
        ("#EXTM3U", Error::Unsupported),
        ("<html>", Error::Invalid),
    ] {
        assert_eq!(
            super::inspect(response(200, "video/mp4", body)?).err(),
            Some(error)
        );
    }
    Ok(())
}

#[test]
fn media_redirects_and_api_failures() -> Test {
    let input = url(DIRECT)?;
    let cancel = CancelToken::default();
    for body in [
        "https://k.youku.com.evil.test/file",
        "http://k.youku.com/file",
        "https://vixeo.io/file",
        "https://user@k.youku.com/file",
        "https://k.youku.com:4242/file",
    ] {
        let mock = Mock {
            body,
            status: 302,
            media: "",
        };
        let file = File::resolve_with(&mock, &input, &cancel)?;
        assert_eq!(
            file.download(&mock, &HeaderMap::new()).err(),
            Some(Error::Invalid)
        );
    }
    for (code, error) in [
        (-4001, Error::GeoBlocked),
        (-6001, Error::Missing),
        (-6004, Error::Unavailable(3600)),
    ] {
        let body = serde_json::json!({"data":{"error":{"code":code}}}).to_string();
        assert_eq!(
            super::youku_error(response(200, "application/json", &body)?).err(),
            Some(error)
        );
    }
    Ok(())
}
