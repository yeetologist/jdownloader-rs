# Gallery collection references

JDownloader, Copyright (C) 2009 JD-Team support@jdownloader.org, GPL-3.0-or-later, without warranty. Sources under svn_trunk/src/jd/plugins/decrypter, entry points buildAnnotationUrls or DecrypterPlugin and decryptIt. Domain aliases come from hoster/{SaintTo,JpgChurch,PixhostTo,PimpandhostCom,GenericImgShot}.java.

* ImgurComGallery uses ImgurComHoster’s default website mode, ajaxalbums or gallery album_images JSON and download IDs. CyberdropMeAlbum uses dynamicEl or image-container. SaintToFolder uses file_dwn, FILES or data-id. JpgChurchCrawler strips the slug and starts with the embedded first images page.
* EromeComCrawler follows profile pages, includes posters by default and sets the final album referrer. WallPapersCraftCom selects requested then original resolution and sets the page referrer. PixabayComCrawler uses contentUrl or the audio download anchor.
* ImagebamCom distinguishes gallery, view, image and thumbnail forms. ImgBoxCom and ImgBoxComGallery share gallery IDs and single image extraction. PixhostToGallery filters hoster links. ImagetwistComGallery normalizes public folders. ImxToGallery, TurboimagehostCom, PimpandhostComAlbum and Up2imgComAlbum follow site-specific page links or counters.
* GenericImgShotCrawler uses zero-based pages unless p is specified. SimpleHtmlBasedGalleryPlugin visits linked galleries and numbers JPGs per package. CommonsWikimediaOrg emits File pages from Pictures_by_User categories. PhotobucketComAlbum uses public GraphQL album, image and subalbum queries with separate cursors.

## Custom offline comparison

Compiled the 20 original Java classes and inspected their 32 annotation patterns. All 56 entries of links.rs ALL_DOMAINS occur in those patterns. A temporary loopback Browser ran the original decryptIt methods. Compared with tests.rs through run, the same entry point used by crawl.

* JpgChurchCrawler and albums.rs church on album/title.ab produced /img/1 (a.jpg, 10 bytes) and /img/2 (b.jpg, 20 bytes), dropping the repeated first ID on page two. Rust also exercises the jpg.church alias.
* PixabayComCrawler and html.rs pixabay on videos/cat-12 and music/cat-5 yielded cdn.test/cat.mp4 and cdn.test/audio.mp3. ImgBox gallery g/ab yielded http://imgbox.com/C. Saint folder a/abcde yielded /d/K, f, 7 bytes. The Java browser rewrite changed the Saint host to loopback, so only the path and metadata were compared.

Other extraction checks are synthetic Rust fixtures. No live tests, full application replay, or provider registration. Every request including metadata counts against max_pages. HTTPS canonicalization uses the primary domain, and regional restrictions return Restricted. The crawl API has no Imgur credentials, custom naming preferences, DirectHTTP chunk properties or Java package comments. Authenticated Imgur API mode, those properties and complete error parity remain outside this comparison.
