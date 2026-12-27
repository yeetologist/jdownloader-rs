use super::*;
use crate::hostweb::fixture::Fixture;
use base64::Engine as _;
use std::fs;

fn replay(raw: &str, routes: &str, bodies: &[&str], password: Option<&str>) -> Result<Output> {
    let dir = tempfile::tempdir().map_err(|_| Error::Io)?;
    fs::write(dir.path().join("routes.txt"), routes).map_err(|_| Error::Io)?;
    for (i, b) in bodies.iter().enumerate() {
        fs::write(dir.path().join(i.to_string()), b).map_err(|_| Error::Io)?;
    }
    let options = Options {
        password: password.map(str::to_owned),
        ..Options::default()
    };
    run(
        &Url::parse(raw).map_err(|_| Error::InvalidUrl)?,
        &options,
        &CancelToken::default(),
        &Fixture::new(dir.path().to_owned()),
    )
}
fn single(raw: &str, body: &str) -> Result<Output> {
    let url =
        canonical(&Url::parse(raw).map_err(|_| Error::InvalidUrl)?).ok_or(Error::InvalidUrl)?;
    replay(
        raw,
        &format!("GET {} -> 200 text/html 0", url.path()),
        &[body],
        None,
    )
}

#[test]
fn domains_and_routes() -> std::result::Result<(), url::ParseError> {
    assert_eq!(ALL_DOMAINS.len(), 47);
    assert!(ALL_DOMAINS.windows(2).all(|p| p[0] < p[1]));
    for host in ALL_DOMAINS {
        assert!(family(host).is_some(), "{host}");
    }
    for raw in [
        "filecrypt.cc/Container/ABCDEF1234.html?mirror=2",
        "sflk.in/0123456789",
        "safelinking.net/d/com/Abcdef1",
        "kprotector.com/p0/ABc",
        "guard.link/folder/deadbeef",
        "lnk.snahp.eu/name",
        "protect-mylinks.com/decrypt.php?i=1234567890abcdef",
        "media.streamcrypt.net/hoster.a.php?id=Z1",
        "fr.linkbox.zone/a/s/aB?pid=15",
        "www.f95zone.to/threads/slug.12/post-7",
        "linkcrypter.xyz/links/captcha-verify/a-b/",
        "get-to.link/name/?id=abc%3D",
    ] {
        let u = Url::parse(&format!("https://{raw}"))?;
        assert!(is_container(&u), "{u}");
        assert!(link_id(&u).is_some());
    }
    for raw in [
        "link.tl/login",
        "pubiza.com/register",
        "downl.ink/ABCDEF",
        "evil.keeplinks.me/p/a",
        "user@lbx.so/f/a",
        "linkbox.to/f-detail/a",
        "linkbox.to/a/d/a?pid=no",
        "filecrypt.cc/Container/short",
        "filecrypt.cc.example/Container/ABCDEF1234",
        "lbx.to:1234/s/a",
        "streamcrypt.net.evil/a/b",
    ] {
        assert!(
            !is_container(&Url::parse(&format!("https://{raw}"))?),
            "{raw}"
        );
    }
    Ok(())
}

#[test]
fn targeted_html() -> Result<()> {
    for (path, body) in [
        (
            "lnk.snahp.eu/Title",
            "<p><a href='https://files.test/a'>File</a></p>",
        ),
        (
            "rapidcrypt.net/download/abc",
            "<a class='push_button blue' href='https://files.test/a'>Go</a>",
        ),
        (
            "keeplinks.co/p/abc",
            "<textarea>https://files.test/a https://keeplinks.org/p/b</textarea>",
        ),
        (
            "linkguard.org/folder/1234abcd",
            "<textarea>https://files.test/a</textarea>",
        ),
        (
            "locknex.com/container/12",
            r#"window.CNL_LINKS = ["https://files.test/a"]"#,
        ),
        (
            "linkcrypter.xyz/links/ab-c/",
            "<a href='https://files.test/a' target='_blank'>Go</a>",
        ),
        (
            "linkhub.icu/view/abc",
            "<a href='https://files.test/a' target='_blank'>Go</a>",
        ),
        (
            "get-to.link/something",
            "<div> </p>https://files.test/a</div> </div>",
        ),
        ("link.tl/aabb", "top.location.href = 'https://files.test/a'"),
        (
            "protect-mylinks.com/f?i=1234567890123456",
            "window.location='https://files.test/a';",
        ),
    ] {
        let out = single(
            &format!("https://{path}"),
            &format!("<a href='https://ads.test/'>ad</a>{body}"),
        )?;
        assert_eq!(out.items.len(), 1, "{path}");
        assert_eq!(out.items[0].url.as_str(), "https://files.test/a", "{path}");
    }
    Ok(())
}

#[test]
fn password_form_cookie_and_scope() -> Result<()> {
    let raw = "https://lnk.snahp.eu/Title";
    let form = "<form action='/open'><input name='Pass1'><input name='csrf' value='xyz'></form>";
    assert_eq!(single(raw, form), Err(Error::PasswordRequired));
    let out = replay(
        raw,
        "GET /Title -> 200 text/html 0 set-cookie:sid=x
POST /open q:Pass1=a&b q:csrf=xyz c:sid=x -> 200 text/html 1",
        &[form, "<p><a href='https://files.test/a'>file</a>"],
        Some("a&b"),
    )?;
    assert_eq!(out.items[0].url.as_str(), "https://files.test/a");
    assert_eq!(
        replay(
            raw,
            "GET /Title -> 200 text/html 0",
            &[&form.replace("/open", "https://evil.test/")],
            Some("secret")
        ),
        Err(Error::Restricted)
    );
    Ok(())
}

#[test]
fn challenges_and_offline() {
    for (raw, body, error) in [
        (
            "https://locknex.com/container/1",
            "<input name='cc_x'>",
            Error::CaptchaRequired,
        ),
        (
            "https://filecrypt.to/Container/AB12345678",
            "<h2>Security check</h2>",
            Error::CaptchaRequired,
        ),
        (
            "https://filecrypt.to/Container/AB12345678",
            "<form><input name='pssw'></form>",
            Error::PasswordRequired,
        ),
        (
            "https://link.tl/a1b2",
            "<form id='display_go_form'></form>",
            Error::CaptchaRequired,
        ),
        ("https://f95zone.to/masked/abc", "", Error::AccountRequired),
        ("https://linkhub.icu/view/abc", "", Error::Empty),
        ("https://downl.ink/123abc", "dynamic()", Error::Unsupported),
        (
            "https://get-to.link/file/?id=a",
            "404 - This link is expired",
            Error::NotFound,
        ),
    ] {
        assert_eq!(single(raw, body), Err(error), "{raw}");
    }
    assert_eq!(
        replay(
            "https://downl.ink/123abc",
            "GET /123abc -> 429 text/html 0",
            &[""],
            None
        ),
        Err(Error::RateLimited(None))
    );
}

#[test]
fn linkbox_children_and_shortlinks() -> Result<()> {
    let out = replay("https://lbx.so/d/Test", "", &[], None)?;
    assert_eq!(out.items[0].url.as_str(), "https://www.linkbox.to/a/d/Test");
    let list = r#"{"data":{"dirName":"Parent","list":[{"type":"dir","name":"Child","id":12},{"type":"file","item_id":"345","name":"data","sub_type":"zip","size":34}]}}"#;
    let out=replay("https://linkbox.cloud/f/short","GET /f/short -> 302 text/html redirect:https://www.linkbox.to/a/d/Test
GET /api/file/share_out_list/ q:shareToken=Test q:pid=0 q:pageNo=1 q:scene=comList -> 200 application/json 0",&[list],None)?;
    assert_eq!(
        out.items[0].url.as_str(),
        "https://www.linkbox.to/a/d/Test?pid=12"
    );
    assert_eq!(out.items[0].subdir.as_deref(), Some("Parent/Child"));
    assert_eq!(
        out.items[1].url.as_str(),
        "https://www.linkbox.to/f-detail/345"
    );
    assert_eq!(out.items[1].name.as_deref(), Some("data.zip"));
    assert_eq!(out.items[1].size, Some(34));
    Ok(())
}

#[test]
fn filecrypt_mirrors_and_cnl() -> Result<()> {
    let raw = "https://filecrypt.cc/Container/ABCDEF1234";
    let body = "<h2>Pack</h2><a href='/Container/ABCDEF1234.html?mirror=0'></a><a href='/Container/ABCDEF1234.html?mirror=1'></a><a href='/Link/Abc.html' class='button download'>Go</a>";
    let out = replay(
        raw,
        "GET /Container/ABCDEF1234.html q:mirror=1 -> 200 text/html 1
GET /Container/ABCDEF1234.html -> 200 text/html 0
GET /Link/Abc.html -> 302 text/html redirect:https://files.test/direct",
        &[body, "DownloadDLC('xyz')"],
        None,
    )?;
    assert_eq!(out.package.as_deref(), Some("Pack"));
    assert_eq!(out.items[0].url.as_str(), "https://files.test/direct");
    assert_eq!(out.items[1].url.path(), "/DLC/xyz.dlc");
    let out = single(
        raw,
        "CNLPOP('id','00112233445566778899aabbccddeeff','bO8edOBzEfN/xCBOre0rI7In3qXpfbg8Fku7ZvlyiZg=')",
    )?;
    assert_eq!(out.items[0].url.as_str(), "https://files.test/cnl");
    Ok(())
}

#[test]
fn safe_security() -> Result<()> {
    let raw = "https://safelinking.net/p/abcdef1234";
    let routes = "GET /p/abcdef1234 -> 200 text/html 0
POST /v1/protected -> 200 application/json 1
POST /v1/captcha -> 200 application/json 2";
    let bodies = [
        "",
        r#"{"security":{"usePassword":true}}"#,
        r#"{"links":[{"url":"https://files.test/a"}]}"#,
    ];
    assert_eq!(
        replay(raw, routes, &bodies, None),
        Err(Error::PasswordRequired)
    );
    let out = replay(raw, routes, &bodies, Some("pw"))?;
    assert_eq!(out.items[0].url.as_str(), "https://files.test/a");
    assert_eq!(
        replay(
            raw,
            routes,
            &["", r#"{"security":{"useCaptcha":true}}"#],
            None
        ),
        Err(Error::CaptchaRequired)
    );
    Ok(())
}

#[test]
fn redirects_and_decoding() -> Result<()> {
    let target = "https://files.test/a";
    let encoded = STANDARD.encode(target);
    let outer = STANDARD.encode(format!("window.location.replace('{target}');"));
    let script = format!(
        "eval(atob('{}'))",
        STANDARD.encode(format!("eval(atob('{outer}'))"))
    );
    for out in [
        single("https://downl.ink/abcdef", &script)?,
        single(
            &format!("https://safelinkconverter.com/index.php?id={encoded}"),
            "",
        )?,
        replay(
            "https://streamcrypt.net/abc/123",
            "GET /abc/123 -> 302 text/html redirect:https://files.test/a",
            &[],
            None,
        )?,
        replay(
            "https://multi.hotshare.biz/123456789abc",
            "GET /123456789abc -> 200 text/html 0
GET /a_123456789abc -> 200 text/html 1",
            &[
                "<a href='/a_123456789abc'>mirror</a>",
                "<input name='shturl' value='https://files.test/a'>",
            ],
            None,
        )?,
        replay(
            "https://hubcloud.foo/drive/1234567890",
            "GET /drive/1234567890 -> 200 text/html 0
GET /step -> 200 text/html 1",
            &[
                "var url = 'https://hubcloud.foo/step';",
                "<title>File</title><a href='https://files.test/a' id='fsl'>Download</a>",
            ],
            None,
        )?,
    ] {
        assert_eq!(out.items[0].url.as_str(), target);
    }
    Ok(())
}

#[test]
fn cancellation_and_partial_mirror() -> Result<()> {
    let raw = "https://filecrypt.cc/Container/ABCDEF1234";
    let cancel = CancelToken::default();
    cancel.cancel();
    let url = Url::parse(raw).map_err(|_| Error::InvalidUrl)?;
    assert_eq!(
        crawl(&url, &Options::default(), &cancel),
        Err(Error::Cancelled)
    );
    let out = replay(
        raw,
        "GET /Container/ABCDEF1234.html -> 200 text/html 0
GET /Link/one.html -> 302 text/html redirect:https://files.test/one
GET /Link/two.html -> 200 text/html 1",
        &[
            "<a href='/Link/one.html'></a><a href='/Link/two.html'></a>",
            "<div class='cutcaptcha'>",
        ],
        None,
    )?;
    assert_eq!(out.items.len(), 1);
    assert_eq!(out.partial, Some(Error::CaptchaRequired));
    Ok(())
}

#[test]
fn password_rejection_and_linkhub_continue() -> Result<()> {
    let raw = "https://linkhub.icu/get/test";
    let routes = "GET /get/test -> 200 text/html 0
GET /view/test -> 200 text/html 1
POST /view/test q:pass=abc -> 200 text/html 2";
    let form = "<form><input name='pass'><input name='unlock' value='UNLOCK'></form>";
    let link = "<a href='https://files.test/file' target='_blank'>file</a>";
    assert_eq!(
        replay(raw, routes, &["/view/test", form, form], Some("abc")),
        Err(Error::PasswordRequired)
    );
    let out = replay(raw, routes, &["/view/test", form, link], Some("abc"))?;
    assert_eq!(out.items[0].password.as_deref(), Some("abc"));
    Ok(())
}
