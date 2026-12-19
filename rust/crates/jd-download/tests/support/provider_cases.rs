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
];

pub const UNKNOWN: &[&str] = &[
    "https://files.example.test/archive.zip",
    "https://cdn.example.test/v/clip.mp4",
    "https://example.test/f/SynthFile0001",
    "https://example.test/d/Synth01",
    "https://gofile.example.test/d/Synth01",
];

pub const PASSIVE_MEDIA: &[&str] = &["https://www.youtube.com/watch?v=synthetic01"];
