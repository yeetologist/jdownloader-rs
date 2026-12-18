#![forbid(unsafe_code)]

pub fn to_ascii(domain: Option<String>) -> Result<Option<String>, String> {
    domain
        .as_deref()
        .map(jd_punycode::to_ascii)
        .transpose()
        .map_err(|error| match error {
            jd_punycode::Overflow => "ArithmeticException: Punycode overflow".into(),
        })
}

pub fn is_ascii(s: Option<String>) -> Result<bool, String> {
    s.map(|value| value.is_ascii()).ok_or_else(|| {
        "NullPointerException: Cannot invoke \"String.length()\" because \"<parameter1>\" is null".into()
    })
}
