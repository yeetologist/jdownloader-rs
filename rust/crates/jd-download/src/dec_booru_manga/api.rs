use super::{Api, Crawler, Error, Value, address, array, field, json, query, rx};
use crate::hostweb::text::decode;

fn title(v: &Value) -> Option<String> {
    field(v)
        .or_else(|| field(&v["en"]))
        .or_else(|| v.as_object()?.values().find_map(field))
        .map(str::to_owned)
}
fn id(v: &Value) -> Option<String> {
    field(v)
        .map(str::to_owned)
        .or_else(|| v.as_u64().map(|n| n.to_string()))
}
const MANGA: &str = "https://api.mangadex.org";
const PIXIV: &str = "https://www.pixiv.net/ajax";

impl<A: Api> Crawler<'_, A> {
    pub(super) fn manga(&mut self) -> Result<(), Error> {
        let root = self.root.clone();
        let key = root.path().split('/').nth(2).ok_or(Error::InvalidUrl)?;
        if root.path().starts_with("/chapter/") {
            if key.bytes().all(|b| b.is_ascii_digit()) {
                self.fetch(&root)?;
                let target = self.web.last_url().ok_or(Error::Protocol)?.clone();
                if target == root {
                    return Err(Error::NotFound);
                }
                self.add(target.as_str());
                return Ok(());
            }
            let data = self.request(&format!(
                "{MANGA}/chapter/{key}?includes[]=scanlation_group&includes[]=manga&includes[]=user"
            ))?;
            let attr = &data["data"]["attributes"];
            let series = title(&attr["mangaTitle"]).or_else(|| {
                array(&data["data"]["relationships"])
                    .iter()
                    .find(|r| r["type"] == "manga")
                    .and_then(|r| title(&r["attributes"]["title"]))
            });
            let parts = [
                series,
                field(&attr["volume"]).map(|s| format!("Vol_{s}")),
                field(&attr["chapter"]).map(|s| format!("Ch_{s}")),
                title(&attr["title"]),
                title(&attr["translatedLanguage"]),
            ];
            self.title = Some(parts.into_iter().flatten().collect::<Vec<_>>().join("-"));
            let home = self.request(&format!("{MANGA}/at-home/server/{key}?forcePort443=false"))?;
            let base = field(&home["baseUrl"]).ok_or(Error::Protocol)?;
            let hash = field(&home["chapter"]["hash"]).ok_or(Error::Protocol)?;
            for page in array(&home["chapter"]["data"])
                .iter()
                .filter_map(field)
                .take(self.options.max_items)
            {
                self.add(&format!("{base}/data/{hash}/{page}"));
            }
        } else {
            let data = self.request(&format!(
                "{MANGA}/manga/{key}/?includes[]=artist&includes[]=author&includes[]=cover_art"
            ))?;
            let series = title(&data["data"]["attributes"]["title"]);
            let tab = query(&root, "tab");
            if tab.as_deref() != Some("chapters") {
                self.title = series.as_ref().map(|s| format!("{s} Covers"));
                self.feed(key, true)?;
            }
            if tab.as_deref() != Some("art") && !self.full() {
                self.title = series;
                self.feed(key, false)?;
            }
        }
        Ok(())
    }
    fn feed(&mut self, key: &str, covers: bool) -> Result<(), Error> {
        let mut offset = 0;
        for _ in 0..self.options.max_pages {
            let endpoint = if covers {
                format!("{MANGA}/cover?order[volume]=asc&manga[]={key}&limit=32&offset={offset}")
            } else {
                format!(
                    "{MANGA}/manga/{key}/feed?limit=32&includes[]=scanlation_group&includes[]=user&order[volume]=desc&order[chapter]=desc&offset={offset}&contentRating[]=safe&contentRating[]=suggestive&contentRating[]=erotica&contentRating[]=pornographic"
                )
            };
            let page = self.request(&endpoint)?;
            let rows = array(&page["data"]);
            for row in rows {
                if covers && let Some(file) = field(&row["attributes"]["fileName"]) {
                    self.add(&format!("https://uploads.mangadex.org/covers/{key}/{file}"));
                }
                if !covers && let Some(chapter) = field(&row["id"]) {
                    self.add(&format!("https://mangadex.org/chapter/{chapter}"));
                }
                if self.full() {
                    return Ok(());
                }
            }
            offset += rows.len();
            if rows.len() < 32 || page["total"].as_u64().is_some_and(|n| n <= offset as u64) {
                break;
            }
        }
        Ok(())
    }
    pub(super) fn pixiv(&mut self) -> Result<(), Error> {
        let root = self.root.clone();
        let key = query(&root, "illust_id")
            .filter(|s| {
                root.path().ends_with("/member_illust.php")
                    && !s.is_empty()
                    && s.bytes().all(|b| b.is_ascii_digit())
            })
            .or_else(|| {
                root.path()
                    .split('/')
                    .find(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
                    .map(str::to_owned)
            })
            .ok_or(Error::InvalidUrl)?;
        if root.path().contains("/users/") {
            return self.profile(&key);
        }
        let base = format!("{PIXIV}/illust/{key}");
        let response = self.request(&base)?;
        if response["error"] == true {
            return Err(Error::Restricted);
        }
        let body = &response["body"];
        self.title = field(&body["illustTitle"])
            .or_else(|| field(&body["title"]))
            .map(|s| format!("{key} {s}"));
        if body["illustType"] == 2 {
            let meta = format!("{base}/ugoira_meta?lang=en");
            let animation = self.request(&meta)?;
            self.add(field(&animation["body"]["originalSrc"]).ok_or(Error::Protocol)?);
            self.add(&meta);
        } else if body["pageCount"].as_u64().is_some_and(|n| n > 1)
            || field(&body["urls"]["original"]).is_none()
        {
            let pages = self.request(&format!("{base}/pages?lang=en"))?;
            for page in array(&pages["body"]).iter().take(self.options.max_items) {
                if let Some(url) = field(&page["urls"]["original"]) {
                    self.add(url);
                }
            }
        } else if let Some(url) = field(&body["urls"]["original"]) {
            self.add(url);
        }
        Ok(())
    }
    fn profile(&mut self, key: &str) -> Result<(), Error> {
        let root = self.root.clone();
        let html = self.fetch(&root)?;
        self.title = super::html::heading(&html).map(|s| s.trim_end_matches(" [pixiv]").to_owned());
        let bookmarks = root.path().contains("/bookmarks/");
        let mut offset = 0;
        for _ in 0..self.options.max_pages {
            let path = if bookmarks {
                format!("illusts/bookmarks?lang=en&tag=&offset={offset}&limit=100&rest=show")
            } else {
                "profile/all?lang=en".to_owned()
            };
            let data = self.request(&format!("{PIXIV}/user/{key}/{path}"))?;
            let body = &data["body"];
            for kind in ["illusts", "manga"] {
                if (kind == "illusts" && root.path().ends_with("/manga"))
                    || (kind == "manga" && root.path().ends_with("/illustrations"))
                {
                    continue;
                }
                if let Some(map) = body[kind].as_object() {
                    for item in map.keys() {
                        self.add(&format!("/artworks/{item}"));
                        if self.full() {
                            return Ok(());
                        }
                    }
                }
            }
            let works = array(&body["works"]);
            for work in works {
                if let Some(item) = id(&work["illustId"]).or_else(|| id(&work["id"])) {
                    self.add(&format!("/artworks/{item}"));
                }
            }
            if !bookmarks || works.len() < 100 || self.full() {
                break;
            }
            offset += works.len();
        }
        Ok(())
    }
    pub(super) fn sketch(&mut self) -> Result<(), Error> {
        let user = self.root.path().trim_matches('/');
        let mut next = address(&format!(
            "https://sketch.pixiv.net/api/walls/{user}/posts/public.json?count=20"
        ))?;
        self.title = Some(user.to_owned());
        for _ in 0..self.options.max_pages {
            let data = json(&self.fetch(&next)?)?;
            for post in array(&data["data"]["items"]) {
                for media in array(&post["media"]) {
                    if let Some(url) = field(&media["photo"]["original"]["url"]) {
                        self.add(url);
                    }
                    if self.full() {
                        return Ok(());
                    }
                }
            }
            let Some(path) = field(&data["_links"]["next"]["href"]) else {
                break;
            };
            next = next.join(path).map_err(|_| Error::Protocol)?;
        }
        Ok(())
    }
    pub(super) fn sankaku(&mut self) -> Result<(), Error> {
        let root = self.root.clone();
        let path = root.path().trim_matches('/');
        let lang = path
            .split('/')
            .next()
            .filter(|s| (2..=3).contains(&s.len()))
            .unwrap_or("en");
        let base = format!("https://beta.sankakucomplex.com/{lang}");
        let tags = query(&root, "tags").unwrap_or_default();
        self.title = Some(tags.clone());
        let api = "https://sankakuapi.com";
        if let Some((_, book)) = path.split_once("books/") {
            let pool = self.request(&format!(
                "{api}/pools/{book}?lang={lang}&includes[]=series&exceptStatuses[]=deleted"
            ))?;
            if let (Some(author), Some(name)) = (
                field(&pool["author"]["name"]),
                field(&pool["name_en"]).or_else(|| field(&pool["name_ja"])),
            ) {
                self.title = Some(format!("{author} - {name}"));
            }
            for (i, post) in array(&pool["posts"])
                .iter()
                .take(self.options.max_items)
                .enumerate()
            {
                if let Some(key) = id(&post["id"]) {
                    self.add(&format!(
                        "{base}/post/show/{key}?tags=pool%3A{book}&page={i}"
                    ));
                }
            }
            return Ok(());
        }
        let books = path.ends_with("books");
        let mut endpoint = if books {
            address(&format!(
                "{api}/pools/keyset?lang={lang}&limit=20&includes[]=series"
            ))?
        } else {
            address(&format!(
                "{api}/posts/keyset?lang={lang}&limit=40&hide_posts_in_books=in-larger-tags"
            ))?
        };
        endpoint.query_pairs_mut().append_pair("tags", &tags);
        if books {
            endpoint.query_pairs_mut().append_pair("pool_type", "0");
        } else if let Some(page) = query(&root, "page") {
            endpoint.query_pairs_mut().append_pair("page", &page);
        }
        let mut next = endpoint.clone();
        for _ in 0..self.options.max_pages {
            let data = json(&self.fetch(&next)?)?;
            if data["success"] == false {
                return Err(Error::Restricted);
            }
            for item in array(&data["data"]) {
                if let Some(key) = id(&item["id"]) {
                    let kind = if books { "books" } else { "post/show" };
                    let mut url = address(&format!("{base}/{kind}/{key}"))?;
                    url.query_pairs_mut().append_pair("tags", &tags);
                    self.add(url.as_str());
                }
                if self.full() {
                    return Ok(());
                }
            }
            let Some(cursor) = field(&data["meta"]["next"]) else {
                break;
            };
            next = endpoint.clone();
            next.query_pairs_mut().append_pair("next", cursor);
        }
        Ok(())
    }
    pub(super) fn nhentai(&mut self) -> Result<(), Error> {
        let root = self.root.clone();
        let key = root.path().trim_matches('/').trim_start_matches("g/");
        let mut html = String::new();
        let data = if self.host == "nhentai.xxx" {
            None
        } else {
            match self.request(&format!("https://nhentai.net/api/v2/galleries/{key}")) {
                Ok(data) => Some(data),
                Err(
                    Error::NotFound | Error::Protocol | Error::Restricted | Error::AccountRequired,
                ) => None,
                Err(e) => return Err(e),
            }
        };
        let data = if let Some(data) = data {
            data
        } else {
            html = self.fetch(&root)?;
            rx!(r#"(?:JSON\.parse|parseJSON)\(\s*["'](\{.*?\})["']\s*\)"#)
                .captures(&html)
                .and_then(|c| {
                    json(&c[1])
                        .or_else(|_| json(&c[1].replace("\\\"", "\"")))
                        .ok()
                })
                .unwrap_or_default()
        };
        self.title = field(&data["title"]["english"])
            .or_else(|| field(&data["title"]["japanese"]))
            .map(str::to_owned)
            .or_else(|| super::html::heading(&html));
        let count = array(&data["pages"])
            .len()
            .max(array(&data["images"]["pages"]).len());
        if count > 0 {
            for i in 1..=count.min(self.options.max_items) {
                self.add(&format!("https://nhentai.net/g/{key}/{i}/"));
            }
        } else {
            for m in rx!(r"/g/(\d+)/\d+/?").captures_iter(&html) {
                if &m[1] == key {
                    self.add(&m[0]);
                }
            }
        }
        Ok(())
    }
    pub(super) fn hitomi(&mut self) -> Result<(), Error> {
        let key = rx!(r"(\d+)\.html$")
            .captures(self.root.path())
            .ok_or(Error::InvalidUrl)?[1]
            .to_owned();
        let page = address(&format!("https://hitomi.la/galleries/{key}.html"))?;
        let html = self.fetch(&page)?;
        let script = rx!(r#"src=["']([^"']+/\d+\.js)["']"#)
            .captures_iter(&html)
            .find(|m| m[1].ends_with(&format!("/{key}.js")))
            .map_or_else(
                || format!("https://ltn.gold-usergeneratedcontent.net/galleries/{key}.js"),
                |m| decode(&m[1]),
            );
        let js = self.fetch(&page.join(&script).map_err(|_| Error::Protocol)?)?;
        let data = json(
            js.trim()
                .split_once('=')
                .map_or_else(|| js.trim(), |(_, s)| s.trim())
                .trim_end_matches(';'),
        )?;
        self.title = title(&data["title"]);
        let mut routing = None;
        for file in array(&data["files"]).iter().take(self.options.max_items) {
            if let Some(url) = field(&file["url"]) {
                self.add(url);
            } else {
                if routing.is_none() {
                    let gg =
                        self.fetch(&address("https://ltn.gold-usergeneratedcontent.net/gg.js")?)?;
                    routing = Some(Routing::parse(&gg)?);
                }
                self.add(&routing.as_ref().ok_or(Error::Protocol)?.image(file)?);
            }
        }
        Ok(())
    }
}

struct Routing {
    prefix: String,
    default: usize,
    exceptions: std::collections::HashSet<usize>,
}
impl Routing {
    fn parse(gg: &str) -> Result<Self, Error> {
        let prefix = rx!(r#"\bb\s*:\s*['"](\d+/)['"]"#)
            .captures(gg)
            .ok_or(Error::Unsupported)?[1]
            .to_owned();
        let default = rx!(r"\b(?:var|let)\s+o\s*=\s*([01])")
            .captures(gg)
            .ok_or(Error::Unsupported)?[1]
            .parse()
            .map_err(|_| Error::Protocol)?;
        let exceptions = rx!(r"case\s+(\d+)\s*:")
            .captures_iter(gg)
            .filter_map(|m| m[1].parse().ok())
            .collect();
        Ok(Self {
            prefix,
            default,
            exceptions,
        })
    }
    fn image(&self, file: &Value) -> Result<String, Error> {
        let hash = field(&file["hash"])
            .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or(Error::Protocol)?;
        let n = usize::from_str_radix(&format!("{}{}", &hash[63..], &hash[61..63]), 16)
            .map_err(|_| Error::Protocol)?;
        let shard = 1 + (self.default ^ usize::from(self.exceptions.contains(&n)));
        let name = field(&file["name"]).unwrap_or_default();
        let (host, folder, ext) = if file["haswebp"] == 1 {
            ("w", "", "webp")
        } else if file["hasavif"] == 1 {
            ("a", "", "avif")
        } else {
            (
                "i",
                "images/",
                name.rsplit_once('.').ok_or(Error::Protocol)?.1,
            )
        };
        Ok(format!(
            "https://{host}{shard}.gold-usergeneratedcontent.net/{folder}{}{n}/{hash}.{ext}",
            self.prefix
        ))
    }
}
