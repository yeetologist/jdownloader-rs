use super::{Error, Url, Visit, first, json, number, rx};
use std::{
    fmt::Write,
    time::{SystemTime, UNIX_EPOCH},
};
fn random_cookie() -> Result<String, Error> {
    let mut bytes = [0; 10];
    getrandom::fill(&mut bytes).map_err(|_| Error::Io)?;
    let mut value = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Error::Io)?
        .as_millis()
        .to_string();
    value.extend(bytes.iter().map(|v| char::from(b'0' + v % 10)));
    Ok(value)
}
fn player_query(key: &str) -> Result<String, Error> {
    let mut random = [0; 5];
    getrandom::fill(&mut random).map_err(|_| Error::Io)?;
    let mut order = [(15, 3), (10, 2), (12, 1), (14, 0)];
    for i in 0..4 {
        order.swap(i, usize::from(random[i + 1] % 4));
    }
    let flags = order.iter().fold(0, |n, (_, v)| (n << 2) | v) ^ 0xa7;
    let odd = if random[0] % 2 == 0 { random[0] + 1 } else { 1 };
    let seed = [
        odd,
        flags,
        order[0].0 * 16 + order[1].0,
        order[2].0 * 16 + order[3].0,
    ];
    if !key.is_ascii() || !rx!(r"^[a-f0-9]{56,}$").is_match(key) {
        return Err(Error::Protocol);
    }
    let mut columns = seed;
    let mut rows = [0; 7];
    for (i, row) in rows.iter_mut().enumerate() {
        *row = seed[i % 4];
        for (j, col) in columns.iter_mut().enumerate() {
            let p = 8 * i + 2 * j;
            let byte = u8::from_str_radix(&key[p..p + 2], 16).map_err(|_| Error::Protocol)?;
            *row ^= byte;
            *col ^= byte;
        }
    }
    let mut value = format!("{odd:02X}{flags:X}{:02X}{:02X}", seed[2], seed[3]);
    for byte in [
        rows[6], columns[0], rows[5], columns[1], rows[4], columns[2], rows[3], columns[3],
        rows[2], rows[1], rows[0],
    ] {
        write!(value, "{byte:02X}").map_err(|_| Error::Protocol)?;
    }
    Ok(format!("?key1={key}&key2={value}&ft=FC"))
}
impl Visit<'_> {
    pub(super) fn pandora(&mut self, b: &str) -> Result<Option<Url>, Error> {
        let data = json(first(rx!(r"nextVodInfo\s*=\s*(\{.*?\});"), b).ok_or(Error::NotFound)?)?;
        let info = &data["flvInfo"];
        let title = info["title"].as_str().ok_or(Error::NotFound)?;
        self.named(title, ".flv");
        self.info.size = Some(
            number(&info["filesize"])
                .filter(|n| *n > 0)
                .ok_or(Error::NotFound)?,
        );
        if !self.download {
            return Ok(None);
        }
        let path = if let Some(src) = info["flv"].as_str() {
            let raw = first(rx!(r"(/[^/]+/_user////.+)"), src).ok_or(Error::Protocol)?;
            let user = first(rx!(r"[?&]ch_userid=([a-z0-9]{2,})"), self.link.url.as_str())
                .ok_or(Error::Protocol)?;
            if !user.is_ascii() {
                return Err(Error::Protocol);
            }
            raw.replace(
                "/_user////",
                &format!("/_user/{}/{}/{user}/", &user[..1], &user[1..2]),
            )
        } else {
            first(rx!(r#"var vod = "http.*?\.tv([^"]+)""#), b)
                .ok_or(Error::Protocol)?
                .to_owned()
        };
        let dummy = 10000 + getrandom::u32().map_err(|_| Error::Io)? % 40000;
        let (_, reply) =
            self.page(self.endpoint(&format!("/channel/cryptKey.ptv?dummy={dummy}?"))?)?;
        let key = first(rx!(r#""([^"]+)""#), &reply).ok_or(Error::Protocol)?;
        let query = player_query(key)?;
        for name in ["PCID", "RC"] {
            self.cookies
                .set_domain("pandora.tv", name, &random_cookie()?);
        }
        let country = self.cookie("ipCountry").ok_or(Error::Protocol)?;
        if !rx!(r"^[a-z]{2}$").is_match(&country) {
            return Err(Error::Protocol);
        }
        let base = "https://trans-idx.pandora.tv/flvorgx.pandora.tv";
        let options = format!("&class=normal&country={country}&skip=0&method=differ");
        let index = self.endpoint(&format!("{base}{path}{query}{options}"))?;
        let (_, reply) = self.page(index)?;
        if reply.contains("error") {
            return Err(Error::Protocol);
        }
        self.direct(first(rx!(r#""([^"]+)""#), &reply))
    }
}
