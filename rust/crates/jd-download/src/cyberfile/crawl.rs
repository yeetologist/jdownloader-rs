use super::{
    Error, Password, Passwords, Resource,
    net::{self, Api, Method, Net, Page, Session},
    page, parse,
};
use jd_form::cancel::CancelToken;
use reqwest::Url;
use std::collections::{HashSet, VecDeque};

const PER_PAGE: usize = 100;
const MAX_PAGES: u32 = 200;
const MAX_FOLDERS: usize = 256;
const MAX_DEPTH: usize = 16;
const MAX_FILES: usize = 20_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub stored: Url,
    pub name: Option<String>,
    pub folder: Vec<String>,
    pub size: Option<u64>,
    pub file_id: Option<u64>,
    pub unlocked_by: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub folder: Vec<String>,
    pub error: Error,
}

#[derive(Debug, Default)]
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

struct State<'a> {
    passwords: &'a Passwords,
    files: HashSet<String>,
    folders: HashSet<String>,
    queue: VecDeque<Job>,
    out: Crawl,
}

pub fn collect(url: &Url, passwords: &Passwords, cancel: &CancelToken) -> Result<Crawl, Error> {
    let net = Net::create()?;
    crawl(&net, url, passwords, cancel)
}

pub(crate) fn crawl(
    api: &(impl Api + ?Sized),
    url: &Url,
    passwords: &Passwords,
    cancel: &CancelToken,
) -> Result<Crawl, Error> {
    let root = super::canonical(url)
        .filter(super::is_collection)
        .ok_or(Error::Page)?;
    let mut state = State {
        passwords,
        files: HashSet::new(),
        folders: HashSet::from([super::link_id(&root).ok_or(Error::Page)?]),
        queue: VecDeque::from([Job {
            url: root,
            parent: Vec::new(),
            depth: 0,
        }]),
        out: Crawl::default(),
    };
    let mut first = true;
    while let Some(job) = state.queue.pop_front() {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let mut session = net::session(
            super::site(&job.url).ok_or(Error::Invalid)?,
            api,
            Some(cancel),
        );
        let path = job.parent.clone();
        let result = folder(&mut session, &mut state, &job);
        match result {
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(error) if first => return Err(error),
            Ok(()) | Err(Error::Empty) => (),
            Err(error) => state.out.failures.push(Failure {
                folder: path,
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

fn folder<A: Api + ?Sized>(
    session: &mut Session<'_, A>,
    state: &mut State<'_>,
    job: &Job,
) -> Result<(), Error> {
    match parse(&job.url).ok_or(Error::Page)? {
        Resource::Legacy { id, slug, .. } => legacy(session, state, job, &id, slug.as_deref()),
        Resource::Folder(id) => modern(session, state, job, &id, true),
        Resource::Shared(id) => modern(session, state, job, &id, false),
        Resource::File { .. } => Err(Error::Page),
    }
}

fn load_body(node: Option<&str>, page_start: u32) -> String {
    let (kind, node) = node.map_or(("nonaccountshared", ""), |n| ("folder", n));
    format!(
        "pageType={kind}&nodeId={node}&perPage={PER_PAGE}&filterOrderBy=&additionalParams%5BsearchTerm%5D=&additionalParams%5BfilterUploadedDateRange%5D=&pageStart={page_start}"
    )
}

fn load<A: Api + ?Sized>(
    session: &mut Session<'_, A>,
    origin: &Url,
    node: Option<&str>,
    page_start: u32,
) -> Result<String, Error> {
    let url = origin
        .join("/account/ajax/load_files")
        .map_err(|_| Error::Invalid)?;
    let page = session.page(Method::Post(load_body(node, page_start)), &url)?;
    json_html(&page)
}

fn json_html(page: &Page) -> Result<String, Error> {
    if let Some(error) = page::status_error(page.status) {
        return Err(error);
    }
    let value: serde_json::Value = serde_json::from_str(&page.body).map_err(|_| Error::Invalid)?;
    value
        .get("html")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .ok_or(Error::Invalid)
}

pub(super) fn submit_password<A: Api + ?Sized>(
    session: &mut Session<'_, A>,
    base: &Url,
    form: &page::PasswordForm,
    password: &Password,
) -> Result<Page, Error> {
    let action = form
        .action
        .as_deref()
        .filter(|a| !a.is_empty())
        .map_or_else(|| Ok(base.clone()), |a| base.join(a))
        .map_err(|_| Error::Invalid)?;
    if action.host_str() != base.host_str() || action.scheme() != "https" {
        return Err(Error::Invalid);
    }
    let mut body = url::form_urlencoded::Serializer::new(String::new());
    for (key, value) in form.fields.iter().filter(|(k, _)| k != form.key) {
        body.append_pair(key, value);
    }
    body.append_pair(form.key, password.expose());
    Ok(session.page(Method::Post(body.finish()), &action)?)
}

fn unlock<A: Api + ?Sized>(
    session: &mut Session<'_, A>,
    state: &State<'_>,
    job: &Job,
    origin: &Url,
    html: &str,
) -> Result<bool, Error> {
    let Some(form) = page::password_form(html, false) else {
        return Ok(false);
    };
    let password = state.passwords.get(&job.url).ok_or(Error::Password)?;
    let base = origin
        .join("/account/ajax/load_files")
        .map_err(|_| Error::Invalid)?;
    let reply = submit_password(session, &base, &form, password)?;
    let value: serde_json::Value = serde_json::from_str(&reply.body).map_err(|_| Error::Invalid)?;
    if value.get("success").and_then(serde_json::Value::as_bool) == Some(true) {
        Ok(true)
    } else {
        Err(Error::Password)
    }
}

fn modern<A: Api + ?Sized>(
    session: &mut Session<'_, A>,
    state: &mut State<'_>,
    job: &Job,
    id: &str,
    hashed: bool,
) -> Result<(), Error> {
    let landing = session.page(Method::Get, &job.url)?;
    if landing.status == 404 || !landing.url.as_str().contains(id) {
        return Err(Error::Missing);
    }
    if let Some(error) = page::classify(&landing.url, &landing.body) {
        return Err(error);
    }
    process(session, state, job, &landing, hashed)
}

fn process<A: Api + ?Sized>(
    session: &mut Session<'_, A>,
    state: &mut State<'_>,
    job: &Job,
    landing: &Page,
    hashed: bool,
) -> Result<(), Error> {
    let node = page::node_id(&landing.body).map(str::to_owned);
    if hashed && node.is_none() {
        return Err(Error::Private);
    }
    let origin = landing.url.clone();
    let mut html = load(session, &origin, node.as_deref(), 1)?;
    let mut unlocked = None;
    if unlock(session, state, job, &origin, &html)? {
        html = load(session, &origin, node.as_deref(), 1)?;
        if page::password_form(&html, false).is_some() {
            return Err(Error::Password);
        }
        unlocked = state.passwords.get(&job.url).and_then(Password::origin);
    }
    let path = folder_path(&job.parent, &page::crumbs(&html));
    let mut number = 1u32;
    let mut seen_here = HashSet::new();
    loop {
        let fresh = absorb(state, job, (&path, unlocked), &html, &mut seen_here)?;
        let next = page::next_page(&html);
        if fresh < PER_PAGE || next != Some(number + 1) {
            return Ok(());
        }
        number += 1;
        if number > MAX_PAGES {
            state.out.truncated = true;
            return Err(Error::Limit);
        }
        html = load(session, &origin, node.as_deref(), number)?;
    }
}

fn folder_path(parent: &[String], crumbs: &[String]) -> Vec<String> {
    if crumbs.is_empty() {
        return parent.to_vec();
    }
    if crumbs.starts_with(parent) {
        return crumbs.to_vec();
    }
    let mut path = parent.to_vec();
    if let Some(last) = crumbs.last() {
        path.push(last.clone());
    }
    path
}

fn absorb(
    state: &mut State<'_>,
    job: &Job,
    (path, unlocked): (&[String], Option<usize>),
    html: &str,
    here: &mut HashSet<String>,
) -> Result<usize, Error> {
    let mut fresh = 0;
    for item in page::items(html) {
        let Some(url) = Url::parse(&item.url)
            .ok()
            .filter(|u| super::site_host(u) == super::site_host(&job.url) && super::is_file(u))
            .and_then(|u| super::canonical(&u))
        else {
            continue;
        };
        let Some(key) = super::link_id(&url) else {
            continue;
        };
        if !here.insert(key.clone()) {
            continue;
        }
        fresh += 1;
        if !state.files.insert(key) {
            continue;
        }
        if state.out.entries.len() >= MAX_FILES {
            state.out.truncated = true;
            return Err(Error::Limit);
        }
        state.out.entries.push(Entry {
            stored: url,
            name: item.name,
            folder: path.to_vec(),
            size: item.size,
            file_id: item.file_id.parse().ok(),
            unlocked_by: unlocked,
        });
    }
    for hash in page::folder_hashes(html) {
        let Ok(url) = job.url.join(&format!("/folder/{hash}")) else {
            continue;
        };
        let Some(key) = super::link_id(&url) else {
            continue;
        };
        if !here.insert(key.clone()) {
            continue;
        }
        fresh += 1;
        if !state.folders.insert(key) {
            continue;
        }
        if job.depth + 1 > MAX_DEPTH || state.folders.len() > MAX_FOLDERS {
            state.out.truncated = true;
            state.out.failures.push(Failure {
                folder: path.to_vec(),
                error: Error::Limit,
            });
            continue;
        }
        state.queue.push_back(Job {
            url,
            parent: path.to_vec(),
            depth: job.depth + 1,
        });
    }
    Ok(fresh)
}

fn legacy<A: Api + ?Sized>(
    session: &mut Session<'_, A>,
    state: &mut State<'_>,
    job: &Job,
    id: &str,
    slug: Option<&str>,
) -> Result<(), Error> {
    let mut landing = session.page(Method::Get, &job.url)?;
    if landing.status == 404 || !landing.url.as_str().contains(id) {
        return Err(Error::Missing);
    }
    if page::legacy_empty(&landing.body) {
        return Err(Error::Empty);
    }
    let mut unlocked = None;
    if let Some(form) = page::password_form(&landing.body, true) {
        let password = state.passwords.get(&job.url).ok_or(Error::Password)?;
        landing = submit_password(session, &landing.url, &form, password)?;
        if page::password_form(&landing.body, true).is_some() {
            return Err(Error::Password);
        }
        unlocked = password.origin();
    }
    let title = page::legacy_title(&landing.body).or_else(|| {
        slug.and_then(|s| s.split('/').next())
            .and_then(|s| page::safe_component(&s.replace('_', " ")))
    });
    let mut path = job.parent.clone();
    path.extend(title);
    let mut found = false;
    for row in page::legacy_rows(&landing.body) {
        let Some(url) = Url::parse(&row.url)
            .ok()
            .filter(|u| super::site_host(u) == super::site_host(&job.url) && super::is_file(u))
            .and_then(|u| super::canonical(&u))
        else {
            continue;
        };
        found = true;
        let Some(key) = super::link_id(&url) else {
            continue;
        };
        if state.files.insert(key) {
            let name = row.name.or_else(|| match parse(&url) {
                Some(Resource::File { name, .. }) => name,
                _ => None,
            });
            state.out.entries.push(Entry {
                stored: url,
                name,
                folder: path.clone(),
                size: row.size,
                file_id: None,
                unlocked_by: unlocked,
            });
        }
    }
    if found {
        Ok(())
    } else {
        process(session, state, job, &landing, false)
    }
}
