use jd_download::grab::{Error, extract};
use reqwest::Url;

type Result = std::result::Result<(), Box<dyn std::error::Error>>;

fn urls(input: &str, base: Option<&Url>) -> std::result::Result<Vec<String>, Error> {
    Ok(extract(input, base)?
        .into_iter()
        .map(String::from)
        .collect())
}

#[test]
fn text_and_lists_preserve_first_occurrence_after_normalization() -> Result {
    let text = "\u{feff}HTTPS://ONE.test:443/a/../b#part\r\n\
        See (http://two.test/音楽), then <https://one.test/b#other>.\n\
        https://one.test/B\thttp://two.test/%E9%9F%B3%E6%A5%BD\n\
        https://[::1]:8080/last";
    assert_eq!(
        urls(text, None)?,
        [
            "https://one.test/b",
            "http://two.test/%E9%9F%B3%E6%A5%BD",
            "https://one.test/B",
            "https://[::1]:8080/last"
        ]
    );
    assert_eq!(extract("no links here", None)?, Vec::<Url>::new());
    assert_eq!(extract("", None)?, Vec::<Url>::new());
    Ok(())
}

#[test]
fn markup_and_visible_text_share_order_and_ignore_non_links() -> Result {
    let input = r#"<!doctype html><html><base href="https://ignored.test/">
        <!-- <a href='https://ignored.test/comment'> -->
        <a data-href='https://ignored.test/data' title="x > y" HREF = 'https://one.test/a&amp;b'>first</a>
        https://two.test/second
        <SCRIPT src="https://ignored.test/code"> https://ignored.test/script </script>
        <style> https://ignored.test/style </STYLE>
        <img alt='href="https://ignored.test/alt"' src=https://three.test/3>
        <a href="https://one.test/a&#38;b#again">duplicate</a></html>"#;
    assert_eq!(
        urls(input, None)?,
        [
            "https://one.test/a&b",
            "https://two.test/second",
            "https://three.test/3"
        ]
    );
    Ok(())
}

#[test]
fn only_explicit_base_resolves_relative_references() -> Result {
    let base = Url::parse("https://base.test/dir/page.html")?;
    let html = r##"<base href="https://ignored.test/"><a href="../file">one</a>
        <a href='next'>two</a><a href="#local">same</a><a href="">empty</a>
        <img src=//cdn.test/a><a href='/file#dup'>again</a>"##;
    assert_eq!(extract(html, None)?, Vec::<Url>::new());
    assert_eq!(
        urls(html, Some(&base))?,
        [
            "https://base.test/file",
            "https://base.test/dir/next",
            "https://cdn.test/a"
        ]
    );
    let list = "./a\n../b\n/c\n//other.test/d\ne.zip\nfiles/f";
    assert_eq!(extract(list, None)?, Vec::<Url>::new());
    assert_eq!(
        urls(list, Some(&base))?,
        [
            "https://base.test/dir/a",
            "https://base.test/b",
            "https://base.test/c",
            "https://other.test/d",
            "https://base.test/dir/e.zip",
            "https://base.test/dir/files/f"
        ]
    );
    Ok(())
}

#[test]
fn rejects_unsafe_and_malformed_candidates_without_losing_good_links() -> Result {
    let base = Url::parse("https://base.test/")?;
    for raw in [
        "https://user:secret@host.test/",
        "https://@host.test/",
        "//user@host.test/f",
        "https://host.test/?",
        "/a?key=value",
        "javascript:alert(1)",
        "data:text/plain,https://host.test",
        "ftp://host.test",
        "file:///local",
        "mailto:me@host.test",
        "https:host.test",
        "https:/host.test",
        "https:///host.test",
        "https://",
        "https://[invalid",
        "https://host.test:65536/a",
        "https://host.test:/a",
        "https://host.test/a%2Z",
        "https://host.test/a\\b",
        "https://host.test/a\0b",
    ] {
        assert!(extract(raw, Some(&base))?.is_empty(), "plain: {raw:?}");
        assert!(
            extract(&format!("<a href='{raw}'>skip</a>"), Some(&base))?.is_empty(),
            "markup: {raw:?}"
        );
    }
    let html = "<a href='//u&#64;host.test/'><a href='/f&#63;key'><a href='/f&quest;key'><a href='javascript&colon;alert(1)'><a href='/bad path'><a href='&#xD800;'><a href='/good'>";
    assert_eq!(urls(html, Some(&base))?, ["https://base.test/good"]);
    Ok(())
}

#[test]
fn invalid_base_errors_do_not_echo_input() -> Result {
    for raw in [
        "file:///private",
        "https://private@host.test/",
        "https://host.test/?private",
    ] {
        let base = Url::parse(raw)?;
        let result = extract("./a", Some(&base));
        assert_eq!(result, Err(Error::InvalidBase));
        assert!(!Error::InvalidBase.to_string().contains("private"));
    }
    Ok(())
}

#[test]
fn bounds_bytes_attempts_and_resolution_amplification() -> Result {
    assert_eq!(
        extract(&"é".repeat(524_289), None),
        Err(Error::InputTooLarge)
    );
    assert_eq!(
        extract(&format!("https://host.test/{}", "a".repeat(8192)), None),
        Err(Error::LimitExceeded)
    );
    assert_eq!(
        extract(&"https://host.test/a\n".repeat(4097), None),
        Err(Error::LimitExceeded)
    );
    assert_eq!(
        extract(&"<a href='?'>".repeat(4097), None),
        Err(Error::LimitExceeded)
    );
    let base = Url::parse(&format!("https://host.test/{}/", "a".repeat(4096)))?;
    assert_eq!(
        extract(&"./file\n".repeat(1024), Some(&base)),
        Err(Error::LimitExceeded)
    );
    Ok(())
}

#[test]
fn handles_balanced_parentheses_and_incomplete_markup() -> Result {
    let text = "(https://one.test/a), https://two.test/a(b) <a href='https://ignored.test/";
    assert_eq!(
        urls(text, None)?,
        ["https://one.test/a", "https://two.test/a(b)"]
    );
    assert_eq!(
        extract("<!-- https://ignored.test/", None)?,
        Vec::<Url>::new()
    );
    assert_eq!(
        extract("<script> https://ignored.test/", None)?,
        Vec::<Url>::new()
    );
    Ok(())
}

#[test]
fn album_keeps_only_distinct_same_origin_file_anchors() -> Result {
    use jd_download::grab::album;
    let base = Url::parse("https://bunkr.cr/a/Synthetic")?;
    let html = r"<a href='/f/First'><img src='/f/thumbnail'></a><a href='/f/First#dup'></a>
        <a href='https://other.test/f/outside'></a><a href='/f/nested/file'></a>
        <a href='/f/query?secret=1'></a><script><a href='/f/script'></a></script>
        /f/plain <A HREF='/f/Second'></A>";
    let links = album(html, &base)?;
    assert_eq!(
        links.iter().map(Url::path).collect::<Vec<_>>(),
        ["/f/First", "/f/Second"]
    );
    assert_eq!(
        album("<img src='/f/thumbnail'>", &base),
        Err(Error::NoFiles)
    );
    assert_eq!(
        album(html, &Url::parse("https://other.test/a/Synthetic")?),
        Err(Error::InvalidBase)
    );
    Ok(())
}

#[test]
fn bunkr_public_sources_and_download_precedence() -> Result {
    use jd_download::grab::bunkr_media;
    let base = Url::parse("https://bunkr.cr/f/Synthetic")?;
    let video = "<video><source TYPE='video/mp4' src='https://cdn2.bunkr.ru/video.mp4'></video>";
    assert_eq!(bunkr_media(video, &base)?.path(), "/video.mp4");
    assert_eq!(
        bunkr_media("<a href='/files/full.JPG'> Enlarge image </a>", &base)?.path(),
        "/files/full.JPG"
    );
    assert_eq!(
        bunkr_media(
            &format!("{video}<a download href='//cdn.bunkr.cr/full.zip'>Original</a>"),
            &base
        )?
        .path(),
        "/full.zip"
    );
    Ok(())
}

#[test]
fn bunkr_unsupported_pages_never_fall_back_to_html() -> Result {
    use jd_download::grab::bunkr_media;
    let base = Url::parse("https://bunkr.cr/f/Synthetic")?;
    for href in [
        "https://notbunkr.cr/file.mp4",
        "https://cdn.bunkr.cr.example/file.mp4",
        "https://user@cdn.bunkr.cr/file.mp4",
        "http://cdn.bunkr.cr/file.mp4",
        "/f/other",
        "/x.mp4&#63;secret=1",
        "/maintenance-vid.mp4",
        "/x.html",
    ] {
        let page = format!(
            "<img src='/thumb.jpg'><script>\"<a download href='/fake.mp4'>\"</script><a download href='{href}'>File</a>"
        );
        assert_eq!(bunkr_media(&page, &base), Err(Error::NoMedia));
    }
    assert_eq!(
        bunkr_media(&"x".repeat(1_048_577), &base),
        Err(Error::InputTooLarge)
    );
    assert_eq!(
        bunkr_media("", &base.join("/a/album")?),
        Err(Error::InvalidBase)
    );
    Ok(())
}
