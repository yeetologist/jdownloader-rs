use http::{HeaderMap, HeaderValue, header};
use jd_download::{
    attention::{self, Decision, NewAttention, Subject, WorkflowState},
    manual_import::{self, ImportRequest, TrustedDigest},
    providers::{
        Detection, DetectionKind, Restriction,
        detection::{detect_html_challenge, detect_http_restriction},
    },
};

#[test]
fn covers_all_restriction_categories_and_false_positive_guards() {
    let cases: &[(&str, u16, &str, Option<DetectionKind>)] = &[
        (
            "cf_interstitial",
            403,
            "<html><head><title>Just a moment...</title></head><body class='cf-browser-verification'></body></html>",
            Some(DetectionKind::PageChallenge),
        ),
        (
            "embedded_turnstile",
            200,
            r#"<form><div class="cf-turnstile" data-sitekey="0x4AAA"></div></form>"#,
            Some(DetectionKind::Turnstile),
        ),
        (
            "embedded_recaptcha",
            200,
            r#"<form><div class="g-recaptcha" data-sitekey="6LcKey"></div></form>"#,
            Some(DetectionKind::Recaptcha),
        ),
        (
            "embedded_hcaptcha",
            200,
            r#"<form><div class="h-captcha" data-sitekey="hc-123"></div></form>"#,
            Some(DetectionKind::HCaptcha),
        ),
        (
            "image_captcha",
            200,
            r#"<form id="captchaform"><img src="/captchas/x99.jpg"><input name="code"></form>"#,
            Some(DetectionKind::ImageCaptcha),
        ),
        (
            "challenge_with_player_markup",
            200,
            r#"<video src="/v.mp4"></video><div class="cf-turnstile" data-sitekey="0x4AAA"></div>'/pass_md5/abc'"#,
            Some(DetectionKind::Turnstile),
        ),
        (
            "incidental_turnstile_script_only",
            200,
            r#"<html><head><script src="https://challenges.cloudflare.com/turnstile/v0/api.js"></script></head><body><a href="/dl">File</a></body></html>"#,
            None,
        ),
        (
            "incidental_recaptcha_hcaptcha_scripts",
            200,
            r#"<html><head><script src="https://js.hcaptcha.com/1/api.js"></script><script src="https://www.google.com/recaptcha/api.js"></script></head><body>Ordinary page mentioning recaptcha</body></html>"#,
            None,
        ),
        (
            "generic_403_not_captcha",
            403,
            "<html><body><h1>403 Forbidden</h1></body></html>",
            Some(DetectionKind::AccessDenied),
        ),
        (
            "http_401_login",
            401,
            "<html><body>Sign in required</body></html>",
            Some(DetectionKind::Login),
        ),
        (
            "http_404_removed",
            404,
            "<html><body>File not found</body></html>",
            Some(DetectionKind::Removed),
        ),
        (
            "ordinary_page",
            200,
            "<html><body><h1>sample.bin</h1><span>10 MB</span></body></html>",
            None,
        ),
    ];

    for (name, status, html, expected) in cases {
        let detected = detect_http_restriction(*status, None, html).map(|d| d.kind);
        assert_eq!(detected, *expected, "case {name}");
    }

    let mut headers = HeaderMap::new();
    headers.insert(header::RETRY_AFTER, HeaderValue::from_static("1800"));
    let rl = detect_http_restriction(429, Some(&headers), "Too Many Requests").unwrap();
    assert_eq!(rl.kind, DetectionKind::RateLimited);
    assert_eq!(rl.restriction, Restriction::RateLimited);
    assert_eq!(rl.retry_after_secs, Some(1800));

    let dood_turnstile = r#"$.get("/pass?op=validate&gc_response=");<script src="https://challenges.cloudflare.com/turnstile/v0/api.js"></script>"#;
    assert_eq!(
        detect_html_challenge(200, None, None, dood_turnstile).map(|d| d.kind),
        Some(DetectionKind::Turnstile)
    );
}

#[test]
fn attention_restart_expiry_cancellation_and_no_secrets_persisted() {
    let dir = tempfile::tempdir().unwrap();
    for (id, kind) in [
        (1, DetectionKind::PageChallenge),
        (2, DetectionKind::Password),
        (3, DetectionKind::Premium),
        (4, DetectionKind::UnsupportedDynamic),
    ] {
        attention::record(
            dir.path(),
            NewAttention {
                subject: Subject::Job(id),
                provider: "Provider".to_owned(),
                source_url: format!("https://alice:topsecret@example.test/file/{id}#tok=xyz"),
                filename: Some(format!("file_{id}.bin")),
                expected_size: Some(256),
                expected_sha256: None,
                expected_md5: None,
                detection: Detection::from_kind(kind),
                retry_after_ms: None,
                ttl_ms: Some(10_000),
            },
            1_000,
        )
        .unwrap();
    }

    attention::decide(dir.path(), "job:2", Decision::Cancel, 2_000).unwrap();
    attention::decide(dir.path(), "job:3", Decision::Skip, 2_000).unwrap();
    let expired = attention::expire(dir.path(), 20_000).unwrap();
    assert_eq!(expired, 2);

    let reloaded = attention::load(dir.path()).unwrap();
    assert_eq!(
        reloaded.find("job:1").unwrap().workflow,
        WorkflowState::Expired
    );
    assert_eq!(
        reloaded.find("job:2").unwrap().workflow,
        WorkflowState::Cancelled
    );
    assert_eq!(
        reloaded.find("job:3").unwrap().workflow,
        WorkflowState::Skipped
    );
    assert_eq!(
        reloaded.find("job:4").unwrap().workflow,
        WorkflowState::Expired
    );

    let raw = std::fs::read_to_string(dir.path().join(attention::FILE)).unwrap();
    assert!(!raw.contains("topsecret"));
    assert!(!raw.contains("tok=xyz"));
}

#[test]
fn manual_import_md5_and_interrupted_safety() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("md5.bin");
    let dst = dir.path().join("final.bin");
    let data = b"md5-checked-content";
    std::fs::write(&src, data).unwrap();
    let md5_hex = "9563847f69c18738283453864161430a";

    let bad = manual_import::import_file(&ImportRequest {
        source: &src,
        destination: &dst,
        expected_size: Some(data.len() as u64),
        trusted_digest: Some(TrustedDigest::Md5(md5_hex.to_owned())),
        confirmed: false,
    });
    assert!(matches!(
        bad,
        Err(manual_import::Error::DigestMismatch { algorithm: "md5" })
    ));
    assert!(!dst.exists());
    assert_eq!(std::fs::read(&src).unwrap(), data);
}
