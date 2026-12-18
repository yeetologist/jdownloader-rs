use flate2::{Compression, write::GzEncoder};
use jd_download::archive::{
    Cleanup, Error, Existing, Options, Outcome, extract, extract_auto, extract_with,
    is_first_volume, is_multipart, is_supported,
};
use std::{
    fs,
    io::{Cursor, Write},
    path::Path,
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

fn sevenz(entries: &[(&str, Option<&[u8]>)], password: Option<&str>) -> Result<Vec<u8>> {
    let mut writer = sevenz_rust2::ArchiveWriter::new(Cursor::new(Vec::new()))?;
    if let Some(password) = password {
        writer.set_content_methods(vec![
            sevenz_rust2::encoder_options::AesEncoderOptions::new(password.into()).into(),
            sevenz_rust2::EncoderMethod::LZMA2.into(),
        ]);
    }
    for &(name, data) in entries {
        match data {
            Some(data) => {
                writer
                    .push_archive_entry(sevenz_rust2::ArchiveEntry::new_file(name), Some(data))?;
            }
            None => {
                writer.push_archive_entry::<&[u8]>(
                    sevenz_rust2::ArchiveEntry::new_directory(name),
                    None,
                )?;
            }
        }
    }
    Ok(writer.finish()?.into_inner())
}

#[test]
fn extracts_7z_nested_empty_and_directory_entries() -> Result {
    let dir = tempfile::tempdir()?;
    let bytes = sevenz(
        &[
            ("folder/deep/secret", Some(b"contents")),
            ("empty", None),
            ("zero", Some(b"")),
            ("folder/λ", Some(b"lzma")),
        ],
        None,
    )?;
    let source = dir.path().join("Input.7Z");
    fs::write(&source, &bytes)?;
    let dest = extract_auto(&source)?;
    assert_eq!(dest, dir.path().join("Input"));
    assert_eq!(fs::read(dest.join("folder/deep/secret"))?, b"contents");
    assert_eq!(fs::read(dest.join("folder/λ"))?, b"lzma");
    assert_eq!(fs::read(dest.join("zero"))?, b"");
    assert!(dest.join("empty").is_dir());
    assert_eq!(fs::read(&source)?, bytes);
    assert_eq!(extract_auto(&source), Err(Error::Exists));
    let unnamed = dir.path().join("download.bin");
    fs::write(&unnamed, &bytes)?;
    extract(&unnamed, &dir.path().join("sniffed"))?;
    assert_eq!(fs::read(dir.path().join("sniffed/zero"))?, b"");
    Ok(())
}

#[test]
fn rejects_password_protected_7z_without_output() -> Result {
    let bytes = sevenz(&[("private", Some(b"private data"))], Some("secret"))?;
    assert_eq!(rejected_as("locked.7z", &bytes)?, Error::Encrypted);
    Ok(())
}

#[test]
fn rejects_multipart_volumes_before_reading() -> Result {
    let bytes = sevenz(&[("a", Some(b"a"))], None)?;
    for name in ["set.zip.002", "set.z01", "set.part1.rar", "set.r00"] {
        assert!(is_multipart(Path::new(name)));
        assert!(!is_supported(Path::new(name)));
        assert_eq!(rejected_as(name, &bytes)?, Error::Multipart);
        let dir = tempfile::tempdir()?;
        let source = dir.path().join(name);
        fs::write(&source, &bytes)?;
        assert_eq!(extract_auto(&source), Err(Error::Multipart));
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
    }
    for name in ["set.7z", "set.zip", "set.tar.gz", "part1.7z", "v2.0.zip"] {
        assert!(!is_multipart(Path::new(name)));
        assert!(is_supported(Path::new(name)));
    }
    assert!(!is_supported(Path::new("set.rar")));
    Ok(())
}

#[test]
fn rejects_unsafe_corrupt_and_expanding_7z() -> Result {
    for name in ["../escape", "/abs", "a/../b", "a//b"] {
        let bytes = sevenz(&[("ok", Some(b"ok")), (name, Some(b"x"))], None)?;
        assert_eq!(rejected_as("x.7z", &bytes)?, Error::UnsafeEntry, "{name}");
    }
    let bytes = sevenz(&[("a", Some(b"x")), ("A", Some(b"y"))], None)?;
    assert_eq!(rejected_as("x.7z", &bytes)?, Error::UnsafeEntry);
    let mut writer = sevenz_rust2::ArchiveWriter::new(Cursor::new(Vec::new()))?;
    let mut link = sevenz_rust2::ArchiveEntry::new_file("link");
    link.has_windows_attributes = true;
    link.windows_attributes = 0x8000 | (0o120_777 << 16);
    writer.push_archive_entry(link, Some(&b"target"[..]))?;
    let bytes = writer.finish()?.into_inner();
    assert_eq!(rejected_as("x.7z", &bytes)?, Error::UnsafeEntry);
    let mut bytes = sevenz(&[("a", Some(&[7; 4096]))], None)?;
    let middle = bytes.len() / 2;
    bytes[middle] ^= 0xFF;
    let error = rejected_as("x.7z", &bytes)?;
    assert_eq!(error, Error::Invalid7z);
    assert_eq!(
        rejected_as("x.7z", b"7z\xBC\xAF\x27\x1C")?,
        Error::Invalid7z
    );
    let zeros = vec![0; 3 * 1024 * 1024];
    let bytes = sevenz(&[("bomb", Some(&zeros))], None)?;
    assert_eq!(rejected_as("x.7z", &bytes)?, Error::Limit);
    Ok(())
}

fn split(dir: &Path, base: &str, bytes: &[u8], parts: usize) -> Result<Vec<std::path::PathBuf>> {
    let size = bytes.len().div_ceil(parts);
    let mut paths = Vec::new();
    for (index, chunk) in bytes.chunks(size).enumerate() {
        let path = dir.join(format!("{base}.{:03}", index + 1));
        fs::write(&path, chunk)?;
        paths.push(path);
    }
    Ok(paths)
}

#[test]
fn extracts_split_7z_and_zip_volumes_and_keeps_them_by_default() -> Result {
    let dir = tempfile::tempdir()?;
    let seven = sevenz(&[("a/b", Some(&[3; 5000][..]))], None)?;
    let volumes = split(dir.path(), "set.7z", &seven, 3)?;
    assert!(is_first_volume(&volumes[0]) && is_supported(&volumes[0]));
    assert!(!is_first_volume(&volumes[1]) && !is_supported(&volumes[1]));
    assert_eq!(extract_auto(&volumes[1]), Err(Error::Multipart));
    let dest = extract_auto(&volumes[0])?;
    assert_eq!(dest, dir.path().join("set"));
    assert_eq!(fs::read(dest.join("a/b"))?, [3; 5000]);
    assert!(volumes.iter().all(|v| v.exists()));
    let zipped = archive(&[("z", b"zip data")])?;
    let volumes = split(dir.path(), "other.zip", &zipped, 2)?;
    extract(&volumes[0], &dir.path().join("zipped"))?;
    assert_eq!(fs::read(dir.path().join("zipped/z"))?, b"zip data");
    Ok(())
}

#[test]
fn incomplete_volume_set_leaves_nothing_behind() -> Result {
    let dir = tempfile::tempdir()?;
    let bytes = sevenz(&[("a", Some(b"a"))], None)?;
    let source = dir.path().join("set.7z.001");
    fs::write(&source, &bytes)?;
    assert_eq!(extract_auto(&source), Err(Error::MissingVolume));
    assert_eq!(fs::read_dir(dir.path())?.count(), 1);
    let volumes = split(
        dir.path(),
        "cut.7z",
        &sevenz(&[("a", Some(&[1; 4000][..]))], None)?,
        3,
    )?;
    fs::remove_file(&volumes[2])?;
    assert!(extract(&volumes[0], &dir.path().join("cut")).is_err());
    assert!(!dir.path().join("cut").exists());
    assert_eq!(fs::read_dir(dir.path())?.count(), 3);
    Ok(())
}

#[test]
fn tries_passwords_and_reports_wrong_or_missing_ones() -> Result {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("locked.7z");
    fs::write(
        &source,
        sevenz(&[("p", Some(b"private data"))], Some("secret"))?,
    )?;
    let dest = dir.path().join("out");
    assert_eq!(extract(&source, &dest), Err(Error::Encrypted));
    let wrong = Options {
        passwords: vec!["nope".into()],
        ..Options::default()
    };
    assert_eq!(
        extract_with(&source, &dest, &wrong),
        Err(Error::WrongPassword)
    );
    assert_eq!(fs::read_dir(dir.path())?.count(), 1);
    let right = Options {
        passwords: vec!["nope".into(), "secret".into()],
        ..Options::default()
    };
    let outcome = extract_with(&source, &dest, &right)?;
    assert_eq!(
        outcome,
        Outcome::Extracted {
            dest: dest.clone(),
            removed: Vec::new()
        }
    );
    assert_eq!(fs::read(dest.join("p"))?, b"private data");
    Ok(())
}

#[test]
fn existing_destination_policies_never_overwrite() -> Result {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("in.zip");
    fs::write(&source, archive(&[("f", b"new")])?)?;
    let dest = dir.path().join("out");
    fs::create_dir(&dest)?;
    fs::write(dest.join("f"), b"old")?;
    assert_eq!(extract(&source, &dest), Err(Error::Exists));
    let skip = Options {
        existing: Existing::Skip,
        ..Options::default()
    };
    assert_eq!(
        extract_with(&source, &dest, &skip)?,
        Outcome::Skipped(dest.clone())
    );
    let rename = Options {
        existing: Existing::Rename,
        ..Options::default()
    };
    for suffix in 1..=2 {
        let target = dir.path().join(format!("out ({suffix})"));
        assert_eq!(
            extract_with(&source, &dest, &rename)?,
            Outcome::Extracted {
                dest: target.clone(),
                removed: Vec::new()
            }
        );
        assert_eq!(fs::read(target.join("f"))?, b"new");
    }
    assert_eq!(fs::read(dest.join("f"))?, b"old");
    assert!(source.exists());
    Ok(())
}

#[test]
fn delete_archive_cleanup_runs_only_after_success() -> Result {
    let dir = tempfile::tempdir()?;
    let cleanup = Options {
        cleanup: Cleanup::DeleteArchive,
        ..Options::default()
    };
    let broken = dir.path().join("broken.zip");
    fs::write(&broken, b"not a zip")?;
    assert!(extract_with(&broken, &dir.path().join("b"), &cleanup).is_err());
    assert!(broken.exists());
    let volumes = split(
        dir.path(),
        "set.7z",
        &sevenz(&[("x", Some(&[9; 3000][..]))], None)?,
        2,
    )?;
    let outcome = extract_with(&volumes[0], &dir.path().join("set"), &cleanup)?;
    assert_eq!(
        outcome,
        Outcome::Extracted {
            dest: dir.path().join("set"),
            removed: volumes.clone()
        }
    );
    assert!(volumes.iter().all(|v| !v.exists()));
    assert_eq!(fs::read(dir.path().join("set/x"))?, [9; 3000]);
    Ok(())
}
