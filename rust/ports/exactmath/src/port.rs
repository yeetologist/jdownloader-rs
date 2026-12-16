#![forbid(unsafe_code)]

fn arithmetic_exception(error: jd_exactmath::Overflow) -> String {
    format!("ArithmeticException: {error}")
}

pub fn multiply_exact(x: i64, y: i64) -> Result<i64, String> {
    jd_exactmath::multiply(x, y).map_err(arithmetic_exception)
}

pub fn cast_exact_to_int(l: i64) -> Result<i64, String> {
    jd_exactmath::narrow(l)
        .map(i64::from)
        .map_err(arithmetic_exception)
}
