use jd_exactmath::{Overflow, add_i32, add_i64, multiply, narrow, subtract_i32, subtract_i64};

#[test]
fn signed_products_are_exact_in_both_orders() {
    for (x, y, result) in [
        (i64::MIN, 0, Ok(0)),
        (i64::MIN, 1, Ok(i64::MIN)),
        (i64::MIN, -1, Err(Overflow::Long)),
        (i64::MIN / 2, 2, Ok(i64::MIN)),
        (i64::MIN / 2 - 1, 2, Err(Overflow::Long)),
        (3_037_000_499, 3_037_000_499, Ok(9_223_372_030_926_249_001)),
        (3_037_000_500, 3_037_000_500, Err(Overflow::Long)),
    ] {
        assert_eq!(multiply(x, y), result);
        assert_eq!(multiply(y, x), result);
    }
}

#[test]
fn narrowing_has_distinct_failures_from_int_arithmetic() {
    let low = i64::from(i32::MIN);
    let high = i64::from(i32::MAX);
    assert_eq!(narrow(low), Ok(i32::MIN));
    assert_eq!(narrow(high), Ok(i32::MAX));
    assert_eq!(narrow(low - 1), Err(Overflow::Narrowing));
    assert_eq!(narrow(high + 1), Err(Overflow::Narrowing));
    assert_eq!(Overflow::Narrowing.to_string(), "int overflow");
    assert_eq!(Overflow::Integer.to_string(), "integer overflow");
    assert_eq!(Overflow::Long.to_string(), "long overflow");
}

#[test]
fn int_overloads_match_wide_arithmetic() {
    let values = [i32::MIN, i32::MIN + 1, -1, 0, 1, i32::MAX - 1, i32::MAX];
    let exact = |n| i32::try_from(n).map_err(|_| Overflow::Integer);
    for x in values {
        for y in values {
            let (a, b) = (i64::from(x), i64::from(y));
            assert_eq!(add_i32(x, y), exact(a + b));
            assert_eq!(subtract_i32(x, y), exact(a - b));
        }
    }
}

#[test]
fn long_overloads_match_wide_arithmetic() {
    let values = [i64::MIN, i64::MIN + 1, -1, 0, 1, i64::MAX - 1, i64::MAX];
    let exact = |n| i64::try_from(n).map_err(|_| Overflow::Long);
    for x in values {
        for y in values {
            let (a, b) = (i128::from(x), i128::from(y));
            assert_eq!(add_i64(x, y), exact(a + b));
            assert_eq!(subtract_i64(x, y), exact(a - b));
        }
    }
}
