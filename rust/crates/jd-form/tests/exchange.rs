use jd_form::{
    chain::Chain, disposition, forward, headers::Headers, jar::Jar, length, mediatype,
    redirect::Method, response, responseheaders::ResponseHeaders, setcookie, status,
};
use serde_json::{Value, json};
use std::fmt::Write;
use url::Url;

#[test]
fn replay_exchanges() {
    let fresh = std::env::var_os("JD_EXCHANGE_CASES")
        .map(std::fs::read_to_string)
        .transpose()
        .unwrap()
        .unwrap_or_default();
    for line in include_str!("../../../fixtures/exchange.jsonl")
        .lines()
        .chain(fresh.lines())
    {
        let row: Value = serde_json::from_str(line).unwrap();
        let bytes = row["message"].as_str().unwrap().as_bytes();
        let response = response::parse(bytes).unwrap();
        let fields = ResponseHeaders::parse(&response.header_block);
        let status = response.status;
        let content_type = fields.get("Content-Type");
        let size = fields.get("Content-Length");
        let cookies = fields.all("Set-Cookie");
        let location = fields.get("Location");
        let mut body = String::new();
        for byte in response.body {
            write!(body, "{byte:02x}").unwrap();
        }
        let actual = json!({
            "message":row["message"], "status":status, "ok":status::is_ok(status, &[404]),
            "type":mediatype::content_type(content_type), "charset":mediatype::try_charset(content_type,None).unwrap(),
            "length":length::content_length(size).unwrap(),
            "complete":length::complete(status,size,fields.get("Content-Range")).unwrap(),
            "filename":disposition::filename(fields.get("Content-Disposition")),
            "location":location,"cookies":cookies,
            "body":body
        });
        assert_eq!(actual, row);
        let mut jar = Jar::default();
        for header in cookies {
            jar.add(setcookie::parse("example.invalid", "/start", true, header).unwrap());
        }
        assert_eq!(jar.cookies().len(), 2);
        if let Some(location) = location {
            follow(status, location).unwrap();
        }
    }
}

fn follow(status: i32, location: &str) -> Result<(), Box<dyn std::error::Error>> {
    let url = Url::parse("https://example.invalid/start")?;
    let mut chain = Chain::new(Method::Post, url.as_str())?;
    let (method, next) = chain.follow(status, location)?.ok_or("missing redirect")?;
    assert_eq!(next, url.join(location)?.as_str());
    let mut original = Headers::default();
    original.put("Content-Type", "text/plain");
    original.put("Content-Length", "9");
    let headers = forward::headers(&url, &Url::parse(&next)?, &original, Method::Post, method)
        .map_err(|e| format!("{e:?}"))?;
    assert!(!headers.contains("Content-Length"));
    assert_eq!(headers.contains("Content-Type"), status == 307);
    Ok(())
}
