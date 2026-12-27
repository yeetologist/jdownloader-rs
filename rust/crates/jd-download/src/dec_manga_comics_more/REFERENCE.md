# Manga and comics crawler references

JDownloader, Copyright (C) 2009 JD-Team support@jdownloader.org. GNU GPL v3 or later, without warranty. See the original notices in svn_trunk/src/jd/plugins/decrypter.

Read each class's DecrypterPlugin annotation or getAnnotationUrls and decryptIt before implementation. Shared references include hoster/Mangafox.isOffline, hoster/HanimeTv.getPluginDomains and svn_utils StringUtils.getPadLength (decimal digit count).

- GenshinManga reads sExt by channel. MangaTx and MangareaderTo split series and chapter routes, the latter requesting vertical high quality AJAX pages. Mangakakalot rewrites the dead domain, pages chapter offsets by raw response size, decodes url_img, and sets the new reader's origin referer.
- Mangafox rewrites mirrors to fanfox and enumerates page documents. MangahomeComCrawler skips image zero without options. MangatownComCrawler enumerates numbered HTML pages. WieMangaCom reuses the initial page for the first option. MangahostCom converts WebP preview paths. UnionmangasCom prefers lazy links.
- ComicWalkerCom follows viewer links or requests episode frames. NewComicInfo prefers buttons to masks and tag navigation. ReadAllComics prefers numbered JPEGs. ReadComicsOnlineRu uses the all block and chapter dropdown. ZipComic uses the issue slug for names. ReadMng requests all-pages and falls back to ts_reader.
- HentaiAnimestigmaCom and HentaiAnimestigmaComCrawler traverse list, bookmark and iframe. HentaiDude and HentaiDudeComCrawler follow styled Next links for titled episodes. HanimeTvCrawler prefers signed direct downloads over player sources. PornComixInfoPornIlikecomixCom handles three image layouts and book links.

## Offline checks and limits

A temporary Java harness compiled the 22 original classes, loaded their annotations or URL builders, and replayed four unmodified decryptIt methods through a loopback Browser. The corresponding Rust tests call run with a scripted hostweb::Api.

| Input | Java and Rust result |
| --- | --- |
| Genshin /en/manga/detail/5, channel 42 | Book, cover.png |
| MangaTx /manga/my-book/chapter-2.5/, one JPEG | my book - Chapter 2.5, my book_2.5_1.jpg |
| ZipComic /book-issue-1, one responsive image | book issue 1, book issue 1_1.jpg |
| ReadAllComics /book/, logo plus 01.jpg, no title | readallcomics.com, readallcomics.com_1.jpg |

The synthetic java_envelope case uses HanimeTvCrawler.encryptToken on a demo slug and verifies hanime::token. The Rust handshake test uses a scripted CSRF response, empty direct downloads and two stream qualities. No account login, live traffic, registry integration, playback or complete Java replay was tested.

routes.rs uses HTTPS, validates the whole path, tolerates optional trailing slashes on several readers and excludes hoster page documents on Fanfox and Mangahome. The duplicate Animestigma and Dude registrations share galleries.rs. Hostweb limits network access to approved hosts and HTTPS. Animestigma uses GET for same-site players and returns external frames without probing them. It does not reproduce Java's HEAD retries. HentaiDude follows Next until a cycle or limit. ILikeComix limits chapter discovery to same-site links. Pagination limits apply to listing or reader pages, with separate metadata requests. Entry URLs replace Java plugin wrappers, retain page referers and use sanitized package names as subdirectories. Numbered reader URLs still require downstream hosters.
