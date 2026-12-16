use jd_form::{FieldParser, submit::preferred_submit};
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let parser = FieldParser::new()?;
    let html = "<input name=q><button disabled><input type=submit><button name=go value=Go>";
    for _ in 0..6 {
        let mut checksum = 0;
        let start = Instant::now();
        for _ in 0..2000 {
            let parsed = parser.parse_detailed_fields(html);
            let controls: Vec<_> = parsed
                .iter()
                .map(|f| (&f.field, f.is_submit_type()))
                .collect();
            checksum += preferred_submit(&controls, None).ok_or("missing submit")?;
        }
        println!("{checksum} {}", start.elapsed().as_nanos() / 2000);
    }
    Ok(())
}
