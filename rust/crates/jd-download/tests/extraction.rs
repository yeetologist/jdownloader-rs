use jd_download::extraction::{
    Cleanup, Status,
    passwords::Book,
    run::{self, Drain, Environment, Kind},
    store::{Fields, Store},
    template::{self, Context},
};
use std::{
    fs, io,
    io::{Cursor, Write},
    path::{Path, PathBuf},
    time::Duration,
};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn zip_bytes(entries: &[(&str, &[u8])]) -> Result<Vec<u8>> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for &(name, data) in entries {
        writer.start_file(name, options)?;
        writer.write_all(data)?;
    }
    Ok(writer.finish()?.into_inner())
}

fn sevenz(entries: &[(&str, &[u8])], password: Option<&str>) -> Result<Vec<u8>> {
    let mut writer = sevenz_rust2::ArchiveWriter::new(Cursor::new(Vec::new()))?;
    if let Some(password) = password {
        writer.set_content_methods(vec![
            sevenz_rust2::encoder_options::AesEncoderOptions::new(password.into()).into(),
            sevenz_rust2::EncoderMethod::LZMA2.into(),
        ]);
    }
    for &(name, data) in entries {
        writer.push_archive_entry(sevenz_rust2::ArchiveEntry::new_file(name), Some(data))?;
    }
    Ok(writer.finish()?.into_inner())
}

fn plenty(path: &Path) -> io::Result<u64> {
    path.metadata().map(|_| u64::MAX / 4)
}

fn none(path: &Path) -> io::Result<u64> {
    path.metadata().map(|_| 0)
}

fn slow(path: &Path) -> io::Result<u64> {
    std::thread::sleep(Duration::from_millis(40));
    plenty(path)
}

fn env(trash: Option<PathBuf>) -> Environment {
    Environment {
        space: plenty,
        trash,
        download_root: None,
        poll: Duration::from_millis(50),
    }
}

struct Fixture {
    dir: tempfile::TempDir,
    store: Store,
}

impl Fixture {
    fn new() -> Result<Self> {
        let dir = tempfile::tempdir()?;
        fs::create_dir(dir.path().join("state"))?;
        let store = run::block(Store::open(&dir.path().join("state/extraction.db")))??;
        fs::create_dir(dir.path().join("dl"))?;
        Ok(Self { dir, store })
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join("dl").join(name)
    }

    fn drain(&self, env: &Environment, book: &Book, pending: &[PathBuf]) -> Result<run::Summary> {
        let pending = pending.to_vec();
        let list = move || pending.clone();
        Ok(Drain {
            store: &self.store,
            env,
            book,
            pending: &list,
            stop: &|| true,
        }
        .run()?)
    }

    fn entry(&self, id: u64) -> Result<jd_download::extraction::Entry> {
        Ok(run::block(self.store.get(id))??)
    }

    fn enqueue(&self, path: &Path) -> Result<u64> {
        run::enqueue(&self.store, path, "Pack", "example.test")?.ok_or_else(|| "not queued".into())
    }
}

fn split(bytes: &[u8], parts: usize) -> Vec<Vec<u8>> {
    let size = bytes.len().div_ceil(parts);
    bytes.chunks(size).map(<[u8]>::to_vec).collect()
}

#[test]
fn waits_for_every_volume_then_extracts_split_7z() -> Result {
    let fx = Fixture::new()?;
    let payload = vec![7; 20_000];
    let data = sevenz(&[("docs/readme.txt", &payload)], None)?;
    let parts = split(&data, 3);
    fs::write(fx.path("set.7z.001"), &parts[0])?;
    fs::write(fx.path("set.7z.003"), &parts[2])?;
    let id = fx.enqueue(&fx.path("set.7z.003"))?;
    assert_eq!(fx.entry(id)?.source, fx.path("set.7z.001"));
    let summary = fx.drain(&env(None), &Book::default(), &[fx.path("set.7z.002")])?;
    assert_eq!(summary.finished.len(), 0);
    assert_eq!(fx.entry(id)?.detail, "waiting for downloads");
    fx.drain(&env(None), &Book::default(), &[])?;
    let waiting = fx.entry(id)?;
    assert_eq!(
        (waiting.status, waiting.detail.as_str()),
        (Status::Waiting, "missing_volume: set.7z.002")
    );
    fs::write(fx.path("set.7z.002"), &parts[1])?;
    assert_eq!(fx.enqueue(&fx.path("set.7z.002"))?, id);
    let summary = fx.drain(&env(None), &Book::default(), &[])?;
    assert_eq!(summary.finished, vec![(id, Status::Done)]);
    assert_eq!(fs::read(fx.path("set/docs/readme.txt"))?, vec![7; 20_000]);
    for name in ["set.7z.001", "set.7z.002", "set.7z.003"] {
        assert!(fx.path(name).is_file());
    }
    let done = fx.entry(id)?;
    assert_eq!(done.identity.len(), 3);
    assert_eq!(done.processed, done.total);
    Ok(())
}

#[test]
fn reports_crc_unsafe_space_and_never_deletes_on_failure() -> Result {
    let fx = Fixture::new()?;
    let mut crc = zip_bytes(&[("payload.txt", b"example payload")])?;
    let offset = crc
        .windows(7)
        .position(|w| w == b"example")
        .ok_or("payload")?;
    crc[offset] ^= 1;
    fs::write(fx.path("crc.zip"), &crc)?;
    fs::write(fx.path("evil.zip"), zip_bytes(&[("../escape", b"x")])?)?;
    fs::write(fx.path("big.zip"), zip_bytes(&[("a", b"a")])?)?;
    run::block(fx.store.set_setting("cleanup", "delete"))??;
    let crc_id = fx.enqueue(&fx.path("crc.zip"))?;
    let evil_id = fx.enqueue(&fx.path("evil.zip"))?;
    fx.drain(&env(None), &Book::default(), &[])?;
    let space_id = fx.enqueue(&fx.path("big.zip"))?;
    let mut tight = env(None);
    tight.space = none;
    fx.drain(&tight, &Book::default(), &[])?;
    for (id, detail) in [(crc_id, "crc"), (evil_id, "unsafe"), (space_id, "no_space")] {
        let entry = fx.entry(id)?;
        assert_eq!(
            (entry.status, entry.detail.as_str()),
            (Status::Failed, detail)
        );
    }
    assert_eq!(fs::read(fx.path("crc.zip"))?, crc);
    assert!(fx.path("evil.zip").is_file() && fx.path("big.zip").is_file());
    assert!(!fx.dir.path().join("escape").exists());
    let mut names: Vec<_> = fs::read_dir(fx.path(""))?
        .map(|e| e.map(|e| e.file_name()))
        .collect::<io::Result<_>>()?;
    names.sort();
    assert_eq!(names, ["big.zip", "crc.zip", "evil.zip"]);
    Ok(())
}

#[test]
fn ordered_scoped_passwords_and_retry_after_prompt() -> Result {
    let fx = Fixture::new()?;
    let bytes = sevenz(&[("secret.txt", b"hidden")], Some("pkgpass"))?;
    fs::write(fx.path("locked.7z"), &bytes)?;
    let id = fx.enqueue(&fx.path("locked.7z"))?;
    fx.drain(&env(None), &Book::default(), &[])?;
    let entry = fx.entry(id)?;
    assert_eq!(
        (entry.status, entry.detail.as_str()),
        (Status::Password, "password_required")
    );
    let mut book = Book::default();
    book.add_session("session")?;
    book.add_package("Other", "pkgpass")?;
    book.add_file(&fx.path("locked.7z"), " filepass ")?;
    assert_eq!(
        book.candidates(&fx.path("locked.7z"), "Pack", "locked"),
        [" filepass ", "filepass", "session", "locked"]
    );
    assert!(!format!("{book:?}").contains("filepass"));
    assert!(run::block(fx.store.transition(
        id,
        &[Status::Password],
        Status::Queued,
        ""
    ))??);
    fx.drain(&env(None), &book, &[])?;
    let entry = fx.entry(id)?;
    assert_eq!(
        (entry.status, entry.detail.as_str()),
        (Status::Password, "wrong_password")
    );
    let input = format!(
        "{{\"scope\":\"package\",\"key\":\"Pack\",\"password\":\"pkgpass\"}}\n{{\"scope\":\"file\",\"key\":{:?},\"password\":\"wrong\"}}\n",
        fx.path("locked.7z")
    );
    let book = Book::read(input.as_bytes())?;
    assert_eq!(
        book.candidates(&fx.path("locked.7z"), "Pack", "locked"),
        ["wrong", "pkgpass", "locked"]
    );
    assert!(Book::read(&b"{\"scope\":\"provider\",\"password\":\"x\"}\n"[..]).is_err());
    assert!(run::block(fx.store.transition(
        id,
        &[Status::Password],
        Status::Queued,
        ""
    ))??);
    fx.drain(&env(None), &book, &[])?;
    assert_eq!(fx.entry(id)?.status, Status::Done);
    assert_eq!(fs::read(fx.path("locked/secret.txt"))?, b"hidden");
    let stored = fs::read(fx.dir.path().join("state/extraction.db"))?;
    assert!(!stored.windows(7).any(|w| w == b"pkgpass"));
    Ok(())
}

#[test]
fn cancels_running_extraction_and_retries() -> Result {
    let fx = Fixture::new()?;
    let files: Vec<(String, Vec<u8>)> = (0..40).map(|i| (format!("f{i}"), vec![1; 1000])).collect();
    let entries: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(n, d)| (n.as_str(), d.as_slice()))
        .collect();
    fs::write(fx.path("many.zip"), zip_bytes(&entries)?)?;
    let id = fx.enqueue(&fx.path("many.zip"))?;
    let mut slow_env = env(None);
    slow_env.space = slow;
    let summary = std::thread::scope(|scope| {
        let worker = scope.spawn(|| {
            fx.drain(&slow_env, &Book::default(), &[])
                .map_err(|e| e.to_string())
        });
        loop {
            if fx.entry(id).is_ok_and(|e| e.status == Status::Running) {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        std::thread::sleep(Duration::from_millis(100));
        let cancel = run::block(fx.store.request_cancel(id));
        (worker.join(), cancel)
    });
    let (joined, cancel) = summary;
    assert_eq!(cancel??, Status::Running);
    let summary = joined.map_err(|_| "worker panicked")??;
    assert_eq!(summary.finished, vec![(id, Status::Cancelled)]);
    assert!(!fx.path("many").exists());
    assert_eq!(fs::read_dir(fx.path(""))?.count(), 1);
    assert!(run::block(fx.store.transition(
        id,
        &[Status::Cancelled],
        Status::Queued,
        ""
    ))??);
    fx.drain(&env(None), &Book::default(), &[])?;
    let done = fx.entry(id)?;
    assert_eq!((done.status, done.attempts), (Status::Done, 2));
    assert_eq!(fs::read_dir(fx.path("many"))?.count(), 40);
    Ok(())
}

#[test]
fn recovers_interrupted_and_staged_entries_without_clobbering() -> Result {
    let fx = Fixture::new()?;
    fs::write(fx.path("a.zip"), zip_bytes(&[("a.txt", b"A")])?)?;
    fs::write(fx.path("b.zip"), zip_bytes(&[("b.txt", b"B")])?)?;
    fs::write(fx.path("c.zip"), zip_bytes(&[("c.txt", b"C")])?)?;
    let a = fx.enqueue(&fx.path("a.zip"))?;
    let b = fx.enqueue(&fx.path("b.zip"))?;
    let c = fx.enqueue(&fx.path("c.zip"))?;
    run::evaluate(&fx.store, &[])?;
    for id in [a, b, c] {
        assert_eq!(run::block(fx.store.claim())??.map(|e| e.id), Some(id));
    }
    let stale = fx.path(&format!("{}x", run::stage_prefix(a)));
    fs::create_dir_all(stale.join("contents"))?;
    fs::write(stale.join("contents/partial"), b"partial")?;
    let unrelated = fx.path(".jd-extract-other");
    fs::create_dir(&unrelated)?;
    let staged = fx.path(&format!("{}y", run::stage_prefix(b)));
    fs::create_dir_all(staged.join("contents"))?;
    fs::write(staged.join("contents/b.txt"), b"B")?;
    let fields = Fields {
        dest: Some(&fx.path("b")),
        stage: Some(&staged),
        identity: None,
    };
    assert!(run::block(fx.store.update(
        b,
        &[Status::Running],
        Status::Staged,
        "staged",
        fields
    ))??);
    fs::create_dir(fx.path("c"))?;
    fs::write(fx.path("c/user.txt"), b"keep")?;
    let settings = run::block(fx.store.settings())??;
    run::recover(&fx.store, &settings, &env(None))?;
    assert!(!stale.exists() && !staged.exists() && unrelated.is_dir());
    assert_eq!(fx.entry(a)?.status, Status::Queued);
    assert_eq!(fx.entry(b)?.status, Status::Done);
    assert_eq!(fs::read(fx.path("b/b.txt"))?, b"B");
    assert_eq!(fx.entry(c)?.status, Status::Queued);
    fx.drain(&env(None), &Book::default(), &[])?;
    assert_eq!(fs::read(fx.path("a/a.txt"))?, b"A");
    let failed = fx.entry(c)?;
    assert_eq!(
        (failed.status, failed.detail.as_str()),
        (Status::Failed, "exists")
    );
    assert_eq!(fs::read(fx.path("c/user.txt"))?, b"keep");
    assert!(!fx.path("c/c.txt").exists());
    run::block(fx.store.set_setting("existing", "rename"))??;
    assert!(run::block(fx.store.transition(
        c,
        &[Status::Failed],
        Status::Queued,
        ""
    ))??);
    fx.drain(&env(None), &Book::default(), &[])?;
    assert_eq!(fs::read(fx.path("c (1)/c.txt"))?, b"C");
    Ok(())
}

#[test]
fn cleanup_is_opt_in_and_checks_volume_identity() -> Result {
    let fx = Fixture::new()?;
    let trash = fx.dir.path().join("trash");
    let data = zip_bytes(&[("x.txt", b"x")])?;
    for name in ["keep.zip", "delete.zip", "trash.zip", "changed.zip"] {
        fs::write(fx.path(name), &data)?;
    }
    let keep = fx.enqueue(&fx.path("keep.zip"))?;
    fx.drain(&env(Some(trash.clone())), &Book::default(), &[])?;
    assert_eq!(fx.entry(keep)?.detail, "extracted");
    assert!(fx.path("keep.zip").is_file());
    run::block(fx.store.set_setting("cleanup", "delete"))??;
    let delete = fx.enqueue(&fx.path("delete.zip"))?;
    fx.drain(&env(Some(trash.clone())), &Book::default(), &[])?;
    assert_eq!(fx.entry(delete)?.detail, "extracted; deleted 1/1 volumes");
    assert!(!fx.path("delete.zip").exists());
    run::block(fx.store.set_setting("cleanup", "trash"))??;
    let trashed = fx.enqueue(&fx.path("trash.zip"))?;
    fx.drain(&env(Some(trash.clone())), &Book::default(), &[])?;
    assert_eq!(fx.entry(trashed)?.detail, "extracted; trashed 1/1 volumes");
    assert_eq!(fs::read(trash.join("files/trash.zip"))?, data);
    let info = fs::read_to_string(trash.join("info/trash.zip.trashinfo"))?;
    assert!(info.starts_with("[Trash Info]\nPath=/") && info.contains("DeletionDate="));
    let volumes = vec![fx.path("changed.zip")];
    let identity = jd_download::extraction::identity::capture(&volumes)?;
    fs::write(fx.path("changed.zip"), b"replaced by user")?;
    let detail = run::cleanup(&identity, Cleanup::Delete, &env(None));
    assert!(detail.contains("cleanup skipped"));
    assert_eq!(fs::read(fx.path("changed.zip"))?, b"replaced by user");
    Ok(())
}

#[test]
fn rar_is_reported_blocked_and_templates_are_confined() -> Result {
    let fx = Fixture::new()?;
    assert_eq!(
        run::classify(&fx.path("a.part2.rar")),
        Kind::Rar(fx.path("a.part1.rar"))
    );
    assert_eq!(
        run::classify(&fx.path("a.r00")),
        Kind::Rar(fx.path("a.rar"))
    );
    assert_eq!(
        run::classify(&fx.path("a.zip.002")),
        Kind::Supported(fx.path("a.zip.001"))
    );
    assert_eq!(run::classify(&fx.path("a.bin")), Kind::Other);
    let id = fx.enqueue(&fx.path("movie.part03.rar"))?;
    let entry = fx.entry(id)?;
    assert_eq!(entry.status, Status::Blocked);
    assert_eq!(entry.source, fx.path("movie.part01.rar"));
    let now = chrono::Local::now();
    let ctx = Context {
        folder: Path::new("/dl/Movies/Action"),
        archive: "set",
        package: "My/Pack",
        host: "host.test",
        download_root: Some(Path::new("/dl")),
        now,
    };
    assert_eq!(
        template::resolve("", &ctx)?,
        Path::new("/dl/Movies/Action/set")
    );
    assert_eq!(
        template::resolve(
            "/out/%SUBFOLDER%/%PACKAGENAME%-%HOSTER%/%ARCHIVENAME%",
            &ctx
        )?,
        Path::new("/out/Movies/Action/My_Pack-host.test/set")
    );
    let dated = template::resolve("x/$DATE:yyyy-MM-dd$", &ctx)?;
    assert_eq!(
        dated,
        Path::new("/dl/Movies/Action/x").join(now.format("%Y-%m-%d").to_string())
    );
    assert!(template::resolve("../%ARCHIVENAME%", &ctx).is_err());
    assert!(template::resolve("/", &ctx).is_err());
    Ok(())
}

#[test]
fn concurrency_setting_bounds_and_store_schema() -> Result {
    let fx = Fixture::new()?;
    assert_eq!(run::block(fx.store.settings())??.concurrency, 1);
    assert!(run::block(fx.store.set_setting("concurrency", "0"))?.is_err());
    assert!(run::block(fx.store.set_setting("concurrency", "9"))?.is_err());
    run::block(fx.store.set_setting("concurrency", "3"))??;
    for index in 0..6 {
        let name = format!("n{index}.zip");
        fs::write(fx.path(&name), zip_bytes(&[("f", b"1")])?)?;
        fx.enqueue(&fx.path(&name))?;
    }
    let summary = fx.drain(&env(None), &Book::default(), &[])?;
    assert_eq!(summary.finished.len(), 6);
    assert!(summary.finished.iter().all(|(_, s)| *s == Status::Done));
    let reopened = run::block(Store::open(&fx.dir.path().join("state/extraction.db")))??;
    assert_eq!(run::block(reopened.settings())??.concurrency, 3);
    Ok(())
}

#[test]
#[ignore = "10k-entry scale run takes minutes in debug; run with --ignored"]
fn ten_thousand_entry_queue() -> Result {
    let fx = Fixture::new()?;
    let bytes = zip_bytes(&[("f", b"1")])?;
    let started = std::time::Instant::now();
    let count: usize = std::env::var("JD_EXTRACTION_SCALE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(10_000);
    for index in 0..count {
        let name = format!("n{index}.zip");
        fs::write(fx.path(&name), &bytes)?;
        fx.enqueue(&fx.path(&name))?;
    }
    let enqueued = started.elapsed();
    run::block(fx.store.set_setting("concurrency", "4"))??;
    let summary = fx.drain(&env(None), &Book::default(), &[])?;
    let all = run::block(fx.store.list())??;
    assert_eq!(summary.finished.len(), count);
    assert!(all.iter().all(|e| e.status == Status::Done));
    eprintln!(
        "{count} entries: enqueue {enqueued:?}, total {:?}",
        started.elapsed()
    );
    Ok(())
}
