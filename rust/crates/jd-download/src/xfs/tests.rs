use super::{crawl::crawl, file::check_with, *};
use crate::hostweb::{Api, fixture::Fixture};
use crate::probe::Response;
use http::{HeaderMap, HeaderValue};
use jd_form::cancel::CancelToken;
use std::{io::Read, path::PathBuf};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/xfs")
}

struct Net(Fixture);

impl Net {
    fn new() -> Self {
        Self(Fixture::new(dir()))
    }
}

impl Api for Net {
    fn get(
        &self,
        url: &Url,
        headers: &HeaderMap,
        cookie: Option<HeaderValue>,
    ) -> std::io::Result<Response> {
        self.0.get(url, headers, cookie)
    }

    fn post(
        &self,
        url: &Url,
        headers: &HeaderMap,
        body: String,
        cookie: Option<HeaderValue>,
    ) -> std::io::Result<Response> {
        self.0.post(url, headers, body, cookie)
    }

    fn pause(&self, _: Duration) {}
}

fn url(s: &str) -> Url {
    Url::parse(s).unwrap()
}

fn java(kind: &str) -> Vec<String> {
    std::fs::read_to_string(dir().join("../javafirst-providers.txt"))
        .unwrap()
        .lines()
        .filter_map(|l| l.strip_prefix(&format!("XfsCases {kind} ")))
        .map(str::to_owned)
        .collect()
}

fn field<'a>(row: &'a str, key: &str) -> Option<&'a str> {
    let start = row.find(&format!(" {key}="))? + key.len() + 2;
    let rest = &row[start..];
    let end = [" size=", " linkID="]
        .iter()
        .filter_map(|m| rest.find(m))
        .min()
        .filter(|_| key == "name");
    Some(match end {
        Some(e) => &rest[..e],
        None => rest.split(' ').next().unwrap_or(rest),
    })
}

fn java_error(text: &str) -> Option<Error> {
    if text == "none" {
        return None;
    }
    if text.starts_with("AccountRequiredException") {
        return Some(Error::Premium);
    }
    let status = field(&format!(" {text}"), "status")?.parse::<u64>().ok()?;
    let wait = field(&format!(" {text}"), "wait")?
        .parse::<i64>()
        .unwrap_or(-1);
    let secs = u64::try_from(wait).map_or(300, |w| w / 1000);
    Some(match status {
        16 | 4096 => Error::RateLimited(secs),
        32 => Error::Missing,
        2048 => Error::Unavailable(secs),
        131_072 => Error::Refused,
        _ => Error::Unsupported,
    })
}

#[test]
fn patterns_match_java_except_explicit_ports() {
    let rows = java("pattern");
    assert!(rows.len() >= 40);
    for row in rows {
        let raw = row.split(' ').next().unwrap();
        let parsed = parse(&url(raw));
        let host = field(&row, "host").unwrap();
        let crawler = field(&row, "crawler").unwrap();
        let id = field(&row, "linkID").unwrap();
        if url(raw).port().is_some() {
            assert!(
                parsed.is_none(),
                "{raw}: explicit ports are rejected by design"
            );
            continue;
        }
        match &parsed {
            Some(Resource::File(link)) => {
                assert_eq!(link.site.host, host, "{raw}");
                assert_eq!(crawler, "none", "{raw}");
                assert_eq!(link_id(&url(raw)).as_deref(), Some(id), "{raw}");
            }
            Some(Resource::Folder(folder)) => {
                assert_eq!(host, "none", "{raw}");
                assert!(crawler.starts_with("katfile"), "{raw}");
                assert_eq!(folder.site.host, "katfile.com");
            }
            None => assert_eq!((host, crawler), ("none", "none"), "{raw}"),
        }
    }
}

#[test]
fn policy_matches_java() {
    for row in java("policy") {
        let host = row.split(' ').next().unwrap();
        let site = SITES.into_iter().find(|s| s.host == host).unwrap();
        assert_eq!(field(&row, "domains").unwrap(), site.domains.join(","));
        assert_eq!(field(&row, "resume").unwrap() == "true", site.resumable);
        let chunks = field(&row, "chunks").unwrap();
        assert_eq!(site.max_chunks == 1, chunks == "1", "{host}");
        let max = field(&row, "maxFree").unwrap();
        assert_eq!(
            site.max_simultaneous.map(|m| m.to_string()),
            (max != "-1").then(|| max.to_owned())
        );
        let start = row.find(" content=").unwrap();
        let input = match host {
            "uploadrar.com" => "https://www.uploadrar.net/urfile000001/a%20b.rar.html",
            "katfile.com" => "https://katfile.biz/kffile000001",
            _ => "https://lulu.st/lufile000001",
        };
        let link = link(&url(input)).unwrap();
        assert_eq!(
            field(&row[start..], "content").unwrap(),
            link.content().unwrap().as_str()
        );
        let fallback = &row[row.find(" fallback=").unwrap() + 10..row.find(" linkID=").unwrap()];
        assert_eq!(fallback, link.fallback_name());
        assert_eq!(
            field(&row, "linkID").unwrap(),
            link_id(&url(input)).unwrap()
        );
    }
}

fn expected_info(
    case: &str,
    java: Result<(String, Option<u64>), Error>,
) -> Result<(String, Option<u64>, Option<Error>), Error> {
    match (case, java) {
        ("katfile.com/kfchal000005", _) => Err(Error::Captcha),
        ("uploadrar.com/urmain000007", _) => Err(Error::Unavailable(30 * 60)),
        ("uploadrar.com/urprem000006" | "katfile.com/kfprem000003", Ok((n, s))) => {
            Ok((n, s, Some(Error::Premium)))
        }
        (_, Ok((n, s))) => Ok((n, s, None)),
        (_, Err(e)) => Err(e),
    }
}

#[test]
fn link_checks_match_java_with_restrictions_surfaced() {
    let rows = java("info");
    assert_eq!(rows.len(), 12);
    for row in rows {
        let case = row.split(' ').next().unwrap();
        let java = match field(&row, "status") {
            Some("TRUE") => {
                let size = field(&row, "size").unwrap().parse::<i64>().unwrap();
                Ok((
                    field(&row, "name").unwrap().to_owned(),
                    u64::try_from(size).ok(),
                ))
            }
            _ => Err(java_error(&row[row.find("error=").unwrap() + 6..]).unwrap()),
        };
        let api = Net::new();
        let got = check_with(
            &api,
            &url(&format!("https://{case}")),
            &CancelToken::default(),
        )
        .map(|i| (i.name.unwrap_or_default(), i.size, i.restriction));
        assert_eq!(got, expected_info(case, java), "{case}");
    }
}

fn read_all(mut response: Response) -> Vec<u8> {
    let mut out = Vec::new();
    response.body_mut().read_to_end(&mut out).unwrap();
    out
}

#[test]
fn downloads_follow_java_flows() {
    let rows = java("flow");
    assert_eq!(rows.len(), 8);
    for row in rows {
        let case = row.split(' ').next().unwrap();
        let api = Net::new();
        let opened = File::open(
            &api,
            &url(&format!("https://{case}")),
            &CancelToken::default(),
        );
        let expected = field(&row, "dl")
            .or_else(|| field(&row, "official"))
            .filter(|d| d.starts_with("https://"));
        let error = row
            .find(" error=")
            .map(|i| java_error(&row[i + 7..]).unwrap());
        match (expected, error) {
            (Some(link), None) => {
                let file = opened.unwrap_or_else(|e| panic!("{case}: {e}"));
                assert_eq!(file.current.lock().unwrap().media.as_str(), link, "{case}");
                let name = &row[row.find(" name=").unwrap() + 6..row.find(" dl0=").unwrap()];
                assert_eq!(Some(name), file.name(), "{case}");
                let body = read_all(file.fetch(&api, &HeaderMap::new()).unwrap());
                assert!(!body.is_empty() && !body.starts_with(b"<"));
            }
            (None, Some(error)) => assert_eq!(opened.unwrap_err(), error, "{case}"),
            (None, None) => {
                let flagged = match row.contains("password=true") {
                    true => Error::Password,
                    false if row.contains("recaptcha=true") => Error::Captcha,
                    false => Error::Unsupported,
                };
                assert_eq!(opened.unwrap_err(), flagged, "{case}");
            }
            (Some(_), Some(_)) => unreachable!(),
        }
    }
}

#[test]
fn error_table_matches_java() {
    let texts: Vec<String> = std::fs::read_to_string(dir().join("error_texts.txt"))
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    for row in java("errors") {
        let index: usize = row.split(' ').next().unwrap().parse().unwrap();
        let html = &texts[index];
        for site in [&UPLOADRAR, &KATFILE, &LULUSTREAM] {
            let start = row.find(&format!("{}={{", site.host)).unwrap() + site.host.len() + 2;
            let part = &row[start..start + row[start..].find('}').unwrap()];
            let get = |k: &str| {
                let marker = if k == "check" {
                    "check=".to_owned()
                } else {
                    format!("; {k}=")
                };
                let s = part.find(&marker).unwrap() + marker.len();
                part[s..].split("; ").next().unwrap().to_owned()
            };
            let ctx = format!("{index} {}", site.host);
            assert_eq!(
                page::check_errors(site, 200, "https://x/y", html).err(),
                java_error(&get("check")),
                "{ctx}"
            );
            assert_eq!(
                Some(page::last_resort(html)),
                java_error(&get("last")),
                "{ctx}"
            );
            assert_eq!(
                page::offline(site, 200, html).to_string(),
                get("offline"),
                "{ctx}"
            );
            assert_eq!(
                page::wait_seconds(site, html).map_or_else(|| "null".to_owned(), |w| w.to_string()),
                get("wait"),
                "{ctx}"
            );
            assert_eq!(page::password(html).to_string(), get("password"), "{ctx}");
        }
    }
    for row in java("code") {
        let (code, rest) = row.split_once(' ').unwrap();
        assert_eq!(
            page::status_error(code.parse().unwrap()),
            java_error(rest),
            "{code}"
        );
    }
    for row in java("server") {
        let (body, rest) = row.split_once(' ').unwrap();
        let text = if body == "error_nofile" {
            body.to_owned()
        } else {
            body.replace('_', " ")
        };
        assert_eq!(page::server_error(&text), java_error(rest), "{body}");
    }
}

fn java_crawl(root: &str) -> Result<Vec<(String, String, i64, String)>, Error> {
    let rows: Vec<String> = java("crawl")
        .into_iter()
        .filter(|r| r.starts_with(&format!("{root} ")))
        .collect();
    if let Some(error) = rows
        .iter()
        .find_map(|r| r.split_once(" error=").map(|(_, e)| e.to_owned()))
    {
        return Err(if error.starts_with("DecrypterRetryException") {
            Error::Empty
        } else if error.starts_with("AccountRequiredException") {
            Error::Account
        } else {
            java_error(&error).unwrap()
        });
    }
    Ok(rows
        .iter()
        .filter_map(|r| {
            let (_, item) = r.split_once(" -> ")?;
            let link = item.split(' ').next()?.to_owned();
            let name = item[item.find(" name=")? + 6..item.find(" size=")?].to_owned();
            let size = item[item.find(" size=")? + 6..item.find(" pkg=")?]
                .parse()
                .ok()?;
            let pkg = item[item.find(" pkg=")? + 5..item.find(" available=")?].to_owned();
            Some((link, name, size, pkg))
        })
        .collect())
}

fn files(rows: &[(String, String, i64, String)]) -> Vec<(String, String, i64, String)> {
    rows.iter().filter(|r| r.1 != "null").cloned().collect()
}

#[test]
fn folders_match_java_with_bounded_recursion() {
    let root = "https://katfile.com/users/synthuser";
    let mut expected = files(&java_crawl(root).unwrap());
    let sub = java_crawl(&format!("{root}/77/Sub_Pack")).unwrap();
    expected.extend(
        files(&sub)
            .into_iter()
            .map(|(l, n, s, p)| (l, n, s, format!("Synth Pack/{p}"))),
    );
    let api = Net::new();
    let got = crawl(&api, &url(root), &CancelToken::default()).unwrap();
    assert!(got.failures.is_empty() && !got.truncated);
    let got: Vec<_> = got
        .entries
        .iter()
        .map(|e| {
            let size = e.size.map_or(-1, |s| i64::try_from(s).unwrap());
            (
                e.stored.to_string(),
                e.name.clone().unwrap(),
                size,
                e.folder.join("/"),
            )
        })
        .collect();
    assert_eq!(got, expected);
    let ids: Vec<_> = crawl(&api, &url(root), &CancelToken::default())
        .unwrap()
        .entries
        .into_iter()
        .map(|e| e.id)
        .collect();
    assert!(ids.iter().all(|i| i.starts_with("katfile.com://kfrow")));
}

#[test]
fn folder_errors_and_partial_failures_match_java() {
    for (path, expected) in [
        ("ghostuser", Error::Missing),
        ("lockeduser", Error::Account),
        ("emptyuser", Error::Empty),
    ] {
        let root = format!("https://katfile.com/users/{path}");
        assert_eq!(java_crawl(&root).unwrap_err(), expected);
        assert_eq!(
            crawl(&Net::new(), &url(&root), &CancelToken::default()).unwrap_err(),
            expected
        );
    }
    let root = "https://katfile.com/users/brokenuser";
    assert_eq!(
        java_crawl(&format!("{root}/90/Gone_Sub")).unwrap_err(),
        Error::Missing
    );
    let got = crawl(&Net::new(), &url(root), &CancelToken::default()).unwrap();
    assert_eq!(files(&java_crawl(root).unwrap()).len(), got.entries.len());
    assert_eq!(
        got.failures,
        vec![Failure {
            url: url(&format!("{root}/90/Gone_Sub")),
            folder: vec!["Broken Pack".to_owned()],
            error: Error::Missing
        }]
    );
}

#[test]
fn cancelled_crawl_and_resolve_stop_before_requests() {
    let cancel = CancelToken::default();
    cancel.cancel();
    let api = Net::new();
    assert_eq!(
        crawl(&api, &url("https://katfile.com/users/synthuser"), &cancel).unwrap_err(),
        Error::Cancelled
    );
    assert_eq!(
        File::open(&api, &url("https://uploadrar.com/urfile000001"), &cancel).unwrap_err(),
        Error::Cancelled
    );
    assert!(api.0.log.lock().unwrap().is_empty());
}

#[test]
fn aliases_dead_domains_and_ids_are_consistent() {
    let forms = [
        "https://uploadrar.com/urfile000001",
        "https://www.uploadrar.net/urfile000001/x.rar.html",
        "https://uploadrar.com/e/urfile000001",
        "https://uploadrar.com/embed-urfile000001.html",
        "https://uploadrar.com/d/urfile000001",
        "https://cloud.getpczone.com/urfile000001",
    ];
    for form in forms {
        assert_eq!(
            link_id(&url(form)).as_deref(),
            Some("uploadrar.com://urfile000001"),
            "{form}"
        );
        assert!(is_site_file(&UPLOADRAR, &url(form)));
        assert!(!is_site_file(&KATFILE, &url(form)));
    }
    assert_eq!(
        canonical(&url("https://lulu.st/lufile000001"))
            .unwrap()
            .as_str(),
        "https://lulustream.com/lufile000001"
    );
    assert_eq!(
        canonical(&url("https://katfile.ws/kffile000001?killcode=1")),
        None
    );
    for bad in [
        "https://uploadrar.com/urfile000001#frag",
        "https://user@uploadrar.com/urfile000001",
        "ftp://uploadrar.com/urfile000001",
        "https://uploadrar.com/",
        "https://katfile.com/users/",
        "https://lulustream.com/e/short",
    ] {
        assert!(parse(&url(bad)).is_none(), "{bad}");
    }
    assert_eq!(
        redact(&url("https://katfile.com/users/synthuser")),
        "katfile.com/folder/…"
    );
}

#[test]
fn renewal_and_html_bodies_never_become_content() {
    let api = Net::new();
    let file = File::open(
        &api,
        &url("https://uploadrar.com/urfile000001"),
        &CancelToken::default(),
    )
    .unwrap();
    file.current.lock().unwrap().media = url("https://s1.uploadrar.com/gone/expired.rar");
    let body = read_all(file.fetch(&api, &HeaderMap::new()).unwrap());
    assert_eq!(body.len(), 4096);
    assert_eq!(file.max_chunks(8), 8.min(UPLOADRAR.max_chunks));
    assert!(file.resumable());
    let kat = File::open(
        &api,
        &url("https://katfile.com/kffile000001"),
        &CancelToken::default(),
    )
    .unwrap();
    assert_eq!((kat.max_chunks(8), kat.resumable()), (1, false));
    kat.current.lock().unwrap().media = url("https://katfile.com/kfgone000002");
    let error = kat.fetch(&api, &HeaderMap::new()).map(|_| ());
    assert!(error.is_ok(), "renewal re-resolves after an HTML body");
    kat.current.lock().unwrap().media = url("https://evil.test/x");
    assert!(kat.fetch(&api, &HeaderMap::new()).is_err());
}

#[test]
fn ranged_requests_resume_from_offset() {
    let api = Net::new();
    let file = File::open(
        &api,
        &url("https://lulustream.com/lufile000001"),
        &CancelToken::default(),
    )
    .unwrap();
    assert_eq!(file.variant(), Some("original 1920x1080"));
    let mut headers = HeaderMap::new();
    headers.insert(http::header::RANGE, HeaderValue::from_static("bytes=4000-"));
    let response = file.fetch(&api, &headers).unwrap();
    assert_eq!(response.status(), http::StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        read_all(response),
        crate::hostweb::fixture::media_bytes(5000)[4000..].to_vec()
    );
}

#[test]
fn non_resumable_sites_restart_instead_of_ranging() {
    let api = Net::new();
    let kat = File::open(
        &api,
        &url("https://katfile.com/kffile000001"),
        &CancelToken::default(),
    )
    .unwrap();
    let mut headers = HeaderMap::new();
    headers.insert(http::header::RANGE, HeaderValue::from_static("bytes=100-"));
    let response = kat.fetch(&api, &headers).unwrap();
    assert_eq!(response.status(), http::StatusCode::OK);
    assert_eq!(read_all(response).len(), 3000);
}

#[test]
fn bounds_and_waits_are_capped() {
    let api = Net::new();
    let session = file::session(&api, &KATFILE, None);
    assert!(matches!(
        super::file::cap_wait(&session, 601),
        Err(Error::RateLimited(601))
    ));
    assert_eq!(
        page::wait_seconds(&KATFILE, "var estimated_time = 50;"),
        Some(5)
    );
    let rows = page::variants(
        r#"<a href="/d/abcdefghijkl_x">x</a><a href="/d/abcdefghijkl_n">n</a>>1280x720, 1.5 GB"#,
    );
    assert_eq!(rows.len(), 2);
    assert_eq!(page::best(&rows).map(|v| v.quality), Some('x'));
}

#[test]
fn my3cloud_dood_matches_java_fixtures() {
    let fx =
        Fixture::new(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/video"));
    let cancel = CancelToken::default();

    let embed = check_with(
        &fx,
        &Url::parse("https://my3cloud.com/e/abc123def456").unwrap(),
        &cancel,
    )
    .unwrap();
    assert_eq!(embed.name.as_deref(), Some("Dood Sample.mp4"));
    assert_eq!(embed.size, None);
    assert_eq!(embed.restriction, None);

    let dl_info = check_with(
        &fx,
        &Url::parse("https://www.my3cloud.com/d/abc123def456").unwrap(),
        &cancel,
    )
    .unwrap();
    assert_eq!(dl_info.name.as_deref(), Some("Dood Sample.mp4"));
    assert_eq!(dl_info.size, Some(13_107_200));

    assert_eq!(
        check_with(
            &fx,
            &Url::parse("https://my3cloud.com/e/offiframe123").unwrap(),
            &cancel,
        )
        .unwrap_err(),
        Error::Missing
    );
    assert_eq!(
        check_with(
            &fx,
            &Url::parse("https://my3cloud.com/e/offtitle1234").unwrap(),
            &cancel,
        )
        .unwrap_err(),
        Error::Missing
    );

    let guarded = check_with(
        &fx,
        &Url::parse("https://my3cloud.com/e/guard1234567").unwrap(),
        &cancel,
    )
    .unwrap();
    assert_eq!(guarded.name.as_deref(), Some("Guarded Clip.mp4"));
    assert_eq!(guarded.restriction, Some(Error::Captcha));
    assert_eq!(
        File::open(
            &fx,
            &Url::parse("https://my3cloud.com/e/guard1234567").unwrap(),
            &cancel,
        )
        .unwrap_err(),
        Error::Captcha
    );

    let file = File::open(
        &fx,
        &Url::parse("https://my3cloud.com/d/abc123def456").unwrap(),
        &cancel,
    )
    .unwrap();
    assert_eq!(file.name(), Some("Dood Sample.mp4"));
    assert_eq!(file.max_chunks(8), 2);
    assert!(file.resumable());
    let resp = file.fetch(&fx, &http::HeaderMap::new()).unwrap();
    assert_eq!(resp.status(), http::StatusCode::OK);
}

#[test]
fn challenge_wins_over_player_and_wait_arithmetic_never_wraps() {
    let sample = r#"<div class="cf-turnstile"></div><video></video>'/pass_md5/example'"#;
    assert_eq!(
        page::check_errors(&MY3CLOUD, 200, "", sample),
        Err(Error::Captcha)
    );
    assert_eq!(
        page::check_errors(
            &KATFILE,
            200,
            "",
            "You have to wait 18446744073709551615 days"
        ),
        Err(Error::RateLimited(u64::MAX))
    );
    assert_eq!(
        page::wait_seconds(
            &UPLOADRAR,
            r#"<span id="seconds">999999999999999999999</span>"#
        ),
        Some(u64::MAX)
    );
}

#[test]
fn catalog_is_disjoint_and_complete() {
    use std::collections::HashSet;
    let mut domains = HashSet::new();
    let mut classes: HashSet<&str> = HashSet::new();
    let native = crate::providers::NATIVE
        .into_iter()
        .filter(|spec| {
            spec.id != crate::providers::XFS.id
                && !SITES.iter().any(|site| site.domains == spec.domains)
        })
        .flat_map(|spec| spec.domains)
        .collect::<HashSet<_>>();
    assert_eq!(ALL_SITES.len(), 373);
    for &site in ALL_SITES {
        assert_eq!(site.domains.first(), Some(&site.host));
        classes.extend(
            site.java
                .iter()
                .take_while(|&&c| c != "XFileSharingProBasic"),
        );
        for &domain in site.domains {
            assert!(domains.insert(domain), "{domain}");
            assert!(!native.contains(&domain), "{domain}");
            assert!(domain.contains('.'));
            assert!(
                domain.split('.').all(|s| !s.is_empty()
                    && s.len() <= 63
                    && !s.starts_with('-')
                    && !s.ends_with('-')
                    && s.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')),
                "{domain}"
            );
            assert_eq!(site_of_host(domain), Some(site));
            assert!(file::hosts(site)(domain));
            assert!(!file::hosts(site)("other.invalid"));
        }
        assert!(
            site.dead
                .iter()
                .chain(site.folder_domains)
                .all(|d| site.domains.contains(d))
        );
    }
    assert!(!file::hosts(site_of_host("takefile.link").unwrap())(
        "vip.takefile.link"
    ));
    assert_eq!(classes.len(), 317);
    assert_eq!(domains.len(), 917);
    assert_eq!(domains, all_domains().collect());
}

#[test]
fn all_catalog_sites_accept_a_file_and_keep_its_identity() {
    for &site in ALL_SITES {
        let prefix = match site.java.first().copied() {
            Some("DigitalsiloCom") => "storage/",
            Some(
                "DoodstreamCom" | "VeevTo" | "FilemoonSx" | "FilelionsTo" | "StreamhideCom"
                | "VinovoTo",
            ) => "e/",
            _ => "",
        };
        for domain in site.domains {
            let input = url(&format!("https://{domain}/{prefix}abc123def456"));
            let normalized = canonical(&input).unwrap_or_else(|| panic!("{input}"));
            assert_eq!(
                site_host(&normalized),
                Some(site.host),
                "{input} -> {normalized}"
            );
            assert_eq!(
                link_id(&normalized),
                Some(format!("{}://abc123def456", site.host))
            );
        }
    }
}

#[test]
fn catalog_matches_anonymous_java_policies() {
    use crate::providers::DIRECT_MAX_CHUNKS as max;
    for (domain, primary, path, chunks, resume, cap, video) in [
        ("api.ddl.to", "ddownload.com", "", 1, true, Some(1), false),
        ("ddl.to", "ddownload.com", "", 1, true, Some(1), false),
        ("usersfiles.com", "send.now", "", 1, true, Some(10), false),
        ("send.cm", "send.now", "", 1, true, Some(10), false),
        ("uploadydl.com", "uploady.io", "", 1, false, Some(1), false),
        ("datanodes.to", "datanodes.to", "", max, true, None, false),
        ("videzz.net", "vidoza.net", "e/", 1, true, Some(5), true),
        ("filemoon.eu", "filemoon.sx", "e/", max, true, None, true),
        ("voe-unblock.com", "voe.sx", "embed-", max, true, None, true),
        ("hexupload.net", "hexload.com", "", 1, true, None, false),
        ("dropapk.to", "drop.download", "", max, true, None, false),
        ("dood.to", "dood.re", "e/", max, true, Some(10), true),
        ("uploadrar.net", "uploadrar.com", "", max, true, None, false),
        ("katfile.co", "katfile.com", "", 1, false, Some(1), false),
        ("lulu.st", "lulustream.com", "embed/", max, true, None, true),
        (
            "my3cloud.com",
            "my3cloud.com",
            "e/",
            2,
            true,
            Some(10),
            true,
        ),
    ] {
        let input = url(&format!("http://www.{domain}/{path}abc123def456"));
        let site = link(&input).unwrap_or_else(|| panic!("{domain}")).site;
        assert_eq!(site_host(&input), Some(primary));
        assert_eq!(link_id(&input), Some(format!("{primary}://abc123def456")));
        assert_eq!(
            (
                site.max_chunks,
                site.resumable,
                site.max_simultaneous,
                site.video()
            ),
            (chunks, resume, cap, video),
            "{domain}"
        );
        let rewritten = matches!(
            domain,
            "api.ddl.to"
                | "usersfiles.com"
                | "uploadydl.com"
                | "filemoon.eu"
                | "dropapk.to"
                | "uploadrar.net"
                | "lulu.st"
        );
        let expected = if domain == "api.ddl.to" {
            "api.ddownload.com"
        } else if rewritten {
            primary
        } else {
            domain
        };
        assert_eq!(
            canonical(&input),
            Some(url(&format!("https://www.{expected}/{path}abc123def456")))
        );
    }
}

#[test]
fn catalog_folder_and_custom_paths() {
    for raw in [
        "datanodes.to/users/example",
        "hotlink.cc/folder/aa-bb",
        "filespace.com/dir/abc",
        "vip.takefile.link/folder/12-ab",
        "file.al/public/1/archive",
        "nelion.me/go/abc",
    ] {
        let input = url(&format!("https://{raw}"));
        assert!(is_folder(&input), "{raw}");
        assert!(!is_file(&input));
        assert_eq!(canonical(&input), Some(input));
    }
    assert_eq!(
        canonical(&url("https://vtube.to/abc123def456")),
        Some(url("https://vtube.network/abc123def456"))
    );
    assert!(!is_folder(&url("https://send.cm/users/example")));
    assert!(!is_file(&url("https://filemoon.sx/abc123def456")));
    assert_eq!(
        link_id(&url("https://filemoon.sx/e/abc12/clip")),
        Some("filemoon.sx://abc12".into())
    );
    assert_eq!(
        link_id(&url("https://voe.sx/e/abc123def456/clip")),
        Some("voe.sx://abc123def456".into())
    );
}

#[test]
fn catalog_resolves_and_fetches_synthetic_files() {
    let net = Net(Fixture::new(dir().join("catalog")));
    let cancel = CancelToken::default();
    for (path, name, resume) in [
        ("ddownload.com/ddtest000001", "archive.zip", true),
        ("uploady.io/uptest000002", "archive.zip", false),
        ("vidoza.net/e/vztest000003", "clip.mp4", true),
    ] {
        let input = url(&format!("https://{path}"));
        let file = File::open(&net, &input, &cancel).unwrap_or_else(|e| panic!("{path} {e}"));
        assert_eq!(file.name(), Some(name));
        assert_eq!(file.resumable(), resume);
        assert_eq!(file.max_chunks(8), 1);
        let mut response = file.fetch(&net, &HeaderMap::new()).unwrap();
        let mut bytes = Vec::new();
        response.body_mut().read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, crate::hostweb::fixture::media_bytes(1024));
    }
    let cross = url("https://ddownload.com/crosshost001");
    assert!(File::open(&net, &cross, &cancel).is_err());
    assert_eq!(
        net.0.log.lock().unwrap().last().unwrap(),
        "GET ddownload.com/crosshost001"
    );
}
