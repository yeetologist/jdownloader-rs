use jd_download::publish::{NameError, validate_name};

#[test]
fn rejects_paths_streams_and_nonportable_leaves() {
    for name in [
        "",
        " ",
        ".",
        "..",
        "../escape",
        "..\\escape",
        "a/b",
        "a\\b",
        "a/",
        "/root",
        r"C:drive",
        r"C:\absolute",
        r"\\share\file",
        r"\\?\C:\device",
        "a:stream:$DATA",
        " start",
        "end.",
        "end ",
        "hidden\u{202e}txt.exe",
        "a\u{2066}b",
    ] {
        assert!(validate_name(name).is_err(), "{name:?}");
    }
    for c in ('\0'..='\u{1f}')
        .chain('\u{7f}'..='\u{9f}')
        .chain("<>:\"/\\|?*".chars())
    {
        for name in [format!("{c}x"), format!("x{c}y"), format!("x{c}")] {
            assert!(validate_name(&name).is_err(), "{name:?}");
        }
    }
}

#[test]
fn rejects_devices_even_with_extensions_and_padding() {
    let devices = ["con", "pRn", "aUx", "Nul", "CONin$", "ConOUT$", "clock$"];
    let ports = ["CoM", "lPt"]
        .into_iter()
        .flat_map(|prefix| "0123456789¹²³".chars().map(move |n| format!("{prefix}{n}")));
    for device in devices.map(String::from).into_iter().chain(ports) {
        for tail in ["", ".log", "   .log.old", "..dat"] {
            let name = format!("{device}{tail}");
            assert_eq!(validate_name(&name), Err(NameError::Reserved), "{name:?}");
        }
    }
}

#[test]
fn portable_names_and_component_length_in_utf8_bytes() {
    for name in [
        ".env",
        "..cache",
        "a..b",
        "文 件 🦀.log",
        "AUXiliary",
        "com10",
        "backup.nul",
        "100%20",
    ] {
        assert_eq!(validate_name(name), Ok(()), "{name:?}");
    }
    for unit in ["x", "ä", "文", "🦀"] {
        for bytes in 250..=260 {
            let name = unit.repeat(bytes / unit.len()) + &"x".repeat(bytes % unit.len());
            assert_eq!(
                validate_name(&name),
                if bytes <= 255 {
                    Ok(())
                } else {
                    Err(NameError::TooLong)
                }
            );
        }
    }
}
