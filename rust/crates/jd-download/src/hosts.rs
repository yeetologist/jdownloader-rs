mod domains;
mod error;

pub use domains::ALL_DOMAINS;
pub use error::Error;

use crate::{probe::Response, providers, transport::Client};
use http::HeaderMap;
use jd_form::cancel::CancelToken;
use reqwest::Url;
use std::io;

pub const MAX_CHUNKS: usize = crate::providers::DIRECT_MAX_CHUNKS;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    pub available: bool,
    pub name: Option<String>,
    pub size: Option<u64>,
    pub restriction: Option<Error>,
}

fn allowed_authority(url: &Url) -> bool {
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return false;
    }
    let Some(host) = url.host_str().map(|h| h.trim_end_matches('.')) else {
        return false;
    };
    !providers::is_media_site(host) && ALL_DOMAINS.iter().any(|d| providers::on_domain(host, d))
}

macro_rules! dispatch_packs {
    (
        opt: [$($vo:ident => $mo:ident),+ $(,)?],
        mid: [$($vm:ident => $mm:ident),+ $(,)?],
        wave: [$($vw:ident => $mw:ident),+ $(,)?]
    ) => {
        #[derive(Clone)]
        enum Inner {
            $($vo(Box<crate::$mo::File>),)+
            $($vm(Box<crate::$mm::File>),)+
            $($vw(Box<crate::$mw::File>),)+
        }

        #[derive(Clone)]
        pub struct File(Inner);

        #[cfg(test)]
        #[must_use]
        pub(crate) const fn pack_domain_slices() -> &'static [&'static [&'static str]] {
            &[
                $(crate::$mo::ALL_DOMAINS,)+
                $(crate::$mm::ALL_DOMAINS,)+
                $(crate::$mw::ALL_DOMAINS,)+
            ]
        }

        #[must_use]
        pub fn is_file(url: &Url) -> bool {
            if !allowed_authority(url) {
                return false;
            }
            $(if crate::$mo::is_file(url) { return true; })+
            $(if crate::$mm::is_file(url) { return true; })+
            let raw = url.as_str();
            $(if crate::$mw::is_file(raw) { return true; })+
            false
        }

        #[must_use]
        pub fn canonical(url: &Url) -> Option<Url> {
            if !allowed_authority(url) {
                return None;
            }
            $(if crate::$mo::is_file(url) { return crate::$mo::canonical(url); })+
            $(if crate::$mm::is_file(url) { return crate::$mm::canonical(url); })+
            let raw = url.as_str();
            $(if crate::$mw::is_file(raw) { return crate::$mw::canonical(raw).ok().and_then(|s| Url::parse(&s).ok()); })+
            None
        }

        #[must_use]
        pub fn link_id(url: &Url) -> Option<String> {
            if !allowed_authority(url) {
                return None;
            }
            $(if crate::$mo::is_file(url) { return crate::$mo::link_id(url); })+
            $(if crate::$mm::is_file(url) { return crate::$mm::link_id(url); })+
            let raw = url.as_str();
            $(if crate::$mw::is_file(raw) { return crate::$mw::link_id(raw).ok(); })+
            None
        }

        #[must_use]
        pub fn site_host(url: &Url) -> Option<&'static str> {
            if !allowed_authority(url) {
                return None;
            }
            $(if crate::$mo::is_file(url) { return crate::$mo::site_host(url); })+
            $(if crate::$mm::is_file(url) { return crate::$mm::site_host(url); })+
            let raw = url.as_str();
            $(if crate::$mw::is_file(raw) { return crate::$mw::site_host(raw); })+
            None
        }

        pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
            if !allowed_authority(url) {
                return Err(Error::Invalid);
            }
            $(
                if crate::$mo::is_file(url) {
                    let info = crate::$mo::check(url, cancel)?;
                    return Ok(Info {
                        available: info.available,
                        name: info.name,
                        size: info.size,
                        restriction: info.restriction.map(Error::from),
                    });
                }
            )+
            $(
                if crate::$mm::is_file(url) {
                    let info = crate::$mm::check(url, cancel)?;
                    return Ok(Info {
                        available: info.available,
                        name: Some(info.name),
                        size: info.size,
                        restriction: None,
                    });
                }
            )+
            $(
                if crate::$mw::is_file(url.as_str()) {
                    let info = crate::$mw::check(url, cancel)?;
                    return Ok(Info {
                        available: true,
                        name: Some(info.name),
                        size: info.size,
                        restriction: None,
                    });
                }
            )+
            Err(Error::Invalid)
        }

        impl File {
            pub fn resolve(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
                if !allowed_authority(url) {
                    return Err(Error::Invalid);
                }
                $(
                    if crate::$mo::is_file(url) {
                        return Ok(Self(Inner::$vo(Box::new(
                            crate::$mo::File::resolve(url, cancel)?,
                        ))));
                    }
                )+
                $(
                    if crate::$mm::is_file(url) {
                        return Ok(Self(Inner::$vm(Box::new(
                            crate::$mm::File::resolve(url, cancel)?,
                        ))));
                    }
                )+
                $(
                    if crate::$mw::is_file(url.as_str()) {
                        return Ok(Self(Inner::$vw(Box::new(
                            crate::$mw::File::resolve(url, cancel)?,
                        ))));
                    }
                )+
                Err(Error::Invalid)
            }

            #[must_use]
            pub fn name(&self) -> Option<&str> {
                match &self.0 {
                    $(Inner::$vo(f) => f.name(),)+
                    $(Inner::$vm(f) => Some(f.name()),)+
                    $(Inner::$vw(f) => Some(f.name()),)+
                }
            }

            #[must_use]
            pub fn size(&self) -> Option<u64> {
                match &self.0 {
                    $(Inner::$vo(f) => f.size(),)+
                    $(Inner::$vm(f) => f.size(),)+
                    $(Inner::$vw(f) => f.size(),)+
                }
            }

            #[must_use]
            pub fn resumable(&self) -> bool {
                match &self.0 {
                    $(Inner::$vo(f) => f.resumable(),)+
                    $(Inner::$vm(f) => f.resumable(),)+
                    $(Inner::$vw(f) => f.resumable(),)+
                }
            }

            #[must_use]
            pub fn max_chunks(&self, requested: usize) -> usize {
                match &self.0 {
                    $(Inner::$vo(f) => f.max_chunks(requested),)+
                    $(Inner::$vm(f) => f.max_chunks(requested),)+
                    $(Inner::$vw(f) => f.max_chunks(requested),)+
                }
            }

            pub fn get(&self, client: &Client, headers: &HeaderMap) -> io::Result<Response> {
                match &self.0 {
                    $(Inner::$vo(f) => f.get(client, headers),)+
                    $(Inner::$vm(f) => f.get(client, headers),)+
                    $(Inner::$vw(f) => f.get(client, headers),)+
                }
            }
        }
    };
}

dispatch_packs!(
    opt: [HostsArchiveDev => hosts_archive_dev, HostsClassic => hosts_classic, HostsCloud => hosts_cloud, HostsFile => hosts_file],
    mid: [HostsFreshExtra => hosts_fresh_extra, HostsFreshFiles => hosts_fresh_files, HostsFreshMedia => hosts_fresh_media, HostsFreshPackE => hosts_fresh_pack_e, HostsGalleries => hosts_galleries, HostsImageAudio => hosts_image_audio, HostsTransfer => hosts_transfer, HostsVideo => hosts_video],
    wave: [HostsWave4A => hosts_wave4_a, HostsWave4B => hosts_wave4_b, HostsWave4C => hosts_wave4_c, HostsWave4D => hosts_wave4_d, HostsWave4E => hosts_wave4_e, HostsWave4F => hosts_wave4_f, HostsWave5A => hosts_wave5_a, HostsWave5B => hosts_wave5_b, HostsWave5C => hosts_wave5_c, HostsWave5D => hosts_wave5_d, HostsWave5E => hosts_wave5_e, HostsWave5F => hosts_wave5_f, HostsWave6A => hosts_wave6_a, HostsWave6B => hosts_wave6_b, HostsWave6C => hosts_wave6_c, HostsWave6D => hosts_wave6_d, HostsWave6E => hosts_wave6_e, HostsWave6F => hosts_wave6_f, HostsWave7A => hosts_wave7_a, HostsWave7B => hosts_wave7_b, HostsWave7C => hosts_wave7_c, HostsWave7D => hosts_wave7_d, HostsWave7E => hosts_wave7_e, HostsWave7F => hosts_wave7_f, HostsWave8A => hosts_wave8_a, HostsWave8B => hosts_wave8_b, HostsWave8C => hosts_wave8_c, HostsWave8D => hosts_wave8_d, HostsWave8E => hosts_wave8_e, HostsWave8F => hosts_wave8_f, HostsWave9A => hosts_wave9_a, HostsWave9B => hosts_wave9_b, HostsWave9C => hosts_wave9_c, HostsWave9D => hosts_wave9_d, HostsWave9E => hosts_wave9_e, HostsWave9F => hosts_wave9_f]
);

#[cfg(test)]
mod tests {
    use crate::{collection::ProviderKind, cyberfile, hosts, kvs, providers, templates, xfs};
    use reqwest::Url;
    use std::collections::BTreeSet;

    #[test]
    fn all_pack_and_family_domains_route_cleanly_without_drift() {
        let mut seen = BTreeSet::new();
        for &d in hosts::ALL_DOMAINS {
            assert_eq!(d, d.to_ascii_lowercase(), "{d}");
            assert!(seen.insert(d), "duplicate hosts domain {d}");
            assert_eq!(
                providers::host_provider(d),
                Some(ProviderKind::Hosts),
                "{d}"
            );
        }
        for &d in xfs::EXTRA_DOMAINS {
            assert!(providers::host_provider(d).is_some(), "unrouted xfs {d}");
        }
        for &d in kvs::EXTRA_DOMAINS {
            assert!(providers::host_provider(d).is_some(), "unrouted kvs {d}");
        }
        for &d in cyberfile::EXTRA_DOMAINS {
            assert!(
                providers::host_provider(d).is_some(),
                "unrouted yetishare {d}"
            );
        }
        for &d in templates::ALL_DOMAINS {
            assert_eq!(
                providers::host_provider(d),
                Some(ProviderKind::Templates),
                "unrouted template {d}"
            );
        }
        for slice in hosts::pack_domain_slices() {
            for &d in *slice {
                assert!(
                    providers::host_provider(d).is_some() || providers::is_media_site(d),
                    "unrouted standalone host {d}"
                );
            }
        }
    }

    #[test]
    fn scheduling_host_isolates_distinct_sites_within_multi_site_families() {
        let a = Url::parse("https://1fichier.com/?abc123").unwrap();
        let a_alias = Url::parse("https://alterupload.com/?abc123").unwrap();
        let b = Url::parse("https://sendspace.com/file/abc123").unwrap();
        assert_eq!(providers::scheduling_host(&a), Some("1fichier.com"));
        assert_eq!(providers::scheduling_host(&a_alias), Some("1fichier.com"));
        assert_ne!(
            providers::scheduling_host(&a),
            providers::scheduling_host(&b)
        );
        let t1 = Url::parse("https://pastebin.com/AbCd12").unwrap();
        let t2 = Url::parse("https://www.xvideos.com/video.abc/title").unwrap();
        assert_eq!(providers::scheduling_host(&t1), Some("pastebin.com"));
        assert_eq!(providers::scheduling_host(&t2), Some("xvideos.com"));
        let x1 = Url::parse("https://ddownload.com/ddtest000001").unwrap();
        let x1_alias = Url::parse("https://ddl.to/ddtest000001").unwrap();
        assert_eq!(providers::scheduling_host(&x1), Some("ddownload.com"));
        assert_eq!(providers::scheduling_host(&x1_alias), Some("ddownload.com"));
    }
}
