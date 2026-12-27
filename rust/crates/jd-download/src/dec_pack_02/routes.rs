use super::{Url, on_domain, rx};

macro_rules! routes {
    ($( [$main:literal $(,$alias:literal)*] => $pattern:literal),+ $(,)?) => {
        pub const ALL_DOMAINS: &[&str] = &[$($main, $($alias,)*)+];

        pub(super) fn family(host: &str) -> Option<&'static str> {
            $(if [$main, $($alias),*].iter().any(|d|on_domain(host,d)){return Some($main);})+
            None
        }

        #[must_use]
        pub fn site_host(url: &Url) -> Option<&'static str> {
            if url.port().is_some() || !url.username().is_empty() || url.password().is_some(){return None;}
            let host=url.host_str()?;
            let raw=&url[..url::Position::AfterQuery];
            match family(host)? {
                $($main if rx!($pattern).is_match(raw)=>Some($main),)+
                _=>None,
            }
        }
    };
}

routes! {
["ponselharian.com","besargaji.com","bahasteknologi.com"] => r#"^(?:https?://(?:www\.)?(?:ponselharian\.com|besargaji\.com|bahasteknologi\.com)/([A-Za-z0-9\-]+))$"#,
["ukdevilz.com"] => r#"^(?:https?://(?:www\.)?(?:ukdevilz\.com)/(?:watch|video)/-?\d+_\d+)$"#,
["novids.com"] => r#"^(?:https?://(?:www\.)?(?:novids\.com)/(?:watch|video)/-?\d+_\d+)$"#,
["mat6tube.com"] => r#"^(?:https?://(?:www\.)?(?:mat6tube\.com)/(?:watch|video)/-?\d+_\d+)$"#,
["noodlemagazine.com"] => r#"^(?:https?://(?:www\.)?(?:noodlemagazine\.com)/(?:watch|video)/-?\d+_\d+)$"#,
["exporntoons.net"] => r#"^(?:https?://(?:www\.)?(?:exporntoons\.net)/(?:watch|video)/-?\d+_\d+)$"#,
["blog.jav4you.com"] => r#"^(?:https?://(?:www\.)?blog\.jav4you\.com/\d{4}/\d{2}/[a-z0-9\-]+/)$"#,
["blogger.com"] => r#"^(?:https?://([a-z0-9\-]+\.)?blogger\.com/video\.g\?token=[a-zA-Z0-9\-_]+)$"#,
["bluemediafiles.com"] => r#"^(?:https?://(?:www\.)?bluemediafiles\.com/url-generator\.php\?url=.+)$"#,
["boards.4chan.org","boards.4channel.org"] => r#"^(?:https?://[\w\.]*?boards\.(?:4chan|4channel)\.org/[0-9a-z]{1,}/(thread/\d+)?)$"#,
["burningseries.ac","bs.to","burningseries.co","burningseries.sx","burningseries.vc","burningseries.cx","burningseries.nz","burningseries.se","burning-series.io","burningseries.tw","bs.cine.to","burning-series.fun","bs-to.fun"] => r#"^(?:https?://(?:www\.)?(?:burningseries\.ac|bs\.to|burningseries\.co|burningseries\.sx|burningseries\.vc|burningseries\.cx|burningseries\.nz|burningseries\.se|burning-series\.io|burningseries\.tw|bs\.cine\.to|burning-series\.fun|bs-to\.fun)/(serie/.*|out/\d+))$"#,
["btcut.io","psa.btcut.io"] => r#"^(?:https?://(?:www\.)?(?:btcut\.io|psa\.btcut\.io)/[A-Za-z0-9]+)$"#,
["byte.to"] => r#"^(?:https?://(?:www\.)?byte\.to/(?:category/[A-Za-z0-9\-/]+-\d+\.html|\?id=\d+)|https?://byte\.to/go\.php\?hash=.+)$"#,
["jdownloader.org"] => r#"^(?:(?:cnl://jdownloader\.org/|http://jdownloader\.org/cnl/).+/)$"#,
["cadooz.com"] => r#"^(?:https?://ecard\.(?:cadooz\.com)/frontend/(?:ecard\.do\?id=|barcode\.do\?hndshk=)([A-Za-z0-9]{20}))$"#,
["camhub.cc"] => r#"^(?:https?://(?:www\.)?camhub\.cc/videos/\d+/([a-z0-9\-]+)/)$"#,
["camshowdownload.com"] => r#"^(?:https?://(?:www\.)?(?:camshowdownload\.com)/(([^/]+/)?video/.+|(dl|download)/.+|[\w\-]+/[\w\-]+/model/[\w\-]+/[\w\-]+))$"#,
["camvault.xyz","camvault.to"] => r#"^(?:https?://(?:www\.)?(?:camvault\.xyz|camvault\.to)/download/[A-Za-z0-9\-_]+\-\d+\.html)$"#,
["catcut.net","cclx.win"] => r#"^(?:https?://(?:www\.)?(?:catcut\.net|cclx\.win)/(?:s/)?[A-Za-z0-9]+)$"#,
["cd-vs.com"] => r#"^(?:https?://(?:\w+\.)?(?:cd-vs\.com)/embed/([a-f0-9\-]+))$"#,
["ceskatelevize.cz"] => r#"^(?:https?://(?:www\.)?ceskatelevize\.cz/(?:porady|ivysilani)/.+)$"#,
["chauthanh.info"] => r#"^(?:https?://[\w\.]*?chauthanh\.info/(animeDownload/anime/.*?|\w+/view/[^/]+)\.html)$"#,
["chip.de"] => r#"^(?:https?://(?:[a-z0-9\-]+\.)?(?:chip\.de)/bildergalerie/([^/]+)_(\d+)\.html)$"#,
["chip.eu","chip.asia"] => r#"^(?:https?://(?:[a-z0-9\-]+\.)?(?:chip\.eu|chip\.asia)/bildergalerie/([^/]+)_(\d+)\.html)$"#,
["civitai.com","civitai.red"] => r#"^(?:https?://(?:www\.)?(?:civitai\.com|civitai\.red)/(models/.+|posts/\d+|user/.+))$"#,
["classiccinemaonline.com"] => r#"^(?:https?://(www\.)?classiccinemaonline\.com/(?:index.php/)?.+$)$"#,
["clicka.cc"] => r#"^(?:https?://(?:www\.)?(?:clicka\.cc)/.+)$"#,
["clictune.com","mylinks.xyz","dlink4.com","dlink8.com"] => r#"^(?:https?://(?:www\.)?(?:clictune\.com|mylinks\.xyz|dlink4\.com|dlink8\.com)/([A-Za-z0-9]+))$"#,
["canna-power.to","canna.to"] => r#"^(?:https?://(?:www\.|[a-z]{2}\.)?(?:canna-power\.to|canna\.to)/(?:cpuser/)?links\.php\?action=[^<>"/&]+&kat_id=\d+&fileid=\d+)$"#,
["comunidadmontepinar.es"] => r#"^(?:https?://(?:www\.)?comunidadmontepinar\.es/episodios/\d+x\d+)$"#,
["container.cool"] => r#"^(?:https?://(?:www\.)?(?:container\.cool)/d/[A-Za-z0-9]+)$"#,
}

#[must_use]
pub fn is_container(url: &Url) -> bool {
    site_host(url).is_some()
}

#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    let site = site_host(url)?;
    let mut u = url.clone();
    u.set_fragment(None);
    if site == "jdownloader.org" {
        return Some(u);
    }
    u.set_scheme("https").ok()?;
    match site {
        "cadooz.com" => {
            let id = url.query_pairs().next()?.1;
            u.set_path("/frontend/ecard.do");
            u.set_query(Some(&format!("id={id}")));
        }
        "canna-power.to" => {
            u.set_path("/links.php");
            u.set_query(Some(&format!(
                "action=popup&{}",
                url.query()?.split_once('&')?.1
            )));
        }
        "burningseries.ac"
            if !matches!(
                url.host_str()?.trim_start_matches("www."),
                "burningseries.sx" | "burningseries.cx" | "bs.cine.to"
            ) =>
        {
            u.set_host(Some(site)).ok()?;
        }
        _ => (),
    }
    Some(u)
}

#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    canonical(url).map(Into::into)
}
