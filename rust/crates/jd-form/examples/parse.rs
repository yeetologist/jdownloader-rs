use jd_form::FieldParser;
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let parser = FieldParser::new()?;
    let html = "<input name='file' value='a+b'><button name=go>Save</button><select name=mode><option value=1></select>";
    for _ in 0..6 {
        let mut checksum = 0;
        let start = Instant::now();
        for _ in 0..2000 {
            for field in parser.parse_fields(html).fields() {
                checksum += field.key.as_ref().map_or(0, String::len)
                    + field.value.as_ref().map_or(0, String::len);
            }
        }
        println!("{checksum} {}", start.elapsed().as_nanos() / 2000);
    }
    Ok(())
}
