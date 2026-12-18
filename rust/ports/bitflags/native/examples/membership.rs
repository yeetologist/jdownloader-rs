use jd_bitflags::{contains_all, contains_none, contains_some};
use std::io::{self, BufRead};

fn main() -> io::Result<()> {
    let invalid = |_| io::Error::from(io::ErrorKind::InvalidData);
    for row in io::stdin().lock().lines() {
        let row = row?;
        let mut fields = row.split_whitespace();
        let mut next = || fields.next().ok_or(io::ErrorKind::InvalidData);
        let mask: i32 = next()?.parse().map_err(invalid)?;
        let expected = [next()?, next()?, next()?];
        let flags = fields
            .map(str::parse)
            .collect::<Result<Vec<i32>, _>>()
            .map_err(invalid)?;
        let actual = [
            contains_all(mask, &flags),
            contains_none(mask, &flags),
            contains_some(mask, &flags),
        ];
        assert_eq!(
            actual.map(|value| if value { "true" } else { "false" }),
            expected,
            "{row}"
        );
    }
    Ok(())
}
