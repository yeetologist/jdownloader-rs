# Folder and album pack B

JDownloader, Copyright (C) 2008, 2009, 2013 JD-Team support@jdownloader.org, GPL-3.0-or-later.
Read before implementation under svn_trunk/src/jd/plugins/decrypter. Routes follow getAnnotationUrls or DecrypterPlugin.urls and hoster getPluginDomains. Listing behavior follows decryptIt.

* MochaMyFolder reads shares then verifies protected folders and groups entries by path. OneTwoThreePanComFolder reads g_initialProps or share/get with ParentFileId. PicdropComAlbum uses album file keys and lastSortKey. RootzSoFolder reads data.files. PremiumizeMeZeveraFolder requires an account before accessCloudItem.
* MyrientEristaMeFolder.parseHTTPDirectory skips parents and decodes paths. SolidFilesComFolder supports direct content and lists subfolders by default (SolidFilesComConfig). SimFileShareNetFolder excludes parent and self. QiwiGgFolder prefers embedded files over HTML. WorkuploadComFolder submits passwordprotected_archive. UfileIoFolder reads loaded wrappers.
* U115ComFolder reads UAPI after the pass form. UlozToFolder.crawlFolder lists files then children in batches of 50. UploadgComFolder reads bootstrapData and pages by share hash and XSRF cookie.
* SaikoanimesNetFolder uses container-down, SwiftuploadsComFolder distributes total size, UpfilesIoFolder uses UpfilesIo.isValidFileID, UploaderJpFolder handles age_confirmation, UpstoReFolder reads left cells and WrzutaNetFolder deduplicates IDs. PrnHstComFldr distinguishes movies and galleries, ThisvidComAlbums rewrites playlist links and thumbnail resolutions, XpnFldr selects dl links.

## Offline evidence

Custom checks only. The original Java classes supplied 27 patterns for 22 decrypters. Case-insensitive full matches on the HTTP inputs in tests::routes agreed for 24 positive and 13 negative cases. QiwiGg.java could not compile because Plugin.getCorrectOrApplyFileNameExtension is absent. Both Qiwi cases use source inspection only. PrnHstComFldr omits the slash after the host in its generated pattern. The Rust route accepts /123/ and /embed/123 as handled by the parser and PornHostCom.

The original decryptIt methods ran against synthetic loopback responses. SimFileShare /folder/1/, Rootz /folder/X and Ufile /f/X each produced one.bin, 4000 bytes, package Pack (tests::java_loopback_rows). Myrient /files/A%20B/C/ returned a b.zip, 2048 bytes, and a child directory under A B/C (tests::directories). Workupload /archive/X returned one & two, 4000 bytes, package Pack on the unlocked table (tests::forms). The Java form POST was not replayed.

With full site markup Java returned one_file and a child for SolidFiles, file A for Wrzuta and A and B at 2000 bytes each for Akirabox. The Rust tests also accept a missing title element, a bare table row and relative links respectively. Java missed the size in the final Wrzuta cell. Rust reads it. No live traffic, application replay or rust-anything port gate.

## Boundaries

* The public crawl interface has no account context. Premiumize and Zevera stop at AccountRequired. Uloz accepts JD_ULOZ_AUTH_TOKEN for X-Auth-Token without embedding Java's credential. Tracking URLs resolve the first redirect only. Age-gated Uloz flows are unverified.
* The shared transport uses HTTPS including legacy 115 and Xup and retains bounded responses. Options supply one password attempt. Output sanitizes package names and subdirectories, has no hoster property bag, and uses jd-file fragments to distinguish Uploadg children. Direct file entries retain HTTP URLs. Dispatch and downstream download handling are outside this pack.
* Pagination uses the requested caps per listing. Rust sends Picdrop's lastSortKey and increments 123pan's Page where Java repeats the first request or stops after page one. These extensions have no live verification. Tests cover duplicate keys, item and page caps, cancellation and partial errors.
