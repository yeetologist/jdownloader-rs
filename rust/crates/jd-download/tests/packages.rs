use jd_download::{
    catalog::Catalog,
    checkpoint::JobId,
    packages::{Error, Package, Packages},
};
use std::{collections::HashMap, path::Path};
use tempfile::tempdir;
use turso::Builder;

type Result = std::result::Result<(), Box<dyn std::error::Error>>;

fn package(name: &str, folder: &Path, priority: i32) -> Package {
    Package {
        name: name.to_owned(),
        folder: folder.to_owned(),
        priority,
    }
}

#[tokio::test]
async fn priorities_and_name_ties_survive_reopen() -> Result {
    let dir = tempdir()?;
    let path = dir.path().join("packages.db");
    let packages = Packages::open(&path).await?;
    assert_eq!(packages.list().await?, Vec::<Package>::new());
    assert!(packages.assignments().await?.is_empty());
    let first = package("Z", dir.path(), i32::MAX);
    let second = package("A", dir.path(), 0);
    let third = package("B", dir.path(), 0);
    let last = package("Déjà vu", &dir.path().join("new folder"), i32::MIN);
    for item in [&last, &third, &first, &second] {
        packages.add(item).await?;
    }
    let expected = [first, second, third, last];
    assert_eq!(packages.list().await?, expected);
    drop(packages);
    let reopened = Packages::open(&path).await?;
    assert_eq!(reopened.list().await?, expected);
    Ok(())
}

#[tokio::test]
async fn duplicate_and_missing_labels_leave_existing_assignments_intact() -> Result {
    let dir = tempdir()?;
    let path = dir.path().join("packages.db");
    let packages = Packages::open(&path).await?;
    let original = package("A's files", dir.path(), -1);
    let other = package("Other", &dir.path().join("second"), 1);
    packages.add(&original).await?;
    packages.add(&other).await?;
    let id = JobId(42);
    let another = JobId(u64::MAX);
    packages.bind(id, &original.name).await?;
    packages.bind(another, &original.name).await?;
    packages.bind(another, &original.name).await?;
    let duplicate = package(&original.name, &other.folder, 2);
    assert_eq!(packages.add(&duplicate).await, Err(Error::Duplicate));
    assert_eq!(packages.bind(id, "missing").await, Err(Error::Missing));
    assert_eq!(
        packages.bind(JobId(9), "missing").await,
        Err(Error::Missing)
    );
    let bindings = packages.assignments().await?;
    assert_eq!(bindings.len(), 2);
    assert_eq!(bindings.get(&id), Some(&original));
    assert_eq!(bindings.get(&another), Some(&original));
    packages.bind(id, &other.name).await?;
    drop(packages);
    let reopened = Packages::open(&path).await?;
    assert_eq!(
        reopened.assignments().await?,
        HashMap::from([(id, other), (another, original)])
    );
    Ok(())
}

#[tokio::test]
async fn invalid_names_and_folders_are_not_persisted() -> Result {
    let dir = tempdir()?;
    let packages = Packages::open(&dir.path().join("packages.db")).await?;
    for name in [
        "",
        "  ",
        " leading",
        "trailing ",
        ".",
        "..",
        "a/b",
        "a\\b",
        "a\0b",
        "a\nb",
    ] {
        assert_eq!(
            packages.add(&package(name, dir.path(), 0)).await,
            Err(Error::InvalidName)
        );
        assert_eq!(packages.bind(JobId(1), name).await, Err(Error::InvalidName));
    }
    for folder in [
        Path::new("relative").to_owned(),
        dir.path().join("../other"),
        dir.path().join("bad\0folder"),
        dir.path().join("bad\nfolder"),
    ] {
        assert_eq!(
            packages.add(&package("ok", &folder, 0)).await,
            Err(Error::InvalidFolder)
        );
    }
    assert_eq!(packages.list().await?, Vec::<Package>::new());
    assert!(packages.assignments().await?.is_empty());
    Ok(())
}

#[tokio::test]
async fn rejects_nonlocal_targets_and_foreign_schema() -> Result {
    for path in [
        "",
        ":memory:",
        "file:packages.db",
        "packages.db?mode=memory",
    ] {
        assert!(matches!(
            Packages::open(Path::new(path)).await,
            Err(Error::InvalidPath)
        ));
    }
    let dir = tempdir()?;
    let path = dir.path().join("foreign.db");
    let db = Builder::new_local(path.to_str().ok_or("invalid path")?)
        .build()
        .await?;
    let conn = db.connect()?;
    conn.execute("CREATE TABLE unrelated (id INTEGER PRIMARY KEY)", ())
        .await?;
    assert!(matches!(
        Packages::open(&path).await,
        Err(Error::InvalidSchema)
    ));
    let mut rows = conn.query("SELECT name FROM sqlite_schema", ()).await?;
    assert_eq!(
        rows.next()
            .await?
            .ok_or("missing table")?
            .get::<String>(0)?,
        "unrelated"
    );
    assert!(rows.next().await?.is_none());
    Ok(())
}

#[tokio::test]
async fn rejects_invalid_stored_priority_and_orphan_binding() -> Result {
    let dir = tempdir()?;
    let path = dir.path().join("packages.db");
    let packages = Packages::open(&path).await?;
    packages.add(&package("files", dir.path(), 0)).await?;
    packages.bind(JobId(1), "files").await?;
    drop(packages);
    let db = Builder::new_local(path.to_str().ok_or("invalid path")?)
        .build()
        .await?;
    let conn = db.connect()?;
    conn.execute("UPDATE packages SET priority = 2147483648", ())
        .await?;
    let reopened = Packages::open(&path).await?;
    assert_eq!(reopened.list().await, Err(Error::Corrupt));
    assert_eq!(reopened.assignments().await, Err(Error::Corrupt));
    conn.execute("DELETE FROM packages", ()).await?;
    assert_eq!(reopened.assignments().await, Err(Error::Corrupt));
    Ok(())
}

#[tokio::test]
async fn migrates_v1_and_preserves_bindings_through_rename_and_removal() -> Result {
    let dir = tempdir()?;
    let path = dir.path().join("packages.db");
    let original = package("old", dir.path(), -1);
    let other = package("other", dir.path(), 0);
    {
        let db = Builder::new_local(path.to_str().ok_or("invalid path")?)
            .build()
            .await?;
        let conn = db.connect()?;
        conn.execute_batch(
            "CREATE TABLE packages (name TEXT NOT NULL, folder TEXT NOT NULL, priority INTEGER NOT NULL) STRICT;
             CREATE UNIQUE INDEX package_names ON packages (name);
             CREATE TABLE package_bindings (job INTEGER PRIMARY KEY, name TEXT NOT NULL) STRICT;
             PRAGMA user_version = 1;",
        ).await?;
        let folder = dir.path().to_str().ok_or("invalid folder")?;
        conn.execute(
            "INSERT INTO packages VALUES ('old', ?, -1), ('other', ?, 0)",
            [folder, folder],
        )
        .await?;
        conn.execute(
            "INSERT INTO package_bindings VALUES (1, 'old'), (-1, 'old'), (2, 'other')",
            (),
        )
        .await?;
    }
    let packages = Packages::open(&path).await?;
    assert_eq!(packages.list().await?, [other.clone(), original]);
    let db = Builder::new_local(path.to_str().ok_or("invalid path")?)
        .build()
        .await?;
    let version = db
        .connect()?
        .prepare("PRAGMA user_version")
        .await?
        .query_row(())
        .await?
        .get::<i64>(0)?;
    assert_eq!(version, 2);
    drop(db);
    let renamed = package("New's", &dir.path().join("new"), i32::MAX);
    packages.edit("old", &renamed).await?;
    drop(packages);
    let packages = Packages::open(&path).await?;
    let first = JobId(1);
    let last = JobId(u64::MAX);
    assert_eq!(packages.list().await?, [renamed.clone(), other.clone()]);
    assert_eq!(
        packages.assignments().await?,
        HashMap::from([
            (first, renamed.clone()),
            (last, renamed.clone()),
            (JobId(2), other.clone())
        ])
    );
    assert_eq!(packages.remove("old").await, Err(Error::Missing));
    assert_eq!(packages.remove(&renamed.name).await, Err(Error::Bound));
    packages.unbind(last).await?;
    assert_eq!(packages.unbind(last).await, Err(Error::MissingBinding));
    assert_eq!(packages.remove(&renamed.name).await, Err(Error::Bound));
    packages.unbind(first).await?;
    packages.remove(&renamed.name).await?;
    drop(packages);
    let reopened = Packages::open(&path).await?;
    assert_eq!(reopened.list().await?, std::slice::from_ref(&other));
    assert_eq!(
        reopened.assignments().await?,
        HashMap::from([(JobId(2), other)])
    );
    Ok(())
}

#[tokio::test]
async fn in_place_edit_updates_priority_but_only_future_job_destinations() -> Result {
    let dir = tempdir()?;
    let packages = Packages::open(&dir.path().join("packages.db")).await?;
    let path = dir.path().join("catalog.db");
    let catalog = Catalog::open(&path).await?;
    let original = package("files", dir.path(), i32::MIN);
    packages.add(&original).await?;
    let url = "https://example.invalid/file";
    let first = catalog
        .add(url, &original.folder.join("file"), None)
        .await?;
    packages.bind(first.id, &original.name).await?;
    let edited = package("files", &dir.path().join("new"), 7);
    packages.edit(&original.name, &edited).await?;
    assert_eq!(packages.assignments().await?.get(&first.id), Some(&edited));
    let current = packages.list().await?.pop().ok_or("missing package")?;
    let next = catalog.add(url, &current.folder.join("file"), None).await?;
    packages.bind(next.id, &current.name).await?;
    drop(catalog);
    let jobs = Catalog::open(&path).await?.list().await?;
    assert_eq!(jobs[0].output, original.folder.join("file"));
    assert_eq!(jobs[1].output, edited.folder.join("file"));
    Ok(())
}

#[tokio::test]
async fn rejected_changes_preserve_packages_and_bindings_on_disk() -> Result {
    let dir = tempdir()?;
    let path = dir.path().join("packages.db");
    let packages = Packages::open(&path).await?;
    let original = package("one", dir.path(), 0);
    let other = package("two", dir.path(), -1);
    packages.add(&original).await?;
    packages.add(&other).await?;
    packages.bind(JobId(3), "one").await?;
    assert_eq!(packages.edit("one", &other).await, Err(Error::Duplicate));
    let valid = package("new", dir.path(), 1);
    assert_eq!(packages.edit("missing", &valid).await, Err(Error::Missing));
    assert_eq!(packages.edit("..", &valid).await, Err(Error::InvalidName));
    assert_eq!(packages.remove("..").await, Err(Error::InvalidName));
    assert_eq!(
        packages.edit("one", &package("a/b", dir.path(), 1)).await,
        Err(Error::InvalidName)
    );
    assert_eq!(
        packages
            .edit("one", &package("new", Path::new("relative"), 1))
            .await,
        Err(Error::InvalidFolder)
    );
    assert_eq!(packages.remove("one").await, Err(Error::Bound));
    drop(packages);
    let reopened = Packages::open(&path).await?;
    assert_eq!(reopened.list().await?, [original.clone(), other]);
    assert_eq!(
        reopened.assignments().await?,
        HashMap::from([(JobId(3), original)])
    );
    Ok(())
}

#[tokio::test]
async fn binding_write_failure_rolls_back_package_update() -> Result {
    let dir = tempdir()?;
    let path = dir.path().join("packages.db");
    let packages = Packages::open(&path).await?;
    let original = package("old", dir.path(), 0);
    packages.add(&original).await?;
    let db = Builder::new_local(path.to_str().ok_or("invalid path")?)
        .build()
        .await?;
    db.connect()?
        .execute("DROP TABLE package_bindings", ())
        .await?;
    let replacement = package("new", &dir.path().join("new"), 5);
    assert_eq!(
        packages.edit("old", &replacement).await,
        Err(Error::Database)
    );
    assert_eq!(packages.list().await?, [original]);
    Ok(())
}
