use crate::{expiry::cookie_expiry, jar::Jar, setcookie::Cookie};
use std::fmt;

pub trait Clock {
    fn now_ms(&self) -> i64;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Protected,
    Full,
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Invalid => "invalid cookie for origin",
            Self::Protected => "secure cookie cannot be replaced from this origin",
            Self::Full => "cookie cache is full",
        })
    }
}

impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Stored,
    Replaced,
    Deleted,
    Ignored,
}

#[derive(Debug)]
pub struct Cache<C> {
    clock: C,
    limit: usize,
    jar: Jar,
    expiries: Vec<Option<i64>>,
}

fn same_scope(left: &Cookie, right: &Cookie) -> bool {
    left.key == right.key
        && left.path == right.path
        && left.host_only == right.host_only
        && left.domain.eq_ignore_ascii_case(&right.domain)
}

fn live(expiry: Option<i64>, now: i64) -> bool {
    expiry.is_none_or(|at| at >= now)
}

impl<C: Clock> Cache<C> {
    pub fn new(clock: C, limit: usize) -> Self {
        Self {
            clock,
            limit,
            jar: Jar::default(),
            expiries: Vec::new(),
        }
    }

    pub fn store(
        &mut self,
        host: &str,
        path: &str,
        secure: bool,
        header: &str,
    ) -> Result<Outcome, Error> {
        let now = self.clock.now_ms();
        let cookie = crate::setcookie::parse(host, path, secure, header).ok_or(Error::Invalid)?;
        let expiry = cookie_expiry(header, now).ok_or(Error::Invalid)?;
        self.evict();
        let existing = self
            .jar
            .cookies()
            .iter()
            .position(|stored| same_scope(stored, &cookie));
        if let Some(index) = existing {
            let protected = self
                .jar
                .cookies()
                .get(index)
                .is_some_and(|stored| stored.secure && !cookie.secure);
            if protected {
                return Err(Error::Protected);
            }
        }
        let expired = !live(expiry, now);
        match (existing, expired) {
            (None, true) => Ok(Outcome::Ignored),
            (Some(index), true) => {
                self.retain(|position, _| position != index);
                Ok(Outcome::Deleted)
            }
            (Some(index), false) => {
                self.jar.add(cookie);
                if let Some(slot) = self.expiries.get_mut(index) {
                    *slot = expiry;
                }
                Ok(Outcome::Replaced)
            }
            (None, false) if self.jar.cookies().len() >= self.limit => Err(Error::Full),
            (None, false) => {
                self.jar.add(cookie);
                self.expiries.push(expiry);
                Ok(Outcome::Stored)
            }
        }
    }

    pub fn evict(&mut self) -> usize {
        let now = self.clock.now_ms();
        let expiries = self.expiries.clone();
        let before = self.len();
        self.retain(|index, _| expiries.get(index).is_some_and(|at| live(*at, now)));
        before - self.len()
    }

    fn retain(&mut self, keep: impl Fn(usize, &Cookie) -> bool) {
        let mut jar = Jar::default();
        let mut expiries = Vec::new();
        for (index, (cookie, expiry)) in self.jar.cookies().iter().zip(&self.expiries).enumerate() {
            if keep(index, cookie) {
                jar.add(cookie.clone());
                expiries.push(*expiry);
            }
        }
        self.jar = jar;
        self.expiries = expiries;
    }

    #[must_use]
    pub fn matching(&self, host: &str, path: &str, https: bool) -> Vec<&Cookie> {
        let now = self.clock.now_ms();
        let mut found: Vec<&Cookie> = self
            .jar
            .cookies()
            .iter()
            .zip(&self.expiries)
            .filter(|(cookie, expiry)| live(**expiry, now) && cookie.matches(host, path, https))
            .map(|(cookie, _)| cookie)
            .collect();
        found.sort_by_key(|cookie| std::cmp::Reverse(cookie.path.len()));
        found
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.jar.cookies().len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.jar.cookies().is_empty()
    }

    #[must_use]
    pub fn cookies(&self) -> &[Cookie] {
        self.jar.cookies()
    }
}
