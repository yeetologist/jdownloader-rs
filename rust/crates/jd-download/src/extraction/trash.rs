use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[must_use]
pub fn home_trash() -> Option<PathBuf> {
    if !cfg!(all(unix, not(target_os = "macos"))) {
        return None;
    }
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .map(|home| home.join(".local/share"))
        })?;
    Some(data.join("Trash"))
}

fn private_dir(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)?;
    if !fs::symlink_metadata(path)?.is_dir() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(())
}

fn encode(path: &Path) -> io::Result<String> {
    let text = path.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    Ok(percent_encoding::utf8_percent_encode(text, &PATH).to_string())
}

const PATH: percent_encoding::AsciiSet = percent_encoding::NON_ALPHANUMERIC
    .remove(b'/')
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

pub fn move_to(trash: &Path, file: &Path) -> io::Result<PathBuf> {
    if !cfg!(all(unix, not(target_os = "macos"))) || !file.is_absolute() {
        return Err(io::ErrorKind::Unsupported.into());
    }
    let files = trash.join("files");
    let info = trash.join("info");
    private_dir(&files)?;
    private_dir(&info)?;
    let name = file
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(io::ErrorKind::InvalidInput)?;
    let record = format!(
        "[Trash Info]\nPath={}\nDeletionDate={}\n",
        encode(file)?,
        chrono::Local::now().format("%Y-%m-%dT%H:%M:%S")
    );
    for index in 1..=999_u16 {
        let leaf = if index == 1 {
            name.to_owned()
        } else {
            format!("{name}.{index}")
        };
        let info_path = info.join(format!("{leaf}.trashinfo"));
        let mut handle = match fs::File::create_new(&info_path) {
            Ok(handle) => handle,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        let target = files.join(&leaf);
        let moved = io::Write::write_all(&mut handle, record.as_bytes())
            .and_then(|()| handle.sync_all())
            .and_then(|()| {
                if fs::symlink_metadata(&target).is_ok() {
                    Err(io::ErrorKind::AlreadyExists.into())
                } else {
                    fs::rename(file, &target)
                }
            });
        match moved {
            Ok(()) => return Ok(target),
            Err(error) => {
                fs::remove_file(&info_path)?;
                if error.kind() != io::ErrorKind::AlreadyExists {
                    return Err(error);
                }
            }
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}
