use crate::cli::Error;
use std::{
    env,
    ffi::OsString,
    path::{Path, PathBuf},
};

pub fn resolve_cli(exe: &Path, override_path: Option<OsString>) -> Result<PathBuf, Error> {
    if let Some(path) = override_path {
        let path = PathBuf::from(path);
        if !path.is_absolute() || !path.is_file() {
            return Err(Error::Launch);
        }
        return Ok(path);
    }
    let name = format!("jd-cli{}", env::consts::EXE_SUFFIX);
    let sibling = exe.with_file_name(&name);
    if sibling.is_file() {
        return Ok(sibling);
    }
    if let Ok(resolved) = exe.canonicalize() {
        let target_sibling = resolved.with_file_name(&name);
        if target_sibling.is_file() {
            return Ok(target_sibling);
        }
    }
    Err(Error::Launch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn resolves_paired_sibling_and_rejects_missing_or_relative_override() {
        let dir = tempfile::tempdir().unwrap();
        let portable = dir.path().join("portable bundle");
        fs::create_dir(&portable).unwrap();
        let desktop = portable.join(format!("jd-desktop{}", env::consts::EXE_SUFFIX));
        let cli = portable.join(format!("jd-cli{}", env::consts::EXE_SUFFIX));
        fs::write(&desktop, b"gui").unwrap();

        assert_eq!(resolve_cli(&desktop, None), Err(Error::Launch));

        fs::write(&cli, b"cli").unwrap();
        assert_eq!(resolve_cli(&desktop, None).unwrap(), cli);

        assert_eq!(
            resolve_cli(&desktop, Some(OsString::from("relative/jd-cli"))),
            Err(Error::Launch)
        );
        assert_eq!(
            resolve_cli(&desktop, Some(portable.as_os_str().to_os_string())),
            Err(Error::Launch)
        );
        assert_eq!(
            resolve_cli(&desktop, Some(dir.path().join("missing").into_os_string())),
            Err(Error::Launch)
        );
        assert_eq!(
            resolve_cli(&desktop, Some(cli.as_os_str().to_os_string())).unwrap(),
            cli
        );
    }

    #[cfg(unix)]
    #[test]
    fn resolves_sibling_through_symlinked_desktop_binary() {
        let dir = tempfile::tempdir().unwrap();
        let real_dir = dir.path().join("bundle dir");
        let link_dir = dir.path().join("bin");
        fs::create_dir(&real_dir).unwrap();
        fs::create_dir(&link_dir).unwrap();
        let desktop = real_dir.join("jd-desktop");
        let cli = real_dir.join("jd-cli");
        fs::write(&desktop, b"gui").unwrap();
        fs::write(&cli, b"cli").unwrap();
        let link = link_dir.join("jd-desktop");
        std::os::unix::fs::symlink(&desktop, &link).unwrap();

        assert_eq!(
            resolve_cli(&link, None).unwrap(),
            cli.canonicalize().unwrap()
        );
    }
}
