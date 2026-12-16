use jd_colors::{
    ColorError, cmyk, cmyk_distance, hsv, lab, max_difference, mean_difference, midpoint, mix,
    pack, rgb, rgb_distance, spread, with_alpha,
};

#[test]
fn packed_channels_ignore_alpha_but_add_unmasked_values() {
    assert_eq!(rgb(-65536), [255, 0, 0]);
    assert_eq!(pack(rgb(-1)), 0xff_ffff);
    assert_eq!(pack([-1, 256, 257]), 257);
    assert_eq!(pack([i32::MAX, i32::MIN, 42]), -65494);
}

#[test]
fn black_has_undefined_inks_unless_pixels_match() {
    let [cyan, magenta, yellow, key] = cmyk(0);
    assert!([cyan, magenta, yellow].into_iter().all(f32::is_nan));
    assert_eq!(key.to_bits(), 100_f32.to_bits());
    assert!(cmyk_distance(0, i32::MIN).is_nan());
    assert_eq!(cmyk_distance(0, 0).to_bits(), 0);
    assert_eq!(
        cmyk(0x12_3456).map(f32::to_bits),
        [79.069_77_f32, 39.534_885, 0.0, 66.274_51].map(f32::to_bits)
    );
}

#[test]
fn lab_uses_java_bias_and_transfer_threshold() {
    assert_eq!(lab([0, 0, 255]), [75, 68, -111]);
    assert_eq!(lab([10, 11, 12]), [8, 0, 0]);
    assert_eq!(lab([23, 24, 25]), [21, 0, 0]);
    assert_eq!(
        lab([i32::MAX, i32::MIN, 42]),
        [59_586_181, 26_864_774, 23_232_882]
    );
}

#[test]
fn hue_can_round_up_to_full_circle() {
    assert_eq!(hsv(0xff_0001), [360, 100, 100]);
    assert_eq!(hsv(0x80_8080), [0, 0, 50]);
    assert_eq!(hsv(0x01_0203), [210, 67, 1]);
}

#[test]
fn metrics_distinguish_norms_and_integer_means() {
    assert_eq!(mean_difference(0, 0x03_0400), 2);
    assert_eq!(max_difference(0, 0x03_0400), 4);
    assert_eq!(rgb_distance(0, 0x03_0400).to_bits(), 5_f64.to_bits());
    assert_eq!(spread(0xff_0000), 170);
}

#[test]
fn weights_and_alpha_preserve_truncation_and_errors() {
    assert_eq!(with_alpha(-1, 50), Ok(0x7fff_ffff));
    assert_eq!(with_alpha(0, 101), Err(ColorError::InvalidAlpha));
    assert_eq!(mix(0, -1, 1, -1), Err(ColorError::ZeroWeight));
    assert_eq!(mix(0xff_0000, 0x00_ff00, 3, 1), Ok(0xbf_3f00));
    assert_eq!(midpoint(-1, 0), 0x7f_7f7f);
}
