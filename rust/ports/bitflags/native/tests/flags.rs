use jd_bitflags::{contains_all, contains_none, contains_some, remove_from_set};

#[test]
fn empty_flags_satisfy_both_universal_checks() {
    for mask in [0, 13, -1] {
        assert!(contains_all(mask, &[]));
        assert!(contains_none(mask, &[]));
        assert!(!contains_some(mask, &[]));
    }
}

#[test]
fn each_flag_needs_overlap_not_full_containment() {
    assert!(contains_all(1, &[3, 5, 3]));
    assert!(!contains_all(1, &[3, 4]));
    assert!(contains_some(1, &[4, 3]));
    assert!(!contains_none(1, &[4, 3]));
    assert!(contains_none(9, &[4, 2]));
}

#[test]
fn zero_never_matches_and_sign_is_a_bit() {
    assert!(!contains_all(-1, &[0]));
    assert!(contains_none(-1, &[0]));
    assert!(contains_some(i32::MIN, &[0, -1]));
    assert!(contains_all(i32::MIN, &[-1, i32::MIN]));
    assert!(contains_none(i32::MAX, &[i32::MIN]));
}

#[test]
fn removal_only_clears_selected_bits_across_the_full_long() {
    assert_eq!(remove_from_set(13, 5), 8);
    assert_eq!(remove_from_set(9, 6), 9);
    assert_eq!(remove_from_set(-1, i64::MIN), i64::MAX);
    assert_eq!(remove_from_set(-1, 1 << 32), -4_294_967_297);
    assert_eq!(remove_from_set(i64::MIN, -1), 0);
}
