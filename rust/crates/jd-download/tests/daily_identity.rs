use jd_download::{
    collection::identity as collection,
    insights::identity::{
        Evidence, IdentityIndex, IdentityTier, extract_provider_id, normalize_url,
    },
};
use url::Url;

#[test]
fn history_identity_keys_match_collection_identity() -> Result<(), url::ParseError> {
    for raw in [
        "https://pixeldrain.com/u/abc123",
        "https://pixeldrain.com/api/file/abc123",
        "https://pixeldrain.eu.cc/api/file/abc123",
        "https://filester.me/d/AbC123",
        "https://example.test/files/a.bin#part",
        "https://pixeldrain.com/l/list01#item=1",
    ] {
        let url = Url::parse(raw)?;
        assert_eq!(
            extract_provider_id(raw),
            collection::provider_id(&url),
            "{raw}"
        );
        assert_eq!(
            normalize_url(raw),
            Some(collection::normalized_url(&url)),
            "{raw}"
        );
    }
    Ok(())
}

#[test]
fn history_matches_a_collection_provider_identity_recorded_earlier() {
    let mut index = IdentityIndex::new();
    index.insert(Evidence {
        reference: String::from("history:1"),
        url: String::from("https://pixeldrain.com/u/abc123"),
        sha256: None,
        provider_id: extract_provider_id("https://pixeldrain.com/u/abc123"),
        filename: Some(String::from("a.bin")),
        size_bytes: Some(10),
    });
    let report = index.lookup(&Evidence {
        reference: String::from("history:2"),
        url: String::from("https://pixeldrain.com/api/file/abc123"),
        sha256: None,
        provider_id: None,
        filename: Some(String::from("renamed.bin")),
        size_bytes: Some(10),
    });
    assert_eq!(report.duplicates.len(), 1);
    assert_eq!(report.duplicates[0].tier, IdentityTier::ProviderId);
    assert_eq!(report.duplicates[0].key, "pixeldrain.com://abc123");
}
