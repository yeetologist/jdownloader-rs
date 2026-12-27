pub struct Case {
    pub provider: &'static str,
    pub java: &'static str,
    pub max_chunks: usize,
    pub files: &'static [(&'static str, &'static str)],
    pub containers: &'static [(&'static str, &'static str)],
    pub aliases: &'static [(&'static str, &'static str)],
    pub distinct: &'static [(&'static str, &'static str)],
    pub invalid: &'static [&'static str],
}

pub const CASES: &[Case] = &[
    Case {
        provider: "gofile",
        java: "GofileIo",
        max_chunks: 3,
        files: &[(
            "https://gofile.io/d/Synth01/file/f01/a.bin",
            "gofile:Synth01/f01",
        )],
        containers: &[
            ("https://gofile.io/d/Synth01", "gofile:Synth01"),
            ("https://gofile.io/d/Synth02/", "gofile:Synth02"),
        ],
        aliases: &[(
            "https://gofile.io/d/Synth03/file/f09/x.bin",
            "https://gofile.io/d/Synth03/file/f09/renamed.bin",
        )],
        distinct: &[(
            "https://gofile.io/d/SynthA/file/f01/same.bin",
            "https://gofile.io/d/SynthB/file/f02/same.bin",
        )],
        invalid: &[
            "http://gofile.io/d/Synth01",
            "https://gofile.io/d/Synth01?token=synthetic",
            "https://gofile.io.evil.test/d/Synth01",
            "https://synthetic@gofile.io/d/Synth01",
            "https://gofile.io:8443/d/Synth01",
            "https://gofile.io/d/",
            "https://gofile.io/d/Synth01/file/f01",
        ],
    },
    Case {
        provider: "bunkr",
        java: "Bunkr",
        max_chunks: 1,
        files: &[
            ("https://bunkr.cr/f/SynthFile0001", "bunkr:SynthFile0001"),
            ("https://bunkr.si/v/SynthFile0002", "bunkr:SynthFile0002"),
        ],
        containers: &[("https://bunkr.cr/a/SynthAlbum", "bunkr:SynthAlbum")],
        aliases: &[
            (
                "https://bunkr.si/f/SynthFile0003",
                "https://bunkr.cr/f/SynthFile0003/",
            ),
            (
                "https://www.bunkr.ph/f/SynthFile0004",
                "https://bunkr.cr/f/SynthFile0004",
            ),
        ],
        distinct: &[(
            "https://bunkr.cr/f/SynthFile0005",
            "https://bunkr.cr/f/SynthFile0006",
        )],
        invalid: &[
            "https://bunkr.example.test/f/SynthFile0001",
            "https://bunkr.cr/f/SynthFile0001?n=synthetic",
            "https://bunkr.cr/x/SynthFile0001",
            "http://bunkr.cr/f/SynthFile0001",
            "https://bunkr.cr/f/",
        ],
    },
    Case {
        provider: "pixeldrain",
        java: "PixeldrainCom",
        max_chunks: 1,
        files: &[
            (
                "https://pixeldrain.com/u/Abc12345",
                "pixeldrain.com://Abc12345",
            ),
            (
                "https://pixeldrain.eu.cc/api/file/Def12345",
                "pixeldrain.com://Def12345",
            ),
        ],
        containers: &[
            (
                "https://pixeldrain.com/l/List1234",
                "pixeldrain.com://list/List1234",
            ),
            (
                "https://pixeldrain.net/d/Dir12345",
                "pixeldrain.com://dir/Dir12345",
            ),
        ],
        aliases: &[
            (
                "https://pixeldrain.net/u/Ghi12345",
                "https://pixeldrain.com/u/Ghi12345",
            ),
            (
                "https://pixeldra.in/u/Jkl12345",
                "https://pixeldrain.eu.cc/api/file/Jkl12345",
            ),
        ],
        distinct: &[(
            "https://pixeldrain.com/u/Mno12345",
            "https://pixeldrain.com/u/Pqr12345",
        )],
        invalid: &[
            "https://pixeldrain.com/u/",
            "https://pixeldrain.evil.test/u/Abc12345",
            "https://pixeldrain.com/x/Abc12345",
            "http://pixeldrain.com/u/Abc12345",
        ],
    },
    Case {
        provider: "filester",
        java: "FilesterMe",
        max_chunks: 4,
        files: &[("https://filester.me/d/Abc1234", "filester.me://Abc1234")],
        containers: &[(
            "https://filester.gg/f/0123456789abcdef",
            "filester:0123456789abcdef",
        )],
        aliases: &[(
            "https://filester.si/d/Def5678",
            "https://filester.me/d/Def5678",
        )],
        distinct: &[(
            "https://filester.me/d/Ghi1234",
            "https://filester.me/d/Jkl5678",
        )],
        invalid: &[
            "https://filester.me/d/Abc1234?x=synthetic",
            "https://filester.example.test/d/Abc1234",
            "https://filester.me/x/Abc1234",
        ],
    },
    Case {
        provider: "cyberfile",
        java: "CyberfileSu",
        max_chunks: 1,
        files: &[
            ("https://cyberfile.me/AbCd", "cyberfile.me://AbCd"),
            (
                "https://cyberfile.su/EfGh/synthetic.bin",
                "cyberfile.me://EfGh",
            ),
        ],
        containers: &[(
            "https://cyberfile.me/folder/0123456789abcdef0123456789abcdef",
            "cyberfile.me://folder/0123456789abcdef0123456789abcdef",
        )],
        aliases: &[("https://cyberfile.su/IjKl", "https://www.cyberfile.me/IjKl")],
        distinct: &[("https://cyberfile.me/MnOp", "https://cyberfile.me/mnop")],
        invalid: &[
            "https://cyberfile.example.test/AbCd",
            "https://synthetic@cyberfile.me/AbCd",
        ],
    },
    Case {
        provider: "uploadrar",
        java: "UploadrarCom",
        max_chunks: 20,
        files: &[
            (
                "https://uploadrar.com/synthfile001",
                "uploadrar.com://synthfile001",
            ),
            (
                "https://www.uploadrar.net/synthfile002/synthetic.rar.html",
                "uploadrar.com://synthfile002",
            ),
            (
                "https://cloud.getpczone.com/e/synthfile003",
                "uploadrar.com://synthfile003",
            ),
            ("https://uploadrar.com/d/sy12c", "uploadrar.com://sy12c"),
        ],
        containers: &[],
        aliases: &[
            (
                "https://uploadrar.net/synthfile004",
                "https://uploadrar.com/embed-synthfile004.html",
            ),
            (
                "https://uploadrar.com/d/synthfile005",
                "https://www.uploadrar.com/synthfile005/x.zip",
            ),
        ],
        distinct: &[(
            "https://uploadrar.com/synthfile006",
            "https://uploadrar.com/synthfile007",
        )],
        invalid: &[
            "https://uploadrar.com.example.test/synthfile001",
            "https://synthetic@uploadrar.com/synthfile001",
            "https://dl.uploadrar.com/synthfile001",
            "https://uploadrar.com/synthfile01",
            "https://uploadrar.com/file/synthfile001",
            "https://uploadrar.com/users/synthetic",
        ],
    },
    Case {
        provider: "katfile",
        java: "KatfileCom",
        max_chunks: 1,
        files: &[
            (
                "https://katfile.com/synthfile001",
                "katfile.com://synthfile001",
            ),
            (
                "https://katfile.ws/synthfile002/a.7z.html",
                "katfile.com://synthfile002",
            ),
        ],
        containers: &[
            (
                "https://katfile.com/users/synthetic",
                "katfile.com://users/synthetic",
            ),
            (
                "https://katfile.cloud/users/synthetic/77/Sub_Pack",
                "katfile.com://users/synthetic/77/Sub_Pack",
            ),
        ],
        aliases: &[(
            "https://katfile.biz/synthfile003",
            "https://www.katfile.vip/e/synthfile003",
        )],
        distinct: &[(
            "https://katfile.com/synthfile004",
            "https://katfile.com/synthfile005",
        )],
        invalid: &[
            "https://katfile.example.test/synthfile001",
            "https://katfile.biz/users/synthetic",
            "https://katfile.com/users/synth.etic",
            "https://katfile.com/users/synthetic?op=1",
        ],
    },
    Case {
        provider: "lulustream",
        java: "LulustreamCom",
        max_chunks: 20,
        files: &[
            (
                "https://lulustream.com/synthvideo01",
                "lulustream.com://synthvideo01",
            ),
            (
                "https://luluvdo.com/e/synthvideo02",
                "lulustream.com://synthvideo02",
            ),
            (
                "https://lulustream.com/embed/synthvideo03",
                "lulustream.com://synthvideo03",
            ),
        ],
        containers: &[],
        aliases: &[
            (
                "https://lulu.st/synthvideo04",
                "https://lulustream.com/d/synthvideo04",
            ),
            (
                "https://tnmr.org/embed-synthvideo05",
                "https://www.lulustream.com/synthvideo05/clip.html",
            ),
        ],
        distinct: &[(
            "https://lulustream.com/synthvideo06",
            "https://lulustream.com/synthvideo07",
        )],
        invalid: &[
            "https://lulustream.com.example.test/synthvideo01",
            "https://lulustream.com/embed-synthvideo01.html",
            "https://lulustream.com/synthvideo01/a/b",
            "https://lulustream.com/e/short",
        ],
    },
    Case {
        provider: "kvs-demo",
        java: "KvsDemoCom",
        max_chunks: 2,
        files: &[
            (
                "https://kvs-demo.com/video/422/sample-clip/",
                "kvs-demo.com://422",
            ),
            (
                "https://www.kvs-demo.com/videos/501/plain-demo/",
                "kvs-demo.com://501",
            ),
            ("https://kvs-demo.com/embed/502/", "kvs-demo.com://502"),
        ],
        containers: &[],
        aliases: &[
            (
                "https://kvs-demo.com/video/422/sample-clip/",
                "https://www.kvs-demo.com/videos/422/other-slug/",
            ),
            (
                "https://kvs-demo.com/en/video/423/second-clip/",
                "https://kvs-demo.com/embed/423/",
            ),
        ],
        distinct: &[(
            "https://kvs-demo.com/video/601/first-distinct/",
            "https://kvs-demo.com/video/602/second-distinct/",
        )],
        invalid: &[
            "https://kvs-demo.com.example.test/video/422/sample-clip/",
            "https://kvs-demo.com/categories/music/",
            "https://kvs-demo.com/videos/422/",
            "https://kvs-demo.com:8443/video/422/sample-clip/",
        ],
    },
    Case {
        provider: "streamcash",
        java: "StreamcashTo",
        max_chunks: 20,
        files: &[
            (
                "https://streamcash.to/watch/AbCd123456",
                "streamcash.to://AbCd123456",
            ),
            (
                "https://www.streamcash.to/embed/XyZ9876543",
                "streamcash.to://XyZ9876543",
            ),
        ],
        containers: &[],
        aliases: &[(
            "https://streamcash.to/watch/AbCd123456",
            "https://www.streamcash.to/embed/AbCd123456",
        )],
        distinct: &[(
            "https://streamcash.to/watch/Dist111111",
            "https://streamcash.to/watch/Dist222222",
        )],
        invalid: &[
            "https://streamcash.to.example.test/watch/AbCd123456",
            "https://streamcash.to/watch/short",
            "https://streamcash.to/video/AbCd123456",
            "https://streamcash.to:8443/watch/AbCd123456",
        ],
    },
    Case {
        provider: "my3cloud",
        java: "DoodstreamCom",
        max_chunks: 2,
        files: &[
            (
                "https://my3cloud.com/e/abc123def456",
                "my3cloud.com://abc123def456",
            ),
            (
                "https://www.my3cloud.com/d/xyz987uvw654",
                "my3cloud.com://xyz987uvw654",
            ),
        ],
        containers: &[],
        aliases: &[(
            "https://my3cloud.com/e/abc123def456",
            "https://www.my3cloud.com/d/abc123def456",
        )],
        distinct: &[(
            "https://my3cloud.com/e/dist11111111",
            "https://my3cloud.com/e/dist22222222",
        )],
        invalid: &[
            "https://my3cloud.com.example.test/e/abc123def456",
            "https://my3cloud.com/e/",
            "https://my3cloud.com/v/abc123def456",
            "https://my3cloud.com:8443/e/abc123def456",
        ],
    },
    Case {
        provider: "google_drive",
        java: "GoogleDrive",
        max_chunks: 6,
        files: &[
            (
                "https://drive.google.com/file/d/SynthDriveFile01/view?usp=sharing",
                "drive.google.com://SynthDriveFile01",
            ),
            (
                "https://drive.usercontent.google.com/download?id=SynthDriveFile02&export=download",
                "drive.google.com://SynthDriveFile02",
            ),
            (
                "https://docs.google.com/document/d/SynthDriveDoc001/edit",
                "drive.google.com://SynthDriveDoc001",
            ),
        ],
        containers: &[
            (
                "https://drive.google.com/drive/folders/SynthDriveFold01?resourcekey=0-RkSynth",
                "drive.google.com://folder/SynthDriveFold01",
            ),
            (
                "https://drive.google.com/open?id=SynthDriveOpen01",
                "drive.google.com://open/SynthDriveOpen01",
            ),
        ],
        aliases: &[
            (
                "https://drive.google.com/uc?id=SynthDriveFile03&export=download",
                "https://drive.google.com/file/d/SynthDriveFile03/view",
            ),
            (
                "https://docs.google.com/file/d/SynthDriveFile04/edit",
                "https://drive.usercontent.google.com/download?id=SynthDriveFile04",
            ),
        ],
        distinct: &[(
            "https://drive.google.com/file/d/SynthDriveFile05/view",
            "https://drive.google.com/file/d/SynthDriveFile06/view",
        )],
        invalid: &[
            "http://drive.google.com/file/d/SynthDriveFile01/view",
            "https://drive.google.com.evil.test/file/d/SynthDriveFile01/view",
            "https://synthetic@drive.google.com/file/d/SynthDriveFile01/view",
            "https://drive.google.com:8443/file/d/SynthDriveFile01/view",
            "https://drive.google.com/drive/my-drive",
        ],
    },
    Case {
        provider: "mediafire",
        java: "MediafireCom",
        max_chunks: 15,
        files: &[
            (
                "https://www.mediafire.com/file/synthfile000001/archive.bin/file",
                "mediafire.com://synthfile000001",
            ),
            (
                "https://mfi.re/download/synthfile000002",
                "mediafire.com://synthfile000002",
            ),
        ],
        containers: &[
            (
                "https://www.mediafire.com/folder/synthfold0001/Pack",
                "mediafire.com://folder/synthfold0001",
            ),
            (
                "https://mfi.re/?synthfold0002",
                "mediafire.com://folder/synthfold0002",
            ),
        ],
        aliases: &[
            (
                "https://mfi.re/file/synthfile000003/renamed.bin",
                "https://www.mediafire.com/download/synthfile000003",
            ),
            (
                "https://mediafire.com/?synthfile000004",
                "https://www.mediafire.com/view/synthfile000004/clip.bin",
            ),
        ],
        distinct: &[(
            "https://www.mediafire.com/file/synthfile000005/a.bin",
            "https://www.mediafire.com/file/synthfile000006/a.bin",
        )],
        invalid: &[
            "http://www.mediafire.com/file/synthfile000001/a.bin",
            "https://mediafire.com.evil.test/file/synthfile000001/a.bin",
            "https://synthetic@www.mediafire.com/file/synthfile000001/a.bin",
            "https://www.mediafire.com:8443/file/synthfile000001/a.bin",
            "https://www.mediafire.com/file/short",
        ],
    },
    Case {
        provider: "keep2share",
        java: "Keep2ShareCc",
        max_chunks: 1,
        files: &[
            (
                "https://k2s.cc/file/aaa1111111111",
                "k2s.cc://aaa1111111111",
            ),
            (
                "https://keep2share.cc/f/BBB2222222222/demo.bin",
                "k2s.cc://bbb2222222222",
            ),
            (
                "https://www.k2share.cc/preview/info/Spec-Id_123456?site=ref.test",
                "k2s.cc://Spec-Id_123456",
            ),
        ],
        containers: &[
            (
                "https://k2s.cc/folder/fold111111111",
                "k2s.cc://folder/fold111111111",
            ),
            (
                "https://keep2.cc/folder/info/FOLD222222222",
                "k2s.cc://folder/fold222222222",
            ),
        ],
        aliases: &[
            (
                "https://keep2share.cc/f/CCC3333333333/name.bin",
                "https://k2s.cc/file/ccc3333333333",
            ),
            (
                "https://keep2s.cc/preview/ddd4444444444",
                "https://keep2.cc/file/DDD4444444444",
            ),
        ],
        distinct: &[(
            "https://k2s.cc/file/eee5555555555",
            "https://k2s.cc/file/fff6666666666",
        )],
        invalid: &[
            "http://k2s.cc/file/aaa1111111111",
            "https://k2s.cc/file/short12",
            "https://k2s.cc.evil.test/file/aaa1111111111",
            "https://fileboom.me/file/aaa1111111111",
            "https://tezfiles.com/file/aaa1111111111",
        ],
    },
    Case {
        provider: "turbobit",
        java: "TurboBitNet",
        max_chunks: 1,
        files: &[
            (
                "https://turbobit.net/AbCdEf123456.html",
                "turbobit.net://AbCdEf123456",
            ),
            (
                "https://www.turbo.to/XyZ987654321/demo.zip.html",
                "turbobit.net://XyZ987654321",
            ),
            (
                "https://turb.cc/download/free/abcdef123456",
                "turbobit.net://abcdef123456",
            ),
        ],
        containers: &[(
            "https://turbobit.net/download/folder/12345",
            "turbobit.net://folder/12345",
        )],
        aliases: &[
            (
                "https://turbobit.ru/AbCdEf123456.html",
                "https://turbobit.net/AbCdEf123456.html",
            ),
            (
                "https://www.trbt.cc/GhIjKl654321/other.bin.html",
                "https://new.turbobit.net/GhIjKl654321.html",
            ),
        ],
        distinct: &[(
            "https://turbobit.net/DistCase0001.html",
            "https://turbobit.net/distcase0001.html",
        )],
        invalid: &[
            "http://turbobit.net/AbCdEf123456.html",
            "https://turbobit.net/AbCdEf123456",
            "https://turbobit.net.evil.test/AbCdEf123456.html",
            "https://hitfile.net/AbCdEf123456",
        ],
    },
    Case {
        provider: "rapidgator",
        java: "RapidGatorNet",
        max_chunks: 1,
        files: &[
            (
                "https://rapidgator.net/file/0123456789abcdef0123456789abcdef/synth.zip.html",
                "rapidgator.net://0123456789abcdef0123456789abcdef",
            ),
            (
                "https://rg.to/file/987654321?referer=https://tracker.example.test/x",
                "rapidgator.net://987654321",
            ),
        ],
        containers: &[],
        aliases: &[
            (
                "https://rapidgator.asia/file/0123456789abcdef0123456789abcdef/a.zip.html?utm_source=s1",
                "https://www.rg.to/file/0123456789abcdef0123456789abcdef/b.zip.html?referer=https://evil.example.test/",
            ),
            (
                "http://rapidgator.net/file/12345678",
                "https://www.rapidgator.net/file/12345678/name.bin.html#top",
            ),
        ],
        distinct: &[(
            "https://rapidgator.net/file/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "https://rapidgator.net/file/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
        )],
        invalid: &[
            "https://rapidgator.net/folder/not-numeric/demo.html",
            "https://rapidgator.net/article/premium",
            "https://rapidgator.net/file/short",
            "https://rapidgator.net.evil.test/file/0123456789abcdef0123456789abcdef",
            "https://synthetic@rapidgator.net/file/0123456789abcdef0123456789abcdef",
            "https://rapidgator.net:8443/file/0123456789abcdef0123456789abcdef",
        ],
    },
    Case {
        provider: "xfs",
        java: "XFileSharingProBasic",
        max_chunks: 20,
        files: &[
            (
                "https://clicknupload.click/ddtest000001/archive.zip",
                "clicknupload.click://ddtest000001",
            ),
            (
                "https://clicknupload.link/ddtest000002",
                "clicknupload.click://ddtest000002",
            ),
        ],
        containers: &[(
            "https://clicknupload.org/users/synthetic",
            "clicknupload.click://users/synthetic",
        )],
        aliases: &[
            (
                "https://clicknupload.click/ddtest000001/one.zip",
                "https://clicknupload.link/ddtest000001/two.zip",
            ),
            (
                "https://ddownload.com/ddtest000003/a.zip",
                "https://ddl.to/ddtest000003",
            ),
        ],
        distinct: &[(
            "https://ddownload.com/ddtest000001",
            "https://ddownload.com/ddtest000002",
        )],
        invalid: &[
            "https://ddownload.com/login.html",
            "https://ddownload.com.evil.test/ddtest000001",
            "https://user@ddownload.com/ddtest000001",
        ],
    },
    Case {
        provider: "kvs",
        java: "KernelVideoSharingComV2",
        max_chunks: 2,
        files: &[
            (
                "https://www.porntrex.com/video/12345/sample-clip/",
                "porntrex.com://12345",
            ),
            (
                "https://www.porntrex.com/embed/67890",
                "porntrex.com://67890",
            ),
        ],
        containers: &[],
        aliases: &[
            (
                "https://porntrex.com/video/12345/first-title/",
                "https://www.porntrex.com/embed/12345",
            ),
            (
                "http://porntrex.com/video/67890/a/",
                "https://www.porntrex.com/video/67890/b/",
            ),
        ],
        distinct: &[(
            "https://www.porntrex.com/video/11111/one/",
            "https://www.porntrex.com/video/22222/two/",
        )],
        invalid: &[
            "https://www.porntrex.com/categories/",
            "https://www.porntrex.com.evil.test/video/12345/sample/",
            "https://user@www.porntrex.com/video/12345/sample/",
        ],
    },
    Case {
        provider: "yetishare",
        java: "YetiShareCore",
        max_chunks: 1,
        files: &[
            (
                "https://asdocs.net/AbCd1234/sample.bin",
                "asdocs.net://AbCd1234",
            ),
            ("https://asdfiles.com/EfGh5678", "asdocs.net://EfGh5678"),
        ],
        containers: &[(
            "https://asdocs.net/folder/0123456789abcdef0123456789abcdef",
            "asdocs.net://folder/0123456789abcdef0123456789abcdef",
        )],
        aliases: &[
            (
                "https://asdocs.net/AbCd1234/a.bin",
                "https://www.asdfiles.com/AbCd1234/b.bin",
            ),
            (
                "https://asdocs.net/EfGh5678/first.bin",
                "https://www.asdocs.net/EfGh5678/second.bin",
            ),
        ],
        distinct: &[("https://asdocs.net/IjKl9012", "https://asdocs.net/MnOp3456")],
        invalid: &[
            "https://asdocs.net/account",
            "https://asdocs.net.evil.test/AbCd1234",
            "https://user@asdocs.net/AbCd1234",
        ],
    },
    Case {
        provider: "templates",
        java: "GenericPastebin",
        max_chunks: 20,
        files: &[
            ("https://pastebin.com/AbCd12", "pastebin.com://AbCd12"),
            (
                "https://www.xvideos.com/video.abc/title",
                "xvideos.com://abc",
            ),
        ],
        containers: &[],
        aliases: &[
            (
                "https://pastebin.com/AbCd12",
                "https://www.pastebin.com/download.php?i=AbCd12",
            ),
            (
                "https://www.xvideos.com/video.abc/first",
                "https://www.xvideos.com/video.abc/second",
            ),
        ],
        distinct: &[("https://pastebin.com/IjKl56", "https://pastebin.com/MnOp78")],
        invalid: &[
            "https://pastebin.com/",
            "https://pastebin.com.evil.test/AbCd12",
            "https://user@pastebin.com/AbCd12",
        ],
    },
    Case {
        provider: "hosts",
        java: "PluginForHost",
        max_chunks: 20,
        files: &[
            ("https://1fichier.com/?abc123", "1fichier.com://abc123"),
            ("https://alterupload.com/?def456", "1fichier.com://def456"),
        ],
        containers: &[],
        aliases: &[
            (
                "https://1fichier.com/?abc123",
                "https://alterupload.com/?abc123",
            ),
            (
                "http://www.1fichier.com/?def456&lg=fr",
                "https://1fichier.com/?def456",
            ),
        ],
        distinct: &[(
            "https://1fichier.com/?ghi789",
            "https://1fichier.com/?jkl012",
        )],
        invalid: &[
            "https://1fichier.com/console/index.pl",
            "https://1fichier.com.evil.test/?abc123",
            "https://user@1fichier.com/?abc123",
        ],
    },
    Case {
        provider: "decrypters",
        java: "PluginForDecrypt",
        max_chunks: 20,
        files: &[],
        containers: &[
            ("https://tinyurl.com/Synth01", "tinyurl.com://Synth01"),
            ("https://ouo.io/Synth02", "ouo.io://Synth02"),
        ],
        aliases: &[
            (
                "https://tinyurl.com/Synth01",
                "https://preview.tinyurl.com/Synth01",
            ),
            ("http://ouo.io/Synth02", "https://www.ouo.io/Synth02"),
        ],
        distinct: &[("https://tinyurl.com/Synth03", "https://tinyurl.com/Synth04")],
        invalid: &[
            "https://tinyurl.com/",
            "https://tinyurl.com.evil.test/Synth01",
            "https://user@tinyurl.com/Synth01",
        ],
    },
];

pub const UNKNOWN: &[&str] = &[
    "https://files.example.test/archive.zip",
    "https://cdn.example.test/v/clip.mp4",
    "https://example.test/f/SynthFile0001",
    "https://example.test/d/Synth01",
    "https://gofile.example.test/d/Synth01",
];

pub const PASSIVE_MEDIA: &[&str] = &["https://www.youtube.com/watch?v=synthetic01"];
