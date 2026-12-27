use super::*;
use crate::hostweb::fixture::Fixture;
use std::fmt::Write;

type Check = Result<(), Box<dyn std::error::Error>>;

fn replay(
    input: &str,
    routes: &[(&str, &str)],
    options: &Options,
) -> Result<Output, Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let mut table = String::new();
    for (i, (path, content)) in routes.iter().enumerate() {
        let file = format!("page{i}");
        std::fs::write(dir.path().join(&file), content)?;
        let response = if content.starts_with("redirect:") {
            format!("302 text/html {content}")
        } else {
            format!("200 text/html {file}")
        };
        writeln!(table, "GET {path} -> {response}")?;
    }
    std::fs::write(dir.path().join("routes.txt"), table)?;
    let api = Fixture::new(dir.path().to_owned());
    let out = run(&Url::parse(input)?, options, &CancelToken::default(), &api)?;
    assert!(out.items.len() <= options.max_items);
    Ok(out)
}

#[test]
fn routing_and_mirrors() -> Check {
    assert_eq!(
        ALL_DOMAINS.iter().copied().collect::<HashSet<_>>().len(),
        ALL_DOMAINS.len()
    );
    for raw in [
        "https://archive.org/details/test",
        "https://ia1.archive.org/view_archive.php?archive=x",
        "https://web.archive.org/web/202002*/https://example.test/a",
        "https://old.reddit.com/r/x/comments/a",
        "https://v.redd.it/abc",
        "https://redditmedia.com/mediaembed/aa",
        "https://pawchive.st/a/user/b/post/p-123/revision/2",
        "https://sourceforge.net/settings/mirror_choices?projectname=a&filename=b",
        "https://www.moddb.com/mods/test/downloads/page/2",
        "https://nexusmods.com/game/mods/2",
        "https://artstation.com/artwork/x",
        "https://a.artstation.com/projects/A12",
        "https://deviantart.com/u/gallery/all",
        "https://fav.me/ab3",
        "https://secure.flickr.com/photos/u/sets/33",
        "https://500px.com/p/abc/galleries/test",
    ] {
        let u = Url::parse(raw)?;
        assert!(is_container(&u), "{raw}");
        assert!(link_id(&u).is_some());
    }
    for raw in [
        "https://archive.org.evil.test/details/x",
        "https://user@reddit.com/r/x",
        "ftp://sourceforge.net/projects/x/files/",
        "https://moddb.com/games/x/addons/page/xx",
        "https://nexusmods.com/contents/mods/1",
        "https://artstation.com/jobs",
        "https://deviantart.com/join",
        "https://baddeviantart.com/u/gallery/all",
        "https://kemono.cr/data/x",
    ] {
        assert!(!is_container(&Url::parse(raw)?), "{raw}");
    }
    assert_eq!(
        link_id(&Url::parse("http://www.coomer.su/a/user/b#x")?),
        link_id(&Url::parse("https://coomer.st/a/user/b")?)
    );
    Ok(())
}

#[test]
fn archive_files_and_snapshot() -> Check {
    let out = replay(
        "https://archive.org/details/box",
        &[(
            "/metadata/box",
            r#"{"metadata":{"title":"Box"},"files":[{"name":"../bad"},{"name":"hidden","private":true},{"name":"sub/one #.jpg","size":"42"},{"name":"two"}]}"#,
        )],
        &Options {
            max_items: 1,
            ..Options::default()
        },
    )?;
    assert_eq!(out.package.as_deref(), Some("Box"));
    assert_eq!(out.items[0].url.path(), "/download/box/sub/one%20%23.jpg");
    assert_eq!(out.items[0].size, Some(42));
    assert_eq!(out.items[0].subdir.as_deref(), Some("box/sub"));
    let snap = replay(
        "https://web.archive.org/web/123*/https://example.test/x",
        &[(
            "/web/123if_/https://example.test/x",
            r#"<img src="/web/123im_/https://example.test/p.png">"#,
        )],
        &Options::default(),
    )?;
    assert_eq!(snap.items[0].name.as_deref(), Some("p.png"));
    Ok(())
}

#[test]
fn reddit_gallery_and_embed() -> Check {
    let out = replay(
        "https://reddit.com/gallery/a",
        &[(
            "/comments/a/.json",
            r#"[{"data":{"children":[{"data":{"title":"Post","gallery_data":{"items":[{"media_id":"x"},{"media_id":"y"},{"media_id":"z"}]},"media_metadata":{"x":{"m":"image/png"},"y":{"status":"valid","m":"image/jpeg"},"z":{"status":"unprocessed"}}}}]}}]"#,
        )],
        &Options::default(),
    )?;
    assert_eq!(out.items[0].url.as_str(), "https://i.redd.it/x.png");
    assert_eq!(out.items.len(), 2);
    assert_eq!(out.items[1].url.as_str(), "https://i.redd.it/y.jpeg");
    let embed = replay(
        "https://redditmedia.com/mediaembed/aa",
        &[(
            "/mediaembed/aa",
            r#"<iframe src="//video.test/123"></iframe>"#,
        )],
        &Options::default(),
    )?;
    assert_eq!(embed.items[0].url.as_str(), "https://video.test/123");
    Ok(())
}

#[test]
fn listings_bound_pages_and_preserve_partial_results() -> Check {
    let routes = [
        (
            "/r/test.json q:after=x",
            r#"{"data":{"children":[{"data":{"url":"https://external.test/f"}}],"after":"end"}}"#,
        ),
        (
            "/r/test.json q:sort=new",
            r#"{"data":{"children":[{"data":{"url":"https://v.redd.it/a"}}],"after":"x"}}"#,
        ),
    ];
    let url = "https://reddit.com/r/test";
    let out = replay(
        url,
        &routes,
        &Options {
            max_pages: 1,
            ..Options::default()
        },
    )?;
    assert_eq!(out.items.len(), 1);
    assert_eq!(out.partial, None);
    let full = replay(url, &routes, &Options::default())?;
    assert_eq!(full.items.len(), 2);
    let partial = replay(
        url,
        &[("/r/test.json q:after=x", "bad json"), routes[1]],
        &Options::default(),
    )?;
    assert_eq!(partial.partial, Some(Error::Protocol));
    assert_eq!(partial.items.len(), 1);
    Ok(())
}

#[test]
fn creator_post_and_profile() -> Check {
    let data = r#"{"post":{"id":"7","title":"One","file":{"name":"a.jpg","path":"/ab/c.jpg","size":7},"attachments":[{"path":"/x/a.zip"}]}}"#;
    let out = replay(
        "https://kemono.su/test/user/u/post/7",
        &[("/api/v1/test/user/u/post/7", data)],
        &Options::default(),
    )?;
    assert_eq!(out.package.as_deref(), Some("test - u - 7 - One"));
    assert_eq!(out.items[0].name.as_deref(), Some("a.jpg"));
    assert_eq!(out.items[1].url.as_str(), "https://kemono.cr/data/x/a.zip");
    let profile = replay(
        "https://coomer.party/test/user/u?tag=a",
        &[(
            "/api/v1/test/user/u/posts q:o=0 q:tag=a",
            r#"[{"id":1,"file":{"path":"/a"}}]"#,
        )],
        &Options::default(),
    )?;
    assert_eq!(profile.items[0].url.as_str(), "https://coomer.st/data/a");
    Ok(())
}

#[test]
fn code_and_mod_files() -> Check {
    let sf = replay(
        "https://sourceforge.net/projects/a/files/",
        &[(
            "/projects/a/files/",
            r#"<tr title="one.zip" class="file"><td headers="files_size_h">2 KB</td></tr>net.sf.files = {"f":{"name":"one.zip","downloadable":true,"download_url":"/projects/a/files/one.zip/download"},"g":{"url":"/projects/a/files/folder/","downloadable":false}};"#,
        )],
        &Options::default(),
    )?;
    assert_eq!(sf.items.len(), 2);
    assert_eq!(sf.items[0].size, Some(2048));
    assert_eq!(sf.items[0].url.host_str(), Some("sourceforgedecrypted.net"));
    let db = replay(
        "https://moddb.com/mods/test",
        &[(
            "/mods/test/downloads",
            r#"<a href="/mods/test/downloads/file">A</a><a href="/mods/test/downloads/feed">bad</a>"#,
        )],
        &Options::default(),
    )?;
    assert_eq!(db.items.len(), 1);
    let nexus = replay(
        "https://nexusmods.com/test/mods/9",
        &[(
            "/test/mods/9",
            r#"<meta property="og:title" content="Title">game_id = 2<div class="file-category-header"><h2>Main</h2></div><dt id="file-expander-header-5" data-size="3"></dt><dd data-id="5" data-url="mod.zip"></dd>"#,
        )],
        &Options::default(),
    )?;
    assert_eq!(nexus.items[0].size, Some(3072));
    assert_eq!(nexus.items[0].subdir.as_deref(), Some("test/Title/Main"));
    Ok(())
}

#[test]
fn projects_and_deviations() -> Check {
    assert!(is_container(&Url::parse(
        "https://ada.deviantart.com/art/Sun-1"
    )?));
    let project = replay(
        "https://u.artstation.com/projects/A1",
        &[],
        &Options::default(),
    )?;
    let out = replay(
        project.items[0].url.as_str(),
        &[(
            "/projects/A1.json",
            r#"{"user":{"full_name":"Ada"},"title":"Sun","assets":[{"id":1,"image_url":"https://img.test/large/a.jpg","width":3000}]}"#,
        )],
        &Options::default(),
    )?;
    assert_eq!(out.items[0].name.as_deref(), Some("Ada_Sun_1.jpg"));
    assert_eq!(out.items[0].url.path(), "/4k/a.jpg");
    let art = replay(
        "https://deviantart.com/ada/gallery/all",
        &[
            ("/ada/gallery/all", "window.__CSRF_TOKEN__ = 'example';"),
            (
                "/_puppy/dashared/gallection/contents q:offset=0 q:all_folder=true",
                r#"{"results":[{"deviation":{"url":"/ada/art/Sun-1"}}]}"#,
            ),
        ],
        &Options::default(),
    )?;
    let short = replay(
        "https://fav.me/s1",
        &[
            ("/s1", "redirect:https://deviantart.com/ada/art/Sun-1"),
            ("/ada/art/Sun-1", ""),
        ],
        &Options::default(),
    )?;
    assert_eq!(
        short.items,
        art.items
            .iter()
            .cloned()
            .map(|e| e.with_package(None))
            .collect::<Vec<_>>()
    );
    Ok(())
}

#[test]
fn albums_and_galleries() -> Check {
    let flickr = replay(
        "https://flickr.com/photos/u/albums/1",
        &[
            (
                "/photos/u/albums/1",
                r#"root.YUI_config.flickr.api.site_key = "public""#,
            ),
            (
                "/services/rest q:method=flickr.photosets.getInfo",
                r#"{"photoset":{"title":{"_content":"Park"}}}"#,
            ),
            (
                "/services/rest q:method=flickr.photosets.getPhotos q:photoset_id=1",
                r#"{"photoset":{"pages":1,"photo":[{"id":"22","title":"Leaf"}]}}"#,
            ),
        ],
        &Options::default(),
    )?;
    assert_eq!(flickr.package.as_deref(), Some("Park"));
    assert_eq!(flickr.items[0].url.path(), "/photos/u/22/in/album-1/");
    let px = replay(
        "https://500px.com/p/u/galleries/park",
        &[
            (
                "/v1/users/search q:term=u",
                r#"{"users":[{"username":"U","id":1}]}"#,
            ),
            ("/v1/users/1/galleries/park", r#"{"id":2,"name":"Park"}"#),
            (
                "/v1/users/1/galleries/2/items q:page=1",
                r#"{"total_pages":1,"photos":[{"id":3,"name":"Leaf"}]}"#,
            ),
        ],
        &Options::default(),
    )?;
    assert_eq!(px.items[0].name.as_deref(), Some("U - Leaf - 3.jpg"));
    Ok(())
}

#[test]
fn cancelled_before_fetch() -> Check {
    let cancel = CancelToken::default();
    cancel.cancel();
    assert_eq!(
        crawl(
            &Url::parse("https://archive.org/details/test")?,
            &Options::default(),
            &cancel
        ),
        Err(Error::Cancelled)
    );
    Ok(())
}

#[test]
fn video_redirect_and_user_listing() -> Check {
    let video = replay(
        "https://v.redd.it/abc",
        &[
            (
                "/video/abc",
                "redirect:https://www.reddit.com/r/test/comments/xy/topic/",
            ),
            (
                "/comments/xy/.json",
                r#"[{"data":{"children":[{"data":{"url":"https://v.redd.it/abc"}}]}}]"#,
            ),
        ],
        &Options::default(),
    )?;
    assert_eq!(video.items[0].url.as_str(), "https://v.redd.it/abc");
    let user = replay(
        "https://reddit.com/u/a",
        &[(
            "/user/a/submitted.json q:raw_json=1",
            r#"{"data":{"children":[{"data":{"url":"https://i.redd.it/image.png"}}]}}"#,
        )],
        &Options::default(),
    )?;
    assert_eq!(user.items[0].url.as_str(), "https://i.redd.it/image.png");
    Ok(())
}

#[test]
fn search_cursor_and_mod_mirror() -> Check {
    let search = replay(
        "https://archive.org/search?query=box",
        &[
            (
                "/services/search/v1/scrape q:cursor=a",
                r#"{"items":[{"identifier":"second"}]}"#,
            ),
            (
                "/services/search/v1/scrape q:q=box",
                r#"{"items":[{"identifier":"first"}],"cursor":"a"}"#,
            ),
        ],
        &Options::default(),
    )?;
    assert_eq!(search.items.len(), 2);
    assert_eq!(search.items[1].url.path(), "/details/second");
    let db = replay(
        "https://moddb.com/games/g/downloads/release",
        &[
            (
                "/games/g/downloads/release",
                r#"<div id="downloads45report">"#,
            ),
            (
                "/downloads/start/45/all",
                r#"<a href="/downloads/mirror/123">Mirror</a>"#,
            ),
        ],
        &Options::default(),
    )?;
    assert_eq!(db.items[0].url.host_str(), Some("moddbdecrypted.com"));
    Ok(())
}
