use jd_download::grab::{self, Error, extract};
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

#[test]
fn bunkr_intermediate_requires_a_unique_anchor_on_a_file_page() -> Result {
    use jd_download::grab::bunkr_intermediate;
    let base = Url::parse("https://bunkr.cr/f/Synthetic")?;
    let target = Url::parse("https://dl.bunkr.cr/file/007")?;
    let noise = r"<!-- <a href='https://dl.bunkr.cr/file/1'> -->
        <script>'<a href=https://dl.bunkr.cr/file/2>'</script>
        <a data-href='https://dl.bunkr.cr/file/3'>https://dl.bunkr.cr/file/4</a>
        <img src='https://dl.bunkr.cr/file/5'><a href='/f/other'>Other</a>";
    assert_eq!(bunkr_intermediate(noise, &base), Err(Error::NoMedia));
    let html = format!(
        "{noise}<A HREF='HTTPS://DL.BUNKR.CR/file/00&#55;'>Get</A><a href='{target}'>Again</a>"
    );
    assert_eq!(bunkr_intermediate(&html, &base)?, target);
    assert_eq!(bunkr_intermediate(&html, &target), Err(Error::InvalidBase));
    for path in [
        "/a/album",
        "/f/",
        "/f/nested/file",
        "/f/x?private",
        "/f/x#frag",
        "//other.test/f/x",
    ] {
        assert_eq!(
            bunkr_intermediate(&html, &base.join(path)?),
            Err(Error::InvalidBase)
        );
    }
    Ok(())
}

#[test]
fn bunkr_intermediate_rejects_conflicts_and_malformed_links_even_after_a_match() -> Result {
    use jd_download::grab::bunkr_intermediate;
    let base = Url::parse("https://bunkr.cr/f/Synthetic")?;
    let valid = "<a href='https://dl.bunkr.cr/file/1'>Get</a>";
    for href in [
        "http://dl.bunkr.cr/file/2",
        "//dl.bunkr.cr/file/2",
        "https://dl.bunkr.cr.example/file/2",
        "https://private@dl.bunkr.cr/file/2",
        "https://dl.bunkr.cr@other.test/file/2",
        "https://dl.bunkr.cr:8443/file/2",
        "https://dl.bunkr.cr/file/",
        "https://dl.bunkr.cr/file/2a",
        "https://dl.bunkr.cr/file/２",
        "https://dl.bunkr.cr/file/%32",
        "https://%64l.bunkr.cr/file/2",
        "https://dl.bunkr.cr/FILE/2",
        "https://dl.bunkr.cr/file/1#",
        "https://dl.bunkr.cr/file/2/",
        "https://dl.bunkr.cr/a/../file/2",
        "https://dl.bunkr.cr/file/2&#63;private",
        "https://dl.bunkr.cr/file/2#private",
        "https://dl.bunkr.cr/file/2",
    ] {
        let html = format!("{valid}<a href='{href}'>Other</a>");
        assert_eq!(
            bunkr_intermediate(&html, &base),
            Err(Error::InvalidIntermediate)
        );
    }
    for err in [Error::InvalidIntermediate, Error::DynamicOnly] {
        assert!(!err.to_string().contains("private"));
        assert!(!err.to_string().contains("https://"));
    }
    Ok(())
}

#[test]
fn bunkr_intermediate_observes_extraction_limits() -> Result {
    use jd_download::grab::bunkr_intermediate;
    let base = Url::parse("https://bunkr.cr/f/Synthetic")?;
    assert_eq!(
        bunkr_intermediate(&"x".repeat(1_048_577), &base),
        Err(Error::InputTooLarge)
    );
    let long = format!(
        "<a href='https://dl.bunkr.cr/file/{}'>Get</a>",
        "1".repeat(8192)
    );
    assert_eq!(bunkr_intermediate(&long, &base), Err(Error::LimitExceeded));
    let many = "<a href='https://dl.bunkr.cr/file/1'>Get</a>".repeat(4097);
    assert_eq!(bunkr_intermediate(&many, &base), Err(Error::LimitExceeded));
    Ok(())
}

#[test]
fn bunkr_intermediate_media_uses_static_links_only() -> Result {
    use jd_download::grab::bunkr_media;
    let base = Url::parse("https://dl.bunkr.cr/file/123")?;
    let dynamic = r"<button>Download</button><script>'<a download href=/fake.zip>'</script>
        <a download href='/file/456'>Next</a><a download href='/x.zip?private'>Other</a>";
    assert_eq!(bunkr_media(dynamic, &base), Err(Error::DynamicOnly));
    let video = format!("{dynamic}<video><source type='video/mp4' src='/preview.mp4'></video>");
    assert_eq!(bunkr_media(&video, &base)?, base.join("/preview.mp4")?);
    let html = format!("{video}<a download href='https://cdn.bunkr.cr/full.zip'>Get</a>");
    assert_eq!(
        bunkr_media(&html, &base)?,
        Url::parse("https://cdn.bunkr.cr/full.zip")?
    );
    for raw in [
        "https://dl.bunkr.cr/file/1?private",
        "https://dl.bunkr.cr/file/1#frag",
        "https://dl.bunkr.cr/file/1a",
        "https://dl.bunkr.cr/file/1/2",
        "http://dl.bunkr.cr/file/1",
        "https://private@dl.bunkr.cr/file/1",
        "https://dl.bunkr.cr:8443/file/1",
        "https://dl.bunkr.cr.example/file/1",
        "https://bunkr.cr/file/1",
    ] {
        assert_eq!(
            bunkr_media(&html, &Url::parse(raw)?),
            Err(Error::InvalidBase)
        );
    }
    Ok(())
}

#[test]
fn bunkr_mirrors_canonicalize_and_albums_deduplicate() -> Result {
    use jd_download::grab::{album, canonical, is_album, is_file_page};
    for raw in [
        "https://bunkr.si/v/clip-1",
        "https://www.bunkr.la/i/pic_2",
        "https://bunkr.cr/f/abc/",
        "https://bunkr.si/d/legacy-name.mp4",
    ] {
        let url = Url::parse(raw)?;
        assert!(is_file_page(&url));
        assert_eq!(
            canonical(&url).map(|u| u.host_str().map(str::to_owned)),
            Some(Some("bunkr.cr".into()))
        );
    }
    for raw in [
        "https://bunkr.example/f/a",
        "http://bunkr.si/f/a",
        "https://bunkr.si:8443/f/a",
        "https://bunkr.si/f/../x",
        "https://evil.bunkr.si/f/a",
    ] {
        assert!(!is_file_page(&Url::parse(raw)?), "{raw}");
    }
    let base = Url::parse("https://bunkr.su/a/demo")?;
    assert!(is_album(&base));
    let page = "<a href='/f/one'>1</a><a href='https://bunkr.si/v/one'>1</a><a href='/i/two'>2</a>";
    let got: Vec<String> = album(page, &base)?.into_iter().map(String::from).collect();
    assert_eq!(got, ["https://bunkr.cr/f/one", "https://bunkr.cr/f/two"]);
    Ok(())
}

#[test]
fn advanced_album_json_matches_java_crawler() -> Result {
    let album = Url::parse("https://bunkr.si/a/Paged")?;
    assert_eq!(
        grab::advanced(&album).map(|u| u.to_string()).as_deref(),
        Some("https://bunkr.si/a/Paged?advanced=1")
    );
    let page = "<title>Synthetic | Bunkr</title><script>window.albumFiles = [\
        {slug: \"one\", original: \"one.bin\", name: \"srv-one.bin\", size: 3},\
        {slug: \"two\", original: \"it\\'s\", size: 3},{slug: \"three\", size: 3},\
        {slug: \"one\", size: 3}];</script><a href=\"https://bunkr.si/f/ignored\">x</a>";
    let found: Vec<String> = grab::album(page, &album)?
        .iter()
        .map(Url::to_string)
        .collect();
    assert_eq!(
        found,
        [
            "https://bunkr.cr/f/one",
            "https://bunkr.cr/f/two",
            "https://bunkr.cr/f/three"
        ]
    );
    let empty = "<script>window.albumFiles = [];</script>There are no files in the album";
    assert_eq!(grab::album(empty, &album), Err(Error::NoFiles));
    let anchors = "<a href=\"https://bunkr.si/f/solo\">x</a>";
    assert_eq!(
        grab::album(anchors, &album)?
            .iter()
            .map(Url::to_string)
            .collect::<Vec<_>>(),
        ["https://bunkr.cr/f/solo"]
    );
    assert_eq!(grab::advanced(&Url::parse("https://bunkr.si/f/one")?), None);
    Ok(())
}
