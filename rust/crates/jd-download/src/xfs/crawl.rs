use super::{Error, Resource, Site, file, page, parse};
use crate::hostweb::{Api, Method, Net, Page, Session, text::safe_component};
use http::{HeaderMap, HeaderName, HeaderValue, header};
use jd_form::cancel::CancelToken;
use reqwest::Url;
use std::collections::{HashSet, VecDeque};

const MAX_DEPTH: usize = 8;
const MAX_FOLDERS: usize = 64;
const MAX_PAGES: u32 = 100;
const MAX_ENTRIES: usize = 5000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub stored: Url,
    pub id: String,
    pub name: Option<String>,
    pub folder: Vec<String>,
    pub size: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub url: Url,
    pub folder: Vec<String>,
    pub error: Error,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Crawl {
    pub entries: Vec<Entry>,
    pub failures: Vec<Failure>,
    pub truncated: bool,
}

struct Job {
    url: Url,
    parent: Vec<String>,
    depth: usize,
}

struct State {
    site: &'static Site,
    files: HashSet<String>,
    folders: HashSet<String>,
    queue: VecDeque<Job>,
    out: Crawl,
}

pub fn collect(url: &Url, cancel: &CancelToken) -> Result<Crawl, Error> {
    let Some(Resource::Folder(folder)) = parse(url) else {
        return Err(Error::Page);
    };
    crawl(&Net::new(file::scope(folder.site))?, url, cancel)
}

fn folder_key(url: &Url) -> String {
    format!(
        "{}{}",
        url.host_str()
            .unwrap_or_default()
            .trim_start_matches("www."),
        url.path().trim_end_matches('/')
    )
    .to_ascii_lowercase()
}

pub(crate) fn crawl(
    api: &(impl Api + ?Sized),
    url: &Url,
    cancel: &CancelToken,
) -> Result<Crawl, Error> {
    let Some(Resource::Folder(folder)) = parse(url) else {
        return Err(Error::Page);
    };
    let root = folder.url().ok_or(Error::Invalid)?;
    let mut session = Session::new(api, Some(cancel), file::hosts(folder.site));
    session.seed_domain(folder.site.host, "lang", "english");
    let mut state = State {
        site: folder.site,
        files: HashSet::new(),
        folders: HashSet::from([folder_key(&root)]),
        queue: VecDeque::from([Job {
            url: root,
            parent: Vec::new(),
            depth: 0,
        }]),
        out: Crawl::default(),
    };
    let mut first = true;
    while let Some(job) = state.queue.pop_front() {
        session.check()?;
        let folder = job.parent.clone();
        match crawl_folder(&mut session, &mut state, &job) {
            Ok(()) => (),
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(error) if first && state.out.entries.is_empty() => return Err(error),
            Err(error) => state.out.failures.push(Failure {
                url: job.url,
                folder,
                error,
            }),
        }
        first = false;
    }
    if state.out.entries.is_empty() && state.out.failures.is_empty() {
        return Err(Error::Empty);
    }
    Ok(state.out)
}

fn open_folder<A: Api + ?Sized>(
    session: &mut Session<'_, A>,
    state: &State,
    url: &Url,
) -> Result<Page, Error> {
    let page = session.page(Method::Get, url)?;
    if page.status == 404 {
        return Err(Error::Missing);
    }
    if page::challenge(&page.body) || page::captcha(state.site, &page.body, &page.body) {
        return Err(Error::Captcha);
    }
    if page::xfs5(&page.body) {
        return Err(Error::Unsupported);
    }
    if page::folder_missing(&page.body) {
        return Err(Error::Missing);
    }
    if page::guest_blocked(&page.body) {
        return Err(Error::Account);
    }
    if let Some(error) = page::status_error(page.status) {
        return Err(error);
    }
    Ok(page)
}

fn crawl_folder<A: Api + ?Sized>(
    session: &mut Session<'_, A>,
    state: &mut State,
    job: &Job,
) -> Result<(), Error> {
    let mut page = open_folder(session, state, &job.url)?;
    let title = page::folder_title(&page.body)
        .or_else(|| page::folder_name_from_url(job.url.path()))
        .and_then(|t| safe_component(&t))
        .unwrap_or_else(|| "folder".to_owned());
    let mut path = job.parent.clone();
    path.push(title);
    let host = job.url.host_str().unwrap_or_default().to_owned();
    let mut query: Option<Vec<(String, String)>> = None;
    for number in 1..=MAX_PAGES {
        session.check()?;
        let found = harvest(state, &page, &host, job, &path);
        if found == 0 {
            return Ok(());
        }
        if state.out.truncated {
            return Ok(());
        }
        let next = number + 1;
        if let Some(link) = page::next_page_link(&page.body, next) {
            if number == MAX_PAGES {
                break;
            }
            let url = page.url.join(&link).map_err(|_| Error::Invalid)?;
            page = session.page(Method::Get, &url)?;
        } else {
            if query.is_none() {
                query = page::pagination_query(&page.body);
            }
            let Some(fields) = &query else {
                return Ok(());
            };
            if number == MAX_PAGES {
                break;
            }
            let mut body = url::form_urlencoded::Serializer::new(String::new());
            for (k, v) in fields {
                body.append_pair(k, v);
            }
            body.append_pair("page", &next.to_string());
            let mut ajax = HeaderMap::new();
            ajax.insert(header::ACCEPT, HeaderValue::from_static("*/*"));
            ajax.insert(
                HeaderName::from_static("x-requested-with"),
                HeaderValue::from_static("XMLHttpRequest"),
            );
            ajax.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/x-www-form-urlencoded; charset=UTF-8"),
            );
            page = session.page_with_headers(Method::Post(body.finish()), &page.url, &ajax)?;
        }
        if page::challenge(&page.body) || page::captcha(state.site, &page.body, &page.body) {
            return Err(Error::Captcha);
        }
        if let Some(error) = page::status_error(page.status) {
            return Err(error);
        }
    }
    state.out.truncated = true;
    Ok(())
}

fn harvest(state: &mut State, page: &Page, host: &str, job: &Job, path: &[String]) -> usize {
    let mut found = 0;
    for row in page::folder_rows(&page.body, host, &mut state.files) {
        let Some(stored) = page
            .url
            .join(&row.url)
            .ok()
            .and_then(|u| super::canonical(&u))
        else {
            continue;
        };
        if !super::is_site_file(state.site, &stored) {
            continue;
        }
        if state.out.entries.len() >= MAX_ENTRIES {
            state.out.truncated = true;
            break;
        }
        found += 1;
        state.out.entries.push(Entry {
            id: format!("{}://{}", state.site.host, row.id),
            stored,
            name: row.name.and_then(|n| safe_component(&n)),
            folder: path.to_vec(),
            size: row
                .size_text
                .and_then(|s| crate::hostweb::text::size(&s, None)),
        });
    }
    for raw in page::subfolder_links(&page.body, host) {
        let Some(url) = page.url.join(&raw).ok() else {
            continue;
        };
        if !super::is_site_folder(state.site, &url) || !child(&job.url, &url) {
            continue;
        }
        if !state.folders.insert(folder_key(&url)) {
            continue;
        }
        found += 1;
        if job.depth + 1 > MAX_DEPTH || state.folders.len() > MAX_FOLDERS {
            state.out.truncated = true;
            continue;
        }
        state.queue.push_back(Job {
            url,
            parent: path.to_vec(),
            depth: job.depth + 1,
        });
    }
    found
}

fn child(parent: &Url, candidate: &Url) -> bool {
    let base = parent.path().trim_end_matches('/').to_ascii_lowercase();
    let path = candidate.path().trim_end_matches('/').to_ascii_lowercase();
    path.starts_with(&format!("{base}/"))
        || (base.starts_with("/users/") && path.starts_with("/f/"))
}
