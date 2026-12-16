use jd_form::cookiecache::{Cache, Clock, Error, Outcome};
use std::cell::Cell;
use std::rc::Rc;

#[derive(Clone, Default)]
struct Fixed(Rc<Cell<i64>>);

impl Clock for Fixed {
    fn now_ms(&self) -> i64 {
        self.0.get()
    }
}

fn cache(limit: usize) -> (Cache<Fixed>, Fixed) {
    let clock = Fixed::default();
    clock.0.set(1_000_000);
    (Cache::new(clock.clone(), limit), clock)
}

fn names(cache: &Cache<Fixed>, host: &str, path: &str, https: bool) -> Vec<String> {
    cache
        .matching(host, path, https)
        .iter()
        .map(|cookie| format!("{}={}", cookie.key, cookie.value.as_deref().unwrap_or("")))
        .collect()
}

#[test]
fn orders_longer_paths_first_then_insertion() {
    let (mut cache, _) = cache(8);
    let host = "a.example.invalid";
    assert_eq!(
        cache.store(host, "/", true, "r=1; Path=/"),
        Ok(Outcome::Stored)
    );
    assert_eq!(
        cache.store(host, "/", true, "d=1; Path=/docs"),
        Ok(Outcome::Stored)
    );
    assert_eq!(
        cache.store(host, "/", true, "s=1; Path=/"),
        Ok(Outcome::Stored)
    );
    assert_eq!(
        cache.store(host, "/", true, "e=1; Path=/docs/x"),
        Ok(Outcome::Stored)
    );
    assert_eq!(
        names(&cache, host, "/docs/x/y", false),
        ["e=1", "d=1", "r=1", "s=1"]
    );
    assert_eq!(names(&cache, host, "/other", false), ["r=1", "s=1"]);
    assert_eq!(
        names(&cache, "b.example.invalid", "/", false),
        Vec::<String>::new()
    );
}

#[test]
fn replacement_keeps_position_and_updates_value() {
    let (mut cache, _) = cache(8);
    let host = "a.example.invalid";
    cache.store(host, "/", false, "a=1").ok();
    cache.store(host, "/", false, "b=1").ok();
    assert_eq!(cache.store(host, "/", false, "a=2"), Ok(Outcome::Replaced));
    assert_eq!(names(&cache, host, "/", false), ["a=2", "b=1"]);
}

#[test]
fn evicts_by_injected_clock() {
    let (mut cache, clock) = cache(8);
    let host = "a.example.invalid";
    cache.store(host, "/", false, "short=1; Max-Age=1").ok();
    cache.store(host, "/", false, "long=1; Max-Age=10").ok();
    cache.store(host, "/", false, "session=1").ok();
    clock.0.set(1_000_999);
    assert_eq!(
        names(&cache, host, "/", false),
        ["short=1", "long=1", "session=1"]
    );
    clock.0.set(1_001_000);
    assert_eq!(names(&cache, host, "/", false), ["long=1", "session=1"]);
    assert_eq!(cache.len(), 3);
    assert_eq!(cache.evict(), 1);
    clock.0.set(1_010_000);
    assert_eq!(cache.evict(), 1);
    assert_eq!(names(&cache, host, "/", false), ["session=1"]);
}

#[test]
fn max_age_zero_deletes_only_matching_scope() {
    let (mut cache, _) = cache(8);
    let host = "a.example.invalid";
    cache.store(host, "/", false, "a=1; Path=/").ok();
    cache.store(host, "/", false, "a=2; Path=/x").ok();
    cache
        .store(host, "/", false, "a=3; Domain=example.invalid")
        .ok();
    assert_eq!(
        cache.store(host, "/", false, "a=; Path=/x; Max-Age=0"),
        Ok(Outcome::Deleted)
    );
    assert_eq!(names(&cache, host, "/x", false), ["a=1", "a=3"]);
    assert_eq!(
        cache.store(host, "/", false, "zz=; Max-Age=0"),
        Ok(Outcome::Ignored)
    );
    assert_eq!(
        cache.store(
            host,
            "/",
            false,
            "a=; Expires=Thu, 01 Jan 1970 00:00:00 GMT"
        ),
        Ok(Outcome::Deleted)
    );
    assert_eq!(names(&cache, host, "/", false), ["a=3"]);
    assert_eq!(cache.len(), 1);
}

#[test]
fn secure_cookies_are_protected() {
    let (mut cache, _) = cache(8);
    let host = "a.example.invalid";
    assert_eq!(
        cache.store(host, "/", false, "s=1; Secure"),
        Err(Error::Invalid)
    );
    assert_eq!(
        cache.store(host, "/", true, "s=1; Secure"),
        Ok(Outcome::Stored)
    );
    assert_eq!(cache.store(host, "/", false, "s=2"), Err(Error::Protected));
    assert_eq!(
        cache.store(host, "/", false, "s=; Max-Age=0"),
        Err(Error::Protected)
    );
    assert_eq!(names(&cache, host, "/", false), Vec::<String>::new());
    assert_eq!(names(&cache, host, "/", true), ["s=1"]);
    assert_eq!(
        cache.store(host, "/", true, "s=; Secure; Max-Age=0"),
        Ok(Outcome::Deleted)
    );
    assert!(cache.is_empty());
}

#[test]
fn rejects_invalid_and_bounds_capacity() {
    let (mut cache, clock) = cache(2);
    let host = "a.example.invalid";
    assert_eq!(cache.store(host, "/", false, "=x"), Err(Error::Invalid));
    assert_eq!(
        cache.store(host, "/", false, "a=1; Domain=other.invalid"),
        Err(Error::Invalid)
    );
    cache.store(host, "/", false, "a=1; Max-Age=1").ok();
    cache.store(host, "/", false, "b=1").ok();
    assert_eq!(cache.store(host, "/", false, "c=1"), Err(Error::Full));
    assert_eq!(cache.store(host, "/", false, "b=2"), Ok(Outcome::Replaced));
    clock.0.set(1_002_000);
    assert_eq!(cache.store(host, "/", false, "c=1"), Ok(Outcome::Stored));
    assert_eq!(names(&cache, host, "/", false), ["b=2", "c=1"]);
    assert_ne!(Error::Full.to_string(), "");
}
