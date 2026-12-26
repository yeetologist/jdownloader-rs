# Anonymous download reference

The upstream sources in svn_trunk/src/jd/plugins/hoster are Copyright (C) 2008, 2009, 2010, 2013, 2026 JD-Team support@jdownloader.org, GPL version 3 or later, without warranty. See the original headers for each file.

Java requestFileInformation and handleFree paths for the synthetic tests in crates/jd-download/src/hosts_fresh_files/tests.rs

- MyPikpakCom.fetchFileInfo uses share then file_info and prefers web_content_link to origin media. Preview ranges require special handling.
- ChunkzerCom.checkLinksAPI rejects video IDs. requestLink exchanges tickets for a URL and connection count.
- UpstoRe accepts terms then submits forms. MountFileNet.doFree posts the slow download hash. UploadgigCom.doFree always requests a captcha before free_dl.
- File4GoCom submits getdownload. UploaderJp submits age confirmation when present then agree. FileUploadDotnet selects downloadbutton and a download form or lightbox.
- DataHu.checkLinks indexes link_info by the normalized URL before the website step. UpFileVn posts a SHA-256 token. AndroidFileHostCom checks waiting time and selects the first working mirror.
- Fast2shareCom.requestFileInformationWebsite checks public metadata. handleFree always requires an account.
- VidaraTo.handleDownload uses HLS and FFmpeg. FirestreamTo resolves a token blob for completed videos.

## Offline observations

The columns of urls.tsv are the Java class, synthetic input, plugin host and output of getLinkID after correctDownloadLink. An isolated custom Java harness loaded the 14 original classes through PluginClassLoader and compared each input with its HostPlugin pattern or getAnnotationUrls. All 14 matched. The existing jdhost.TapeBrowser routed requestFileInformation to an ephemeral loopback server serving the check prefixes of tests.rs pages(i). The raw check results are in checks.txt, with class, availability, name and getDownloadSize. Java returned 0 for both videos without a declared length. Rust uses None for those unknown lengths.

The Rust module maps these paths to links::parse, inspect, pages::read, pikpak::read and rest::{chunkzer, data, video, mirrors}. The tests exercise the same inputs and metadata plus Rust-only download exchanges. This comparison covers neither Java handleFree execution nor full application routing. No live site was contacted.

Rust always requests HTTPS, including for the legacy UpFile.vn HTTP identity. Vidara's dead domains can identify links but cannot serve media. File::current_url exposes its HLS master to the media layer and File::get rejects playlists. The standalone module does not run FFmpeg. Downloads require a trusted host at each redirect. Third-party mirrors outside the allowlist and optional PikPak previews are excluded. Account, premium and password gates stop resolution. Captchas require a supplied token. Uploadgig accepts bounded integer arithmetic instead of executing arbitrary page JavaScript. Long waits return a retry delay above 120 seconds. The implementation does not persist expiring URLs or IP history.
