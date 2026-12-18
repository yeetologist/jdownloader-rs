use jd_download::linkmeta::{Availability, Checksum, Media, Meta, MetaStore};
use url::Url;

#[tokio::test(flavor = "current_thread")]
async fn listing_metadata_round_trips_and_keeps_user_variant() {
    let dir = tempfile::tempdir().unwrap();
    let store = MetaStore::open(&dir.path().join("link_meta.db"))
        .await
        .unwrap();
    let folder = vec!["Synthetic Pack".to_owned()];
    let meta = Meta::listed("gofile", Some("clip 01.mp4".into()), Some(6_694_000_000))
        .with_folder(&folder)
        .with_source(&Url::parse("https://gofile.io/d/Synth21").unwrap())
        .with_checksum("md5", Some("0123456789ABCDEF0123456789abcdef"))
        .online();
    let url = "https://gofile.io/d/Synth21/file/f01/clip%2001.mp4".to_owned();
    assert_eq!(store.put_many(&[(url.clone(), meta)]).await.unwrap(), 1);
    let stored = store.all().await.unwrap().remove(&url).unwrap();
    assert_eq!(stored.name.as_deref(), Some("clip 01.mp4"));
    assert_eq!(stored.size, Some(6_694_000_000));
    assert_eq!(stored.package.as_deref(), Some("Synthetic Pack"));
    assert_eq!(stored.folder.as_deref(), Some("Synthetic Pack"));
    assert_eq!(stored.mime.as_deref(), Some("video/mp4"));
    assert_eq!(stored.availability, Availability::Online);
    assert_eq!(
        stored.checksum,
        Checksum::new("md5", "0123456789abcdef0123456789abcdef")
    );
    assert_eq!(
        stored.source.as_deref(),
        Some("https://gofile.io/d/Synth21")
    );
    let mut edited = stored.clone();
    edited.variant = Some("original".into());
    store.put_many(&[(url.clone(), edited)]).await.unwrap();
    let mut fresh = Meta::listed("gofile", Some("clip 01.mp4".into()), Some(1));
    fresh.availability = Availability::Online;
    store.put_many(&[(url.clone(), fresh)]).await.unwrap();
    let again = store.all().await.unwrap().remove(&url).unwrap();
    assert_eq!(again.variant.as_deref(), Some("original"));
    assert_eq!(again.size, Some(1));
    assert_eq!(again.discovered_ms, stored.discovered_ms);
    store.remove(std::slice::from_ref(&url)).await.unwrap();
    assert_eq!(store.all().await.unwrap().len(), 0);
}

#[tokio::test(flavor = "current_thread")]
async fn secrets_and_unsafe_names_never_persist() {
    let dir = tempfile::tempdir().unwrap();
    let store = MetaStore::open(&dir.path().join("link_meta.db"))
        .await
        .unwrap();
    let signed = Url::parse("https://store1.gofile.io/download/web/x/a.bin?token=secret").unwrap();
    let mut meta = Meta::listed("gofile", Some("../escape".into()), None).with_source(&signed);
    meta.folder = Some("../up".into());
    meta.checksum = Some(Checksum {
        kind: "md5".into(),
        hex: "zz".into(),
    });
    meta.reason = Some("bad\u{7}\nreason".into());
    store
        .put_many(&[("https://a.test/x".into(), meta)])
        .await
        .unwrap();
    let stored = store
        .all()
        .await
        .unwrap()
        .remove("https://a.test/x")
        .unwrap();
    assert!(stored.name.is_none() && stored.source.is_none() && stored.folder.is_none());
    assert!(stored.checksum.is_none());
    assert_eq!(stored.reason.as_deref(), Some("badreason"));
    let raw = std::fs::read(dir.path().join("link_meta.db")).unwrap();
    assert!(!String::from_utf8_lossy(&raw).contains("token=secret"));
}

#[tokio::test(flavor = "current_thread")]
async fn media_items_deduplicate_and_update() {
    let dir = tempfile::tempdir().unwrap();
    let store = MetaStore::open(&dir.path().join("link_meta.db"))
        .await
        .unwrap();
    let mut meta = Meta::listed("media", Some("Demo.mp4".into()), None);
    meta.media = Some(Media {
        extractor: "Synthetic".into(),
        media_id: "m1".into(),
        title: "Demo".into(),
        quality: "best".into(),
        ..Media::default()
    });
    let first = store
        .add_media(
            "synthetic:m1",
            "https://media.example.test/watch?v=m1",
            &meta,
        )
        .await
        .unwrap();
    assert_eq!(first, Some(1));
    assert!(
        store
            .add_media(
                "synthetic:m1",
                "https://media.example.test/watch?v=m1",
                &meta
            )
            .await
            .unwrap()
            .is_none()
    );
    meta.media.as_mut().unwrap().quality = "720p".into();
    assert!(store.update_media(1, &meta).await.unwrap());
    let items = store.media().await.unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].meta.media.as_ref().unwrap().quality, "720p");
    assert_eq!(store.remove_media(&[1, 9]).await.unwrap(), 1);
    assert_eq!(store.media().await.unwrap().len(), 0);
}

#[tokio::test(flavor = "current_thread")]
async fn unknown_schema_and_future_records_are_rejected_safely() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("link_meta.db");
    let store = MetaStore::open(&path).await.unwrap();
    assert!(MetaStore::existing(dir.path()).await.unwrap().is_some());
    let mut future = Meta::listed("direct", Some("a.bin".into()), None);
    future.v = 9;
    store
        .put_many(&[("https://a.test/a.bin".into(), future)])
        .await
        .unwrap();
    assert_eq!(store.all().await.unwrap()["https://a.test/a.bin"].v, 1);
    let other = dir.path().join("other.db");
    std::fs::write(&other, b"").unwrap();
    assert!(
        MetaStore::existing(&dir.path().join("missing"))
            .await
            .unwrap()
            .is_none()
    );
    assert!(MetaStore::open(&dir.path().join("dir/")).await.is_err());
}
