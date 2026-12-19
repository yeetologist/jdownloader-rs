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
];

pub const UNKNOWN: &[&str] = &[
    "https://files.example.test/archive.zip",
    "https://cdn.example.test/v/clip.mp4",
    "https://example.test/f/SynthFile0001",
    "https://example.test/d/Synth01",
    "https://gofile.example.test/d/Synth01",
];

pub const PASSIVE_MEDIA: &[&str] = &["https://www.youtube.com/watch?v=synthetic01"];
