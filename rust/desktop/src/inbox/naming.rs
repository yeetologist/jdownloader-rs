use super::sift::{file, host};
use crate::model::Link;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const LIMIT: usize = 8;

pub(crate) fn plan(
    links: &[Link],
    selected: &BTreeSet<u64>,
    pattern: &str,
) -> Result<Vec<(u64, String)>, String> {
    let width = selected.len().to_string().len();
    let mut seen = BTreeMap::new();
    let mut out = Vec::new();
    for (index, link) in links
        .iter()
        .filter(|l| selected.contains(&l.id))
        .enumerate()
    {
        let name = render(pattern, &link.name, index + 1, width)?;
        if let Some(first) = seen.insert(name.to_lowercase(), link.id) {
            return Err(format!("#{first} and #{} would share {name}", link.id));
        }
        out.push((link.id, name));
    }
    if out.len() != selected.len() {
        return Err("Selection changed. Refresh and select again.".into());
    }
    Ok(out)
}

fn render(pattern: &str, name: &str, index: usize, width: usize) -> Result<String, String> {
    let whole = file(name);
    let (stem, ext) = whole.rsplit_once('.').unwrap_or((whole, ""));
    let digits = index.to_string();
    let number = "0".repeat(width.saturating_sub(digits.len())) + &digits;
    let mut out = String::new();
    let mut rest = pattern.trim();
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let end = rest[start..].find('}').ok_or("Unclosed { in pattern")? + start;
        out.push_str(&match &rest[start + 1..end] {
            "n" => number.clone(),
            "name" => stem.to_owned(),
            "ext" => ext.to_owned(),
            "file" => whole.to_owned(),
            "host" => host(name).to_owned(),
            other => {
                return Err(format!(
                    "Unknown field {{{other}}}. Use n, name, ext, file or host"
                ));
            }
        });
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    let out = out.trim().to_owned();
    if out.is_empty()
        || out.len() > 255
        || out == "."
        || out == ".."
        || out.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || out.chars().any(char::is_control)
    {
        return Err(format!("Item {index} would get an unsafe filename"));
    }
    Ok(out)
}

pub(crate) fn describe(plan: &[(u64, String)], package: &str) -> String {
    let target = if package.trim().is_empty() {
        "default folder".to_owned()
    } else {
        format!("package {}", package.trim())
    };
    let mut lines = vec![format!("{} files → {target}", plan.len())];
    lines.extend(
        plan.iter()
            .take(LIMIT)
            .map(|(id, name)| format!("#{id}  →  {name}")),
    );
    if plan.len() > LIMIT {
        lines.push(format!("…and {} more", plan.len() - LIMIT));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn links() -> Vec<Link> {
        [
            "1 https://a.test/x/one.bin",
            "2 https://b.test/two",
            "3 https://a.test/y/one.bin",
        ]
        .iter()
        .map(|l| Link::parse(l).unwrap())
        .collect()
    }

    #[test]
    fn renders_numbered_names_and_rejects_conflicts_and_unsafe_names() {
        let all = BTreeSet::from([1, 2, 3]);
        let planned = plan(&links(), &all, "{n}-{host}-{name}.{ext}").unwrap();
        assert_eq!(
            planned,
            [
                (1, "1-a.test-one.bin".into()),
                (2, "2-b.test-two.".into()),
                (3, "3-a.test-one.bin".into())
            ]
        );
        assert_eq!(
            plan(&links(), &all, "{file}").unwrap_err(),
            "#1 and #3 would share one.bin"
        );
        assert!(plan(&links(), &all, "{n}/{file}").is_err());
        assert!(
            plan(&links(), &all, "{size}")
                .unwrap_err()
                .contains("Unknown")
        );
        assert!(plan(&links(), &all, "{n").is_err());
        assert!(plan(&links(), &BTreeSet::from([1, 9]), "{n}").is_err());
        let text = describe(&planned, " Docs ");
        assert!(text.starts_with("3 files → package Docs\n#1  →  1-a.test-one.bin"));
    }

    #[test]
    fn preview_is_bounded() {
        let many: Vec<(u64, String)> = (1..=20).map(|i| (i, format!("{i}.bin"))).collect();
        let text = describe(&many, "");
        assert_eq!(text.lines().count(), LIMIT + 2);
        assert!(text.ends_with("…and 12 more"));
    }
}
