use super::*;
use crate::{hostweb::fixture::Fixture, providers};
use std::{collections::HashSet, path::Path};

fn sample(shape: Shape) -> (&'static str, Option<&'static str>) {
    use Shape::*;
    let path = match shape {
        Standard | International => "/videos/42/sample/",
        All => "/videos/sample-42.html",
        Numeric => "/42/",
        Slug | LooseSlug => return ("/videos/sample/", None),
        Root | Taboo | Arabic | LooseRoot => return ("/sample/", None),
        Dash => "/videos/42-sample",
        Singular => "/video/42/sample",
        Anysex | OptionalId | Php => "/video/42/sample/",
        VideosId => "/videos/42/",
        Cartoon => "/video42/sample/",
        Watch => "/watch/sample-42",
        OptionalSlug => "/video/42",
        VideoId => "/video/42/",
        Mixed => "/42/sample/",
        LeadingId => "/42-sample/",
        PornMovies => return ("/porn-movies/sample/", Some("sample")),
        Nested => "/videos/videos/42/sample/",
        SingularSlug => return ("/video/sample/", None),
        View => "/vid/42/sample/",
        Html => return ("/sample.html", None),
        Short => "/v/42/",
        Sun => "/v/42/sample/",
        ShortSlug => return ("/v/sample/", None),
        Movies => return ("/movies/sample/", None),
        Hyphen => "/video-42/",
        DashHtml => "/videos/42-sample.html",
        Category => "/sample/42",
        VideosHtml => return ("/videos/sample.html", None),
        Tube => return ("/tube/videos/sample/", Some("sample")),
    };
    (path, Some("42"))
}

fn url(raw: &str) -> Url {
    Url::parse(raw).unwrap()
}

#[test]
fn catalog_matches_java_groups_and_caps() {
    let mut domains = HashSet::new();
    let mut classes = HashSet::new();
    assert_eq!(ALL_SITES.len(), 200);
    for site in ALL_SITES {
        classes.insert(site.class);
        assert_eq!(site.domains[0], site.host);
        assert!(site.resumable);
        let cap = match site.class {
            "KvsDemoCom" => 2,
            "AnysexCom"
            | "CrockotubeCom"
            | "KernelVideoSharingFinevidsXxx"
            | "KernelVideoSharingHdzogCom"
            | "KernelVideoSharingMypornhereCom"
            | "KernelVideoSharingSexwebvideoCom"
            | "WatchMdhTo"
            | "XcafeCom"
            | "YourlustCom" => 1,
            _ => providers::DIRECT_MAX_CHUNKS,
        };
        assert_eq!(site.max_chunks, cap);
        assert_eq!(
            site.max_simultaneous_free,
            match site.class {
                "CrockotubeCom" | "Porn00Org" => 1,
                "WhoreshubCom" => 5,
                _ => i32::MAX,
            }
        );
        let (path, id) = sample(site.shape);
        for &host in site.domains {
            assert_eq!(host, host.to_ascii_lowercase());
            assert!(domains.insert(host), "{host}");
            for spec in providers::NATIVE {
                if spec.id != providers::KVS_DEMO.id
                    && spec.id != providers::KVS.id
                    && host != "pornve.com"
                {
                    assert!(!spec.domains.iter().any(|d|providers::on_domain(host,d)||providers::on_domain(d,host)),"{host}");
                }
            }
            let input = url(&format!("http://{host}{path}"));
            assert!(is_file(&input), "{input}");
            assert_eq!(site_host(&input), Some(site.host));
            assert_eq!(is_extra_file(&input), site.host != DOMAINS[0]);
            assert_eq!(
                link_id(&input),
                id.map(|v| format!("{}://{v}", site.host)),
                "{input}"
            );
            let output = canonical(&input).unwrap();
            assert_eq!(output.scheme(), "https");
            assert_eq!(canonical(&output), Some(output.clone()));
            assert_eq!(site_host(&output), Some(site.host));
            if site.dead_domains.contains(&host) && site.host != "pornktube.com" {
                assert_eq!(output.host_str(), Some(site.host));
            }
        }
    }
    assert_eq!(classes.len(), 95);
    assert_eq!(domains.len(), 385);
    assert!(domains.remove(DOMAINS[0]));
    assert_eq!(domains, EXTRA_DOMAINS.iter().copied().collect());
}

#[test]
fn custom_paths_and_invalid_inputs() {
    for raw in [
        "https://pornhits.com/embed.php?id=42",
        "https://vxxx.com/embed-42/",
        "https://frprn.com/videos/42/",
        "https://sunporno.com/videos/42",
        "https://anysex.com/42/",
        "https://hclips.com/videos/test-42/",
    ] {
        let input = url(raw);
        assert_eq!(parse(&input).unwrap().fuid.as_deref(), Some("42"));
        assert_eq!(canonical(&input), Some(input));
    }
    for raw in [
        "https://smutr.com/videos/42/clip/",
        "https://sexalarab.com/login/",
        "https://boundhub.com.bad/embed/42/",
        "https://boundhub.com:8080/embed/42/",
        "https://anyporn.com/video/42/sample/",
        "https://user@boundhub.com/embed/42/",
        "https://thisvid.com/videos/42/sample/",
    ] {
        assert!(!is_file(&url(raw)), "{raw}");
    }
}

fn fixture() -> Fixture {
    Fixture::new(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/kvs"))
}

#[test]
fn standard_embed_api_and_renewal() {
    let fx = fixture();
    let cancel = CancelToken::default();
    let standard = url("https://boundhub.com/videos/422/sample/");
    let info = check_with(&fx, &standard, &cancel).unwrap();
    assert_eq!(info.variants.len(), 3);
    assert_eq!(info.variant.as_deref(), Some("720p"));
    assert_eq!(info.size, Some(4096));
    let file = File::open(&fx, &standard, &cancel).unwrap();
    assert_eq!(file.max_chunks(100), providers::DIRECT_MAX_CHUNKS);
    assert_eq!(file.fetch(&fx, &HeaderMap::new()).unwrap().status(), 200);
    let embed = url("https://anysex.com/embed/23/");
    let file = File::open(&fx, &embed, &cancel).unwrap();
    assert_eq!(file.name(), "Test & Demo.mp4");
    assert_eq!(file.max_chunks(10), 1);
    *file.current.lock().unwrap() = url("https://anysex.com/expired");
    assert_eq!(file.fetch(&fx, &HeaderMap::new()).unwrap().status(), 200);
    assert_eq!(file.current_url().unwrap().path(), "/assets/movie.mp4");
    let api = url("https://txxx.com/videos/1234567/sample/");
    let info = check_with(&fx, &api, &cancel).unwrap();
    assert_eq!(info.name.as_deref(), Some("Fixture.mp4"));
    assert_eq!(info.variant.as_deref(), Some("720p"));
    assert_eq!(info.size, Some(512));
}

#[test]
fn restrictions_and_cross_site_requests() {
    let fx = fixture();
    let cancel = CancelToken::default();
    for (raw, expected) in [
        ("https://ok.xxx/video/17/", Error::Private),
        ("https://smutr.com/v/18/", Error::Missing),
        ("https://tubewolf.com/movies/sample/", Error::Captcha),
        ("https://anysex.com/embed/24/", Error::Request),
        ("https://anysex.com/embed/25/", Error::Unsupported),
    ] {
        assert_eq!(
            File::open(&fx, &url(raw), &cancel).unwrap_err(),
            expected,
            "{raw}"
        );
    }
    assert_eq!(fx.log.lock().unwrap().len(), 5);
}

#[test]
fn player_specific_sources() {
    let fx = fixture();
    let cancel = CancelToken::default();
    for (input, size) in [
        ("https://pornktu.be/view/1234/", 2048),
        ("https://smutr.com/embed/23/", 512),
        ("https://sleazyneasy.com/videos/23/wrapper/", 512),
    ] {
        let info = check_with(&fx, &url(input), &cancel).unwrap();
        assert_eq!(info.size, Some(size), "{input}");
    }
}
