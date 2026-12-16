use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    ByteLength,
    ShortLength,
    CharLength,
    ByteIndex(i32),
    WordIndex(i32),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ByteLength => f.write_str("Array muss genau 8 Bytes lang sein."),
            Self::ShortLength => f.write_str("Array muss genau 4 Shorts lang sein."),
            Self::CharLength => f.write_str("Array muss genau 4 Chars lang sein."),
            Self::ByteIndex(i) => write!(f, "Index muss zwischen 0 und 7 liegen: {i}"),
            Self::WordIndex(i) => write!(f, "Index muss zwischen 0 und 3 liegen: {i}"),
        }
    }
}

impl std::error::Error for Error {}

#[must_use]
pub fn pack_ints(high: i32, low: i32) -> i64 {
    (i64::from(high) << 32) | i64::from(low.cast_unsigned())
}

#[must_use]
pub fn unpack_ints(packed: i64) -> [i32; 2] {
    let bytes = packed.to_be_bytes();
    let (halves, _) = bytes.as_chunks::<4>();
    [halves[0], halves[1]].map(i32::from_be_bytes)
}

#[must_use]
pub fn pack_floats(high: f32, low: f32) -> i64 {
    pack_ints(high.to_bits().cast_signed(), low.to_bits().cast_signed())
}

#[must_use]
pub fn unpack_floats(packed: i64) -> [f32; 2] {
    unpack_ints(packed).map(|x| f32::from_bits(x.cast_unsigned()))
}

pub fn pack_bytes(bytes: &[i8]) -> Result<i64, Error> {
    let bytes: [i8; 8] = bytes.try_into().map_err(|_| Error::ByteLength)?;
    Ok(i64::from_be_bytes(bytes.map(i8::cast_unsigned)))
}

#[must_use]
pub fn unpack_bytes(packed: i64) -> [i8; 8] {
    packed.to_be_bytes().map(u8::cast_signed)
}

#[must_use]
pub fn pack_chars(chars: [u16; 4]) -> i64 {
    chars
        .into_iter()
        .fold(0, |bits, word| (bits << 16) | i64::from(word))
}

pub fn pack_char_slice(chars: &[u16]) -> Result<i64, Error> {
    Ok(pack_chars(chars.try_into().map_err(|_| Error::CharLength)?))
}

#[must_use]
pub fn unpack_chars(packed: i64) -> [u16; 4] {
    let bytes = packed.to_be_bytes();
    let (words, _) = bytes.as_chunks::<2>();
    std::array::from_fn(|i| u16::from_be_bytes(words[i]))
}

#[must_use]
pub fn pack_shorts(shorts: [i16; 4]) -> i64 {
    pack_chars(shorts.map(i16::cast_unsigned))
}

pub fn pack_short_slice(shorts: &[i16]) -> Result<i64, Error> {
    Ok(pack_shorts(
        shorts.try_into().map_err(|_| Error::ShortLength)?,
    ))
}

#[must_use]
pub fn unpack_shorts(packed: i64) -> [i16; 4] {
    unpack_chars(packed).map(u16::cast_signed)
}

fn slot<T>(array: &mut [T], index: i32, error: fn(i32) -> Error) -> Result<&mut T, Error> {
    usize::try_from(index)
        .ok()
        .and_then(|i| array.get_mut(i))
        .ok_or_else(|| error(index))
}

pub fn byte(packed: i64, index: i32) -> Result<i8, Error> {
    Ok(*slot(&mut unpack_bytes(packed), index, Error::ByteIndex)?)
}

pub fn set_byte(packed: i64, index: i32, value: i8) -> Result<i64, Error> {
    let mut bytes = unpack_bytes(packed);
    *slot(&mut bytes, index, Error::ByteIndex)? = value;
    pack_bytes(&bytes)
}

pub fn char_unit(packed: i64, index: i32) -> Result<u16, Error> {
    Ok(*slot(&mut unpack_chars(packed), index, Error::WordIndex)?)
}

pub fn set_char(packed: i64, index: i32, value: u16) -> Result<i64, Error> {
    let mut chars = unpack_chars(packed);
    *slot(&mut chars, index, Error::WordIndex)? = value;
    Ok(pack_chars(chars))
}

pub fn short(packed: i64, index: i32) -> Result<i16, Error> {
    char_unit(packed, index).map(u16::cast_signed)
}

pub fn set_short(packed: i64, index: i32, value: i16) -> Result<i64, Error> {
    set_char(packed, index, value.cast_unsigned())
}
