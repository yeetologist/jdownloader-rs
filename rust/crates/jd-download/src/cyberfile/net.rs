use super::{Error, Site, media_host};
use crate::hostweb::{self, Fault, Scope};
use jd_form::cancel::CancelToken;

pub(crate) use crate::hostweb::{Api, Method, Page};

pub(crate) type Session<'a, A> = hostweb::Session<'a, A>;

const SCOPE: Scope = Scope {
    label: "CyberFile",
    loopback_var: super::LOOPBACK_VAR,
    media: media_host,
    plain_media: false,
};

impl From<Fault> for Error {
    fn from(fault: Fault) -> Self {
        match fault {
            Fault::Invalid => Self::Invalid,
            Fault::Request => Self::Request,
            Fault::Cancelled => Self::Cancelled,
            Fault::Delayed(seconds) => Self::RateLimited(seconds),
        }
    }
}

pub(crate) struct Net;

impl Net {
    pub(crate) fn create() -> Result<hostweb::Net, Error> {
        Ok(hostweb::Net::new(SCOPE)?)
    }

    pub(crate) fn with_client(client: crate::transport::Client) -> hostweb::Net {
        hostweb::Net::with_client(client, SCOPE)
    }
}

pub(super) fn session<'a, A: Api + ?Sized>(
    site: &Site,
    api: &'a A,
    cancel: Option<&'a CancelToken>,
) -> Session<'a, A> {
    hostweb::Session::new(api, cancel, site.pages)
}

pub(super) fn redirect(
    status: http::StatusCode,
    headers: &http::HeaderMap,
    base: &reqwest::Url,
) -> Option<Result<reqwest::Url, Error>> {
    hostweb::redirect(status, headers, base).map(|r| r.map_err(Error::from))
}
