# F–G crawler references

Behavioral sources under `svn_trunk/src/jd/plugins/decrypter/`, principally
`@DecrypterPlugin`, `buildAnnotationUrls` and `decryptIt`. Copyright (C)
2008, 2009, 2012, 2026 JD-Team support@jdownloader.org, GPL-3.0-or-later
where stated. The Java sources and their notices remain unchanged.

* File2Me uses check_pass then table rows. FotografDe submits guest access,
  visits the overview and reads Photo.setData. FileKareliaRuDecrypter,
  FivemodFileRu and FilesMonsterDecrypter also use the corresponding
  hoster size, filename and offline rules.
* FileHippoComDecrypter strips supported locale prefixes, sets en-US and
  selects update links. FourPlayersDeCrawler primes two endpoints.
  FreeLoopsCom probes force-audio. GameBananaCom groups ProfilePage files
  by version and leaves alternate sources outside those groups.
* Filmpalast, FkbaeTo, FreemoviesfullCc, Fsiblog2ComCrawler, FunimationCom,
  GamestarDeCrawler and Gaskrank extract players, episode sources, media
  redirects or clips. FuraffinityNetCrawler distributes js-submissionData
  entries and follows numbered paths. FuskatorCom exchanges auth for images.
* FrstrlD follows a moved page before location.href. GayfilesmonsterCom
  reverses the first five ID characters unless sptth is present. GdflixCoCrawler
  exchanges key for gdlink. GeneralMultiuploadDecrypter reads status.php
  JSON or HTML then inspects Location or the main frame without following it.
* FlshGt strips FLASHGET markers. GenericBase64Decrypter.handleBase64Decode
  unwraps up to 20 layers. Ftp.internalDecryptIt uses SIZE and LIST with
  max_depth. GenericAutoContainer.canHandle depends on auto-import settings.

## Rust boundary and checks

`routes.rs` tests 35 declared domains. The update subdomain belongs to
filehippo.com. FlashGet uses its declared flashget.com identity only for its
scheme. `generic.rs` exposes `is_ftp`, `is_auto_container` and `decode_base64`
without synthetic hosts. Credential-bearing inputs are excluded. FTP transfer,
directory listing and authentication require a transport outside hostweb,
so crawl returns Unsupported. Automatic containers use Java's original-URL
fallback. Import settings and container parsers remain outside this pack.

`files.rs`, `media.rs` and `mirrors.rs` emit actual URLs in crawl::Entry.
Entry has no DirectHTTP or premium routing flag, MD5, timestamp, description
or plugin properties. Java's account store, interactive retries and CAPTCHA
solver are unavailable. One supplied password is tried on the original
origin. Session requests require HTTPS and scoped redirects. Funimation
returns HLS manifests for downstream media handling. Furaffinity returns
the submissions Java distributes. Page limits bound pagination and mirror
loops. Item limits apply across packages.

Custom offline comparison using compiled, unmodified Java classes and
synthetic input from `tests.rs` matched all 37 positive URL examples and
the three Base64 results as sets. Loopback Java decryptIt replay also
confirmed FileHippo's /update/check/ab/detailed and A & B package suffix,
GameBanana mod 12's a.zip under Demo_v1.1 plus an ungrouped mirror,
Filmpalast's Film A pair, GameStar dmId xyz, FirstURL's /end and
UploadOnAll ABCD1234's status to frame sequence. Other response fixtures
are Rust-only. No live or registered application replay was performed.
