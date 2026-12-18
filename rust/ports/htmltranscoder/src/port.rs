#![forbid(unsafe_code)]

use jd_htmltranscoder::Encoding;

fn transcode(encoding: Encoding, text: Option<String>) -> Result<String, String> {
    text.map(|s| encoding.encode(&s)).ok_or_else(|| {
        r#"NullPointerException: Cannot invoke "String.length()" because "text" is null"#.into()
    })
}

pub fn encode(text: Option<String>) -> Result<String, String> {
    transcode(Encoding::Full, text)
}

pub fn encode_simple(text: Option<String>) -> Result<String, String> {
    transcode(Encoding::Simple, text)
}

pub fn main(_args: serde_json::Value, stdout: &mut String) -> Result<(), String> {
    stdout.push_str(&Encoding::Full.encode("<b>I'm a fat & htmled test</b>"));
    stdout.push('\n');
    Ok(())
}
