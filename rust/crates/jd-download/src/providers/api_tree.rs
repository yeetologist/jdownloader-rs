use jd_form::cancel::CancelToken;
use reqwest::Url;
use std::collections::{HashSet, VecDeque};

const MAX_DEPTH: usize = 16;
const MAX_FOLDERS: usize = 256;
const MAX_FILES: usize = 20_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderFailure<E> {
    pub url: Url,
    pub folder: Vec<String>,
    pub error: E,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crawl<T, E> {
    pub entries: Vec<T>,
    pub failures: Vec<FolderFailure<E>>,
    pub truncated: bool,
}

pub(crate) struct Tree<T> {
    entries: Vec<T>,
    files: HashSet<String>,
    folders: HashSet<String>,
    pending: VecDeque<(String, Vec<String>, usize)>,
    depth: usize,
    full: bool,
}

impl<T> Tree<T> {
    pub(crate) fn insert<E>(
        &mut self,
        id: String,
        entry: impl FnOnce() -> Result<T, E>,
    ) -> Result<bool, E> {
        if self.files.contains(&id) {
            return Ok(false);
        }
        if self.entries.len() >= MAX_FILES {
            self.full = true;
            return Ok(false);
        }
        self.entries.push(entry()?);
        self.files.insert(id);
        Ok(true)
    }

    pub(crate) fn enqueue(&mut self, id: String, path: &[String]) -> bool {
        if self.folders.contains(&id) {
            return false;
        }
        if self.depth >= MAX_DEPTH || self.folders.len() >= MAX_FOLDERS {
            self.full = true;
            return false;
        }
        self.folders.insert(id.clone());
        self.pending.push_back((id, path.to_vec(), self.depth + 1));
        true
    }

    pub(crate) fn full(&self) -> bool {
        self.full
    }
}

pub(crate) fn collect<T, E: Copy + Eq>(
    root: String,
    cancel: &CancelToken,
    cancelled: E,
    empty: E,
    url: impl Fn(&str) -> Result<Url, E>,
    mut read: impl FnMut(&str, &[String], &mut Tree<T>) -> Result<bool, E>,
) -> Result<Crawl<T, E>, E> {
    let mut tree = Tree {
        entries: vec![],
        files: HashSet::new(),
        folders: HashSet::from([root.clone()]),
        pending: VecDeque::from([(root, vec![], 0)]),
        depth: 0,
        full: false,
    };
    let mut failures = vec![];
    while let Some((id, path, depth)) = tree.pending.pop_front() {
        if cancel.is_cancelled() {
            return Err(cancelled);
        }
        tree.depth = depth;
        match read(&id, &path, &mut tree) {
            Ok(limit) => tree.full |= limit,
            Err(error)
                if error == cancelled
                    || (depth == 0 && tree.entries.is_empty() && tree.pending.is_empty()) =>
            {
                return Err(error);
            }
            Err(error) => failures.push(FolderFailure {
                url: url(&id)?,
                folder: path,
                error,
            }),
        }
        if tree.full {
            break;
        }
    }
    if tree.entries.is_empty() && failures.is_empty() && !tree.full {
        return Err(empty);
    }
    Ok(Crawl {
        entries: tree.entries,
        failures,
        truncated: tree.full,
    })
}
