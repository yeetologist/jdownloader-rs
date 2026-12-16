#![forbid(unsafe_code)]

pub fn main(_args: Option<String>, stdout: &mut String) -> Result<(), String> {
    stdout.push_str(&(0xce & 0x8).to_string());
    stdout.push('\n');
    Ok(())
}

pub fn remove_from_set(set: i64, flags: i64) -> Result<i64, String> {
    Ok(jd_bitflags::remove_from_set(set, flags))
}
