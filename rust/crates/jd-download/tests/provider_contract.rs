#[path = "support/provider_cases.rs"]
mod cases;

#[cfg(test)]
mod contract {
    use super::cases::{CASES, Case, PASSIVE_MEDIA, UNKNOWN};
    use jd_download::{
        collection::{
            CollectedLink, LinkOrigin, ProviderKind,
            clipboard::extract_links_from_mixed,
            identity::{self, Evidence},
        },
        insights::{
            Provider,
            profiles::{HARD_MAX_CHUNKS_DIRECT, ProviderCaps},
        },
        providers::{self, Backend, LinkKind, NATIVE},
        waits,
    };
    use std::collections::BTreeSet;
    use url::Url;

    fn url(raw: &str) -> Url {
        Url::parse(raw).unwrap()
    }

    fn case(label: &str) -> &'static Case {
        CASES.iter().find(|c| c.provider == label).unwrap()
    }

    fn valid(case: &Case) -> impl Iterator<Item = (&'static str, &'static str, LinkKind)> {
        case.files
            .iter()
            .map(|(u, id)| (*u, *id, LinkKind::File))
            .chain(
                case.containers
                    .iter()
                    .map(|(u, id)| (*u, *id, LinkKind::Container)),
            )
    }

    #[test]
    fn every_registered_provider_has_a_complete_disjoint_spec_and_contract_case() {
        let mut labels = BTreeSet::new();
        let mut domains = BTreeSet::new();
        for spec in NATIVE {
            let label = spec.id.label();
            assert!(labels.insert(label), "duplicate provider {label}");
            assert_eq!(providers::spec(spec.id).map(|s| s.id), Some(spec.id));
            assert!(!spec.name.is_empty() && !spec.java.is_empty(), "{label}");
            assert!(!spec.domains.is_empty(), "{label}");
            for domain in spec.domains {
                assert_eq!(*domain, domain.to_ascii_lowercase(), "{label}");
                assert!(domains.insert(*domain), "{domain} claimed twice");
                assert_eq!(providers::host_provider(domain), Some(spec.id), "{domain}");
            }
            assert!(
                (1..=HARD_MAX_CHUNKS_DIRECT).contains(&spec.max_chunks),
                "{label}"
            );
            let case = case(label);
            assert!(
                spec.java.contains(&case.java),
                "{label} must cite {}",
                case.java
            );
            assert_eq!(spec.max_chunks, case.max_chunks, "{label} Java chunk cap");
            assert!(
                !case.files.is_empty() || !case.containers.is_empty(),
                "{label}"
            );
            if spec.features.contains(&providers::Feature::Folders) {
                assert!(!case.containers.is_empty(), "{label}");
            } else {
                assert!(case.containers.is_empty(), "{label} has no folder crawler");
                for (raw, _) in case.files {
                    assert!(!(spec.container)(&url(raw)), "{raw}");
                }
            }
            assert!(
                !case.invalid.is_empty() && !case.aliases.is_empty(),
                "{label}"
            );
        }
        for case in CASES {
            assert!(
                labels.contains(case.provider),
                "{} not registered",
                case.provider
            );
        }
        assert!(!labels.contains("direct") && !labels.contains("media"));
    }

    #[test]
    fn valid_patterns_route_natively_with_one_stable_id_across_every_consumer() {
        for case in CASES {
            for (raw, id, kind) in valid(case) {
                let link = url(raw);
                let route = providers::classify(&link);
                assert_eq!(route.provider.label(), case.provider, "{raw}");
                assert_eq!(
                    (route.kind, route.backend),
                    (kind, Backend::Native),
                    "{raw}"
                );
                assert_eq!(route.id.as_deref(), Some(id), "{raw}");
                assert!(route.explain().contains(case.java), "{raw}");
                assert_eq!(route.max_chunks(), case.max_chunks, "{raw}");
                assert_eq!(ProviderKind::detect(&link), route.provider, "{raw}");
                assert_eq!(Provider::classify(raw).as_str(), case.provider, "{raw}");
                let collected = CollectedLink::from_url(&link, LinkOrigin::Clipboard).unwrap();
                assert_eq!(collected.provider, route.provider, "{raw}");
                assert_eq!(collected.provider_id.as_deref(), Some(id), "{raw}");
                let host = link.host_str().unwrap();
                assert_eq!(
                    providers::host_provider(host),
                    Some(route.provider),
                    "{raw}"
                );
                let tier = identity::provider_id(&link);
                assert_eq!(
                    tier.as_deref(),
                    (kind == LinkKind::File).then_some(id),
                    "{raw}"
                );
                let caps = ProviderCaps::for_provider(route.provider.into());
                assert_eq!(caps.max_connections, case.max_chunks, "{raw}");
            }
        }
    }

    #[test]
    fn aliases_collapse_and_distinct_links_stay_separate() {
        for case in CASES {
            for (a, b) in case.aliases {
                let (ra, rb) = (providers::classify(&url(a)), providers::classify(&url(b)));
                assert_eq!(ra.provider.label(), case.provider, "{a}");
                assert_eq!(
                    (ra.provider, &ra.id, ra.kind),
                    (rb.provider, &rb.id, rb.kind),
                    "{a} {b}"
                );
                assert!(ra.id.is_some(), "{a}");
                let evidence = |raw| Evidence {
                    url: Some(url(raw)),
                    ..Evidence::default()
                };
                if ra.kind == LinkKind::File {
                    let shared = identity::identities(&evidence(a))
                        .into_iter()
                        .filter(|i| identity::identities(&evidence(b)).contains(i))
                        .count();
                    assert!(shared > 0, "{a} {b} share no identity tier");
                }
            }
            for (a, b) in case.distinct {
                let (ra, rb) = (providers::classify(&url(a)), providers::classify(&url(b)));
                assert_eq!(ra.provider.label(), case.provider, "{a}");
                assert_ne!(ra.id, rb.id, "{a} {b}");
                let found =
                    extract_links_from_mixed(&format!("{a}\n{b}"), None, LinkOrigin::Clipboard);
                assert_eq!(found.len(), 2, "{a} {b} collapsed");
            }
        }
    }

    #[test]
    fn invalid_lookalike_and_unknown_links_are_never_trusted_natively() {
        for case in CASES {
            for raw in case.invalid {
                let Ok(link) = Url::parse(raw) else { continue };
                let route = providers::classify(&link);
                assert_ne!(route.provider.label(), case.provider, "{raw}");
                assert_ne!(route.backend, Backend::Native, "{raw}");
            }
        }
        for raw in UNKNOWN {
            let link = url(raw);
            let route = providers::classify(&link);
            assert_eq!(route, providers::Route::direct(), "{raw}");
            assert!(route.explain().contains("DirectHTTP"), "{raw}");
            assert_eq!(route.max_chunks(), HARD_MAX_CHUNKS_DIRECT);
            assert_eq!(
                providers::host_provider(link.host_str().unwrap()),
                None,
                "{raw}"
            );
            assert_eq!(Provider::classify(raw), Provider::Direct, "{raw}");
            assert_eq!(identity::provider_id(&link), None, "{raw}");
        }
    }

    #[test]
    fn media_pages_stay_media_and_passive_hosts_are_routed_media_sites() {
        for raw in PASSIVE_MEDIA {
            let route = providers::classify(&url(raw));
            assert_eq!(
                (route.kind, route.backend),
                (LinkKind::Media, Backend::Media),
                "{raw}"
            );
            assert_eq!(route.id.as_deref(), Some("media:synthetic01"));
        }
        for host in providers::PASSIVE_MEDIA_HOSTS {
            if host == "media.example.test" {
                continue;
            }
            assert!(providers::is_media_site(host), "{host}");
            assert_eq!(providers::passive_provider(host), None, "{host}");
        }
        for host in providers::MEDIA_SITES {
            assert_eq!(providers::host_provider(host), None, "{host}");
        }
    }

    #[test]
    fn host_waits_and_history_use_the_shared_provider_identity() {
        let bunkr = case("bunkr").files[0].0;
        let route = providers::classify(&url(bunkr));
        let wait = waits::status(route.provider, 403).unwrap();
        assert_eq!(wait.wait, std::time::Duration::from_mins(10));
        assert!(waits::status(ProviderKind::Direct, 403).is_none());
        assert_eq!(
            Provider::classify("https://cdn.bunkr.ru/synthetic.bin"),
            Provider::Bunkr
        );
        assert_eq!(
            providers::classify(&url("https://cdn.bunkr.ru/synthetic.bin")).backend,
            Backend::Direct
        );
        assert_eq!(
            Provider::classify("https://pixeldrain.net/api/filesystem/synthetic"),
            Provider::Pixeldrain
        );
        assert_eq!(
            Provider::classify("https://cdn.filester.gg/synthetic.bin"),
            Provider::Filester
        );
    }
}

#[test]
fn synthetic_clipboard_history_and_scheduler_keep_file_identity_across_aliases() {
    use jd_download::{
        collection::clipboard::{
            ClipboardMonitor, ClipboardPollOutcome, CollectionPrefs, SyntheticClipboard,
        },
        insights::{identity, profiles::ProfileStore},
        providers,
    };
    let prefs = CollectionPrefs {
        clipboard_enabled: true,
        ..Default::default()
    };
    let profiles = ProfileStore::default();
    for case in &cases::CASES[5..] {
        for &(first, alias) in case.aliases {
            let a = url::Url::parse(first).unwrap();
            let b = url::Url::parse(alias).unwrap();
            let route = providers::classify(&a);
            if route.kind != providers::LinkKind::File {
                continue;
            }
            let spec = route.spec().unwrap();
            assert_eq!(
                providers::scheduling_host(&a),
                providers::scheduling_host(&b)
            );
            for source in [first, alias] {
                let mut input = SyntheticClipboard::new();
                input.push_text(source);
                let extracted = ClipboardMonitor::new().poll(&mut input, &prefs, 0);
                assert!(
                    matches!(extracted,ClipboardPollOutcome::Extracted(ref links) if links.len()==1 && links[0].provider_id==route.id),
                    "{source}"
                );
                assert_eq!(identity::extract_provider_id(source), route.id);
                let policy = profiles.resolve_for_url(source, 40, 40, 20);
                assert_eq!(policy.effective_connections, case.max_chunks);
                assert_eq!(
                    policy.effective_per_host,
                    spec.max_simultaneous.unwrap_or(40)
                );
            }
        }
    }
}

#[test]
fn provider_domain_limits_follow_file_aliases_and_invalid_authority_never_routes() {
    use jd_download::{
        insights::{Provider, profiles::HostPolicy},
        providers,
    };
    for case in &cases::CASES[5..] {
        for &(first, alias) in case.aliases {
            let mut a = url::Url::parse(first).unwrap();
            let b = url::Url::parse(alias).unwrap();
            let spec = providers::classify(&a).spec().unwrap();
            let limit = HostPolicy {
                host_pattern: spec.domains[0].into(),
                enabled: true,
                speed_bps: None,
                max_simultaneous: Some(1),
                max_connections: None,
            };
            assert!(limit.matches(b.host_str().unwrap(), Provider::classify(alias)));
            assert!(!limit.matches("other.test", Provider::Direct));
            a.set_password(Some("synthetic")).unwrap();
            assert_ne!(providers::classify(&a).backend, providers::Backend::Native);
        }
    }
}
