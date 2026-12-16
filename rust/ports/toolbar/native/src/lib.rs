#![forbid(unsafe_code)]

pub const WATCH_BUTTON_SCRIPT: &str = concat!(
    "document.getElementById('watch-headline-user-info').innerHTML+=' ",
    r#"<button onclick=";return false;" title="Narf" type="button" "#,
    r#"class="yt-uix-tooltip-reverse yt-uix-button yt-uix-button-default yt-uix-tooltip" "#,
    r#"id="watch-share" data-button-action="neeee" role="button" data-tooltip-text="Aber sicher">"#,
    r#"<span class="yt-uix-button-content">Herunterladen </span></button>';"#,
);
