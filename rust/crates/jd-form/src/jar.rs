use crate::setcookie::Cookie;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Jar {
    cookies: Vec<Cookie>,
}

pub(crate) fn same_scope(left: &Cookie, right: &Cookie) -> bool {
    left.key == right.key
        && left.path == right.path
        && left.host_only == right.host_only
        && left.domain.eq_ignore_ascii_case(&right.domain)
}

impl Jar {
    pub fn add(&mut self, cookie: Cookie) {
        let mut candidates = self
            .cookies
            .iter()
            .enumerate()
            .filter(|(_, existing)| same_scope(existing, &cookie));
        let Some((first, _)) = candidates.next() else {
            self.cookies.push(cookie);
            return;
        };
        if !cookie.secure
            && self.cookies.iter().any(|existing| {
                same_scope(existing, &cookie) && existing.secure && !existing.key.is_empty()
            })
        {
            return;
        }
        let mut index = 0;
        self.cookies.retain(|existing| {
            let keep = index == first || !same_scope(existing, &cookie);
            index += 1;
            keep
        });
        if let Some(slot) = self.cookies.get_mut(first) {
            *slot = cookie;
        }
    }

    pub fn remove(&mut self, key: &str) -> bool {
        let before = self.cookies.len();
        self.cookies.retain(|cookie| cookie.key != key);
        if self.cookies.len() == before {
            self.cookies
                .retain(|cookie| !cookie.key.eq_ignore_ascii_case(key));
        }
        self.cookies.len() != before
    }

    pub(crate) fn retain(&mut self, mut keep: impl FnMut(usize) -> bool) {
        let mut index = 0;
        self.cookies.retain(|_| {
            let retained = keep(index);
            index += 1;
            retained
        });
    }

    pub fn clear(&mut self) {
        self.cookies.clear();
    }

    #[must_use]
    pub fn cookies(&self) -> &[Cookie] {
        &self.cookies
    }
}
