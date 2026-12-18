#![forbid(unsafe_code)]

use jd_bitpacking::{self as bits, Error};

fn exception(error: Error) -> String {
    let class = match error {
        Error::ByteLength | Error::ShortLength | Error::CharLength => "IllegalArgumentException",
        Error::ByteIndex(_) | Error::WordIndex(_) => "IndexOutOfBoundsException",
    };
    format!("{class}: {error}")
}

pub fn get_high_int(packed: i64) -> Result<i64, String> {
    Ok(bits::unpack_ints(packed)[0].into())
}

pub fn get_low_int(packed: i64) -> Result<i64, String> {
    Ok(bits::unpack_ints(packed)[1].into())
}

pub fn get_high_float(packed: i64) -> Result<f64, String> {
    Ok(bits::unpack_floats(packed)[0].into())
}

pub fn get_low_float(packed: i64) -> Result<f64, String> {
    Ok(bits::unpack_floats(packed)[1].into())
}

pub fn pack_bytes(bytes: Option<Vec<i8>>) -> Result<i64, String> {
    bytes
        .as_deref()
        .ok_or(Error::ByteLength)
        .and_then(bits::pack_bytes)
        .map_err(exception)
}

pub fn unpack_bytes(packed: i64) -> Result<Vec<i8>, String> {
    Ok(bits::unpack_bytes(packed).into())
}

pub fn get_byte(packed: i64, index: i32) -> Result<i8, String> {
    bits::byte(packed, index).map_err(exception)
}

pub fn set_byte(packed: i64, index: i32, value: i8) -> Result<i64, String> {
    bits::set_byte(packed, index, value).map_err(exception)
}

pub fn unpack_shorts(packed: i64) -> Result<Vec<i16>, String> {
    Ok(bits::unpack_shorts(packed).into())
}

pub fn get_short(packed: i64, index: i32) -> Result<i16, String> {
    bits::short(packed, index).map_err(exception)
}

pub fn set_short(packed: i64, index: i32, value: i16) -> Result<i64, String> {
    bits::set_short(packed, index, value).map_err(exception)
}
