use rapidfuzz::distance::{levenshtein, osa};

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    NullLetter,
    TooLong,
}

fn units(value: &str) -> Result<Vec<u16>, Error> {
    let encoded: Vec<_> = value.encode_utf16().collect();
    length(&encoded)?;
    Ok(encoded)
}

fn length(encoded: &[u16]) -> Result<i32, Error> {
    i32::try_from(encoded.len()).map_err(|_| Error::TooLong)
}

pub fn damerau_distance(left: Option<&str>, right: Option<&str>) -> Result<i32, Error> {
    let left = units(left.ok_or(Error::NullLetter)?)?;
    let right = units(right.ok_or(Error::NullLetter)?)?;
    i32::try_from(osa::distance(left, right)).map_err(|_| Error::TooLong)
}

pub fn distance(left: Option<&str>, right: Option<&str>) -> Result<i32, Error> {
    let left = left.unwrap_or_default();
    let right = right.unwrap_or_default();
    if left.is_ascii() && right.is_ascii() {
        i32::try_from(left.len().max(right.len())).map_err(|_| Error::TooLong)?;
        return i32::try_from(levenshtein::distance(left.bytes(), right.bytes()))
            .map_err(|_| Error::TooLong);
    }
    let left = units(left)?;
    let right = units(right)?;
    i32::try_from(levenshtein::distance(left, right)).map_err(|_| Error::TooLong)
}

pub fn difference(left: Option<&str>, right: Option<&str>) -> Result<i32, Error> {
    if left == right {
        return Ok(0);
    }
    let edits = distance(left, right)?;
    let (Some(left), Some(right)) = (left, right) else {
        return Ok(edits);
    };
    let longest = left
        .encode_utf16()
        .count()
        .max(right.encode_utf16().count());
    Ok(edits.wrapping_mul(100) / i32::try_from(longest).map_err(|_| Error::TooLong)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_utf16_units() {
        assert_eq!(distance(Some("😀"), Some("")), Ok(2));
        assert_eq!(difference(Some("😀"), Some("😃")), Ok(50));
    }

    #[test]
    fn distinguishes_null_from_empty() {
        assert_eq!(difference(None, None), Ok(0));
        assert_eq!(difference(None, Some("abc")), Ok(3));
        assert_eq!(difference(Some(""), Some("abc")), Ok(100));
        assert_eq!(damerau_distance(None, Some("")), Err(Error::NullLetter));
    }

    #[test]
    fn uses_restricted_transpositions() {
        assert_eq!(damerau_distance(Some("ab"), Some("ba")), Ok(1));
        assert_eq!(distance(Some("ab"), Some("ba")), Ok(2));
        assert_eq!(damerau_distance(Some("CA"), Some("ABC")), Ok(3));
    }
}
