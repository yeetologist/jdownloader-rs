use jd_form::{FieldParser, FormPart, form_data};
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let parser = FieldParser::new()?;
    let html = "<input name=q><input type=image name=i x=1 y=2><input type=file name=f><button name=b value=go>";
    for _ in 0..6 {
        let mut checksum = 0;
        let start = Instant::now();
        for _ in 0..2000 {
            let mut fields = parser.parse_detailed_fields(html);
            for parsed in &mut fields {
                if parsed.element_type.is_file() && parsed.field.key.as_deref() == Some("f") {
                    parsed.field.value = Some("synthetic/one.txt".to_owned());
                    parsed.field.disabled = false;
                }
            }
            for part in form_data(&fields, None) {
                checksum += match part {
                    FormPart::Variable { key, value } => {
                        key.len() + value.as_ref().map_or(0, String::len)
                    }
                    FormPart::File(file) => file.key.len() + file.filename.len(),
                };
            }
        }
        println!("{checksum} {}", start.elapsed().as_nanos() / 2000);
    }
    Ok(())
}
