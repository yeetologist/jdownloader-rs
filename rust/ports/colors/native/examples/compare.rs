use jd_colors::{ColorError, hsb, hsb_differences, lab_distance, midpoint, mix, rgb, with_alpha};
use std::io::{self, BufRead};

fn outcome(result: Result<i32, ColorError>) -> String {
    match result {
        Ok(pixel) => pixel.to_string(),
        Err(ColorError::ZeroWeight) => "java.lang.ArithmeticException:_/_by_zero".into(),
        Err(ColorError::InvalidAlpha) => {
            "java.lang.IllegalArgumentException:_Color_parameter_outside_of_expected_range:_Alpha"
                .into()
        }
    }
}

fn main() -> io::Result<()> {
    let mut count = 0;
    for line in io::stdin().lock().lines() {
        let row = line?;
        let mut fields = row.split_whitespace();
        let mut input = [0; 8];
        for n in &mut input {
            *n = fields
                .next()
                .ok_or(io::ErrorKind::UnexpectedEof)?
                .parse()
                .map_err(io::Error::other)?;
        }
        let [a, b, left, right, alpha, red, green, blue] = input;
        let mut actual = vec![
            outcome(with_alpha(a, alpha)),
            outcome(mix(a, b, left, right)),
            midpoint(a, b).to_string(),
        ];
        let channels = [rgb(a), [red, green, blue]];
        for value in channels.into_iter().flat_map(hsb) {
            actual.push(i32::from_ne_bytes(value.to_ne_bytes()).to_string());
        }
        for first in channels {
            let values =
                std::iter::once(lab_distance(first, rgb(b))).chain(hsb_differences(first, rgb(b)));
            for value in values {
                let canonical = if value.is_nan() { f64::NAN } else { value };
                actual.push(i64::from_ne_bytes(canonical.to_ne_bytes()).to_string());
            }
        }
        assert_eq!(actual, fields.collect::<Vec<_>>(), "input: {input:?}");
        count += 1;
    }
    assert_eq!(count, 1090);
    println!("Matched {count} original rows");
    Ok(())
}
