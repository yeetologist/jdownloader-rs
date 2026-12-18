use bits::Error;
use jd_bitpacking as bits;

#[test]
fn java_overload_round_trips() {
    for word in [
        0_u64,
        u64::MAX,
        1 << 63,
        (1 << 63) - 1,
        0x8000_0000_7fc1_2345,
        0xff80_0000_0000_0001,
        0x8000_ffff_0000_7fff,
        0xd800_0041_dc00_ffff,
    ]
    .map(u64::cast_signed)
    {
        let [hi, lo] = bits::unpack_ints(word);
        assert_eq!(bits::pack_ints(hi, lo), word);
        let [high, low] = bits::unpack_floats(word);
        assert_eq!(bits::pack_floats(high, low), word);
        let shorts = bits::unpack_shorts(word);
        assert_eq!(bits::pack_shorts(shorts), word);
        assert_eq!(bits::pack_short_slice(&shorts), Ok(word));
        let chars = bits::unpack_chars(word);
        assert_eq!(bits::pack_chars(chars), word);
        assert_eq!(bits::pack_char_slice(&chars), Ok(word));
    }
}

#[test]
fn signed_halves_and_float_payloads() {
    assert_eq!(bits::pack_ints(1, -1), 0x0000_0001_ffff_ffff);
    assert_eq!(bits::pack_ints(i32::MIN, 0), i64::MIN);
    assert_eq!(bits::pack_floats(1.0, -2.5), 0x3f80_0000_c020_0000);
    let payload = f32::from_bits(0xffc1_2345);
    let pair = bits::pack_floats(-0.0, payload);
    assert_eq!(pair.cast_unsigned(), 0x8000_0000_ffc1_2345);
    assert_eq!(
        bits::unpack_floats(pair).map(f32::to_bits),
        [0x8000_0000, 0xffc1_2345]
    );
}

#[test]
fn byte_updates_preserve_neighbors() -> Result<(), Error> {
    let bytes = [-128, -1, 1, 2, 3, 4, 5, 127];
    let word = bits::pack_bytes(&bytes)?;
    assert_eq!(word.cast_unsigned(), 0x80ff_0102_0304_057f);
    for (index, &value) in (0..8).zip(&bytes) {
        assert_eq!(bits::byte(word, index)?, value);
        let changed = bits::set_byte(word, index, !value)?;
        assert_eq!(word ^ changed, 0xff << ((7 - index) * 8));
    }
    Ok(())
}

#[test]
fn utf16_units_and_signed_shorts_share_positions() -> Result<(), Error> {
    let chars = [0xd800, 0x0041, 0xdc00, 0xffff];
    let word = bits::pack_chars(chars);
    assert_eq!(word.cast_unsigned(), 0xd800_0041_dc00_ffff);
    assert_eq!(bits::unpack_shorts(word), [-10240, 65, -9216, -1]);
    for (i, value) in (0..4).zip(chars) {
        assert_eq!(bits::char_unit(word, i)?, value);
        assert_eq!(bits::short(word, i)?, value.cast_signed());
        let changed = bits::set_char(word, i, !value)?;
        assert_eq!(changed, bits::set_short(word, i, !value.cast_signed())?);
        assert_eq!(word ^ changed, 0xffff << ((3 - i) * 16));
    }
    Ok(())
}

#[test]
fn rejects_wrong_lengths_and_out_of_range_positions() {
    assert_eq!(bits::pack_bytes(&[0; 7]), Err(Error::ByteLength));
    assert_eq!(bits::pack_short_slice(&[]), Err(Error::ShortLength));
    assert_eq!(bits::pack_char_slice(&[0; 5]), Err(Error::CharLength));
    for index in [i32::MIN, -1, 8, i32::MAX] {
        assert_eq!(bits::byte(-1, index), Err(Error::ByteIndex(index)));
        assert_eq!(bits::set_byte(0, index, 0), Err(Error::ByteIndex(index)));
    }
    for index in [i32::MIN, -1, 4, i32::MAX] {
        assert_eq!(bits::short(0, index), Err(Error::WordIndex(index)));
        assert_eq!(bits::set_short(0, index, 0), Err(Error::WordIndex(index)));
        assert_eq!(bits::char_unit(0, index), Err(Error::WordIndex(index)));
        assert_eq!(bits::set_char(0, index, 0), Err(Error::WordIndex(index)));
    }
}
