use jd_form::chain::{Chain, Error, MAX_REDIRECTS};
use jd_form::redirect::Method;

const START: &str = "https://start.invalid/a/b?x=1";

fn chain(method: Method) -> Result<Chain, Error> {
    Chain::new(method, START)
}

fn snapshot(chain: &Chain) -> (Method, String, u32) {
    (chain.method(), chain.url().to_owned(), chain.redirects())
}

#[test]
fn starts_with_validated_url() {
    let chain = chain(Method::Get).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(chain.method(), Method::Get);
    assert_eq!(chain.url(), START);
    assert_eq!(chain.redirects(), 0);
}

#[test]
fn rejects_invalid_start() {
    for url in [
        "ftp://start.invalid/",
        "https://user:pw@start.invalid/",
        "relative/path",
        "https://start.invalid/a b",
    ] {
        assert!(matches!(
            Chain::new(Method::Get, url),
            Err(Error::Destination(_))
        ));
    }
}

#[test]
fn strips_start_fragment() {
    let chain = Chain::new(Method::Get, "https://start.invalid/p#frag")
        .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(chain.url(), "https://start.invalid/p");
}

#[test]
fn resolves_relative_location() {
    let mut chain = chain(Method::Get).unwrap_or_else(|error| panic!("{error}"));
    let step = chain
        .follow(302, "../c?y=2")
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        step,
        Some((Method::Get, "https://start.invalid/c?y=2".to_owned()))
    );
    assert_eq!(chain.url(), "https://start.invalid/c?y=2");
    assert_eq!(chain.redirects(), 1);
    let step = chain.follow(301, "/d").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        step,
        Some((Method::Get, "https://start.invalid/d".to_owned()))
    );
    let step = chain
        .follow(303, "http://other.invalid:8080/e")
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        step,
        Some((Method::Get, "http://other.invalid:8080/e".to_owned()))
    );
    assert_eq!(chain.redirects(), 3);
}

#[test]
fn same_url_post_to_get_is_not_cycle() {
    let mut chain = chain(Method::Post).unwrap_or_else(|error| panic!("{error}"));
    let step = chain.follow(302, START).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(step, Some((Method::Get, START.to_owned())));
    assert_eq!(chain.method(), Method::Get);
    let before = snapshot(&chain);
    assert_eq!(chain.follow(302, START), Err(Error::Cycle));
    assert_eq!(snapshot(&chain), before);
}

#[test]
fn temporary_redirect_keeps_method() {
    let mut chain = chain(Method::Post).unwrap_or_else(|error| panic!("{error}"));
    let step = chain.follow(307, "/next").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        step,
        Some((Method::Post, "https://start.invalid/next".to_owned()))
    );
    let step = chain.follow(308, "/last").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        step,
        Some((Method::Post, "https://start.invalid/last".to_owned()))
    );
    let before = snapshot(&chain);
    assert_eq!(chain.follow(307, START), Err(Error::Cycle));
    assert_eq!(snapshot(&chain), before);
}

#[test]
fn head_stays_head() {
    let mut chain = chain(Method::Head).unwrap_or_else(|error| panic!("{error}"));
    let step = chain.follow(302, "/h").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        step,
        Some((Method::Head, "https://start.invalid/h".to_owned()))
    );
}

#[test]
fn fragments_do_not_defeat_cycle_detection() {
    let mut chain = chain(Method::Get).unwrap_or_else(|error| panic!("{error}"));
    let step = chain
        .follow(302, "/p#one")
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        step,
        Some((Method::Get, "https://start.invalid/p".to_owned()))
    );
    let before = snapshot(&chain);
    assert_eq!(chain.follow(302, "/p#two"), Err(Error::Cycle));
    assert_eq!(
        chain.follow(302, "https://start.invalid/a/b?x=1#z"),
        Err(Error::Cycle)
    );
    assert_eq!(snapshot(&chain), before);
}

#[test]
fn detects_longer_loops() {
    let mut chain = chain(Method::Get).unwrap_or_else(|error| panic!("{error}"));
    assert!(chain.follow(302, "/one").is_ok());
    assert!(chain.follow(302, "/two").is_ok());
    let before = snapshot(&chain);
    assert_eq!(chain.follow(302, "/one"), Err(Error::Cycle));
    assert_eq!(snapshot(&chain), before);
}

#[test]
fn allows_twenty_one_and_rejects_twenty_second() {
    assert_eq!(MAX_REDIRECTS, 21);
    let mut chain = chain(Method::Get).unwrap_or_else(|error| panic!("{error}"));
    for index in 1..=21 {
        let step = chain
            .follow(302, &format!("/hop{index}"))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            step,
            Some((Method::Get, format!("https://start.invalid/hop{index}")))
        );
    }
    assert_eq!(chain.redirects(), 21);
    let before = snapshot(&chain);
    assert_eq!(chain.follow(302, "/hop22"), Err(Error::Limit));
    assert_eq!(snapshot(&chain), before);
}

#[test]
fn rejects_invalid_locations_without_mutation() {
    let mut chain = chain(Method::Post).unwrap_or_else(|error| panic!("{error}"));
    let before = snapshot(&chain);
    for (status, location) in [
        (200, "/x"),
        (302, "ftp://start.invalid/x"),
        (302, "javascript:alert(1)"),
        (302, "data:text/plain,hello"),
        (302, "https:missing-authority"),
        (302, "https://user@start.invalid/x"),
        (302, "https://start.invalid:0/x"),
        (302, "https://start.invalid:70000/x"),
        (302, "https://[/x"),
        (999, "/x"),
        (-1, "/x"),
    ] {
        assert!(
            chain.follow(status, location).is_err(),
            "{status} {location}"
        );
        assert_eq!(snapshot(&chain), before);
    }
}

#[test]
fn non_transition_status_ends_chain() {
    let mut chain = chain(Method::Get).unwrap_or_else(|error| panic!("{error}"));
    let before = snapshot(&chain);
    assert_eq!(chain.follow(305, "/proxy"), Ok(None));
    assert_eq!(snapshot(&chain), before);
}
