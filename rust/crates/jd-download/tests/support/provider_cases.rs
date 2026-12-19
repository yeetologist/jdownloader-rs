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
];

pub const UNKNOWN: &[&str] = &[
    "https://files.example.test/archive.zip",
    "https://cdn.example.test/v/clip.mp4",
    "https://example.test/f/SynthFile0001",
    "https://example.test/d/Synth01",
    "https://gofile.example.test/d/Synth01",
];

pub const PASSIVE_MEDIA: &[&str] = &["https://www.youtube.com/watch?v=synthetic01"];
