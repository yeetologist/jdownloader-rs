#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flavor {
    Generic,
    Uploadrar,
    Katfile,
    Lulustream,
    Dood,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feature {
    VideoName,
    Embed,
    SkipWait,
    Image,
    Www,
    Official,
    OfficialCaptcha,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Content {
    Files,
    Video,
    DoodVideo,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Site {
    pub flavor: Flavor,
    pub name: &'static str,
    pub java: &'static [&'static str],
    pub host: &'static str,
    pub domains: &'static [&'static str],
    pub dead: &'static [&'static str],
    pub folder_domains: &'static [&'static str],
    pub max_chunks: usize,
    pub resumable: bool,
    pub max_simultaneous: Option<usize>,
    pub size_html: bool,
    pub abuse_name: bool,
    pub content: Content,
    pub features: &'static [Feature],
}

pub const UPLOADRAR_DOMAINS: [&str; 3] = ["uploadrar.com", "uploadrar.net", "cloud.getpczone.com"];
pub const KATFILE_DOMAINS: [&str; 8] = [
    "katfile.com",
    "katfile.co",
    "katfile.biz",
    "katfile.space",
    "katfile.ws",
    "katfile.vip",
    "katfile.online",
    "katfile.cloud",
];
pub const MY3CLOUD_DOMAINS: [&str; 1] = ["my3cloud.com"];
pub const LULUSTREAM_DOMAINS: [&str; 12] = [
    "lulustream.com",
    "luluvdo.com",
    "luluvid.com",
    "lulu.st",
    "tnmr.org",
    "lulu0.ovh",
    "luluvdoo.com",
    "cdn1.site",
    "lulust.com",
    "luluvido.com",
    "lplaygo.com",
    "luplaylu.com",
];

pub const UPLOADRAR: Site = Site {
    flavor: Flavor::Uploadrar,
    features: &[Feature::SkipWait],
    name: "UploadRAR",
    java: &["UploadrarCom", "XFileSharingProBasic"],
    host: "uploadrar.com",
    domains: &UPLOADRAR_DOMAINS,
    dead: &["uploadrar.net"],
    folder_domains: &[],
    max_chunks: crate::providers::DIRECT_MAX_CHUNKS,
    resumable: true,
    max_simultaneous: None,
    size_html: false,
    abuse_name: true,
    content: Content::Files,
};

pub const KATFILE: Site = Site {
    flavor: Flavor::Katfile,
    features: &[],
    name: "KatFile",
    java: &[
        "KatfileCom",
        "XFileSharingProBasic",
        "GenericXFileShareProFolder",
    ],
    host: "katfile.com",
    domains: &KATFILE_DOMAINS,
    dead: &[],
    folder_domains: &[
        "katfile.vip",
        "katfile.online",
        "katfile.cloud",
        "katfile.com",
    ],
    max_chunks: 1,
    resumable: false,
    max_simultaneous: Some(1),
    size_html: true,
    abuse_name: true,
    content: Content::Files,
};

pub const LULUSTREAM: Site = Site {
    flavor: Flavor::Lulustream,
    features: &[Feature::VideoName, Feature::Official],
    name: "LuluStream",
    java: &["LulustreamCom", "XFileSharingProBasic"],
    host: "lulustream.com",
    domains: &LULUSTREAM_DOMAINS,
    dead: &[
        "tnmr.org",
        "lulust.com",
        "luluvdoo.com",
        "luluvid.com",
        "lulu.st",
    ],
    folder_domains: &[],
    max_chunks: crate::providers::DIRECT_MAX_CHUNKS,
    resumable: true,
    max_simultaneous: None,
    size_html: true,
    abuse_name: false,
    content: Content::Video,
};

pub const MY3CLOUD: Site = Site {
    flavor: Flavor::Dood,
    features: &[Feature::VideoName, Feature::Official],
    name: "My3Cloud",
    java: &["DoodstreamCom", "XFileSharingProBasic"],
    host: "my3cloud.com",
    domains: &MY3CLOUD_DOMAINS,
    dead: &[],
    folder_domains: &[],
    max_chunks: 2,
    resumable: true,
    max_simultaneous: Some(10),
    size_html: false,
    abuse_name: false,
    content: Content::DoodVideo,
};

pub const SITES: [&Site; 4] = [&UPLOADRAR, &KATFILE, &LULUSTREAM, &MY3CLOUD];

impl Site {
    #[must_use]
    pub fn video(&self) -> bool {
        matches!(self.content, Content::Video | Content::DoodVideo)
    }

    #[must_use]
    pub fn skips_wait(&self) -> bool {
        self.features.contains(&Feature::SkipWait)
    }
}

use crate::providers::DIRECT_MAX_CHUNKS;

macro_rules! catalog {
    ($([$($java:literal),+], [$host:literal $(, $alias:literal)*], $dead:expr, $folders:expr,
        $chunks:expr, $resume:expr, $cap:expr, $size:expr, $abuse:expr, $content:ident,
        [$($feature:ident),*];)*) => {
        pub static EXTRA_DOMAINS: &[&str] = &[$($host, $($alias,)*)*];

        pub static ALL_SITES: &[&Site] = &[
            &UPLOADRAR, &KATFILE, &LULUSTREAM, &MY3CLOUD,
            $(&Site {
                flavor: Flavor::Generic,
                name: $host,
                java: &[$($java),+],
                host: $host,
                domains: &[$host $(, $alias)*],
                dead: &$dead,
                folder_domains: &$folders,
                max_chunks: $chunks,
                resumable: $resume,
                max_simultaneous: $cap,
                size_html: $size,
                abuse_name: $abuse,
                content: Content::$content,
                features: &[$(Feature::$feature),*],
            },)*
        ];

        pub(super) fn catalog_hosts(primary: &str) -> fn(&str) -> bool {
            match primary {
                $($host => |host| super::site_of_host($host).is_some_and(|site| super::same_site(site, host)),)*
                _ => |_| false,
            }
        }
    };
}

include!("catalog.rs");
