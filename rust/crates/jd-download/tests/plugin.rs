use jd_download::plugin::{Error, Plan, Plugin, Registry};
use jd_form::cancel::CancelToken;
use reqwest::Url;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const INPUT: &str = "https://source.invalid/item?key=private";

#[derive(Default)]
struct Calls {
    matches: AtomicUsize,
    resolves: AtomicUsize,
}

impl Calls {
    fn counts(&self) -> (usize, usize) {
        (
            self.matches.load(Ordering::Relaxed),
            self.resolves.load(Ordering::Relaxed),
        )
    }
}

struct Fake {
    id: &'static str,
    priority: i32,
    matches: bool,
    cancel_match: Option<CancelToken>,
    cancel_resolve: bool,
    output: Option<Result<Plan, Error>>,
    calls: Arc<Calls>,
}

impl Fake {
    fn new(id: &'static str, priority: i32) -> Self {
        Self {
            id,
            priority,
            matches: true,
            cancel_match: None,
            cancel_resolve: false,
            output: None,
            calls: Arc::default(),
        }
    }
}

impl Plugin for Fake {
    fn id(&self) -> &'static str {
        self.id
    }

    fn priority(&self) -> i32 {
        self.priority
    }

    fn matches(&self, _: &Url) -> bool {
        self.calls.matches.fetch_add(1, Ordering::Relaxed);
        if let Some(token) = &self.cancel_match {
            token.cancel();
        }
        self.matches
    }

    fn resolve(&self, url: &Url, token: &CancelToken) -> Result<Plan, Error> {
        self.calls.resolves.fetch_add(1, Ordering::Relaxed);
        if self.cancel_resolve {
            token.cancel();
        }
        self.output.clone().unwrap_or_else(|| {
            Ok(Plan {
                url: url.clone(),
                filename: Some(self.id.to_owned()),
            })
        })
    }
}

#[test]
fn higher_priority_then_lexical_id_wins_in_either_order() -> TestResult {
    let url = Url::parse(INPUT)?;
    let token = CancelToken::default();
    for reversed in [false, true] {
        let mut registry = Registry::default();
        let mut skip = Fake::new("skip", i32::MAX);
        skip.matches = false;
        let skip_calls = Arc::clone(&skip.calls);
        let fallback = Fake::new("a", i32::MIN);
        let fallback_calls = Arc::clone(&fallback.calls);
        let mut plugins = [skip, Fake::new("beta", 1), Fake::new("alpha", 1), fallback];
        if reversed {
            plugins.reverse();
        }
        for plugin in plugins {
            registry.register(Box::new(plugin))?;
        }
        for _ in 0..2 {
            let plan = registry.resolve(&url, &token)?;
            assert_eq!(plan.url, url);
            assert_eq!(plan.filename.as_deref(), Some("alpha"));
        }
        assert_eq!(skip_calls.counts(), (2, 0));
        assert_eq!(fallback_calls.counts(), (0, 0));
    }
    Ok(())
}

#[test]
fn duplicate_is_dropped_without_replacing_original() -> TestResult {
    let mut registry = Registry::default();
    for invalid in ["", " ", "bad\nid"] {
        assert_eq!(
            registry.register(Box::new(Fake::new(invalid, 0))),
            Err(Error::InvalidId)
        );
    }
    let original = Fake::new("same", 0);
    let calls = Arc::clone(&original.calls);
    registry.register(Box::new(original))?;
    let duplicate = Fake::new("same", 100);
    let rejected = Arc::clone(&duplicate.calls);
    assert_eq!(
        registry.register(Box::new(duplicate)),
        Err(Error::DuplicateId)
    );
    assert_eq!(Arc::strong_count(&rejected), 1);
    registry.resolve(&Url::parse(INPUT)?, &CancelToken::default())?;
    assert_eq!(calls.counts(), (1, 1));
    drop(registry);
    assert_eq!(Arc::strong_count(&calls), 1);
    Ok(())
}

#[test]
fn no_match_and_plugin_failure_are_distinct() -> TestResult {
    let mut registry = Registry::default();
    let url = Url::parse(INPUT)?;
    let token = CancelToken::default();
    assert_eq!(registry.resolve(&url, &token), Err(Error::NoMatch));
    let mut skip = Fake::new("skip", 2);
    skip.matches = false;
    registry.register(Box::new(skip))?;
    assert_eq!(registry.resolve(&url, &token), Err(Error::NoMatch));
    let mut failing = Fake::new("fail", 1);
    failing.output = Some(Err(Error::InvalidUrl));
    registry.register(Box::new(failing))?;
    registry.register(Box::new(Fake::new("fallback", 0)))?;
    assert_eq!(registry.resolve(&url, &token), Err(Error::InvalidUrl));
    Ok(())
}

fn with_plan(url: Url, filename: Option<&str>) -> Result<Registry, Error> {
    let mut plugin = Fake::new("rewrite", 1);
    plugin.output = Some(Ok(Plan {
        url,
        filename: filename.map(str::to_owned),
    }));
    let mut registry = Registry::default();
    registry.register(Box::new(plugin))?;
    Ok(registry)
}

#[test]
fn rejects_unsafe_urls_before_dispatch_and_on_return() -> TestResult {
    let token = CancelToken::default();
    let mut registry = Registry::default();
    let plugin = Fake::new("pass", 1);
    let calls = Arc::clone(&plugin.calls);
    registry.register(Box::new(plugin))?;
    for input in [
        "file:///private",
        "ftp://private.invalid/",
        "https://private@source.invalid/",
        "http://user:private@source.invalid/",
        "https://private.invalid:0/",
    ] {
        let unsafe_url = Url::parse(input)?;
        assert_eq!(
            registry.resolve(&unsafe_url, &token),
            Err(Error::InvalidUrl)
        );
        let rewrite = with_plan(unsafe_url, None)?;
        let error = rewrite.resolve(&Url::parse(INPUT)?, &token).unwrap_err();
        assert_eq!(error, Error::InvalidUrl);
        assert!(!format!("{error} {error:?}").contains("private"));
    }
    assert_eq!(calls.counts(), (0, 0));
    Ok(())
}

#[test]
fn validates_filename_and_redacts_plan() -> TestResult {
    let token = CancelToken::default();
    let url = Url::parse(INPUT)?;
    for name in ["", "..", "../private", "dir\\file", "NUL.txt", "bad\0file"] {
        let registry = with_plan(url.clone(), Some(name))?;
        assert_eq!(registry.resolve(&url, &token), Err(Error::InvalidFilename));
    }
    for name in [None, Some("private-文.zip")] {
        let output = Url::parse("http://private.invalid/file?key=private#fragment")?;
        let plan = with_plan(output, name)?.resolve(&url, &token)?;
        assert_eq!(plan.url.as_str(), "http://private.invalid/file?key=private");
        assert_eq!(plan.filename.as_deref(), name);
        assert!(!format!("{plan:?}").contains("private"));
    }
    Ok(())
}

#[test]
fn cancellation_stops_dispatch_at_callback_boundaries() -> TestResult {
    for (before, matching, resolving, expected) in [
        (true, false, false, (0, 0)),
        (false, true, false, (1, 0)),
        (false, false, true, (1, 1)),
    ] {
        let token = CancelToken::default();
        if before {
            token.cancel();
        }
        let mut plugin = Fake::new("cancel", 1);
        plugin.cancel_match = matching.then(|| token.clone());
        plugin.cancel_resolve = resolving;
        let calls = Arc::clone(&plugin.calls);
        let mut registry = Registry::default();
        registry.register(Box::new(plugin))?;
        assert_eq!(
            registry.resolve(&Url::parse(INPUT)?, &token),
            Err(Error::Cancelled)
        );
        assert!(token.is_cancelled());
        assert_eq!(calls.counts(), expected);
    }
    Ok(())
}
