use jd_form::extract::Extractor;

fn replay(corpus: &str) -> Result<usize, Box<dyn std::error::Error>> {
    let extractor = Extractor::new()?;
    let mut count = 0;
    for line in corpus.lines().filter(|line| !line.is_empty()) {
        let (html, expected): (String, Vec<String>) = serde_json::from_str(line)?;
        assert_eq!(extractor.forms(&html), expected, "{line}");
        count += 1;
    }
    Ok(count)
}

#[test]
fn recorded() -> Result<(), Box<dyn std::error::Error>> {
    let count = replay(include_str!("../../../fixtures/extract.jsonl"))?;
    assert_eq!(count, 31);
    Ok(())
}

#[test]
fn fresh() -> Result<(), Box<dyn std::error::Error>> {
    if let Some(path) = std::env::var_os("JD_EXTRACT_CASES") {
        let count = replay(&std::fs::read_to_string(path)?)?;
        assert_eq!(count, 256);
    }
    Ok(())
}
