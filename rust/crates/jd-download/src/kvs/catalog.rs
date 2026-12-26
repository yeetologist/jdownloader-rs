use super::paths::Shape;
use super::{DOMAINS, MAX_CHUNKS};
use crate::providers::DIRECT_MAX_CHUNKS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Player {
    Website,
    Api,
    EmbedWorkaround,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Site {
    pub class: &'static str,
    pub host: &'static str,
    pub domains: &'static [&'static str],
    pub dead_domains: &'static [&'static str],
    pub shape: Shape,
    pub resumable: bool,
    pub max_chunks: usize,
    pub max_simultaneous_free: i32,
    pub has_private_videos: bool,
    pub prefer_html: bool,
    pub player: Player,
    pub player_overrides: &'static [&'static str],
}

const DEMO: Site = Site {
    class: "KvsDemoCom",
    host: DOMAINS[0],
    domains: &DOMAINS,
    dead_domains: &[],
    shape: Shape::Standard,
    resumable: true,
    max_chunks: MAX_CHUNKS,
    max_simultaneous_free: i32::MAX,
    has_private_videos: true,
    prefer_html: false,
    player: Player::Website,
    player_overrides: &["isValidDirectURL"],
};

macro_rules! catalog {
    ($($class:ident $shape:ident [$host:literal $(, $alias:literal)*] {$($field:ident: $value:expr),*})*) => {
        pub static EXTRA_DOMAINS: &[&str] = &[$($host, $($alias,)*)*];
        pub static ALL_SITES: &[Site] = &[DEMO, $(Site {
            class: stringify!($class),
            host: $host,
            domains: &[$host, $($alias),*],
            shape: Shape::$shape,
            $($field: $value,)*
            ..DEFAULT
        }),*];
    };
}

const DEFAULT: Site = Site {
    max_chunks: DIRECT_MAX_CHUNKS,
    player_overrides: &[],
    ..DEMO
};

const DEFAULT_HOST_OVERRIDES: &[&str] = &["getDllink", "addQualityURL", "handleQualitySelection"];

catalog! {
    AdultdeepfakesCom Dash ["adultdeepfakes.com"] {}
    AnonVCom Standard ["anon-v.com"] {}
    AnypornCom Numeric ["anyporn.com"] {}
    AnysexCom Anysex ["anysex.com"] {max_chunks: 1}
    BoundhubCom Standard ["boundhub.com"] {}
    BravopornCom VideosId ["bravoporn.com"] {}
    CamVideosOrg Standard ["camvideos.org"] {prefer_html: true, player: Player::EmbedWorkaround}
    CamwhoresTv Standard [
        "camwhores.tv", "camlovers.tv", "cam-recorder.net", "camwhores10.com", "camwhores10.tv",
        "camwhores1.com", "camwhores1.tv", "camwhores2.com", "camwhores2.tv", "camwhores3.com",
        "camwhores3.tv", "camwhores4.com", "camwhores4.tv", "camwhores5.com", "camwhores5.tv",
        "camwhores6.com", "camwhores6.tv", "camwhores7.com", "camwhores7.tv", "camwhores8.com",
        "camwhores8.tv", "camwhores9.com", "camwhores9.tv", "camwhores.adult", "camwhores.agency",
        "camwhores.art", "camwhoresbay.adult", "camwhoresbay.net", "camwhoresbay.org",
        "camwhoresbay.porn", "camwhoresbay.sex", "camwhoresbay.sexy", "camwhoresbay.tv",
        "camwhoresbay.webcam", "camwhoresbay.wtf", "camwhoresbay.xxx", "camwhores.best",
        "camwhores.biz", "camwhores.camera", "camwhores.cc", "camwhores.click", "camwhores.cloud",
        "camwhorescloud.net", "camwhorescloud.org", "camwhorescloud.porn", "camwhorescloud.tv",
        "camwhorescloud.xxx", "camwhores.com.co", "camwhores.company", "camwhores.cool",
        "camwhores.dance", "camwhores.digital", "camwhores.eu", "camwhores.exposed", "camwhores.fans",
        "camwhores.film", "camwhores.global", "camwhores.guru", "camwhores.id", "camwhores.in",
        "camwhores.io", "camwhores.lol", "camwhores.love", "camwhores.media", "camwhores.movie",
        "camwhores.one", "camwhores.online", "camwhores.porn", "camwhores.red", "camwhores.rip",
        "camwhores.ru.com", "camwhores.run", "camwhores.sex", "camwhores.sexy", "camwhores.shop",
        "camwhores.show", "camwhores.social", "camwhores.store", "camwhores.stream", "camwhores.studio",
        "camwhores.sucks", "camwhores.tips", "camwhores.today", "camwhores.top", "camwhores.tube",
        "camwhorestv.co", "camwhorestv.org", "camwhores.us.com", "camwhores.vc", "camwhores.video",
        "camwhores.vip", "camwhores.watch", "camwhores.webcam", "camwhores.work", "camwhores.works",
        "camwhores.ws", "camwhores.wtf", "camwhorez.com", "camwhorez.net", "camwhorez.porn",
        "camwhorez.sex", "camwhorez.tv", "camwhorez.video", "perfectpussy.tv", "purfectpussy.com",
        "purfectpussy.net", "purfectpussy.org", "purfectpussy.porn", "purfectpussy.sex",
        "purfectpussy.tv", "vidwhore.com", "camwhores.sc", "camwhores.org"
    ] {dead_domains: &["camwhores.org"], prefer_html: true, player: Player::EmbedWorkaround}
    CamwhoresbayCom Standard ["camwhoresbay.com"] {}
    CamwhoreshdCom Standard ["camwhoreshd.com", "cwtvembeds.com"] {player_overrides: &["getDllink"]}
    CartoontubeXxx Cartoon ["cartoontube.xxx"] {}
    CrazypornXxx Standard ["crazyporn.xxx"] {}
    CrockotubeCom Watch ["crockotube.com"] {max_chunks: 1, max_simultaneous_free: 1}
    EachpornCom OptionalSlug ["eachporn.com"] {}
    EbalkaNl International ["ebalka.nl", "ebalka.fun"] {}
    FapalityCom Numeric ["fapality.com"] {player: Player::EmbedWorkaround}
    FrprnCom VideosId ["frprn.com"] {}
    GoodpornTo Standard ["sincity.is", "goodporn.to", "goodporn.se"] {dead_domains: &["goodporn.to", "goodporn.se"]}
    HdtubePorn LooseSlug ["hdtube.porn"] {}
    JapanWhoresCom Standard ["japan-whores.com"] {prefer_html: true}
    JavbangersCom Singular ["javbangers.com", "javwhores.com"] {}
    KernelVideoSharingComBabestubeCom Standard ["babestube.com", "foxytube.com", "moviesand.com", "submityourflicks.com"] {}
    KernelVideoSharingComCamhubCc Standard ["camhub.cc", "camhub.world", "camhub.one", "camhub.tv", "zzpornozz.xyz"] {player_overrides: &["getDllink"]}
    KernelVideoSharingComCamstreamsTv Standard ["camstreams.tv"] {}
    KernelVideoSharingComHomoXxx VideosId ["homo.xxx"] {}
    KernelVideoSharingComThepornbangCom All ["thepornbang.com"] {prefer_html: true, player_overrides: &["handleQualitySelection"]}
    KernelVideoSharingComThepornbangCom All ["porngrey.net"] {prefer_html: true, player_overrides: &["handleQualitySelection"]}
    KernelVideoSharingComV2AbxxxCom Standard ["abxxx.com"] {player: Player::Api}
    KernelVideoSharingComV2FapnadoXxx Standard ["fapnado.xxx", "fapnado.com"] {player_overrides: &["decryptDirectURLIfRequired", "decrypt_url", "addQualityURL"]}
    KernelVideoSharingComV2HclipsCom Standard ["hclips.com", "videohclips.com", "privatehomeclips.com"] {player: Player::EmbedWorkaround}
    KernelVideoSharingComV2HostsDefault Standard ["sleazyneasy.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["pornwhite.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["voyeurhit.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["hotmovs.com", "hotmovs.tube"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["porndr.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["momvids.com", "motherporno.com"] {dead_domains: &["motherporno.com"], player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["wankoz.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["zbporn.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["xozilla.com", "xozilla.xxx"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["fetishshrine.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["sheshaft.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["yeswegays.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["analdin.com", "analdin.xxx"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["vikiporn.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["katestube.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["bravoteens.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["onlygayvideo.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["mylust.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["yourporngod.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["everydayporn.co"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["upornia.com", "upornia.tube"] {player: Player::Api, player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["vr.pornhat.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["xxxymovies.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["needgayporn.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["pornicom.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["tubepornclassic.com"] {player: Player::Api, player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["deviants.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["faapy.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["nudez.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["pornomovies.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["3movs.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["gaysearch.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["punishbang.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["pornfd.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["fpo.xxx"] {prefer_html: true, player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["footstockings.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["wild-pornstars.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["4kporn.xxx"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["bigwank.com"] {prefer_html: true, player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["xxxshake.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["xgroovy.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["heavyfetish.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["fapcat.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["hoes.tube"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["maturetubehere.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["homemade.xxx"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["xhand.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["pornditt.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["donkparty.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["femefun.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["pervertium.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["havefunporn.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["bdsmx.tube"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["thebussybandit.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["baddiesonly.tv"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["shemale6.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["urgayporn.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["gotgayporn.com", "bonertube.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["ah-me.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["pornve.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["thegay.com"] {player: Player::Api, player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["mrgay.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["gayboystube.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["pornwex.tv"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["x-tg.tube"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["severeporn.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["x-fetish.tube"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["gayporntube.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["cartoonporn.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["cloudbate.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["xhand.net"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["megatube.xxx"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["cluset.com"] {prefer_html: true, player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["bootyexpo.net"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["xxbrits.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["porndd.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["x-video.tube"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["lesbian8.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["justporn.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["w4nkr.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["fullpornxxx.net"] {prefer_html: true, player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["fullhd.xxx"] {prefer_html: true, player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["fapbox.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["nakedtube.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["txxx.porn"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["xmegadrive.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["alphaporno.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["hellporno.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["bravotube.net"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["shameless.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["femdomtb.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["wowxxx.to", "wow.xxx"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["neporn.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["ooxxx.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["porndos.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["free4kporn.com"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["freepornvideos.xxx"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault Standard ["extreme.adult"] {player_overrides: DEFAULT_HOST_OVERRIDES}
    KernelVideoSharingComV2HostsDefault2 Mixed ["camvideos.tv"] {}
    KernelVideoSharingComV2HostsDefault2 Mixed ["alotporn.com"] {}
    KernelVideoSharingComV2HostsDefault3 LeadingId ["pisshamster.com"] {player_overrides: &["labelToHeight"]}
    KernelVideoSharingComV2HostsDefault4 Slug ["watcherotic.com"] {player_overrides: &["getDllink"]}
    KernelVideoSharingComV2HostsDefault4 Slug ["pimpbunny.com"] {player_overrides: &["getDllink"]}
    KernelVideoSharingComV2NudeyogaNet Root ["nudeyoga.net"] {}
    KernelVideoSharingComV2TabootubeXxx Taboo ["tabootube.xxx"] {player_overrides: &["getDllink"]}
    KernelVideoSharingComV2TheclassicpornCom Standard ["theclassicporn.com"] {prefer_html: true}
    KernelVideoSharingComWatchpornTo Standard ["watchporn.to"] {}
    KernelVideoSharingFapnowXxx Standard ["fapnow.xxx"] {}
    KernelVideoSharingFinevidsXxx Standard ["finevids.xxx"] {max_chunks: 1, player_overrides: &["getDllink"]}
    KernelVideoSharingHdzogCom Standard ["hdzog.com", "videohdzog.com", "hdzog.tube"] {max_chunks: 1, player: Player::Api}
    KernelVideoSharingLove4pornCom Standard ["love4porn.com"] {}
    KernelVideoSharingMypornhereCom Standard ["mypornhere.com"] {max_chunks: 1}
    KernelVideoSharingNudogramCom Standard ["nudogram.com"] {player_overrides: &["getDllink"]}
    KernelVideoSharingPornadoXxx Standard ["pornado.xxx", "private-shows.net", "anon-v.lol", "anon-v.net", "anon-v.org", "anon-v.ru", "anon-v.su", "anon-v.to", "anon-v.tube", "anon-v.vip", "anon-v.wtf", "anon-v.xyz"] {dead_domains: &["private-shows.net"]}
    KernelVideoSharingPorntnCom Standard ["porntn.com"] {}
    KernelVideoSharingSexwebvideoCom Standard ["sexwebvideo.com", "sexwebvideo.net", "videowebcam.tv"] {max_chunks: 1}
    KernelVideoSharingShooshtimeCom Standard ["shooshtime.com"] {prefer_html: true}
    MambahuyambaCom VideoId [
        "vip.huyamba.mobi", "caramba.huyamba.mobi", "mobi.huyamba.mobi", "rt.huyamba.mobi",
        "x.huyamba.mobi", "lx.mambahuyamba.com", "web.mambahuyamba.com", "sx.mambahuyamba.com",
        "deep.mambahuyamba.com", "most.mambahuyamba.com", "huyamba.info", "pornogovno.me"
    ] {dead_domains: &[
        "most.mambahuyamba.com", "deep.mambahuyamba.com", "sx.mambahuyamba.com", "lx.mambahuyamba.com",
        "x.huyamba.mobi", "rt.huyamba.mobi", "web.mambahuyamba.com", "mobi.huyamba.mobi",
        "caramba.huyamba.mobi"
    ]}
    MilffoxCom PornMovies ["milffox.com"] {player_overrides: &["getDllink"]}
    MrdeepfakesCom Singular ["mrdeepfakes.com"] {player: Player::EmbedWorkaround}
    MulherespeladasvipCom Nested ["mulherespeladasvip.com"] {}
    OkXxx VideoId ["ok.xxx"] {player: Player::EmbedWorkaround}
    PerfectgirlsXxx VideoId ["perfectgirls.xxx", "perfectgirls.net", "perfektdamen.co"] {}
    PervclipsCom Tube ["pervclips.com"] {player_overrides: &["getDllink"]}
    Porn00Org Slug ["porn00.org"] {max_simultaneous_free: 1}
    PornalinCom SingularSlug ["pornalin.com"] {prefer_html: true}
    PornbimboCom Standard ["pornbimbo.com"] {}
    PorngemCom All ["porngem.com"] {}
    PorngoCom Standard ["porngo.com"] {prefer_html: true}
    PornhatCom OptionalId ["pornhat.com"] {prefer_html: true}
    PornhitsCom Php ["pornhits.com"] {prefer_html: true, player_overrides: &["getDllink", "decryptMagic"]}
    PornktuBe View ["pornktube.com", "pornktube.club", "pornktube.tv", "pornktube.vip", "pornktu.be"] {dead_domains: &["pornktube.tv", "pornktube.vip", "pornktube.com", "pornktu.be", "pornktube.club"], player_overrides: &["getDllink"]}
    PorntrexCom Singular ["porntrex.com"] {prefer_html: true}
    PorntryCom Standard ["porntry.com"] {prefer_html: true}
    Rule34videoCom Standard ["rule34video.com", "rule34video.party"] {prefer_html: true}
    Rule34videoCom Standard ["rule34gen.com"] {prefer_html: true}
    Sex3Com Numeric ["sex3.com"] {player: Player::EmbedWorkaround}
    SexalarabCom Arabic ["sexalarab.com"] {}
    SexvidXxx Html ["sexvid.xxx"] {}
    SexvidXxx Html ["pornid.xxx"] {}
    SmutrCom Short ["smutr.com"] {player: Player::EmbedWorkaround}
    SunPornoCom Sun ["sunporno.com"] {}
    TheyarehugeCom ShortSlug ["theyarehuge.com", "tryboobs.com"] {player_overrides: &["getDllink"]}
    ThisvidCom Slug ["thisvid.com"] {}
    ThothubOrg Standard ["thothub.org", "thothub.to"] {}
    TktubeCom Standard ["tktube.com"] {}
    TubewolfCom Movies ["tubewolf.com"] {player_overrides: &["findRealVideoURLOnEmbedPage"]}
    TxxxCom Standard ["txxx.com", "txxx.me", "tubecup.com", "videotxxx.com", "txxx.tube", "txxxporn.tube"] {player: Player::Api}
    UipornCom All ["uiporn.com"] {}
    VeryfreepornCom Standard ["veryfreeporn.com"] {prefer_html: true}
    VideocelebsNet Html ["videocelebs.net"] {}
    VjavCom Standard ["vjav.com"] {}
    VxxxCom Hyphen ["vxxx.com"] {player: Player::Api, player_overrides: &["getAPIParam1", "getAPICroppedVideoID"]}
    WatchMdhTo LooseSlug ["fyxxr.to", "watchdirty.org", "watchdirty.is", "watchdirty.to", "watchmdh.to"] {dead_domains: &["watchdirty.to", "watchmdh.to"], max_chunks: 1, player_overrides: &["getDllink"]}
    WatchMdhTo LooseRoot ["mdhstream.cc", "fyxstream.cc"] {max_chunks: 1, player_overrides: &["getDllink"]}
    WatchMdhTo LooseRoot ["mdhporn.co", "fyxporn.co"] {max_chunks: 1, player_overrides: &["getDllink"]}
    WebcamsbabeCom DashHtml ["sexcams-24.com", "webcamsbabe.com"] {player_overrides: &["getDllink"]}
    WebcamsbabeCom DashHtml ["privaterecords.life", "private-records.com", "webcamvau.com", "privat-zapisi.biz"] {player_overrides: &["getDllink"]}
    WhoreshubCom Standard ["whoreshub.com"] {max_simultaneous_free: 5}
    XbabeCom Slug ["xbabe.com"] {player_overrides: &["getDllink"]}
    XcafeCom Numeric ["xcafe.com"] {max_chunks: 1, player: Player::EmbedWorkaround}
    XcumCom Short ["xcum.com"] {player: Player::EmbedWorkaround}
    XeroticaCom All ["xerotica.com"] {}
    XfreehdCom Standard ["xfreehd.com"] {player_overrides: &["getDllink"]}
    XtitsCom Standard ["xtits.com", "xtits.xxx"] {}
    XxxTube Standard ["x-x-x.tube"] {}
    XxxsexzooCom Category ["xxxsexzoo.com"] {player_overrides: &["getDllink"]}
    YogapornNet Root ["yogaporn.net"] {}
    YourlustCom VideosHtml ["yourlust.com"] {max_chunks: 1}
}
