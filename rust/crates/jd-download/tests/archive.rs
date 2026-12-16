use jd_download::archive::{Error, extract};
use std::{
    fs,
    io::{Cursor, Write},
};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn stored() -> SimpleFileOptions {
    SimpleFileOptions::default().compression_method(CompressionMethod::Stored)
}

fn archive(entries: &[(&str, &[u8])]) -> Result<Vec<u8>> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for &(name, data) in entries {
        writer.start_file(name, stored())?;
        writer.write_all(data)?;
    }
    Ok(writer.finish()?.into_inner())
}

fn rejected(bytes: &[u8]) -> Result<Error> {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("private.zip");
    let dest = dir.path().join("out");
    fs::write(&source, bytes)?;
    let error = extract(&source, &dest)
        .err()
        .ok_or("extraction succeeded")?;
    assert!(!dest.try_exists()?);
    assert_eq!(fs::read_dir(dir.path())?.count(), 1);
    assert_eq!(fs::read(source)?, bytes);
    assert!(!error.to_string().contains("private"));
    Ok(error)
}

#[test]
fn publishes_stored_deflated_empty_and_nested_entries() -> Result {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("input.zip");
    let dest = dir.path().join("out");
    let mut writer = ZipWriter::new(fs::File::create(&source)?);
    writer.start_file("folder/deep/secret", stored())?;
    writer.write_all(b"contents")?;
    writer.add_directory("folder/", stored())?;
    writer.add_directory("empty/", stored())?;
    writer.start_file("zero", stored())?;
    writer.start_file(
        "folder/λ",
        stored().compression_method(CompressionMethod::Deflated),
    )?;
    writer.write_all(b"deflated")?;
    writer.finish()?;
    extract(&source, &dest)?;
    assert_eq!(fs::read(dest.join("folder/deep/secret"))?, b"contents");
    assert_eq!(fs::read(dest.join("folder/λ"))?, b"deflated");
    assert!(dest.join("empty").is_dir());
    assert_eq!(fs::read(dest.join("zero"))?, b"");
    assert_eq!(fs::read_dir(dir.path())?.count(), 2);
    Ok(())
}

#[test]
fn never_replaces_a_file_or_directory_even_when_empty() -> Result {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("input.zip");
    let dest = dir.path().join("out");
    fs::write(&source, archive(&[("item", b"new")])?)?;
    fs::write(&dest, b"old")?;
    assert_eq!(extract(&source, &dest), Err(Error::Exists));
    assert_eq!(fs::read(&dest)?, b"old");
    fs::remove_file(&dest)?;
    fs::create_dir(&dest)?;
    assert_eq!(extract(&source, &dest), Err(Error::Exists));
    assert_eq!(fs::read_dir(&dest)?.count(), 0);
    Ok(())
}

#[test]
fn rejects_unsafe_names_and_discards_the_whole_stage() -> Result {
    for name in [
        "../private",
        "a/../private",
        "./private",
        "/private",
        "a//private",
        "C:/private",
        "a\\..\\private",
        "private:stream",
        "NUL.txt",
        "private. ",
    ] {
        let bytes = archive(&[("first", b"ok"), (name, b"bad")])?;
        assert_eq!(rejected(&bytes)?, Error::UnsafeEntry, "{name}");
    }
    Ok(())
}

#[test]
fn rejects_links_even_without_children() -> Result {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    writer.add_symlink("link", "../private", stored())?;
    assert_eq!(
        rejected(&writer.finish()?.into_inner())?,
        Error::UnsafeEntry
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn refuses_source_destination_and_ancestor_links() -> Result {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("input.zip");
    fs::write(&source, archive(&[("entry", b"ok")])?)?;
    let link = dir.path().join("link");
    let dest = dir.path().join("out");
    symlink(&source, &link)?;
    assert_eq!(extract(&link, &dest), Err(Error::UnsafeEntry));
    symlink(&dest, dir.path().join("dangling"))?;
    assert_eq!(
        extract(&source, &dir.path().join("dangling")),
        Err(Error::Exists)
    );
    fs::create_dir(dir.path().join("real"))?;
    symlink(dir.path(), dir.path().join("alias"))?;
    assert_eq!(
        extract(&source, &dir.path().join("alias/real/out")),
        Err(Error::UnsafeEntry)
    );
    assert!(!dir.path().join("real/out").try_exists()?);
    assert!(!dest.try_exists()?);
    Ok(())
}

#[test]
fn rejects_duplicates_case_aliases_and_file_directory_conflicts() -> Result {
    let mut bytes = archive(&[("aaa", b"x"), ("bbb", b"y")])?;
    for _ in 0..2 {
        let offset = bytes
            .windows(3)
            .position(|w| w == b"bbb")
            .ok_or("missing entry")?;
        bytes[offset..offset + 3].copy_from_slice(b"aaa");
    }
    assert_eq!(rejected(&bytes)?, Error::UnsafeEntry);
    for other in ["AAA", "aaa/child"] {
        rejected(&archive(&[("aaa", b"x"), (other, b"y")])?)?;
    }
    Ok(())
}

#[test]
fn rejects_invalid_crc_truncation_and_mismatched_headers() -> Result {
    rejected(b"not a zip")?;
    let bytes = archive(&[("private", b"example")])?;
    rejected(&bytes[..bytes.len() - 5])?;
    for index in [30, 37] {
        let mut corrupted = bytes.clone();
        corrupted[index] ^= 1;
        rejected(&corrupted)?;
    }
    Ok(())
}

#[test]
fn rejects_high_expansion_and_false_output_sizes() -> Result {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    writer.start_file(
        "bomb",
        stored().compression_method(CompressionMethod::Deflated),
    )?;
    writer.write_all(&vec![0; 2 * 1024 * 1024])?;
    let mut bytes = writer.finish()?.into_inner();
    assert_eq!(rejected(&bytes)?, Error::Limit);
    let central = bytes
        .windows(4)
        .position(|w| w == b"PK\x01\x02")
        .ok_or("no directory")?;
    for size in [1_u32, 0, u32::MAX - 1] {
        bytes[22..26].copy_from_slice(&size.to_le_bytes());
        bytes[central + 24..central + 28].copy_from_slice(&size.to_le_bytes());
        rejected(&bytes)?;
    }
    Ok(())
}

#[test]
fn rejects_excessive_depth_and_entry_count() -> Result {
    let name = format!("{}file", "a/".repeat(32));
    assert_eq!(rejected(&archive(&[(&name, b"")])?)?, Error::Limit);
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..4097 {
        writer.start_file(i, stored())?;
    }
    assert_eq!(rejected(&writer.finish()?.into_inner())?, Error::Limit);
    Ok(())
}

#[test]
fn enforces_aggregate_expansion_across_small_entries() -> Result {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let data = vec![0; 512 * 1024];
    for i in 0..4 {
        writer.start_file(i, stored().compression_method(CompressionMethod::Deflated))?;
        writer.write_all(&data)?;
    }
    assert_eq!(rejected(&writer.finish()?.into_inner())?, Error::Limit);
    Ok(())
}

#[test]
fn concurrent_publishers_cannot_both_claim_an_empty_destination() -> Result {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("empty.zip");
    let dest = dir.path().join("out");
    fs::write(&source, archive(&[])?)?;
    let barrier = std::sync::Barrier::new(2);
    let publish = || {
        barrier.wait();
        extract(&source, &dest)
    };
    std::thread::scope(|scope| -> Result {
        let other = scope.spawn(publish);
        let first = publish();
        let second = other.join().map_err(|_| "publisher failed")?;
        assert_ne!(first.is_ok(), second.is_ok());
        Ok(())
    })?;
    assert!(dest.is_dir());
    assert_eq!(fs::read_dir(dir.path())?.count(), 2);
    Ok(())
}
