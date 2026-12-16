#![forbid(unsafe_code)]

fn result(value: Result<i32, jd_distance::Error>) -> Result<i64, String> {
    value.map(i64::from).map_err(|error| match error {
        jd_distance::Error::NullLetter => {
            "IllegalArgumentException: Letter must not be null".into()
        }
        jd_distance::Error::TooLong => "IllegalArgumentException: String too long".into(),
    })
}

pub fn damerau_levenshtein_distance(l1: Option<String>, l2: Option<String>) -> Result<i64, String> {
    result(jd_distance::damerau_distance(l1.as_deref(), l2.as_deref()))
}

pub fn get_levenshtein_distance(s: Option<String>, t: Option<String>) -> Result<i64, String> {
    result(jd_distance::distance(s.as_deref(), t.as_deref()))
}

pub fn get_levenshtein_difference(s: Option<String>, t: Option<String>) -> Result<i64, String> {
    result(jd_distance::difference(s.as_deref(), t.as_deref()))
}
