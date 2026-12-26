use crate::cli::{Cli, Error};
use serde::Deserialize;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct Folder {
    pub source: String,
    pub files: usize,
    pub failed_subfolders: usize,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct Failure {
    pub source: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct Summary {
    pub added: usize,
    pub refreshed: usize,
    pub duplicates: usize,
    pub filtered: usize,
    pub replaced: usize,
    pub folders: Vec<Folder>,
    pub media_added: usize,
    pub media_failed: usize,
    pub media_offline_skipped: usize,
    pub failures: Vec<Failure>,
}

impl Summary {
    pub(crate) fn parse(stdout: &str) -> Result<Self, Error> {
        stdout
            .lines()
            .rev()
            .find(|line| line.trim_start().starts_with('{'))
            .map_or_else(
                || Ok(Self::default()),
                |line| serde_json::from_str(line).map_err(|_| Error::Format),
            )
    }

    pub(crate) fn line(&self) -> String {
        let files: usize = self.folders.iter().map(|f| f.files).sum();
        let mut parts = vec![format!("{} added", self.added + self.media_added)];
        if !self.folders.is_empty() {
            parts.push(format!(
                "{} {} expanded into {files} files",
                self.folders.len(),
                if self.folders.len() == 1 {
                    "folder"
                } else {
                    "folders"
                }
            ));
        }
        for (count, what) in [
            (self.refreshed, "already listed (metadata refreshed)"),
            (self.duplicates, "duplicates skipped"),
            (self.filtered, "filtered by rules"),
            (self.replaced, "raw folder rows replaced"),
            (
                self.media_offline_skipped,
                "media pages need Add links online",
            ),
        ] {
            if count > 0 {
                parts.push(format!("{count} {what}"));
            }
        }
        let failed = self.failures.len();
        if failed > 0 {
            parts.push(format!(
                "{failed} failed — see the red rows or hover Availability for reasons"
            ));
        }
        parts.join(" · ")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    Quality,
    Audio,
    Subtitles,
}

impl Field {
    pub(crate) const fn flag(self) -> &'static str {
        match self {
            Self::Quality => "--quality",
            Self::Audio => "--audio",
            Self::Subtitles => "--subtitles",
        }
    }

    pub(crate) const fn choices(self) -> &'static [&'static str] {
        match self {
            Self::Quality => &[
                "best", "2160p", "1440p", "1080p", "720p", "480p", "360p", "compat", "audio",
            ],
            Self::Audio => &["original", "mp3_320", "mp3_192", "aac", "opus", "flac"],
            Self::Subtitles => &["none", "en", "all"],
        }
    }
}

impl Cli {
    pub(crate) async fn add_links(&self, input: String, online: bool) -> Result<Summary, Error> {
        let args: &[&str] = if online {
            &["grab", "-", "--expand", "--json"]
        } else {
            &["grab", "-", "--json"]
        };
        let out = self.call_killable(args, Some(&input), Error::Grab).await?;
        Summary::parse(&out)
    }

    pub(crate) async fn media_items(&self, args: Vec<String>) -> Result<Summary, Error> {
        let mut full = vec!["media-items".to_owned()];
        full.extend(args);
        let refs: Vec<&str> = full.iter().map(String::as_str).collect();
        let out = self.promote(&refs).await?;
        Summary::parse(&out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_summary_reports_counts_and_failures_without_urls_in_the_line() {
        let raw = "Collected 21 new links\n{\"added\":21,\"refreshed\":0,\"duplicates\":2,\"filtered\":0,\"replaced\":1,\"folders\":[{\"source\":\"https://gofile.io/d/S\",\"files\":21,\"failed_subfolders\":0}],\"media_added\":1,\"media_failed\":0,\"media_offline_skipped\":0,\"failures\":[{\"source\":\"https://x.test/a\",\"reason\":\"gone\"}]}";
        let summary = Summary::parse(raw).unwrap();
        assert_eq!(summary.added, 21);
        assert_eq!(summary.folders[0].files, 21);
        let line = summary.line();
        assert!(line.starts_with("22 added · 1 folder expanded into 21 files"));
        assert!(line.contains("2 duplicates skipped"));
        assert!(line.contains("1 failed"));
        assert!(!line.contains("gofile.io"));
        assert_eq!(
            Summary::parse("Collected 0 new links\n").unwrap(),
            Summary::default()
        );
        assert!(Summary::parse("{oops").is_err());
    }
}
