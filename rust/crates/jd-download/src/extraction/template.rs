use chrono::{DateTime, Local};
use std::{
    fmt,
    path::{Component, Path, PathBuf},
};

#[derive(Debug, PartialEq, Eq)]
pub struct Invalid;

impl fmt::Display for Invalid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid extraction destination template")
    }
}

impl std::error::Error for Invalid {}

pub struct Context<'a> {
    pub folder: &'a Path,
    pub archive: &'a str,
    pub package: &'a str,
    pub host: &'a str,
    pub download_root: Option<&'a Path>,
    pub now: DateTime<Local>,
}

fn safe(value: &str) -> String {
    let cleaned: String = value
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches('.');
    if matches!(trimmed, "" | "." | "..") {
        String::new()
    } else {
        trimmed.to_owned()
    }
}

fn java_date(pattern: &str, now: &DateTime<Local>) -> String {
    let mut out = String::new();
    let mut rest = pattern;
    while let Some(c) = rest.chars().next() {
        let run = rest.chars().take_while(|&d| d == c).count();
        let spec = match (c, run) {
            ('y', 2) => Some("%y"),
            ('y', _) => Some("%Y"),
            ('M', _) => Some("%m"),
            ('d', _) => Some("%d"),
            ('H', _) => Some("%H"),
            ('m', _) => Some("%M"),
            ('s', _) => Some("%S"),
            _ if c.is_ascii_alphabetic() => return String::new(),
            _ => None,
        };
        match spec {
            Some(spec) => out.push_str(&now.format(spec).to_string()),
            None => out.extend(std::iter::repeat_n(c, run)),
        }
        rest = &rest[c.len_utf8() * run..];
    }
    safe(&out)
}

fn subfolder(ctx: &Context<'_>) -> String {
    let Some(root) = ctx.download_root else {
        return String::new();
    };
    ctx.folder.strip_prefix(root).map_or_else(
        |_| String::new(),
        |relative| {
            relative
                .components()
                .filter_map(|part| match part {
                    Component::Normal(name) => name.to_str().map(safe),
                    _ => None,
                })
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join("/")
        },
    )
}

fn expand(template: &str, ctx: &Context<'_>) -> String {
    let mut path = template
        .replace("%PACKAGENAME%", &safe(ctx.package))
        .replace("%ARCHIVENAME%", &safe(ctx.archive))
        .replace("%HOSTER%", &safe(ctx.host))
        .replace("%SUBFOLDER%", &subfolder(ctx));
    while let Some(start) = path.find("$DATE:") {
        let Some(length) = path[start + 6..].find('$') else {
            path.truncate(start);
            break;
        };
        let end = start + 6 + length;
        let value = java_date(&path[start + 6..end], &ctx.now);
        path.replace_range(start..=end, &value);
    }
    path
}

pub fn resolve(template: &str, ctx: &Context<'_>) -> Result<PathBuf, Invalid> {
    let archive = safe(ctx.archive);
    if archive.is_empty() || !ctx.folder.is_absolute() {
        return Err(Invalid);
    }
    if template.trim().is_empty() {
        return Ok(ctx.folder.join(archive));
    }
    let expanded = expand(template, ctx);
    let mut result = PathBuf::new();
    let relative = Path::new(&expanded);
    if relative.is_relative() {
        result.push(ctx.folder);
    }
    for component in relative.components() {
        match component {
            Component::ParentDir => return Err(Invalid),
            Component::CurDir => (),
            other => result.push(other),
        }
    }
    if result.file_name().is_none() || result.components().count() < 2 {
        return Err(Invalid);
    }
    Ok(result)
}
