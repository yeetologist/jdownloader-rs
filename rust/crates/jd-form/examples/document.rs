use jd_form::DocumentParser;
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let parser = DocumentParser::new()?;
    let html = "<!--<form></form>--><form action='../send?a=1&amp;b=2' method='post'><input name=q><button name=go></form><form action='?p=1'><input name=x></form>";
    let base = "https://example.invalid/dir/page";
    for _ in 0..6 {
        let start = Instant::now();
        let mut sum = 0;
        for _ in 0..2000 {
            for form in parser.forms(html)? {
                sum += form
                    .resolved_action(Some(base))?
                    .ok_or("missing action")?
                    .len()
                    + form.fields.len()
                    + form.encoding.len();
            }
        }
        println!("{sum} {}", start.elapsed().as_nanos() / 2000);
    }
    Ok(())
}
