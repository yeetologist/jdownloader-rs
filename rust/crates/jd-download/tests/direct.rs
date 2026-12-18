use jd_download::{
    direct::{Direct, Inbox, InboxError},
    plugin::{Error, Plugin, Registry},
};
use jd_form::cancel::CancelToken;
use reqwest::Url;
use std::path::Path;
use tempfile::tempdir;
use turso::Builder;

type Result = std::result::Result<(), Box<dyn std::error::Error>>;

#[test]
fn offline_resolution_preserves_url_and_decodes_only_the_leaf() -> Result {
    assert_eq!(Direct.id(), "direct");
    assert!(Direct.priority() < 0);
    let mut registry = Registry::default();
    registry.register(Box::new(Direct))?;
    for (raw, expected) in [
        (
            "http://host.test:8080/a/b+file%20name.txt",
            "b+file name.txt",
        ),
        ("https://host.test/%2F/%e2%98%83.bin", "☃.bin"),
        ("https://[::1]:8443/日記.zip", "日記.zip"),
        ("https://host.test/a%40b", "a@b"),
    ] {
        let url = Url::parse(raw)?;
        assert!(Direct.matches(&url));
        let plan = registry.resolve(&url, &CancelToken::default())?;
        assert_eq!(plan.url, url);
        assert_eq!(plan.filename.as_deref(), Some(expected));
    }
    Ok(())
}

#[test]
fn unsafe_or_ambiguous_names_require_explicit_output() -> Result {
    for leaf in [
        "",
        "dir/",
        ".hidden",
        "%2Ehidden",
        "%2dflag",
        "../",
        "a%2fb",
        "%5C",
        "a%00b",
        "a%0Ab",
        "x%3Ay",
        "x%3Fy",
        "x%252Fy",
        "%25",
        "%",
        "%2",
        "%ZZ",
        "%FF",
        "NUL.txt",
        "COM1",
        "%20a",
        "a%20",
        "a.",
        "x%E2%80%AEy",
        &"x".repeat(256),
    ] {
        let url = Url::parse(&format!("https://host.test/dir/{leaf}"))?;
        let plan = Direct.resolve(&url, &CancelToken::default())?;
        assert_eq!(plan.filename, None);
        assert_eq!(plan.url, url);
    }
    Ok(())
}

#[test]
fn cancelled_resolution_does_not_produce_a_plan() -> Result {
    let token = CancelToken::default();
    token.cancel();
    assert_eq!(
        Direct.resolve(&Url::parse("http://host.test/file")?, &token),
        Err(Error::Cancelled)
    );
    Ok(())
}

#[tokio::test]
async fn direct_and_inbox_reject_non_durable_urls_without_disclosure() -> Result {
    let dir = tempdir()?;
    let inbox = Inbox::open(&dir.path().join("links.db")).await?;
    for raw in [
        "file:///tmp/example",
        "ftp://host.test/item",
        "data:,item",
        "http://host.test:0/",
        "http://private@host.test/",
        "https://:private@host.test/",
        "https://host.test/?",
        "http://host.test/#",
        "http://host.test/a?key=private",
        "https://host.test/a#private",
    ] {
        let url = Url::parse(raw)?;
        assert!(!Direct.matches(&url));
        assert_eq!(
            Direct.resolve(&url, &CancelToken::default()),
            Err(Error::InvalidUrl)
        );
        let error = inbox
            .insert(&url)
            .await
            .err()
            .ok_or("accepted invalid URL")?;
        assert_eq!(error, InboxError::InvalidUrl);
        assert!(!format!("{error} {error:?}").contains("private"));
    }
    assert_eq!(inbox.list().await?.len(), 0);
    Ok(())
}

#[tokio::test]
async fn insertion_order_and_canonical_deduplication_survive_reopen() -> Result {
    let dir = tempdir()?;
    let path = dir.path().join("links.db");
    let inbox = Inbox::open(&path).await?;
    let first = Url::parse("HTTPS://HOST.test:443/z")?;
    let second = Url::parse("https://host.test/a'b%20c")?;
    let third = Url::parse("https://host.test/Z")?;
    assert!(inbox.insert(&first).await?);
    assert!(inbox.insert(&second).await?);
    assert!(!inbox.insert(&Url::parse("https://host.test/z")?).await?);
    drop(inbox);
    let inbox = Inbox::open(&path).await?;
    assert!(!inbox.insert(&second).await?);
    assert!(inbox.insert(&third).await?);
    assert_eq!(inbox.list().await?, [first, second, third]);
    Ok(())
}

#[tokio::test]
async fn inbox_requires_a_dedicated_local_file() -> Result {
    let dir = tempdir()?;
    std::fs::write(dir.path().join("links.db-wal"), [])?;
    for path in [
        Path::new(":memory:"),
        Path::new("file:example"),
        dir.path(),
        &dir.path().join("links.db"),
    ] {
        assert!(matches!(
            Inbox::open(path).await,
            Err(InboxError::InvalidPath)
        ));
    }
    Ok(())
}

#[tokio::test]
async fn incompatible_schema_and_untrusted_rows_are_rejected() -> Result {
    let dir = tempdir()?;
    let path = dir.path().join("links.db");
    drop(Inbox::open(&path).await?);
    let db = Builder::new_local(path.to_str().ok_or("path")?)
        .build()
        .await?;
    let conn = db.connect()?;
    for raw in [
        "bad",
        "https://host.test/?private",
        "https://HOST.test:443/file",
    ] {
        conn.execute("INSERT INTO inbox_links (url) VALUES (?)", [raw])
            .await?;
        let inbox = Inbox::open(&path).await?;
        assert_eq!(inbox.list().await, Err(InboxError::Corrupt));
        conn.execute("DELETE FROM inbox_links", ()).await?;
    }
    conn.execute("PRAGMA user_version = 3", ()).await?;
    assert!(matches!(
        Inbox::open(&path).await,
        Err(InboxError::InvalidSchema)
    ));
    conn.execute("PRAGMA user_version = 2", ()).await?;
    conn.execute("DROP INDEX inbox_url", ()).await?;
    assert!(matches!(
        Inbox::open(&path).await,
        Err(InboxError::InvalidSchema)
    ));
    Ok(())
}

#[tokio::test]
async fn folders_persist_migrate_and_follow_removal() -> Result {
    use jd_download::direct::InboxError;
    let dir = tempdir()?;
    let path = dir.path().join("links.db");
    let db = Builder::new_local(path.to_str().ok_or("path")?)
        .build()
        .await?;
    let conn = db.connect()?;
    conn.execute(
        "CREATE TABLE inbox_links (id INTEGER PRIMARY KEY CHECK (id > 0), url TEXT NOT NULL) STRICT",
        (),
    )
    .await?;
    conn.execute("CREATE UNIQUE INDEX inbox_url ON inbox_links (url)", ())
        .await?;
    conn.execute("PRAGMA user_version = 1", ()).await?;
    conn.execute(
        "INSERT INTO inbox_links (url) VALUES ('https://host.test/old.bin')",
        (),
    )
    .await?;
    drop(conn);
    let inbox = Inbox::open(&path).await?;
    let a = Url::parse("https://gofile.io/d/A/file/1/x.bin")?;
    let b = Url::parse("https://gofile.io/d/B/file/2/x.bin")?;
    assert!(inbox.insert_in(&a, Some("Album/Disc 1")).await?);
    assert!(inbox.insert_in(&b, Some("Album/Disc 2")).await?);
    assert!(!inbox.insert_in(&a, Some("Other")).await?);
    for bad in ["../x", "/abs", "a//b", ".hidden", "a/", "a\\b", ""] {
        assert_eq!(
            inbox
                .insert_in(&Url::parse("https://host.test/n.bin")?, Some(bad))
                .await,
            Err(InboxError::InvalidFolder),
            "{bad}"
        );
    }
    let reopened = Inbox::open(&path).await?;
    assert_eq!(
        reopened.folders().await?,
        [
            None,
            Some("Album/Disc 1".into()),
            Some("Album/Disc 2".into())
        ]
    );
    jd_download::bulk::remove(&reopened, &[2]).await?;
    assert_eq!(
        reopened.folders().await?,
        [None, Some("Album/Disc 2".into())]
    );
    Ok(())
}
