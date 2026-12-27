use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("Invalid host URL or response")]
    Invalid,
    #[error("File not found")]
    Missing,
    #[error("Password required")]
    Password,
    #[error("Private or restricted file")]
    Private,
    #[error("Account required")]
    Account,
    #[error("Premium account required")]
    Premium,
    #[error("Captcha required")]
    Captcha,
    #[error("Rate limited for {0} seconds")]
    RateLimited(u64),
    #[error("Temporarily unavailable for {0} seconds")]
    Unavailable(u64),
    #[error("Unsupported file or stream")]
    Unsupported,
    #[error("Request failed")]
    Request,
    #[error("Cancelled")]
    Cancelled,
}

impl Error {
    #[must_use]
    pub const fn wait(self) -> Option<Duration> {
        match self {
            Self::RateLimited(s) | Self::Unavailable(s) => Some(Duration::from_secs(s)),
            _ => None,
        }
    }
}

macro_rules! from_wave_err {
    ($($mod:ident),+ $(,)?) => {
        $(
            impl From<crate::$mod::Error> for Error {
                fn from(err: crate::$mod::Error) -> Self {
                    match err {
                        crate::$mod::Error::InvalidUrl | crate::$mod::Error::Protocol => Self::Invalid,
                        crate::$mod::Error::NotFound => Self::Missing,
                        crate::$mod::Error::Restricted => Self::Private,
                        crate::$mod::Error::CaptchaRequired => Self::Captcha,
                        crate::$mod::Error::AccountRequired => Self::Account,
                        crate::$mod::Error::RateLimited(d) => {
                            Self::RateLimited(d.map_or(60, |v| v.as_secs().max(1)))
                        }
                        crate::$mod::Error::Unsupported => Self::Unsupported,
                        crate::$mod::Error::Cancelled => Self::Cancelled,
                        crate::$mod::Error::Network | crate::$mod::Error::Io => Self::Request,
                    }
                }
            }
        )+
    };
}

macro_rules! from_file_err {
    ($($mod:ident),+ $(,)?) => {
        $(
            impl From<crate::$mod::Error> for Error {
                fn from(err: crate::$mod::Error) -> Self {
                    match err {
                        crate::$mod::Error::Invalid => Self::Invalid,
                        crate::$mod::Error::Missing => Self::Missing,
                        crate::$mod::Error::Password => Self::Password,
                        crate::$mod::Error::Captcha => Self::Captcha,
                        crate::$mod::Error::Premium => Self::Premium,
                        crate::$mod::Error::Account => Self::Account,
                        crate::$mod::Error::RateLimited(s) => Self::RateLimited(s),
                        crate::$mod::Error::Unavailable(s) => Self::Unavailable(s),
                        crate::$mod::Error::Refused => Self::Private,
                        crate::$mod::Error::Unsupported => Self::Unsupported,
                        crate::$mod::Error::Request => Self::Request,
                        crate::$mod::Error::Cancelled => Self::Cancelled,
                    }
                }
            }
        )+
    };
}

macro_rules! from_transfer_err {
    ($($mod:ident),+ $(,)?) => {
        $(
            impl From<crate::$mod::Error> for Error {
                fn from(err: crate::$mod::Error) -> Self {
                    match err {
                        crate::$mod::Error::Invalid => Self::Invalid,
                        crate::$mod::Error::Missing => Self::Missing,
                        crate::$mod::Error::Private => Self::Private,
                        crate::$mod::Error::Captcha => Self::Captcha,
                        crate::$mod::Error::Request => Self::Request,
                        crate::$mod::Error::Unavailable(s) => Self::Unavailable(s),
                        crate::$mod::Error::Cancelled => Self::Cancelled,
                        crate::$mod::Error::Unsupported => Self::Unsupported,
                    }
                }
            }
        )+
    };
}

macro_rules! from_media_err {
    ($($mod:ident),+ $(,)?) => {
        $(
            impl From<crate::$mod::Error> for Error {
                fn from(err: crate::$mod::Error) -> Self {
                    match err {
                        crate::$mod::Error::Invalid => Self::Invalid,
                        crate::$mod::Error::Missing => Self::Missing,
                        crate::$mod::Error::Private | crate::$mod::Error::GeoBlocked => Self::Private,
                        crate::$mod::Error::Captcha => Self::Captcha,
                        crate::$mod::Error::Request => Self::Request,
                        crate::$mod::Error::Unavailable(s) => Self::Unavailable(s),
                        crate::$mod::Error::Cancelled => Self::Cancelled,
                        crate::$mod::Error::Unsupported => Self::Unsupported,
                    }
                }
            }
        )+
    };
}

impl From<crate::hosts_archive_dev::Error> for Error {
    fn from(err: crate::hosts_archive_dev::Error) -> Self {
        match err {
            crate::hosts_archive_dev::Error::Invalid => Self::Invalid,
            crate::hosts_archive_dev::Error::Missing => Self::Missing,
            crate::hosts_archive_dev::Error::Private => Self::Private,
            crate::hosts_archive_dev::Error::AccountRequired => Self::Account,
            crate::hosts_archive_dev::Error::Captcha => Self::Captcha,
            crate::hosts_archive_dev::Error::Request => Self::Request,
            crate::hosts_archive_dev::Error::Unavailable(s) => Self::Unavailable(s),
            crate::hosts_archive_dev::Error::Cancelled => Self::Cancelled,
            crate::hosts_archive_dev::Error::Unsupported => Self::Unsupported,
        }
    }
}

impl From<crate::hosts_fresh_files::Error> for Error {
    fn from(err: crate::hosts_fresh_files::Error) -> Self {
        match err {
            crate::hosts_fresh_files::Error::Invalid => Self::Invalid,
            crate::hosts_fresh_files::Error::Missing => Self::Missing,
            crate::hosts_fresh_files::Error::Account => Self::Account,
            crate::hosts_fresh_files::Error::Premium => Self::Premium,
            crate::hosts_fresh_files::Error::Password => Self::Password,
            crate::hosts_fresh_files::Error::Captcha => Self::Captcha,
            crate::hosts_fresh_files::Error::Request => Self::Request,
            crate::hosts_fresh_files::Error::RateLimited(s) => Self::RateLimited(s),
            crate::hosts_fresh_files::Error::Unavailable(s) => Self::Unavailable(s),
            crate::hosts_fresh_files::Error::Cancelled => Self::Cancelled,
            crate::hosts_fresh_files::Error::Unsupported
            | crate::hosts_fresh_files::Error::Preview => Self::Unsupported,
        }
    }
}

impl From<crate::hosts_fresh_pack_e::Error> for Error {
    fn from(err: crate::hosts_fresh_pack_e::Error) -> Self {
        match err {
            crate::hosts_fresh_pack_e::Error::Invalid => Self::Invalid,
            crate::hosts_fresh_pack_e::Error::Missing => Self::Missing,
            crate::hosts_fresh_pack_e::Error::Private => Self::Private,
            crate::hosts_fresh_pack_e::Error::Account => Self::Account,
            crate::hosts_fresh_pack_e::Error::Password => Self::Password,
            crate::hosts_fresh_pack_e::Error::RateLimited(s) => Self::RateLimited(s),
            crate::hosts_fresh_pack_e::Error::Captcha => Self::Captcha,
            crate::hosts_fresh_pack_e::Error::Request => Self::Request,
            crate::hosts_fresh_pack_e::Error::Unavailable(s) => Self::Unavailable(s),
            crate::hosts_fresh_pack_e::Error::Cancelled => Self::Cancelled,
            crate::hosts_fresh_pack_e::Error::Unsupported => Self::Unsupported,
        }
    }
}

impl From<crate::hosts_video::Error> for Error {
    fn from(err: crate::hosts_video::Error) -> Self {
        match err {
            crate::hosts_video::Error::Invalid => Self::Invalid,
            crate::hosts_video::Error::Missing => Self::Missing,
            crate::hosts_video::Error::Private | crate::hosts_video::Error::GeoBlocked => {
                Self::Private
            }
            crate::hosts_video::Error::Account => Self::Account,
            crate::hosts_video::Error::Captcha => Self::Captcha,
            crate::hosts_video::Error::Request => Self::Request,
            crate::hosts_video::Error::Unavailable(s) => Self::Unavailable(s),
            crate::hosts_video::Error::Cancelled => Self::Cancelled,
            crate::hosts_video::Error::Unsupported => Self::Unsupported,
        }
    }
}

impl From<crate::hosts_classic::Error> for Error {
    fn from(err: crate::hosts_classic::Error) -> Self {
        match err {
            crate::hosts_classic::Error::Invalid => Self::Invalid,
            crate::hosts_classic::Error::Missing => Self::Missing,
            crate::hosts_classic::Error::Password => Self::Password,
            crate::hosts_classic::Error::Captcha => Self::Captcha,
            crate::hosts_classic::Error::Premium => Self::Premium,
            crate::hosts_classic::Error::Account => Self::Account,
            crate::hosts_classic::Error::RateLimited(s) => Self::RateLimited(s),
            crate::hosts_classic::Error::Unavailable(s) => Self::Unavailable(s),
            crate::hosts_classic::Error::Refused => Self::Private,
            crate::hosts_classic::Error::Unsupported => Self::Unsupported,
            crate::hosts_classic::Error::Request => Self::Request,
            crate::hosts_classic::Error::Cancelled => Self::Cancelled,
            crate::hosts_classic::Error::Slots => Self::Unavailable(60),
        }
    }
}

from_file_err!(hosts_cloud, hosts_file);
from_transfer_err!(hosts_fresh_extra, hosts_galleries, hosts_transfer);
from_media_err!(hosts_fresh_media, hosts_image_audio);
from_wave_err!(
    hosts_wave4_a,
    hosts_wave4_b,
    hosts_wave4_c,
    hosts_wave4_d,
    hosts_wave4_e,
    hosts_wave4_f,
    hosts_wave5_a,
    hosts_wave5_b,
    hosts_wave5_c,
    hosts_wave5_d,
    hosts_wave5_e,
    hosts_wave5_f,
    hosts_wave6_a,
    hosts_wave6_b,
    hosts_wave6_c,
    hosts_wave6_d,
    hosts_wave6_e,
    hosts_wave6_f,
    hosts_wave7_a,
    hosts_wave7_b,
    hosts_wave7_c,
    hosts_wave7_d,
    hosts_wave7_e,
    hosts_wave7_f,
    hosts_wave8_a,
    hosts_wave8_b,
    hosts_wave8_c,
    hosts_wave8_d,
    hosts_wave8_e,
    hosts_wave8_f,
    hosts_wave9_a,
    hosts_wave9_b,
    hosts_wave9_c,
    hosts_wave9_d,
    hosts_wave9_e,
    hosts_wave9_f,
);
