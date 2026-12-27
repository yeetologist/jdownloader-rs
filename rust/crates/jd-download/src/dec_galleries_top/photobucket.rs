use super::{Error, Gallery, Method, Url, albums::json};
use http::{HeaderMap, HeaderValue};
use serde_json::{Value, json};

const USERS: &str = "query GetAllPublicAlbums($owner:String!,$sortBy:Sorter!){getAllPublicAlbums(owner:$owner,sortBy:$sortBy){id}}";
const DETAILS: &str = "query GetPublicAlbumDetails($owner:String!,$albumId:String!){getPublicAlbumDetails(owner:$owner,albumId:$albumId){title imageCount nestedAlbumsCount}}";
const IMAGES: &str = "query GetPublicAlbumImagesV2($albumId:String!,$scrollPointer:String,$sortBy:Sorter){getPublicAlbumImagesV2(albumId:$albumId,scrollPointer:$scrollPointer,sortBy:$sortBy,pageSize:40,password:\"\"){scrollPointer items{id originalFilename originalImage{size}}}}";
const CHILDREN: &str = "query GetPublicSubAlbumsV2($albumId:String!,$scrollPointer:String,$username:String!,$sortBy:Sorter){getPublicSubAlbumsV2(albumId:$albumId,scrollPointer:$scrollPointer,username:$username,sortBy:$sortBy,nestedImagesCount:0,pageSize:14){scrollPointer items{id}}}";

impl Gallery<'_> {
    fn graphql(&mut self, query: &str, variables: &Value) -> Result<Value, Error> {
        let name = query
            .split_once(' ')
            .and_then(|(_, s)| s.split_once('('))
            .ok_or(Error::Protocol)?
            .0;
        let mut headers = HeaderMap::new();
        for (key, val) in [
            ("content-type", "application/json"),
            ("origin", "https://next.photobucket.com"),
            ("referer", "https://next.photobucket.com/"),
            ("apollographql-client-name", "photobucket-web"),
            ("apollographql-client-version", "1.26.0"),
        ] {
            headers.insert(key, HeaderValue::from_static(val));
        }
        let body = json!({"operationName":name,"query":query,"variables":variables});
        let url = Url::parse("https://app.photobucket.com/api/graphql/v2")
            .map_err(|_| Error::InvalidUrl)?;
        let page = self.fetch(&url, Method::Post(body.to_string()), &headers)?;
        let mut data = json(&page.body)?;
        if data["errors"].as_array().is_some_and(|a| !a.is_empty()) {
            return Err(Error::Restricted);
        }
        let key = name.replacen("Get", "get", 1);
        data["data"]
            .get_mut(key)
            .map(Value::take)
            .ok_or(Error::Protocol)
    }

    pub(super) fn photobucket(&mut self) -> Result<(), Error> {
        let root = self.root.clone();
        let mut parts = root.path().trim_end_matches('/').split('/').skip(2);
        let user = parts.next().ok_or(Error::InvalidUrl)?;
        let sort = json!({"field":"TITLE","desc":false});
        let Some(id) = parts.nth(1) else {
            let albums = self.graphql(USERS, &json!({"owner":user,"sortBy":sort}))?;
            for album in albums.as_array().ok_or(Error::Protocol)? {
                let key = album["id"].as_str().ok_or(Error::Protocol)?;
                self.add(&root, &format!("/u/{user}/a/{key}"), None, None, false);
            }
            return Ok(());
        };
        let details = self.graphql(DETAILS, &json!({"owner":user,"albumId":id}))?;
        let title = details["title"].as_str().ok_or(Error::Protocol)?;
        self.title(title);
        for (op, count) in [(IMAGES, "imageCount"), (CHILDREN, "nestedAlbumsCount")] {
            let total = details[count].as_u64().ok_or(Error::Protocol)?;
            let start = self.items.len();
            let mut cursor = None::<String>;
            while !self.done() && ((self.items.len() - start) as u64) < total {
                let vars = if op == CHILDREN {
                    json!({"albumId":id,"username":user,"scrollPointer":cursor,"sortBy":sort})
                } else {
                    json!({"albumId":id,"scrollPointer":cursor,"sortBy":cursor.as_ref().map(|_|json!({"field":"DATE","desc":true}))})
                };
                let page = self.graphql(op, &vars)?;
                let before = self.items.len();
                for row in page["items"].as_array().ok_or(Error::Protocol)? {
                    let key = row["id"].as_str().ok_or(Error::Protocol)?;
                    let path = if op == IMAGES {
                        format!("/u/{user}/a/{id}/p/{key}")
                    } else {
                        format!("/u/{user}/a/{key}")
                    };
                    self.add(
                        &root,
                        &path,
                        row["originalFilename"].as_str(),
                        row["originalImage"]["size"].as_u64(),
                        false,
                    );
                }
                let next = page["scrollPointer"].as_str().filter(|s| !s.is_empty());
                if before == self.items.len() || next.is_none() || cursor.as_deref() == next {
                    break;
                }
                cursor = next.map(str::to_owned);
            }
        }
        for item in &mut self.items {
            item.subdir = crate::crawl::sanitize_subdir(&format!("{user}/{title}"));
        }
        Ok(())
    }
}
