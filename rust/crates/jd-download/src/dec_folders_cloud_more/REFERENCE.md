# Folder and cloud references

JDownloader, Copyright (C) 2009, 2012, 2013, 2014 JD-Team support@jdownloader.org. GPL-3.0-or-later, distributed without warranty. Sources under svn_trunk/src/jd/plugins/decrypter, annotations and decryptIt unless indicated. Domain arrays also come from the corresponding hoster getPluginDomains.

* AdriveComDecrypter follows the public iframe and path rows. BaseShareComCrawler resolves mixtape embeds and updateSong. BigfileCc uses urlfile rows. ChoMikujPlFolder reads file details, FilesList, folder links and login forms. DataHuFolder follows next_page_link. DepositfilesComFolder requests German text listings.
* AmazonCloudDecrypter and hoster AmazonCloud.getListFromNode use share nodeInfo and 200-child offsets. BlockfilestoreComFolder reads result.detail and items. Cloud1und1De walks ui:fs children with guest PIN. CloudUpCom reads URI-encoded preload items and video embeds.
* CopyCaseComFolder reads breadcrumbs and paged file-folders. CtDiskComFolder uses getdir.php then aaData. DatoidCzFolder selects USE_API. DownloadRuFolder reads contents. FreeDiscPlFolder joins directory tree and resource data.
* IPFS probes the gateway, narrowing indexes by filename. PanBaiduCom and PanBaiduComCrawler use share verification, embedded lists, user feeds and 100-item share/list pages.
* AlldebridComFolder and TorboxAppCrawler require AccountController credentials before magnet/status or mylist. Options supplies no account.
* NzbindexCom converts collections or one search page, skipping incomplete releases. MicrosoftComCrawler reads DLCDetails with the MicrosoftComDecrypter confirmation fallback. MicrosoftComShorturlCrawler returns the first redirect.

## Offline evidence and limits

A temporary Java Pattern harness using the annotation expressions and expanded host lists accepted one representative input per class (24/24). The legacy PanBaiduCom expression rejects yun.baidu.com/s/abc, which PanBaiduComCrawler accepts. The corresponding Rust tests use the union. A separate Java extraction check produced A-one from "[A] one yEnc", a-title from artist A and song Title, and captured the Tools DLCDetails object with one.zip of size 10. Compare tests.rs indexes, embedded_media and microsoft_variants.

The other tests replay synthetic requests through execute, hostweb::Session and Fixture. They exercise html.rs, listings.rs, shares.rs, chomik.rs and baidu.rs. These custom checks cover neither full JVM execution nor live downloads. No matching generated port gate was found.

Rust uses scoped HTTPS requests and bounded listings. Account-only routes return AccountRequired. Java host-plugin properties, account persistence, interactive retries and offline dummy links have no equivalent in crawl::Entry. Amazon uses temporary file links and the legacy share API. Baidu emits dlink when supplied and otherwise records the share with a file ID fragment, which needs hoster support to download. Folder entries carry the current path, but Options cannot supply an inherited parent path. Data.hu's disabled password handler remains disabled. FreeDisc recognizes common filename suffixes. Chomikuj covers accessible HTML and FilesList pages without Java's saved sessions or virtual-path recovery. Provider and collection registration are outside this pack.
