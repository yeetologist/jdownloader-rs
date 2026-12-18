use crate::collection::{
    AvailabilityStatus, CollectedLink, CollectionError, DuplicateStatus, FileCategory, LinkOrigin,
    ProviderKind,
};
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

const MAX_REGEX_BYTES: usize = 4096;
const REGEX_SIZE_LIMIT: usize = 1 << 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextOp {
    Exact,
    #[default]
    Contains,
    StartsWith,
    EndsWith,
    Wildcard,
    Regex,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextCondition {
    pub op: TextOp,
    pub pattern: String,
    #[serde(default)]
    pub negate: bool,
    #[serde(default)]
    pub case_sensitive: bool,
}

impl TextCondition {
    #[must_use]
    pub fn new(op: TextOp, pattern: impl Into<String>) -> Self {
        Self {
            op,
            pattern: pattern.into(),
            negate: false,
            case_sensitive: false,
        }
    }

    pub fn compile(&self) -> Result<CompiledText, CollectionError> {
        if self.pattern.len() > MAX_REGEX_BYTES {
            return Err(CollectionError::LimitExceeded("pattern length"));
        }
        let regex = match self.op {
            TextOp::Regex => build_safe_regex(&self.pattern, !self.case_sensitive)?,
            TextOp::Wildcard => {
                let expr = wildcard_to_regex(&self.pattern, false);
                build_safe_regex(&expr, !self.case_sensitive)?
            }
            TextOp::Exact => {
                let expr = format!("^{}$", regex::escape(&self.pattern));
                build_safe_regex(&expr, !self.case_sensitive)?
            }
            TextOp::Contains => {
                let expr = regex::escape(&self.pattern);
                build_safe_regex(&expr, !self.case_sensitive)?
            }
            TextOp::StartsWith => {
                let expr = format!("^{}", regex::escape(&self.pattern));
                build_safe_regex(&expr, !self.case_sensitive)?
            }
            TextOp::EndsWith => {
                let expr = format!("{}$", regex::escape(&self.pattern));
                build_safe_regex(&expr, !self.case_sensitive)?
            }
        };
        Ok(CompiledText {
            regex,
            negate: self.negate,
            op: self.op,
        })
    }
}

#[derive(Clone, Debug)]
pub struct CompiledText {
    regex: Regex,
    negate: bool,
    op: TextOp,
}

impl CompiledText {
    #[must_use]
    pub fn matches(&self, input: &str) -> (bool, Vec<String>) {
        let captures = self.regex.captures(input);
        let raw_match = captures.is_some();
        let matched = if self.negate { !raw_match } else { raw_match };
        let groups = captures.map_or_else(Vec::new, |caps| {
            caps.iter()
                .skip(1)
                .map(|m| m.map_or(String::new(), |g| g.as_str().to_owned()))
                .collect()
        });
        (matched, groups)
    }

    #[must_use]
    pub const fn op(&self) -> TextOp {
        self.op
    }

    #[must_use]
    pub const fn is_negated(&self) -> bool {
        self.negate
    }
}

pub fn build_safe_regex(pattern: &str, case_insensitive: bool) -> Result<Regex, CollectionError> {
    if pattern.len() > MAX_REGEX_BYTES {
        return Err(CollectionError::LimitExceeded("regex pattern length"));
    }
    let has_case_flag = pattern.contains("(?i)") || pattern.contains("(?-i)");
    let has_dotall_flag = pattern.contains("(?s)") || pattern.contains("(?-s)");
    RegexBuilder::new(pattern)
        .case_insensitive(case_insensitive && !has_case_flag)
        .dot_matches_new_line(!has_dotall_flag)
        .size_limit(REGEX_SIZE_LIMIT)
        .dfa_size_limit(REGEX_SIZE_LIMIT)
        .build()
        .map_err(|e| CollectionError::InvalidRegex(e.to_string()))
}

#[must_use]
pub fn wildcard_to_regex(pattern: &str, anchor_full: bool) -> String {
    let mut out = String::new();
    let mut has_wildcard = false;
    let mut non_empty_parts = 0usize;
    if pattern.starts_with('*') {
        has_wildcard = true;
        out.push_str("(.*)");
    }
    let mut literal = String::new();
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '*' {
            while chars.peek() == Some(&'*') {
                chars.next();
            }
            if !literal.is_empty() {
                if non_empty_parts > 0 {
                    has_wildcard = true;
                    out.push_str("(.*?)");
                }
                push_wildcard_part(&mut out, &literal, &mut has_wildcard);
                literal.clear();
                non_empty_parts += 1;
            }
        } else {
            literal.push(c);
        }
    }
    if !literal.is_empty() {
        if non_empty_parts > 0 {
            has_wildcard = true;
            out.push_str("(.*?)");
        }
        push_wildcard_part(&mut out, &literal, &mut has_wildcard);
        non_empty_parts += 1;
    }
    if out.is_empty() {
        out.push_str("(.*)");
    } else if non_empty_parts > 0 {
        if pattern.ends_with('*') {
            has_wildcard = true;
            out.push_str("(.*)");
        }
        if anchor_full || has_wildcard {
            out.insert(0, '^');
            out.push('$');
        }
    }
    out
}

fn push_wildcard_part(out: &mut String, part: &str, has_wildcard: &mut bool) {
    let mut chunk = String::new();
    for ch in part.chars() {
        if ch == '?' {
            if !chunk.is_empty() {
                out.push_str(&regex::escape(&chunk));
                chunk.clear();
            }
            *has_wildcard = true;
            out.push('.');
        } else {
            chunk.push(ch);
        }
    }
    if !chunk.is_empty() {
        out.push_str(&regex::escape(&chunk));
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum SizeCondition {
    Between { min: u64, max: u64 },
    NotBetween { min: u64, max: u64 },
    Min { bytes: u64 },
    Max { bytes: u64 },
    IsUnknown,
}

impl SizeCondition {
    #[must_use]
    pub fn evaluate(&self, known: Option<u64>) -> ConditionVerdict {
        match (self, known) {
            (Self::IsUnknown, None) => ConditionVerdict::Matched,
            (Self::IsUnknown, Some(_)) => ConditionVerdict::Failed,
            (_, None) => ConditionVerdict::Unknown,
            (Self::Between { min, max }, Some(n)) => bool_verdict(n >= *min && n <= *max),
            (Self::NotBetween { min, max }, Some(n)) => bool_verdict(n < *min || n > *max),
            (Self::Min { bytes }, Some(n)) => bool_verdict(n >= *bytes),
            (Self::Max { bytes }, Some(n)) => bool_verdict(n <= *bytes),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConditionVerdict {
    Matched,
    Failed,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConditionExplanation {
    pub field: String,
    pub verdict: ConditionVerdict,
    pub detail: String,
}

#[derive(Clone, Debug, Default)]
pub struct CaptureContext {
    pub filename_groups: Vec<String>,
    pub package_groups: Vec<String>,
    pub host_groups: Vec<String>,
    pub source_groups: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleConditions {
    #[serde(default)]
    pub match_always: bool,
    #[serde(default)]
    pub match_any: bool,
    pub filename: Option<TextCondition>,
    pub category: Option<FileCategory>,
    pub extension: Option<TextCondition>,
    pub size: Option<SizeCondition>,
    pub host: Option<TextCondition>,
    pub source_url: Option<TextCondition>,
    pub package_name: Option<TextCondition>,
    pub status: Option<AvailabilityStatus>,
    pub origin: Option<LinkOrigin>,
    pub duplicate: Option<DuplicateStatus>,
    pub comment: Option<TextCondition>,
    pub provider: Option<ProviderKind>,
    pub min_resolution: Option<u32>,
    pub max_resolution: Option<u32>,
    pub min_duration_secs: Option<u64>,
    pub max_duration_secs: Option<u64>,
    pub creator: Option<TextCondition>,
    pub playlist: Option<TextCondition>,
}

#[derive(Clone, Debug)]
pub struct CompiledConditions {
    pub raw: RuleConditions,
    filename: Option<CompiledText>,
    extension: Option<CompiledText>,
    host: Option<CompiledText>,
    source_url: Option<CompiledText>,
    package_name: Option<CompiledText>,
    comment: Option<CompiledText>,
    creator: Option<CompiledText>,
    playlist: Option<CompiledText>,
}

impl CompiledConditions {
    pub fn compile(raw: &RuleConditions) -> Result<Self, CollectionError> {
        Ok(Self {
            raw: raw.clone(),
            filename: raw
                .filename
                .as_ref()
                .map(TextCondition::compile)
                .transpose()?,
            extension: raw
                .extension
                .as_ref()
                .map(TextCondition::compile)
                .transpose()?,
            host: raw.host.as_ref().map(TextCondition::compile).transpose()?,
            source_url: raw
                .source_url
                .as_ref()
                .map(TextCondition::compile)
                .transpose()?,
            package_name: raw
                .package_name
                .as_ref()
                .map(TextCondition::compile)
                .transpose()?,
            comment: raw
                .comment
                .as_ref()
                .map(TextCondition::compile)
                .transpose()?,
            creator: raw
                .creator
                .as_ref()
                .map(TextCondition::compile)
                .transpose()?,
            playlist: raw
                .playlist
                .as_ref()
                .map(TextCondition::compile)
                .transpose()?,
        })
    }

    #[must_use]
    pub fn evaluate(
        &self,
        link: &CollectedLink,
    ) -> (bool, Vec<ConditionExplanation>, CaptureContext) {
        let mut checks = Vec::new();
        let mut captures = CaptureContext::default();
        if self.raw.match_always {
            checks.push(ConditionExplanation {
                field: "match_always".into(),
                verdict: ConditionVerdict::Matched,
                detail: "match always enabled".into(),
            });
            return (true, checks, captures);
        }
        let mut all_ok = true;
        self.check_scalar_conditions(link, &mut all_ok, &mut checks);
        self.check_text_conditions(link, &mut all_ok, &mut checks, &mut captures);
        self.check_media_conditions(link, &mut all_ok, &mut checks);
        let matched = if self.raw.match_any {
            checks
                .iter()
                .any(|check| check.verdict == ConditionVerdict::Matched)
        } else {
            all_ok
        };
        (matched, checks, captures)
    }

    fn check_scalar_conditions(
        &self,
        link: &CollectedLink,
        all_ok: &mut bool,
        checks: &mut Vec<ConditionExplanation>,
    ) {
        if let Some(expected) = self.raw.status {
            record(
                checks,
                all_ok,
                "status",
                bool_verdict(link.status == expected),
                format!("{:?} == {:?}", link.status, expected),
            );
        }
        if let Some(expected) = self.raw.origin {
            record(
                checks,
                all_ok,
                "origin",
                bool_verdict(link.origin == expected),
                format!("{:?} == {:?}", link.origin, expected),
            );
        }
        if let Some(expected) = self.raw.duplicate {
            record(
                checks,
                all_ok,
                "duplicate",
                bool_verdict(link.duplicate == expected),
                format!("{:?} == {:?}", link.duplicate, expected),
            );
        }
        if let Some(expected) = self.raw.provider {
            record(
                checks,
                all_ok,
                "provider",
                bool_verdict(link.provider == expected),
                format!("{:?} == {:?}", link.provider, expected),
            );
        }
        if let Some(expected) = self.raw.category {
            let verdict = if link.filename.is_none() && link.extension.is_none() {
                ConditionVerdict::Unknown
            } else {
                bool_verdict(link.effective_category() == expected)
            };
            record(
                checks,
                all_ok,
                "category",
                verdict,
                format!("{:?} == {:?}", link.effective_category(), expected),
            );
        }
        if let Some(size_cond) = &self.raw.size {
            let verdict = size_cond.evaluate(link.size.known_bytes());
            record(checks, all_ok, "size", verdict, format!("{:?}", link.size));
        }
    }

    fn check_text_conditions(
        &self,
        link: &CollectedLink,
        all_ok: &mut bool,
        checks: &mut Vec<ConditionExplanation>,
        captures: &mut CaptureContext,
    ) {
        if let Some(cond) = &self.filename {
            let verdict = match link.filename.as_deref() {
                Some(name) => {
                    let (ok, groups) = cond.matches(name);
                    captures.filename_groups = groups;
                    bool_verdict(ok)
                }
                None => ConditionVerdict::Unknown,
            };
            record(
                checks,
                all_ok,
                "filename",
                verdict,
                opt_str(link.filename.as_deref()),
            );
        }
        if let Some(cond) = &self.extension {
            let verdict = match link.extension.as_deref() {
                Some(ext) => bool_verdict(cond.matches(ext).0),
                None => ConditionVerdict::Unknown,
            };
            record(
                checks,
                all_ok,
                "extension",
                verdict,
                opt_str(link.extension.as_deref()),
            );
        }
        if let Some(cond) = &self.host {
            let (ok_host, g_host) = cond.matches(&link.host);
            let (ok_url, g_url) = cond.matches(&link.sanitized_url);
            let matched = if cond.is_negated() {
                ok_host && ok_url
            } else {
                ok_host || ok_url
            };
            captures.host_groups = if g_url.is_empty() { g_host } else { g_url };
            record(
                checks,
                all_ok,
                "host",
                bool_verdict(matched),
                link.host.clone(),
            );
        }
        if let Some(cond) = &self.source_url {
            let (matched, groups) = match_source_urls(cond, &link.source_urls);
            captures.source_groups = groups;
            record(
                checks,
                all_ok,
                "source_url",
                bool_verdict(matched),
                format!("{} source(s)", link.source_urls.len()),
            );
        }
        if let Some(cond) = &self.package_name {
            let verdict = match link.package_name.as_deref() {
                Some(pkg) if !pkg.is_empty() => {
                    let (ok, groups) = cond.matches(pkg);
                    captures.package_groups = groups;
                    bool_verdict(ok)
                }
                _ => ConditionVerdict::Unknown,
            };
            record(
                checks,
                all_ok,
                "package_name",
                verdict,
                opt_str(link.package_name.as_deref()),
            );
        }
        if let Some(cond) = &self.comment {
            let verdict = match link.comment.as_deref() {
                Some(c) if !c.is_empty() => bool_verdict(cond.matches(c).0),
                _ => ConditionVerdict::Unknown,
            };
            record(
                checks,
                all_ok,
                "comment",
                verdict,
                opt_str(link.comment.as_deref()),
            );
        }
    }

    fn check_media_conditions(
        &self,
        link: &CollectedLink,
        all_ok: &mut bool,
        checks: &mut Vec<ConditionExplanation>,
    ) {
        if let Some(min_res) = self.raw.min_resolution {
            let verdict = link
                .media
                .resolution_height
                .map_or(ConditionVerdict::Unknown, |h| bool_verdict(h >= min_res));
            record(
                checks,
                all_ok,
                "min_resolution",
                verdict,
                format!("{:?} >= {min_res}", link.media.resolution_height),
            );
        }
        if let Some(max_res) = self.raw.max_resolution {
            let verdict = link
                .media
                .resolution_height
                .map_or(ConditionVerdict::Unknown, |h| bool_verdict(h <= max_res));
            record(
                checks,
                all_ok,
                "max_resolution",
                verdict,
                format!("{:?} <= {max_res}", link.media.resolution_height),
            );
        }
        if let Some(min_dur) = self.raw.min_duration_secs {
            let verdict = link
                .media
                .duration_secs
                .map_or(ConditionVerdict::Unknown, |d| bool_verdict(d >= min_dur));
            record(
                checks,
                all_ok,
                "min_duration_secs",
                verdict,
                format!("{:?} >= {min_dur}", link.media.duration_secs),
            );
        }
        if let Some(max_dur) = self.raw.max_duration_secs {
            let verdict = link
                .media
                .duration_secs
                .map_or(ConditionVerdict::Unknown, |d| bool_verdict(d <= max_dur));
            record(
                checks,
                all_ok,
                "max_duration_secs",
                verdict,
                format!("{:?} <= {max_dur}", link.media.duration_secs),
            );
        }
        if let Some(cond) = &self.creator {
            let verdict = match link.media.creator.as_deref() {
                Some(c) if !c.is_empty() => bool_verdict(cond.matches(c).0),
                _ => ConditionVerdict::Unknown,
            };
            record(
                checks,
                all_ok,
                "creator",
                verdict,
                opt_str(link.media.creator.as_deref()),
            );
        }
        if let Some(cond) = &self.playlist {
            let verdict = match link.media.playlist.as_deref() {
                Some(p) if !p.is_empty() => bool_verdict(cond.matches(p).0),
                _ => ConditionVerdict::Unknown,
            };
            record(
                checks,
                all_ok,
                "playlist",
                verdict,
                opt_str(link.media.playlist.as_deref()),
            );
        }
    }
}

fn match_source_urls(cond: &CompiledText, sources: &[String]) -> (bool, Vec<String>) {
    if sources.is_empty() {
        return (false, Vec::new());
    }
    if cond.is_negated() {
        let ok = sources.iter().all(|s| cond.matches(s).0);
        return (ok, Vec::new());
    }
    for source in sources.iter().rev() {
        let (ok, groups) = cond.matches(source);
        if ok {
            return (true, groups);
        }
    }
    (false, Vec::new())
}

const fn bool_verdict(matched: bool) -> ConditionVerdict {
    if matched {
        ConditionVerdict::Matched
    } else {
        ConditionVerdict::Failed
    }
}

fn record(
    checks: &mut Vec<ConditionExplanation>,
    all_ok: &mut bool,
    field: &'static str,
    verdict: ConditionVerdict,
    detail: String,
) {
    if verdict != ConditionVerdict::Matched {
        *all_ok = false;
    }
    checks.push(ConditionExplanation {
        field: field.into(),
        verdict,
        detail,
    });
}

fn opt_str(value: Option<&str>) -> String {
    value.map_or_else(|| "<unknown>".into(), str::to_owned)
}
