use jd_download::ephemeral::get;
use std::io::ErrorKind;

#[test]
fn invalid_input_is_rejected_without_echoing_it() {
    for raw in [
        "",
        "not a link",
        "file:///hidden.mp4",
        "http://127.0.0.1/hidden.mp4",
        "https://127.0.0.1/hidden.mp4?key=private",
        "https://user:private@localhost/hidden.mp4",
        "https://bunkr.cr@localhost/hidden.mp4",
        "https://cdn.bunkr.cr.localhost/hidden.mp4",
        "https://localhost/hidden.mp4?next=https://cdn.bunkr.cr/hidden.mp4",
    ] {
        let error = get(raw).err().expect("invalid link accepted");
        assert_eq!(error.kind(), ErrorKind::InvalidInput);
        let report = format!("{error} {error:?}");
        for part in [
            "://",
            "localhost",
            "127.0.0.1",
            "hidden",
            "private",
            "not a link",
        ] {
            assert!(!report.contains(part));
        }
    }
}
