use jd_download::{
    cyberfile, decrypters, filester, gofile, googledrive, grab, hosts, k2s, kvs, mediafire,
    pixeldrain, rapidgator, streamcash, templates, turbobit, xfs,
};
use std::{collections::BTreeSet, fmt};
use url::Url;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Direct,
    BunkrFile,
    BunkrAlbum,
    GoFileShare,
    GoFileEntry,
    PixeldrainFile,
    PixeldrainList,
    PixeldrainAltAlbum,
    PixeldrainDir,
    PixeldrainFsFile,
    FilesterFile,
    FilesterFolder,
    CyberfileFile,
    CyberfileCollection,
    XfsFile,
    XfsFolder,
    KvsFile,
    StreamcashFile,
    GoogleDriveFile,
    GoogleDriveFolder,
    MediafireFile,
    MediafireFolder,
    K2sFile,
    K2sFolder,
    TurbobitFile,
    TurbobitFolder,
    RapidgatorFile,
    TemplateFile,
    HostFile,
    DecrypterContainer,
}

#[must_use]
pub fn kind(url: &Url) -> Kind {
    if gofile::is_share(url) {
        Kind::GoFileShare
    } else if gofile::is_entry(url).unwrap_or(false) {
        Kind::GoFileEntry
    } else if grab::is_album(url) {
        Kind::BunkrAlbum
    } else if grab::is_file_page(url) {
        Kind::BunkrFile
    } else if let Some(target) = pixeldrain::parse_target(url) {
        match target {
            pixeldrain::Target::File(_) => Kind::PixeldrainFile,
            pixeldrain::Target::List { .. } => Kind::PixeldrainList,
            pixeldrain::Target::AltAlbum { .. } => Kind::PixeldrainAltAlbum,
            pixeldrain::Target::Dir(_) => Kind::PixeldrainDir,
            pixeldrain::Target::FilesystemFile(_) => Kind::PixeldrainFsFile,
        }
    } else if filester::is_folder(url) {
        Kind::FilesterFolder
    } else if filester::is_file(url) {
        Kind::FilesterFile
    } else if cyberfile::is_collection(url) {
        Kind::CyberfileCollection
    } else if cyberfile::is_file(url) {
        Kind::CyberfileFile
    } else if xfs::is_folder(url) {
        Kind::XfsFolder
    } else if xfs::is_file(url) {
        Kind::XfsFile
    } else if kvs::is_file(url) {
        Kind::KvsFile
    } else if streamcash::is_file(url) {
        Kind::StreamcashFile
    } else if googledrive::is_folder(url) {
        Kind::GoogleDriveFolder
    } else if googledrive::is_file(url) {
        Kind::GoogleDriveFile
    } else if mediafire::is_folder(url) {
        Kind::MediafireFolder
    } else if mediafire::is_file(url) {
        Kind::MediafireFile
    } else if k2s::is_folder(url) {
        Kind::K2sFolder
    } else if k2s::is_file(url) {
        Kind::K2sFile
    } else if turbobit::is_folder(url) {
        Kind::TurbobitFolder
    } else if turbobit::is_file(url) {
        Kind::TurbobitFile
    } else if rapidgator::is_file(url) {
        Kind::RapidgatorFile
    } else if templates::is_file(url) {
        Kind::TemplateFile
    } else if hosts::is_file(url) {
        Kind::HostFile
    } else if decrypters::is_container(url) {
        Kind::DecrypterContainer
    } else {
        Kind::Direct
    }
}

pub(crate) fn key(url: &Url) -> String {
    if let Some(canon) = pixeldrain::canonical(url) {
        return canon.as_str().to_owned();
    }
    if let Some(canon) = filester::canonical(url) {
        return canon.as_str().to_owned();
    }
    if let Some(id) = cyberfile::link_id(url)
        .or_else(|| xfs::link_id(url))
        .or_else(|| kvs::link_id(url))
        .or_else(|| streamcash::link_id(url))
    {
        return id;
    }
    if let Some(id) = googledrive::link_id(url) {
        return id;
    }
    if let Some(id) = mediafire::link_id(url) {
        return id;
    }
    if let Some(id) = k2s::link_id(url) {
        return id;
    }
    if let Some(id) = turbobit::link_id(url) {
        return id;
    }
    if let Some(id) = rapidgator::link_id(url) {
        return id;
    }
    if let Some(id) = templates::link_id(url) {
        return id;
    }
    if let Some(id) = hosts::link_id(url) {
        return id;
    }
    if let Some(id) = decrypters::link_id(url) {
        return id;
    }
    let raw = url.as_str();
    if matches!(
        url.host_str()
            .and_then(jd_download::providers::host_provider),
        Some(
            jd_download::collection::ProviderKind::Bunkr
                | jd_download::collection::ProviderKind::GoFile
        )
    ) && url.path().len() > 1
    {
        raw.trim_end_matches('/').to_owned()
    } else {
        raw.to_owned()
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub direct: usize,
    pub bunkr: usize,
    pub gofile: usize,
    pub pixeldrain: usize,
    pub filester: usize,
    pub cyberfile: usize,
    pub xfs: usize,
    pub googledrive: usize,
    pub mediafire: usize,
    pub keep2share: usize,
    pub turbobit: usize,
    pub rapidgator: usize,
    pub pages: usize,
    pub duplicates: usize,
    pub failed: usize,
}

impl Summary {
    fn count(&mut self, kind: Kind) {
        match kind {
            Kind::Direct => self.direct += 1,
            Kind::BunkrFile | Kind::BunkrAlbum => self.bunkr += 1,
            Kind::GoFileEntry | Kind::GoFileShare => self.gofile += 1,
            Kind::PixeldrainFile
            | Kind::PixeldrainList
            | Kind::PixeldrainAltAlbum
            | Kind::PixeldrainDir
            | Kind::PixeldrainFsFile => self.pixeldrain += 1,
            Kind::FilesterFile | Kind::FilesterFolder => self.filester += 1,
            Kind::CyberfileFile | Kind::CyberfileCollection => self.cyberfile += 1,
            Kind::XfsFile
            | Kind::XfsFolder
            | Kind::KvsFile
            | Kind::StreamcashFile
            | Kind::TemplateFile
            | Kind::HostFile
            | Kind::DecrypterContainer => self.xfs += 1,
            Kind::GoogleDriveFile | Kind::GoogleDriveFolder => self.googledrive += 1,
            Kind::MediafireFile | Kind::MediafireFolder => self.mediafire += 1,
            Kind::K2sFile | Kind::K2sFolder => self.keep2share += 1,
            Kind::TurbobitFile | Kind::TurbobitFolder => self.turbobit += 1,
            Kind::RapidgatorFile => self.rapidgator += 1,
        }
    }
}

impl fmt::Display for Summary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Detected {} direct, {} Bunkr, {} GoFile, {} Pixeldrain, {} Filester and {} CyberFile links from {} expanded pages; skipped {} duplicates",
            self.direct,
            self.bunkr,
            self.gofile,
            self.pixeldrain,
            self.filester,
            self.cyberfile,
            self.pages,
            self.duplicates
        )?;
        if self.xfs > 0 {
            write!(f, "; {} file-host links", self.xfs)?;
        }
        for (count, name) in [
            (self.googledrive, "Google Drive"),
            (self.mediafire, "MediaFire"),
            (self.keep2share, "Keep2Share"),
            (self.turbobit, "Turbobit"),
            (self.rapidgator, "RapidGator"),
        ] {
            if count > 0 {
                write!(f, "; {count} {name} links")?;
            }
        }
        if self.failed > 0 {
            write!(f, "; {} pages failed", self.failed)?;
        }
        Ok(())
    }
}

pub struct Gathered<E, T = Url> {
    pub urls: Vec<T>,
    pub summary: Summary,
    pub failure: Option<E>,
}

pub trait Item: From<Url> {
    fn url(&self) -> &Url;
}

impl Item for Url {
    fn url(&self) -> &Url {
        self
    }
}

pub fn gather<E, T: Item>(
    urls: Vec<Url>,
    mut expand: impl FnMut(Kind, &Url) -> Result<Vec<T>, E>,
) -> Gathered<E, T> {
    let mut seen = BTreeSet::new();
    let mut out = Gathered {
        urls: Vec::new(),
        summary: Summary::default(),
        failure: None,
    };
    for url in urls {
        let source = key(&url);
        if !seen.insert(source.clone()) {
            out.summary.duplicates += 1;
            continue;
        }
        let found = kind(&url);
        if !matches!(
            found,
            Kind::BunkrAlbum
                | Kind::GoFileShare
                | Kind::PixeldrainList
                | Kind::PixeldrainAltAlbum
                | Kind::PixeldrainDir
                | Kind::FilesterFolder
                | Kind::CyberfileCollection
                | Kind::XfsFolder
                | Kind::GoogleDriveFolder
                | Kind::MediafireFolder
                | Kind::K2sFolder
                | Kind::TurbobitFolder
                | Kind::DecrypterContainer
        ) {
            out.summary.count(found);
            out.urls.push(T::from(url));
            continue;
        }
        match expand(found, &url) {
            Ok(items) => {
                out.summary.pages += 1;
                for item in items {
                    let id = key(item.url());
                    if id == source || seen.insert(id) {
                        out.summary.count(kind(item.url()));
                        out.urls.push(item);
                    } else {
                        out.summary.duplicates += 1;
                    }
                }
            }
            Err(error) => {
                out.summary.failed += 1;
                out.failure.get_or_insert(error);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(raw: &str) -> Url {
        Url::parse(raw).unwrap()
    }

    #[test]
    fn mixed_input_is_classified_and_deduplicated() {
        let input = jd_download::grab::extract(
            "https://example.test/a.bin https://bunkr.cr/f/One              <a href=\"https://bunkr.cr/a/Album\">x</a> https://gofile.io/d/Code              https://gofile.io/d/Code/ https://example.test/a.bin https://bunkr.cr/a/Album/",
            None,
        )
        .unwrap();
        let mut calls = Vec::new();
        let result = gather(input, |kind, page| {
            calls.push((kind, page.path().to_owned()));
            Ok::<_, ()>(match kind {
                Kind::BunkrAlbum => {
                    vec![url("https://bunkr.cr/f/One"), url("https://bunkr.cr/f/Two")]
                }
                _ => vec![
                    url("https://gofile.io/d/Code/file/id1/a.zip"),
                    url("https://example.test/a.bin"),
                ],
            })
        });
        assert_eq!(
            calls,
            [
                (Kind::BunkrAlbum, "/a/Album".to_owned()),
                (Kind::GoFileShare, "/d/Code".to_owned())
            ]
        );
        let paths: Vec<_> = result.urls.iter().map(Url::path).collect();
        assert_eq!(
            paths,
            ["/a.bin", "/f/One", "/f/Two", "/d/Code/file/id1/a.zip"]
        );
        assert_eq!(
            result.summary,
            Summary {
                direct: 1,
                bunkr: 2,
                gofile: 1,
                pixeldrain: 0,
                filester: 0,
                cyberfile: 0,
                xfs: 0,
                googledrive: 0,
                mediafire: 0,
                keep2share: 0,
                turbobit: 0,
                rapidgator: 0,
                pages: 2,
                duplicates: 4,
                failed: 0
            }
        );
        assert!(result.failure.is_none());
    }

    #[test]
    fn cyberfile_aliases_names_and_collections_deduplicate() {
        assert_eq!(
            kind(&url("https://www.cyberfile.su/AbCd/a.bin")),
            Kind::CyberfileFile
        );
        assert_eq!(
            kind(&url("https://cyberfile.me/shared/x-1")),
            Kind::CyberfileCollection
        );
        assert_eq!(
            kind(&url(
                "https://cyberfile.me/folder/0123456789abcdef0123456789abcdef"
            )),
            Kind::CyberfileCollection
        );
        assert_eq!(kind(&url("https://cyberfile.me/account")), Kind::Direct);
        assert_eq!(
            kind(&url("https://cyberfile.me.evil.test/AbCd")),
            Kind::Direct
        );
        let result = gather::<(), Url>(
            vec![
                url("https://cyberfile.me/AbCd"),
                url("https://www.cyberfile.su/AbCd/name.bin"),
                url("https://cyberfile.me/abcd"),
                url("https://cyberfile.su/shared/S1"),
            ],
            |_, _| {
                Ok(vec![
                    url("https://cyberfile.me/AbCd"),
                    url("https://cyberfile.me/Zz9"),
                ])
            },
        );
        assert_eq!(result.summary.cyberfile, 3);
        assert_eq!(result.summary.duplicates, 2);
        assert_eq!(result.urls.len(), 3);
    }

    #[test]
    fn pixeldrain_and_filester_deduplicate_across_mirrors_and_frontends() {
        let input = vec![
            url("https://pixeldrain.net/u/File0001"),
            url("https://pixeldrain.eu.cc/#album=List1&item=0"),
            url("https://filester.si/d/Abc1234"),
            url("https://filester.me/f/0123456789abcdef"),
        ];
        let result = gather(input, |kind, _| {
            Ok::<_, ()>(match kind {
                Kind::PixeldrainAltAlbum => vec![
                    url("https://pixeldrain.com/u/File0001"),
                    url("https://pixeldrain.com/u/File0002"),
                ],
                Kind::FilesterFolder => vec![
                    url("https://filester.me/d/Abc1234"),
                    url("https://filester.me/d/Def5678"),
                ],
                _ => Vec::new(),
            })
        });
        assert_eq!(result.summary.pixeldrain, 2);
        assert_eq!(result.summary.filester, 2);
        assert_eq!(result.summary.duplicates, 2);
        assert_eq!(result.urls.len(), 4);
    }

    #[test]
    fn failed_pages_keep_other_links_and_report_first_error() {
        let input = vec![
            url("https://gofile.io/d/Gone"),
            url("https://example.test/b.bin"),
            url("https://bunkr.cr/a/Missing"),
        ];
        let result = gather::<_, Url>(input, |kind, _| Err(kind));
        assert_eq!(result.urls, [url("https://example.test/b.bin")]);
        assert_eq!(result.failure, Some(Kind::GoFileShare));
        assert_eq!(result.summary.failed, 2);
        assert!(result.summary.to_string().ends_with("2 pages failed"));
    }

    #[test]
    fn lookalike_hosts_and_sensitive_urls_stay_direct() {
        for raw in [
            "https://gofile.io.evil.test/d/Code",
            "https://bunkr.cr/a/Album?token=x",
            "https://gofile.io/d/Code#frag",
            "http://bunkr.cr/a/Album",
            "https://pixeldrain.com.evil.test/u/Abc12345",
            "https://filester.me.evil.test/d/Abc1234",
        ] {
            assert_eq!(kind(&url(raw)), Kind::Direct, "{raw}");
        }
        let mut called = false;
        let result = gather(vec![url("https://bunkr.cr/a/Album?token=x")], |_, _| {
            called = true;
            Ok::<_, ()>(Vec::<Url>::new())
        });
        assert!(!called);
        assert_eq!(result.summary.direct, 1);
    }

    #[test]
    fn decrypter_containers_classify_deduplicate_and_expand() {
        assert_eq!(
            kind(&url("https://tinyurl.com/Synth01")),
            Kind::DecrypterContainer
        );
        assert_eq!(
            kind(&url("https://rapidgator.net/folder/12345/demo.html")),
            Kind::DecrypterContainer
        );
        assert_eq!(kind(&url("https://1fichier.com/?abc123")), Kind::HostFile);
        let input = vec![
            url("https://tinyurl.com/Synth01"),
            url("https://preview.tinyurl.com/Synth01"),
        ];
        let mut calls = Vec::new();
        let result = gather(input, |k, page| {
            calls.push((k, page.as_str().to_owned()));
            Ok::<_, ()>(vec![url("https://1fichier.com/?abc123")])
        });
        assert_eq!(
            calls,
            [(
                Kind::DecrypterContainer,
                "https://tinyurl.com/Synth01".to_owned()
            )]
        );
        assert_eq!(result.urls, [url("https://1fichier.com/?abc123")]);
        assert_eq!(result.summary.pages, 1);
        assert_eq!(result.summary.duplicates, 1);
        assert_eq!(result.summary.xfs, 1);
    }
}
