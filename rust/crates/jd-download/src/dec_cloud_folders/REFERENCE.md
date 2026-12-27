# Public shares

Behavioral sources in svn_trunk/src/jd/plugins/decrypter, primarily decryptIt and buildAnnotationUrls. JDownloader, Copyright (C) 2009, 2012, 2013 JD-Team support@jdownloader.org, GPL v3 or later, without warranty.

* MegaNzFolder and MegaConz list f nodes via cs, decrypt k and a, follow p and emit MegaNz.buildFileFolderLink. RewriteMegaConz preserves a selected node. MegaEncDecrypter uses CBC with separate enc2 key.
* DropBoxComCrawler reads entries and next_request_voucher. OneDriveLiveComCrawler resolves cid and resid then follows children and @odata.nextLink. BoxCom and BoxComCrawler use Box.postStreamData and pageCount.
* DiskYandexNetFolder requests public_key, path and offset in groups of 200. CloudMailRuDecrypter reads body.list by weblink. PCloudComFolderShorturl expands pc.cd and PCloudComFolder.addFolder walks metadata.contents with linkpassword.
* IcedriveNetFolder.crawlFolder uses collection and internal folderId. TeraboxUrlShortener follows Location and TeraboxComFolder uses share/list, verify and 20 rows per page. StackstorageCom uses CSRF and 50 nodes per page. AllsyncCom handles password forms and leaves WebDAV unimplemented.

## Offline evidence and limits

Custom Java harnesses ran the original PCloudComFolderShorturl and RewriteMegaConz decryptIt methods with stub plugin plumbing. The input pc.cd/Abc produced u.pcloud.com/publink/show?code=Abc. File abcdefgh with a 43-character all-A key produced the legacy #! link. Folder abcdefgh with a 22-character all-A key and child selected produced #F!abcdefgh!AAAAAAAAAAAAAAAAAAAAAA!child. Rust canonicalizes the latter to the equivalent modern folder fragment. See tests.rs domains_and_keys and java_cipher_vectors. Java JCE generated the CBC short links and zero-key node vectors for mega.rs and aes.rs. AES is private to the decoder because the allowed manifest has no directly accessible AES primitive. The implementation has no independent security audit.

Other tests replay synthetic pages through run with hostweb::Session. A separate local HTTP check exercised public crawl for pCloud code demo and Allsync path /dir. Both returned one 8-byte entry. dav.rs adds a depth-one public.php/webdav PROPFIND beyond the Java stub using the existing reqwest dependency, Basic share authentication, no redirects and a 4 MiB response bound.

No full Java replay, provider dispatch, account login, live provider validation or downstream transfer verification. listings.rs uses public Yandex resources and stable share URLs for Yandex and pCloud in place of Java hoster-only properties. pages.rs handles public Dropbox preload and voucher responses, without the authenticated API. TeraBox account tokens and the alternate shorturlinfo endpoint are outside this replay. Stackstorage login pages return PasswordRequired. Public share protocols and HTML variants may change.
