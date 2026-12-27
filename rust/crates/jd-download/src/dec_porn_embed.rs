use crate::{
    crawl::{Entry, Error, Options, Output, parse_http_url, referer_headers},
    hostweb::{
        Api, Net, Scope, Session, read_text, redirect,
        text::{decode, first, rx},
    },
    providers::on_domain,
};
use jd_form::cancel::CancelToken;
use reqwest::Url;

mod extract;
mod rules;
mod sex;
#[cfg(test)]
mod tests;

pub const LOOPBACK_VAR: &str = "JD_DEC_PORN_EMBED_ALLOW_LOOPBACK";

macro_rules! domains {
    ($($main:literal $(| $alias:literal)*),+ $(,)?) => {
        pub const ALL_DOMAINS: &[&str] = &[$($main, $($alias,)*)+];

        fn primary(host: &str) -> Option<&'static str> {
            match host {
                $($main $(| $alias)* => Some($main),)+
                _ => None,
            }
        }
    };
}

domains! {
    "amateurmasturbations.com",
    "badjojo.com"
        | "realityxxxtube.com"
        | "pornmaki.com"
        | "recordedcams.com"
        | "shockingmovies.com"
        | "rookiepornvideos.com"
        | "chickswithdicks.video"
        | "amateurgaymovies.com"
        | "watchtwinks.com"
        | "chopsticktube.com"
        | "bisexualmantube.com"
        | "realthaisluts.com"
        | "realteenmovies.com"
        | "habibiporn.com"
        | "xlactating.com"
        | "cumloadedgirls.com"
        | "skeetporntube.com"
        | "nopixeljaps.com"
        | "sexyfeet.tv"
        | "facialcumtube.com"
        | "machinefucked.me"
        | "tinydicktube.com",
    "boobinspector.com",
    "boysfood.com",
    "burningcamel.com" | "camelstyle.net",
    "camvideos.org",
    "caminspector.net",
    "camseek.tv",
    "camwhores.tv"
        | "camlovers.tv"
        | "cam-recorder.net"
        | "camwhores10.com"
        | "camwhores10.tv"
        | "camwhores1.com"
        | "camwhores1.tv"
        | "camwhores2.com"
        | "camwhores2.tv"
        | "camwhores3.com"
        | "camwhores3.tv"
        | "camwhores4.com"
        | "camwhores4.tv"
        | "camwhores5.com"
        | "camwhores5.tv"
        | "camwhores6.com"
        | "camwhores6.tv"
        | "camwhores7.com"
        | "camwhores7.tv"
        | "camwhores8.com"
        | "camwhores8.tv"
        | "camwhores9.com"
        | "camwhores9.tv"
        | "camwhores.adult"
        | "camwhores.agency"
        | "camwhores.art"
        | "camwhoresbay.adult"
        | "camwhoresbay.net"
        | "camwhoresbay.org"
        | "camwhoresbay.porn"
        | "camwhoresbay.sex"
        | "camwhoresbay.sexy"
        | "camwhoresbay.tv"
        | "camwhoresbay.webcam"
        | "camwhoresbay.wtf"
        | "camwhoresbay.xxx"
        | "camwhores.best"
        | "camwhores.biz"
        | "camwhores.camera"
        | "camwhores.cc"
        | "camwhores.click"
        | "camwhores.cloud"
        | "camwhorescloud.net"
        | "camwhorescloud.org"
        | "camwhorescloud.porn"
        | "camwhorescloud.tv"
        | "camwhorescloud.xxx"
        | "camwhores.com.co"
        | "camwhores.company"
        | "camwhores.cool"
        | "camwhores.dance"
        | "camwhores.digital"
        | "camwhores.eu"
        | "camwhores.exposed"
        | "camwhores.fans"
        | "camwhores.film"
        | "camwhores.global"
        | "camwhores.guru"
        | "camwhores.id"
        | "camwhores.in"
        | "camwhores.io"
        | "camwhores.lol"
        | "camwhores.love"
        | "camwhores.media"
        | "camwhores.movie"
        | "camwhores.one"
        | "camwhores.online"
        | "camwhores.porn"
        | "camwhores.red"
        | "camwhores.rip"
        | "camwhores.ru.com"
        | "camwhores.run"
        | "camwhores.sex"
        | "camwhores.sexy"
        | "camwhores.shop"
        | "camwhores.show"
        | "camwhores.social"
        | "camwhores.store"
        | "camwhores.stream"
        | "camwhores.studio"
        | "camwhores.sucks"
        | "camwhores.tips"
        | "camwhores.today"
        | "camwhores.top"
        | "camwhores.tube"
        | "camwhorestv.co"
        | "camwhorestv.org"
        | "camwhores.us.com"
        | "camwhores.vc"
        | "camwhores.video"
        | "camwhores.vip"
        | "camwhores.watch"
        | "camwhores.webcam"
        | "camwhores.work"
        | "camwhores.works"
        | "camwhores.ws"
        | "camwhores.wtf"
        | "camwhorez.com"
        | "camwhorez.net"
        | "camwhorez.porn"
        | "camwhorez.sex"
        | "camwhorez.tv"
        | "camwhorez.video"
        | "perfectpussy.tv"
        | "purfectpussy.com"
        | "purfectpussy.net"
        | "purfectpussy.org"
        | "purfectpussy.porn"
        | "purfectpussy.sex"
        | "purfectpussy.tv"
        | "vidwhore.com"
        | "camwhores.sc"
        | "camwhores.org",
    "cliphunter.com",
    "crazyporn.xxx",
    "definebabe.com" | "definebabes.com",
    "donkparty.com",
    "ero-video.net",
    "fapbox.com",
    "freeviewmovies.com",
    "frprn.com",
    "fullporner.com",
    "hqporner.com",
    "hqpornerpro.com",
    "kamababax.com" | "kamababa.desi" | "kamababa.com" | "kamababa2.com",
    "nudespree.com",
    "pornado.co",
    "tubesafari.com",
    "pornozavr.net",
    "pornvideost.com",
    "pornzog.com",
    "privaterecords.life" | "private-records.com" | "webcamvau.com" | "privat-zapisi.biz",
    "rasha-porno.cc" | "rasha-porno.com" | "rasha-porno.top",
    "rule34collection.com",
    "sex.com",
    "smutr.com",
    "pornrabbit.com",
    "stileproject.com",
    "pornsteep.com",
    "vidxporn.com",
    "pornziz.com",
    "xnhub.com",
    "watchfree.com",
    "wild-pornstars.com",
    "xxxbunker.com",
}

fn allowed(host: &str) -> bool {
    ALL_DOMAINS.iter().any(|domain| on_domain(host, domain))
}

#[must_use]
pub fn site_host(url: &Url) -> Option<&'static str> {
    if !matches!(url.scheme(), "http" | "https")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let host = url.host_str()?;
    let site = if let Some(site) = primary(host) {
        site
    } else {
        let (sub, domain) = host.split_once('.')?;
        let site = primary(domain)?;
        if sub != "www"
            && !match site {
                "ero-video.net" => rx!(r"^[a-z0-9]+$").is_match(sub),
                "hqporner.com" | "hqpornerpro.com" => rx!(r"^\w+$").is_match(sub),
                _ => false,
            }
        {
            return None;
        }
        site
    };
    let path = if matches!(site, "ero-video.net" | "pornado.co" | "tubesafari.com")
        || url.path() == "/link/out"
    {
        &url[url::Position::BeforePath..url::Position::AfterQuery]
    } else {
        url.path()
    };
    rules::matches(site, path).then_some(site)
}

#[must_use]
pub fn is_container(url: &Url) -> bool {
    site_host(url).is_some()
}

#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    let site = site_host(url)?;
    let mut out = url.clone();
    out.set_scheme("https").ok()?;
    out.set_fragment(None);
    let host = url.host_str()?;
    if matches!(
        host.trim_start_matches("www."),
        "camelstyle.net" | "camwhores.org" | "webcamvau.com"
    ) {
        let new_host = if host.starts_with("www.") {
            format!("www.{site}")
        } else {
            site.to_owned()
        };
        out.set_host(Some(&new_host)).ok()?;
    }
    Some(out)
}

#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    let u = canonical(url)?;
    Some(format!(
        "{}://{}",
        site_host(&u)?,
        u[url::Position::BeforePath..].trim_start_matches('/')
    ))
}

pub fn crawl(url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output, Error> {
    let net = Net::new(Scope {
        label: "video embeds",
        loopback_var: LOOPBACK_VAR,
        media: allowed,
        plain_media: false,
    })?;
    run(url, options, cancel, &net)
}

struct State<'a> {
    session: Session<'a, dyn Api + 'a>,
    site: &'static str,
    options: &'a Options,
    pages: usize,
    items: Vec<Entry>,
    package: Option<String>,
}

fn run(url: &Url, options: &Options, cancel: &CancelToken, api: &dyn Api) -> Result<Output, Error> {
    let source = canonical(url).ok_or(Error::InvalidUrl)?;
    let mut state = State {
        session: Session::new(api, Some(cancel), allowed),
        site: site_host(url).ok_or(Error::InvalidUrl)?,
        options,
        pages: 0,
        items: Vec::new(),
        package: None,
    };
    state.session.check()?;
    let result = state.process(&source);
    state.session.check()?;
    if state.items.is_empty() {
        result?;
        return Err(Error::Empty);
    }
    Ok(Output::finish(state.package, state.items, options.max_items).with_partial(result.err()))
}

impl State<'_> {
    fn add(&mut self, url: Url, base: &Url, name: Option<String>) {
        if self.items.len() < self.options.max_items
            && !self.items.iter().any(|item| item.url == url)
        {
            self.items.push(
                Entry::new(url)
                    .with_referer(Some(base.clone()))
                    .with_package(self.package.clone())
                    .with_name(name),
            );
        }
    }
    fn process(&mut self, source: &Url) -> Result<(), Error> {
        if matches!(self.site, "pornado.co" | "tubesafari.com")
            && let Some(id) = first(
                rx!(r"^id=(ph[a-f0-9]+)$"),
                source.query().unwrap_or_default(),
            )
        {
            let target = parse_http_url(&format!("https://www.pornhub.com/embed/{id}"), None)
                .ok_or(Error::Protocol)?;
            self.add(target, source, None);
            return Ok(());
        }
        let page = if rules::external_redirect(self.site) || source.path() == "/link/out" {
            let Some(page) = self.redirect_page(source)? else {
                return Ok(());
            };
            page
        } else {
            if matches!(self.site, "hqporner.com" | "hqpornerpro.com") {
                self.session
                    .set_last_url(parse_http_url(&format!("https://{}/", self.site), None));
            }
            self.get(source)?
        };
        if self.site == "sex.com" {
            return sex::crawl(self, page);
        }
        self.package = rules::title(self.site, &page.url, &page.body);
        if rules::selfhosted(self.site, &page.url, &page.body) {
            self.self_link(&page.url);
            return Ok(());
        }
        extract::links(self, &page.url, &page.body);
        if self.items.is_empty() {
            extract::fallback(self, &page.url, &page.body)?;
        }
        Ok(())
    }
    fn self_link(&mut self, url: &Url) {
        self.add(
            url.clone(),
            url,
            self.package.as_ref().map(|title| format!("{title}.mp4")),
        );
    }
    fn budget(&mut self) -> Result<(), Error> {
        if self.pages >= self.options.max_pages {
            return Err(Error::Empty);
        }
        self.pages += 1;
        Ok(())
    }
    fn get(&mut self, url: &Url) -> Result<crate::hostweb::Page, Error> {
        self.budget()?;
        let page = self.session.page(crate::hostweb::Method::Get, url)?;
        rules::check(self.site, &page.url, page.status, &page.body)?;
        Ok(page)
    }
    fn redirect_page(&mut self, source: &Url) -> Result<Option<crate::hostweb::Page>, Error> {
        self.budget()?;
        let mut cookies = self.session.cookies();
        let mut url = source.clone();
        let mut headers = self
            .session
            .last_url()
            .filter(|u| u.origin() == source.origin())
            .map(referer_headers)
            .unwrap_or_default();
        for _ in 0..20 {
            self.session.check()?;
            let response = self
                .session
                .api
                .get(&url, &headers, cookies.header_for(&url))
                .map_err(|_| Error::Network)?;
            cookies.absorb(&url, response.headers());
            if let Some(delay) = crate::retry::response_delay(&response) {
                return Err(Error::RateLimited(Some(std::time::Duration::from_secs(
                    delay,
                ))));
            }
            if let Some(next) = redirect(response.status(), response.headers(), &url) {
                let next = next?;
                if parse_http_url(next.as_str(), None).is_none() {
                    return Err(Error::Protocol);
                }
                if next.path().contains("/404.php") {
                    return Err(Error::NotFound);
                }
                if self.site == "ero-video.net" {
                    if next.origin() != source.origin() {
                        return Err(Error::Restricted);
                    }
                } else if self.site == "sex.com" || site_host(&next) != Some(self.site) {
                    self.add(next, source, None);
                    return Ok(None);
                }
                if next.scheme() != "https" {
                    return Err(Error::Protocol);
                }
                headers = if url.origin() == next.origin() {
                    referer_headers(&url)
                } else {
                    http::HeaderMap::new()
                };
                url = next;
                continue;
            }
            let status = response.status().as_u16();
            let body = read_text(response)?;
            rules::check(self.site, &url, status, &body)?;
            return Ok(Some(crate::hostweb::Page {
                url,
                status,
                body,
                html: true,
                downloadable: false,
            }));
        }
        Err(Error::Protocol)
    }
}
