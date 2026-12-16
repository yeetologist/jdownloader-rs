#![forbid(unsafe_code)]

pub fn handle(_url: Option<String>) -> Result<String, String> {
    Ok(jd_toolbar::WATCH_BUTTON_SCRIPT.to_owned())
}

#[cfg(test)]
mod tests {
    use super::handle;

    #[test]
    fn ignores_even_null_and_markup_in_urls() {
        let baseline = handle(None);
        for url in ["", "https://youtu.be/aB3_456-789", "'🎵</button>\0"] {
            assert_eq!(handle(Some(url.to_owned())), baseline);
        }
    }

    #[test]
    fn preserves_watch_target_and_label_spacing() -> Result<(), String> {
        let text = handle(None)?;
        assert!(text.starts_with(
            "document.getElementById('watch-headline-user-info').innerHTML+=' <button "
        ));
        assert!(text.contains(r#"id="watch-share" data-button-action="neeee""#));
        assert!(text.ends_with(">Herunterladen </span></button>';"));
        Ok(())
    }
}
