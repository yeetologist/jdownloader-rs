#[must_use]
pub const fn is_email(_mail: Option<&str>) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::is_email;

    #[test]
    fn stub_rejects_even_plausible_addresses() {
        for mail in [
            None,
            Some(""),
            Some("@"),
            Some("a@example.org"),
            Some("δοκιμή+tag@example.org"),
        ] {
            assert!(!is_email(mail));
        }
    }
}
