use crate::providers::DIRECT_MAX_CHUNKS;
use reqwest::Url;

#[derive(Debug)]
pub struct Site {
    pub java: &'static str,
    pub host: &'static str,
    pub domains: &'static [&'static str],
    pub dead_domains: &'static [&'static str],
    pub resumable: bool,
    pub max_chunks: usize,
    pub max_simultaneous: Option<usize>,
    pub requires_www: bool,
    pub info_page: bool,
    pub(super) pages: fn(&str) -> bool,
}

impl Site {
    pub(super) fn media(&self, url: &Url) -> bool {
        url.scheme() == "https"
            && url.username().is_empty()
            && url.password().is_none()
            && url.port().is_none()
            && url.host_str().is_some_and(|host| self.matches_media(host))
    }

    pub(super) fn matches_media(&self, host: &str) -> bool {
        self.domains
            .iter()
            .any(|d| crate::providers::on_domain(host, d))
    }
}

fn matches_page(host: &str, domains: &[&str]) -> bool {
    let bare = host.strip_prefix("www.").unwrap_or(host);
    domains.contains(&bare) || (host == "n3.filex.cx" && domains.contains(&"filex.cx"))
}

macro_rules! sites {
    ($($java:ident, [$host:literal $(, $alias:literal)*], [$($dead:literal),*], $resume:literal, $chunks:expr, $limit:expr, $www:literal, $info:literal;)*) => {
        pub static EXTRA_DOMAINS: &[&str] = &[$($host, $($alias,)*)*];
        pub static ALL_SITES: &[Site] = &[$(Site {
            java: stringify!($java),
            host: $host,
            domains: &[$host $(, $alias)*],
            dead_domains: &[$($dead),*],
            resumable: $resume,
            max_chunks: $chunks,
            max_simultaneous: $limit,
            requires_www: $www,
            info_page: $info,
            pages: |host| matches_page(host, &[$host $(, $alias)*]),
        }),*];
    };
}

sites! {
    AflamWatch, ["fs.aflam.watch"], [], true, DIRECT_MAX_CHUNKS, None, true, true;
    AndroidhostRu, ["androidhost.ru"], [], true, 1, None, true, true;
    AnonsharingCom, ["anonsharing.com"], [], true, DIRECT_MAX_CHUNKS, None, true, true;
    AnonzipCom, ["anonzip.com"], [], true, DIRECT_MAX_CHUNKS, None, false, true;
    ArchivosMe, ["archivos.me", "212.162.153.174"], ["95.215.205.103", "archivos.club"], false, 1, Some(1), false, true;
    AsdfilesCom, ["asdocs.net", "asdfiles.com"], [], true, 1, None, true, true;
    BippuploadCom, ["bippupload.com"], [], false, 1, None, true, true;
    BlazingshareMe, ["blazingshare.me"], [], false, 1, Some(1), false, true;
    BowfileCom, ["bowfile.com"], [], true, 1, None, true, true;
    BrfilesCom, ["brfiles.com"], [], false, 1, Some(1), false, false;
    CloudcapcityCom, ["cloudcapcity.com"], [], true, DIRECT_MAX_CHUNKS, None, true, true;
    CnubisCom, ["cnubis.com"], [], true, DIRECT_MAX_CHUNKS, None, false, true;
    CovynNet, ["covyn.net"], [], true, DIRECT_MAX_CHUNKS, None, true, true;
    CyberfileSu, ["cyberfile.me", "cyberfile.su"], [], true, 1, None, true, true;
    CyphershareNet, ["cyphershare.net"], [], true, DIRECT_MAX_CHUNKS, None, false, true;
    DasanCo, ["dasan.co"], [], true, DIRECT_MAX_CHUNKS, None, false, true;
    DevdriveCloud, ["devdrive.cloud"], [], true, DIRECT_MAX_CHUNKS, None, true, true;
    DosyauploadCom, ["dosyaupload.com"], [], true, DIRECT_MAX_CHUNKS, None, true, true;
    DosyayukleClub, ["dosyayukle.club"], [], true, DIRECT_MAX_CHUNKS, None, true, true;
    DrFarfarNet, ["dr-farfar.net"], [], true, 1, None, true, true;
    DriveSgpediaCom, ["drive.sgpedia.com"], [], true, DIRECT_MAX_CHUNKS, None, true, true;
    Dz4upCom, ["dz4up1.com", "dz4up.com", "speed4up.net", "speed4up.com"], [], false, 1, Some(1), true, true;
    EgofilesNet, ["egofiles.net"], [], true, 1, None, false, true;
    FastuploadIo, ["fastupload.io"], [], true, DIRECT_MAX_CHUNKS, None, true, true;
    FhscriptCom, ["fhscript.com"], [], true, DIRECT_MAX_CHUNKS, None, false, true;
    FileknotIo, ["fileknot.io"], [], true, 1, Some(1), true, true;
    FilestankCom, ["filestank.com"], [], true, DIRECT_MAX_CHUNKS, None, true, true;
    FilexCx, ["filex.cx"], [], true, DIRECT_MAX_CHUNKS, None, false, true;
    FilezogCom, ["filezog.com"], [], false, 1, None, true, true;
    FireloadCom, ["fireload.com"], [], true, DIRECT_MAX_CHUNKS, None, true, false;
    GamesDatabaseCom, ["games-database.com", "gamesdatabase.net"], [], true, DIRECT_MAX_CHUNKS, None, true, true;
    GfxfileCom, ["gfxfile.com"], [], true, 1, Some(6), true, true;
    GogodlCom, ["gogodl.com"], [], true, 1, Some(1), true, true;
    HerouploadCom, ["heroupload.com", "heroupload.us"], [], true, 1, Some(1), true, true;
    HostmyDe, ["hostmy.de"], [], true, DIRECT_MAX_CHUNKS, None, true, true;
    IceyfileCom, ["iceyfile.com"], ["iceyfile.net"], true, DIRECT_MAX_CHUNKS, None, true, true;
    ImgcubbyCom, ["imgcubby.com"], [], true, DIRECT_MAX_CHUNKS, None, true, true;
    ImgpornTo, ["imgporn.to"], [], true, DIRECT_MAX_CHUNKS, None, true, false;
    IosddlNet, ["iosddl.net"], [], true, DIRECT_MAX_CHUNKS, None, false, true;
    IwaraZip, ["iwara.zip"], [], true, 1, None, true, true;
    KoramaupCom, ["koramaup.com"], [], true, DIRECT_MAX_CHUNKS, None, true, true;
    LetsuploadCo, ["letsupload.io", "letsupload.org", "letsupload.to", "letsupload.co"], [], true, DIRECT_MAX_CHUNKS, None, false, false;
    LoadedfilesOrg, ["loadedfiles.net", "loadedfiles.st"], ["loadedfiles.org"], true, 1, Some(5), false, true;
    MediafilesCc, ["mediafile.cc"], ["mediafiles.cc", "mediafile.cloud", "mediafiles.club"], true, 1, Some(1), false, true;
    MundofileCom, ["mundofile.com"], [], true, 1, Some(1), false, true;
    MundofileInfo, ["mundofile.info"], [], true, 1, Some(1), false, true;
    NetnaijafilesXyz, ["netnaijafiles.xyz"], [], true, DIRECT_MAX_CHUNKS, None, false, true;
    OneCloudfileCom, ["1cloudfile.com"], [], true, DIRECT_MAX_CHUNKS, None, true, true;
    OneFilesharingCom, ["1filesharing.com"], [], true, 1, Some(1), true, true;
    OydiskCom, ["oydisk.com"], [], true, DIRECT_MAX_CHUNKS, None, true, true;
    PobierajNet, ["pobieraj.net", "pobieraj.to", "pobieraj.io"], ["rapidu.vip"], true, 1, Some(1), true, true;
    PrzeslijCom, ["przeslij.com"], [], true, 1, Some(1), true, true;
    QquploadCom, ["qqupload.com"], [], true, 1, Some(1), true, true;
    RapidshareIo, ["rapidshare.io"], [], true, DIRECT_MAX_CHUNKS, None, true, true;
    RapidstoneCom, ["rapidstone.com"], [], false, 1, Some(1), true, true;
    SaikoanimesNet, ["drive.saikoanimes.net"], [], true, DIRECT_MAX_CHUNKS, None, false, true;
    SaikoanimesNet, ["direct.saikoanimes.net"], [], true, DIRECT_MAX_CHUNKS, None, false, true;
    SbuploadCom, ["sbupload.com", "usersdownload.com"], [], true, DIRECT_MAX_CHUNKS, None, true, true;
    ShareplaceOrg, ["shareplace.org"], ["shareplace.com"], true, 1, Some(1), false, true;
    SharewithClick, ["sharewith.click"], [], true, 1, None, true, true;
    SharingWtf, ["sharing.wtf", "filesharing.io"], ["dirrtyshar.es"], false, 1, Some(1), true, false;
    SoliddriveCo, ["soliddrive.co"], [], true, DIRECT_MAX_CHUNKS, None, true, true;
    SqzfileCom, ["sqzfile.com"], [], true, 1, None, true, true;
    SundryfilesCom, ["sundryfiles.com"], [], true, DIRECT_MAX_CHUNKS, None, false, true;
    SundryshareCom, ["sundryshare.com"], [], false, 1, None, true, true;
    SyncsOnline, ["syncs.online"], [], true, 1, Some(1), true, true;
    ThotdriveCom, ["thotdrive.com"], [], true, DIRECT_MAX_CHUNKS, None, true, true;
    TransferioPl, ["transferio.pl"], [], true, DIRECT_MAX_CHUNKS, None, true, true;
    TruefileCc, ["truefile.cc"], [], true, DIRECT_MAX_CHUNKS, None, true, true;
    UdropCom, ["udrop.com"], [], true, DIRECT_MAX_CHUNKS, None, true, true;
    UltimboxOrg, ["ultimbox.org"], ["ultimbox.com"], true, DIRECT_MAX_CHUNKS, None, false, true;
    UploadcornerCom, ["uploadcorner.com"], [], true, DIRECT_MAX_CHUNKS, None, true, true;
    UploadgoodOnline, ["uploadgood.online"], [], true, DIRECT_MAX_CHUNKS, None, true, true;
    UploadifyNet, ["uploadify.net"], [], false, 1, Some(1), true, true;
    UplyMe, ["uply.me"], [], true, DIRECT_MAX_CHUNKS, None, true, true;
    UsafilesNet, ["usafiles.net"], [], true, DIRECT_MAX_CHUNKS, None, true, true;
    VeeosyncCom, ["veeosync.com"], [], true, 1, Some(1), false, true;
    VidpirateCom, ["vidpirate.com"], [], true, DIRECT_MAX_CHUNKS, None, true, true;
    Way4shareCom, ["way4share.com"], [], true, DIRECT_MAX_CHUNKS, None, false, true;
    WdfilesRu, ["wdfiles.ru"], [], true, DIRECT_MAX_CHUNKS, None, false, true;
    WdhoRu, ["wdho.ru"], [], true, DIRECT_MAX_CHUNKS, None, true, true;
    WrzucajPl, ["wrzucaj.pl"], [], true, DIRECT_MAX_CHUNKS, None, false, true;
    XenuploadCom, ["xenupload.com"], [], true, DIRECT_MAX_CHUNKS, None, true, true;
    YetifileCom, ["yetifile.com"], ["ninefile.com"], true, DIRECT_MAX_CHUNKS, None, false, true;
    ZapiszTo, ["zapisz.to"], [], true, DIRECT_MAX_CHUNKS, None, true, true;
}
