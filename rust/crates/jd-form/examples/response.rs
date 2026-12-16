use jd_form::{length, mediatype, response, responseheaders::ResponseHeaders};
use std::{hint::black_box, time::Instant};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let data = concat!(
        "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nContent-Type: text/plain; charset=UTF-8\r\n",
        "X-Test: first\r\nx-test: second\r\n\r\nhello"
    )
    .as_bytes();
    for _ in 0..6 {
        let start = Instant::now();
        let mut sum = 0;
        for _ in 0..2000 {
            let response = response::parse(black_box(data))?;
            let headers = ResponseHeaders::parse(&response.header_block);
            let charset =
                mediatype::try_charset(headers.get("Content-Type"), None)?.ok_or("no charset")?;
            sum += i64::from(response.status)
                + i64::try_from(headers.all("X-Test").len() + charset.len() + response.body.len())?
                + length::content_length(headers.get("Content-Length"))?;
        }
        println!("{sum} {}", start.elapsed().as_nanos() / 2000);
    }
    Ok(())
}
