use crate::headers::Headers;

pub fn merge(request: &mut Headers, browser: Option<&Headers>, dominant: bool) {
    let Some(browser) = browser else {
        return;
    };
    if dominant {
        request.clear();
    }
    for (key, value) in browser.iter() {
        request.put(key, value);
    }
}
