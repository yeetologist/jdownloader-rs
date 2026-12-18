use jd_form::{Form, InputField};
use std::time::Instant;

fn main() -> Result<(), jd_distance::Error> {
    let keys = [
        "filename",
        "file_name",
        "downloadLink",
        "download_url",
        "fileSize",
        "fileId",
    ];
    let queries = ["filenam", "download_url", "link", "id", "fileSize", "file"];
    let mut form = Form::default();
    for key in keys {
        form.insert(
            InputField {
                key: Some(key.to_owned()),
                value: Some(String::new()),
                disabled: false,
            },
            -1,
        );
    }
    for _ in 0..6 {
        let mut checksum = 0;
        let start = Instant::now();
        for i in 0..100_000 {
            checksum += form
                .best_variable(Some(queries[i % queries.len()]))?
                .map_or(0, str::len);
        }
        println!("{checksum} {}", start.elapsed().as_nanos() / 100_000);
    }
    Ok(())
}
