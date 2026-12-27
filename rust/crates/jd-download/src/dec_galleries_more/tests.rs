use super::*;
use crate::hostweb::fixture::Fixture;
use std::{fmt::Write, fs};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn replay(raw: &str, routes: &[(&str, &str)], opts: &Options) -> TestResult<Result<Output, Error>> {
    let dir = tempfile::tempdir()?;
    let mut table = String::new();
    for (i, (req, html)) in routes.iter().enumerate() {
        if let Some(location) = html.strip_prefix("redirect:") {
            writeln!(table, "{req} -> 302 text/html redirect:{location}")?;
        } else {
            writeln!(table, "{req} -> 200 text/html {i}")?;
            fs::write(dir.path().join(i.to_string()), html)?;
        }
    }
    fs::write(dir.path().join("routes.txt"), table)?;
    let fixture = Fixture::new(dir.path().to_owned());
    let out = run(&fixture, &Url::parse(raw)?, opts, &CancelToken::default());
    assert_eq!(
        fixture.log.lock().map_err(|_| Error::Io)?.len(),
        routes.len(),
        "{raw}"
    );
    Ok(out)
}

#[test]
fn routes_and_limits() -> TestResult {
    assert_eq!(ALL_DOMAINS.iter().collect::<HashSet<_>>().len(), 26);
    for raw in [
        "https://hotpic.me/i/X",
        "https://imgsrc.ru/u/a.html",
        "https://parteeey.de/galerie/x-4#mulFile-1",
        "https://user@abload.de/gallery.php?key=A",
        "https://evil.postimg.cc/gallery/A",
        "https://sxypix.com/w/abc",
        "https://imagevenue.com/ME4",
        "https://eroprofile.com/m/photos/view/a",
        "https://ah-me.com/pics/gallery/4/",
    ] {
        assert!(!is_container(&Url::parse(raw)?), "{raw}");
    }
    for raw in [
        "https://abbywinters.com/a/b/c/images/stills",
        "https://abbywinters.com/a/b/c",
        "https://parteeey.de/galerie/uploads/test-10",
    ] {
        assert_eq!(
            replay(raw, &[], &Options::default())?,
            Err(Error::AccountRequired)
        );
    }
    let u = Url::parse("http://www.postlmg.cc/gallery/X#frag")?;
    assert_eq!(link_id(&u).as_deref(), Some("postimages.org://gallery/X"));
    let cancel = CancelToken::default();
    cancel.cancel();
    assert_eq!(
        crawl(&u, &Options::default(), &cancel),
        Err(Error::Cancelled)
    );
    Ok(())
}

#[test]
fn gallery_links_and_packages() -> TestResult {
    for (raw, html, title, target) in [
        (
            "https://ah-me.com/pics/gallery/44/1/",
            r#"<h2>Clouds &amp; Sky</h2><img class="thumb" src="https://cdn.example/work/small/2.jpg">"#,
            "Clouds & Sky",
            "https://cdn.example/work/orig/2.jpg",
        ),
        (
            "https://hotpic.me/album/A3",
            r#"<title>Clouds - HotPic.me</title><a href="https://hotpic.me/i/24" title="light-blue.jpg">"#,
            "Clouds",
            "https://hotpic.me/i/24",
        ),
        (
            "https://postimg.cc/gallery/A",
            r#"<div class="col-sm-3 col-md-2 thumb-container" data-image="Q" data-name="one" data-ext="jpg"><div class="image-controls">"#,
            "A",
            "https://postimg.cc/Q",
        ),
        (
            "https://pornpics.de/galleries/blue-sky-12/",
            r"<div class='thumbwook'><a class='rel-link' href='https://cdn.example/sky.jpg'>",
            "blue sky",
            "https://cdn.example/sky.jpg",
        ),
        (
            "https://sexhd.pics/gallery/a/b/clouds",
            r#"<h4>Gallery : Sky</h4><div class=relativetop><a href="/a.jpg">"#,
            "Sky",
            "https://sexhd.pics/a.jpg",
        ),
        (
            "https://ashemaletube.com/pics/32/blue-sky/",
            r#"<img src="https://cdn.example/images/a-320-1.jpg">"#,
            "blue sky",
            "https://cdn.example/images/a-full-1.jpg",
        ),
        (
            "https://m.ffetish.photos/22-sky.html",
            r#"<meta property="og:title" content="Sky"><img class="lazy" data-src="/uploads/posts/a.jpg"><div class="ui-form">"#,
            "Sky",
            "https://m.ffetish.photos/uploads/posts/a.jpg",
        ),
        (
            "https://imagepond.net/a/ab.cd",
            r#"<h1 class="text-2xl font-bold mb-2">Ocean</h1><a href="/i/2"><a href="/i/2">"#,
            "Ocean",
            "https://www.imagepond.net/i/2",
        ),
        (
            "https://eroprofile.com/m/photos/album/clouds",
            r#"<title>EroProfile - Sky</title><a href="/m/photos/view/cloud">"#,
            "Sky",
            "https://www.eroprofile.com/m/photos/view/cloud",
        ),
        (
            "https://animegalleries.net/album/4",
            r#"<h2 class="title">Sky</h2><a href="/img/45">"#,
            "Sky",
            "http://www.animegalleries.net/img/45",
        ),
    ] {
        let req = format!("GET {}", Url::parse(raw)?.path());
        let out = replay(raw, &[(&req, html)], &Options::default())??;
        assert_eq!(out.partial, None, "{raw}");
        assert_eq!(out.package.as_deref(), Some(title), "{raw}");
        assert_eq!(out.items.len(), 1);
        assert_eq!(out.items[0].url.as_str(), target);
    }
    Ok(())
}

#[test]
fn password_and_tape() -> TestResult {
    let opts = Options {
        password: Some("a+b".into()),
        ..Options::default()
    };
    let gate = r#"<form method="post" action="/check"><input name="token" value="x"><input type="password" name="pwd"></form>"#;
    let ab = "https://abload.de/gallery.php?key=1";
    let req = ("GET /gallery.php q:key=1", gate);
    assert_eq!(
        replay(ab, &[req], &Options::default())?,
        Err(Error::PasswordRequired)
    );
    let post = "POST /check q:pwd=a+b q:token=x";
    assert_eq!(
        replay(ab, &[req, (post, gate)], &opts)?,
        Err(Error::PasswordRequired)
    );
    let out = replay(
        ab,
        &[
            req,
            (
                post,
                r#"<title>Galerie: Snow - abload.de</title>{"filename":"ice.png"}"#,
            ),
        ],
        &opts,
    )??;
    assert_eq!(out.items[0].name.as_deref(), Some("ice.png"));
    assert_eq!(out.items[0].password, opts.password);
    let out = replay(
        "https://imgsrc.su/test/1.html",
        &[
            ("GET /test/1.html", gate),
            (
                post,
                r#"<link rel="canonical" href="https://imgsrc.ru/test/1.html"><title>Winter @ iMGSRC.RU</title><a href='/main/tape.php?aid=2&id=1&pwd=k'>"#,
            ),
            (
                "GET /main/tape.php q:pwd=k",
                "<a id='p37'><a href='/test/tape-2-1-123.html'>",
            ),
            ("GET /test/tape-2-1-123.html", "<a id='p37'><a id='p38'>"),
        ],
        &opts,
    )??;
    assert_eq!(out.package.as_deref(), Some("test @ Winter"));
    assert_eq!(out.items.len(), 2);
    assert_eq!(
        out.items[1].url.as_str(),
        "https://decryptedimgsrc.ru/test/38.html"
    );
    assert_eq!(
        out.items[1].referer.as_ref().map(Url::path),
        Some("/test/tape-2-1-123.html")
    );
    Ok(())
}

#[test]
fn pagination_and_caps() -> TestResult {
    let url = "https://imagevenue.com/GA1";
    let first = (
        "GET /GA1",
        r#"<title>ImageVenue.com - Coast</title><div data-duid="ME1"><span class="extension">png</span><a class="page-link" href="/GA1?page=2">"#,
    );
    let next = (
        "GET /GA1 q:page=2",
        r#"<div data-duid="ME1"><div data-duid="ME2">"#,
    );
    let out = replay(url, &[next, first], &Options::default())??;
    assert_eq!(out.package.as_deref(), Some("Coast"));
    assert_eq!(out.items.len(), 2);
    assert_eq!(out.items[0].name.as_deref(), Some("ME1.png"));
    for (max_pages, max_items) in [(1, 2), (2, 1)] {
        let out = replay(
            url,
            &[first],
            &Options {
                max_pages,
                max_items,
                password: None,
            },
        )??;
        assert_eq!(out.items.len(), 1);
    }
    Ok(())
}

#[test]
fn xhr_and_redirects() -> TestResult {
    let out = replay(
        "https://sxypix.com/watch?g=0123456789abcdef0123456789abcdef",
        &[
            (
                "GET /w/0123456789abcdef0123456789abcdef",
                "data-x='2' data-aid='5' data-photoid='bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb'",
            ),
            (
                "POST /php/gall.php q:x=2 q:aid=5 q:width=1720 q:ghash=0123456789abcdef0123456789abcdef",
                r#"{"r":["data-src='/a.png'","data-src='/a.png'","data-src='/b.png'"]}"#,
            ),
        ],
        &Options::default(),
    )??;
    assert_eq!(out.items[1].name.as_deref(), Some("002_b.png"));
    let out = replay(
        "https://spanking.photos/vfile/abcdefgh1234",
        &[(
            "GET /vfile/abcdefgh1234",
            "redirect:https://files.example/a",
        )],
        &Options::default(),
    )??;
    assert_eq!(out.items[0].url.as_str(), "https://files.example/a");
    let out = replay(
        "https://urlgalleries.net/en/2/winter",
        &[(
            "GET /en/2/winter/ q:a=10000 q:p=1",
            r#"<a class="k2sZipLink" href="/zip"><img class="thumb" src="/ft/img1/2/abcdefgh1234.jpg">"#,
        )],
        &Options::default(),
    )??;
    assert!(out.items[0].referer.is_some());
    assert_eq!(out.items[1].url.as_str(), "https://fappic.com/abcdefgh1234");
    Ok(())
}

#[test]
fn access_classes() -> TestResult {
    for (domain, path, html, error) in [
        (
            "eroprofile.com",
            "/profile",
            ">No access<",
            Error::AccountRequired,
        ),
        (
            "spanking.photos",
            "/1-sky.html",
            "<form id='getlink'>",
            Error::CaptchaRequired,
        ),
        (
            "imagepond.net",
            "/a/2",
            "This album is empty.",
            Error::Empty,
        ),
        (
            "hotpic.cc",
            "/album/a",
            "File Not Found</h1>",
            Error::NotFound,
        ),
        (
            "imgsrc.ro",
            "/test/1.html",
            "<form name='passchk' method='post'><input name='pwd'></form>",
            Error::PasswordRequired,
        ),
        (
            "sxypix.com",
            "/w/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "class='gnf'",
            Error::NotFound,
        ),
    ] {
        assert_eq!(
            replay(
                &format!("https://{domain}{path}"),
                &[(&format!("GET {path}"), html)],
                &Options::default()
            )?,
            Err(error)
        );
    }
    Ok(())
}

#[test]
fn blocked_targets_and_partial_results() -> TestResult {
    let opts = Options {
        password: Some("fixture".into()),
        ..Options::default()
    };
    let foreign =
        r#"<form method="post" action="https://imgsrc.ru/check"><input name="pwd"></form>"#;
    assert_eq!(
        replay(
            "https://abload.de/gallery.php?key=x",
            &[("GET /gallery.php", foreign)],
            &opts
        )?,
        Err(Error::Restricted)
    );
    let out = replay(
        "https://ffetish.video/42-sky.html",
        &[(
            "GET /42-sky.html",
            r#"<img data-src="/uploads/posts/a.jpg"><img src="/engine/modules/antibot/antibot.php">"#,
        )],
        &opts,
    )??;
    assert_eq!(out.partial, Some(Error::CaptchaRequired));
    assert_eq!(out.items.len(), 1);
    assert_eq!(out.items[0].password, None);
    let out = replay(
        "https://imgsrc.ru/main/user.php?user=sky",
        &[(
            "GET /main/user.php q:user=sky",
            r#"<a href="/sky/1.html"><a href="/other/2.html">"#,
        )],
        &opts,
    )??;
    assert_eq!(out.items.len(), 1);
    assert_eq!(out.items[0].url.path(), "/sky/1.html");
    Ok(())
}
