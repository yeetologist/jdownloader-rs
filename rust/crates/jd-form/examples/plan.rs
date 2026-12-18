use jd_form::DocumentParser;
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let parser = DocumentParser::new()?;
    let html = concat!(
        "<form action='../save?q=1&amp;y=2' method=post>",
        "<input name=a value='c d'><input name=a value='x+y'></form>"
    );
    let base = "https://example.invalid/dir/page?p=1";
    for _ in 0..6 {
        let start = Instant::now();
        let mut sum = 0;
        for _ in 0..2000 {
            let forms = parser.forms(html)?;
            let plan = forms
                .first()
                .ok_or("missing form")?
                .plan(Some(base), None, "--jd-test")?;
            sum += plan.url.len() + plan.body.len();
        }
        println!("{sum} {}", start.elapsed().as_nanos() / 2000);
    }
    Ok(())
}
