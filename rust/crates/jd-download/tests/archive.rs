use flate2::{Compression, write::GzEncoder};
use jd_download::archive::{Error, extract, extract_auto};
use std::{
    fs,
    io::{Cursor, Write},
};
use tar::{EntryType, Header};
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
    rejected_as("private.zip", bytes)
}

fn rejected_as(filename: &str, bytes: &[u8]) -> Result<Error> {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join(filename);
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

fn tar_bytes(entries: &[(&str, EntryType, &[u8])]) -> Result<Vec<u8>> {
    let mut builder = tar::Builder::new(Vec::new());
    for &(name, kind, bytes) in entries {
        let mut header = Header::new_gnu();
        header.as_mut_bytes()[..name.len()].copy_from_slice(name.as_bytes());
        header.set_size(bytes.len().try_into()?);
        header.set_entry_type(kind);
        if kind.is_hard_link() || kind.is_symlink() {
            header.set_link_name("first")?;
        }
        header.set_cksum();
        builder.append(&header, bytes)?;
    }
    Ok(builder.into_inner()?)
}

fn gzip(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(bytes)?;
    Ok(encoder.finish()?)
}

#[test]
fn extracts_tar_and_gzip_to_explicit_destinations() -> Result {
    let tar = tar_bytes(&[
        ("nested/λ", EntryType::Regular, b"data"),
        ("nested/", EntryType::Directory, b""),
        ("empty", EntryType::Directory, b""),
        ("zero", EntryType::Regular, b""),
    ])?;
    for (name, bytes) in [("input.tar.gz", gzip(&tar)?), ("input.tar", tar)] {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join(name);
        let dest = dir.path().join("manual");
        fs::write(&source, &bytes)?;
        extract(&source, &dest)?;
        assert_eq!(fs::read(dest.join("nested/λ"))?, b"data");
        assert!(dest.join("empty").is_dir());
        assert_eq!(fs::read(dest.join("zero"))?, b"");
        assert_eq!(fs::read(source)?, bytes);
        assert_eq!(fs::read_dir(dir.path())?.count(), 2);
    }
    Ok(())
}

#[test]
fn rejects_tar_paths_aliases_and_special_entries_after_valid_files() -> Result {
    let first = ("first", EntryType::Regular, b"ok".as_slice());
    for name in [
        "../private",
        "a/../b",
        "/abs",
        "a//b",
        "C:/b",
        "a\\b",
        "NUL",
        "hidden\0/../private",
        "FIRST",
        "first",
    ] {
        let tar = tar_bytes(&[first, (name, EntryType::Regular, b"bad")])?;
        assert_eq!(rejected_as("private.tar", &tar)?, Error::UnsafeEntry);
    }
    for kind in [
        EntryType::Symlink,
        EntryType::Link,
        EntryType::Block,
        EntryType::Char,
        EntryType::Fifo,
        EntryType::GNUSparse,
        EntryType::XHeader,
        EntryType::GNULongName,
    ] {
        let tar = tar_bytes(&[first, ("other", kind, b"")])?;
        assert_eq!(
            rejected_as("private.tar.gz", &gzip(&tar)?)?,
            Error::UnsafeEntry
        );
    }
    rejected_as(
        "private.tar",
        &tar_bytes(&[("dir/", EntryType::Directory, b"bad")])?,
    )?;
    Ok(())
}

#[test]
fn rejects_truncated_corrupt_and_trailing_tar_or_gzip_data() -> Result {
    let mut tar = tar_bytes(&[("file", EntryType::Regular, b"data")])?;
    for len in [0, 512, 514, 1024, tar.len() - 512, tar.len() - 1] {
        rejected_as("private.tar", &tar[..len])?;
    }
    let mut compressed = gzip(&tar)?;
    let len = compressed.len();
    rejected_as("private.tar.gz", &compressed[..len - 1])?;
    compressed[len - 8] ^= 1;
    rejected_as("private.tar.gz", &compressed)?;
    compressed[len - 8] ^= 1;
    compressed.extend_from_slice(&gzip(&tar)?);
    rejected_as("private.tar.gz", &compressed)?;
    tar.push(1);
    rejected_as("private.tar", &tar)?;
    tar.pop();
    tar[0] ^= 1;
    rejected_as("private.tar", &tar)?;
    Ok(())
}

#[test]
fn bounds_tar_declared_sizes_depth_and_entire_gzip_stream() -> Result {
    let deep = format!("{}f", "a/".repeat(32));
    let tar = tar_bytes(&[(&deep, EntryType::Regular, b"")])?;
    assert_eq!(rejected_as("private.tar", &tar)?, Error::Limit);
    let mut header = Header::new_gnu();
    header.set_path("large")?;
    header.set_size(257 * 1024 * 1024);
    header.set_cksum();
    assert_eq!(rejected_as("private.tar", header.as_bytes())?, Error::Limit);
    let data = vec![0; 2 * 1024 * 1024];
    let tar = tar_bytes(&[("file", EntryType::Regular, &data)])?;
    for stream in [tar, data] {
        assert_eq!(
            rejected_as("private.tar.gz", &gzip(&stream)?)?,
            Error::Limit
        );
    }
    Ok(())
}

#[test]
fn rejects_case_conflicts_with_implicit_directories_in_either_order() -> Result {
    for (a, b) in [("a", "A/b"), ("A/b", "a"), ("A/b", "a/c")] {
        let tar = tar_bytes(&[(a, EntryType::Regular, b""), (b, EntryType::Regular, b"")])?;
        assert_eq!(rejected_as("private.tar", &tar)?, Error::UnsafeEntry);
        assert_eq!(
            rejected(&archive(&[(a, b""), (b, b"")])?)?,
            Error::UnsafeEntry
        );
    }
    Ok(())
}

#[test]
fn rejects_ambiguous_ustar_headers() -> Result {
    for field in ["prefix", "name", "linkname"] {
        let mut header = Header::new_ustar();
        header.set_path("item")?;
        header.set_size(0);
        let raw = header.as_ustar_mut().ok_or("expected ustar")?;
        match field {
            "prefix" => raw.prefix[..5].copy_from_slice(b"a\0../"),
            "name" => raw.name[0] = 0xff,
            _ => raw.linkname[0] = b'x',
        }
        header.set_cksum();
        let mut builder = tar::Builder::new(Vec::new());
        builder.append(&header, &[][..])?;
        assert_eq!(
            rejected_as("private.tar", &builder.into_inner()?)?,
            Error::UnsafeEntry
        );
    }
    Ok(())
}

#[test]
fn bounds_tar_entry_count_even_for_empty_directories() -> Result {
    let mut builder = tar::Builder::new(Vec::new());
    for i in 0..4097 {
        let mut header = Header::new_ustar();
        header.set_path(format!("dir{i}"))?;
        header.set_entry_type(EntryType::Directory);
        header.set_size(0);
        header.set_cksum();
        builder.append(&header, &[][..])?;
    }
    assert_eq!(
        rejected_as("private.tar", &builder.into_inner()?)?,
        Error::Limit
    );
    Ok(())
}

#[test]
fn auto_strips_only_the_archive_suffix_and_never_replaces_or_deletes() -> Result {
    let tar = tar_bytes(&[("file", EntryType::Regular, b"data")])?;
    for (name, bytes) in [
        ("Part.1.TaR.Gz", gzip(&tar)?),
        ("Part.1.TAR", tar),
        ("Part.1.Zip", archive(&[("file", b"data")])?),
    ] {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join(name);
        let dest = dir.path().join("Part.1");
        fs::write(&source, &bytes)?;
        assert_eq!(extract_auto(&source)?, dest);
        assert_eq!(fs::read(dest.join("file"))?, b"data");
        fs::write(dest.join("file"), b"old")?;
        assert_eq!(extract_auto(&source), Err(Error::Exists));
        assert_eq!(fs::read(dest.join("file"))?, b"old");
        assert_eq!(fs::read(source)?, bytes);
        assert_eq!(fs::read_dir(dir.path())?.count(), 2);
    }
    Ok(())
}

#[test]
fn auto_refuses_unknown_extensions_and_unsafe_stems() -> Result {
    let dir = tempfile::tempdir()?;
    for name in ["item", "item.gz", "item.zip.part", "item.rar"] {
        let source = dir.path().join(name);
        fs::write(&source, archive(&[])?)?;
        assert_eq!(extract_auto(&source), Err(Error::UnsupportedFormat));
        assert!(source.is_file());
    }
    for name in [".zip", "..tar", "...tar.gz", "NUL.tar", "item .zip"] {
        assert_eq!(
            extract_auto(&dir.path().join(name)),
            Err(Error::UnsafeEntry)
        );
    }
    assert_eq!(fs::read_dir(dir.path())?.count(), 4);
    Ok(())
}

#[test]
fn auto_preserves_download_and_sibling_file_on_failure() -> Result {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("λ.part.tar.gz");
    let sibling = dir.path().join("λ.part");
    let mut bytes = gzip(&tar_bytes(&[("file", EntryType::Regular, b"data")])?)?;
    bytes.pop();
    fs::write(&source, &bytes)?;
    assert!(extract_auto(&source).is_err());
    assert!(!sibling.try_exists()?);
    assert_eq!(fs::read_dir(dir.path())?.count(), 1);
    fs::write(&sibling, b"keep")?;
    assert_eq!(extract_auto(&source), Err(Error::Exists));
    assert_eq!(fs::read(sibling)?, b"keep");
    assert_eq!(fs::read(source)?, bytes);
    Ok(())
}

#[cfg(unix)]
#[test]
fn auto_rejects_source_links_and_dangling_siblings() -> Result {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("item.tar");
    let alias = dir.path().join("alias.tar");
    let sibling = dir.path().join("item");
    let bytes = tar_bytes(&[])?;
    fs::write(&source, &bytes)?;
    symlink(&source, &alias)?;
    assert_eq!(extract_auto(&alias), Err(Error::UnsafeEntry));
    assert!(!dir.path().join("alias").try_exists()?);
    symlink("missing", &sibling)?;
    assert_eq!(extract_auto(&source), Err(Error::Exists));
    assert!(sibling.is_symlink());
    assert_eq!(fs::read(source)?, bytes);
    Ok(())
}
