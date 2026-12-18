const POWERS: [i32; 7] = [1, 26, 676, 17_576, 456_976, 11_881_376, 308_915_776];
const FIRST: i32 = 97;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    TooLarge { maximum: i32 },
    NegativeWidth,
    ArrayLimit,
    Allocation,
}

fn place(exponent: usize) -> i32 {
    POWERS.get(exponent).copied().unwrap_or(i32::MAX)
}

pub fn parse(segment: impl IntoIterator<Item = u16>) -> i32 {
    let units: Vec<_> = segment.into_iter().collect();
    let mut remaining = units.len();
    let mut result = 0_i32;
    for unit in units {
        remaining -= 1;
        let digit = i32::from(unit) - FIRST;
        result = if remaining >= POWERS.len() {
            match digit.signum() {
                -1 => i32::MIN,
                1 => i32::MAX,
                _ if remaining >= 218 => 0,
                _ => result,
            }
        } else {
            let sum = i64::from(result) + i64::from(digit) * i64::from(place(remaining));
            i32::try_from(sum).unwrap_or(if sum < 0 { i32::MIN } else { i32::MAX })
        };
    }
    result
}

#[doc = include_str!("../suffix.md")]
pub fn suffix(mut value: i32, width: i32) -> Result<Vec<u16>, Error> {
    let length = usize::try_from(width);
    let maximum = length.map_or(0, place);
    if value > maximum {
        return Err(Error::TooLarge { maximum });
    }
    let length = length.map_err(|_| Error::NegativeWidth)?;
    if width > i32::MAX - 2 {
        return Err(Error::ArrayLimit);
    }
    let mut units = Vec::new();
    units
        .try_reserve_exact(length)
        .map_err(|_| Error::Allocation)?;
    for exponent in (0..length).rev() {
        let divisor = place(exponent);
        let letter = FIRST.wrapping_add(value / divisor);
        value %= divisor;
        let [lo, hi, ..] = letter.to_le_bytes();
        units.push(u16::from_le_bytes([lo, hi]));
    }
    Ok(units)
}
