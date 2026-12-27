# Protector references

Read-only sources under svn_trunk/src/jd/plugins/decrypter, decryptIt and annotation builders unless indicated. GPL-3.0-or-later, Copyright (C) JD-Team support@jdownloader.org. Years below follow the source notices.

- 2015 FileCryptCc selects Container mirrors, checks password and security forms, reads DLC, CNL or individual Link redirects. DummyCNL.decrypt uses AES CBC with the supplied key as IV.
- 2011 KeepLinksMe calls org/jdownloader/plugins/components/abstractSafeLinking.decryptIt_oldStyle (frmprotect and textarea). SflnkgNt uses decryptIt (direct redirect or JSON hash, security, links).
- 2009 DaddyScriptsDaddysLinkProtector, LinkguardOrg, LocknexCom and LinkhubIcu use Pass1, password or pass and return paragraph anchors, textarea, CNL_LINKS or blank targets. LinkcrypterXyz challenges before blank targets. ProtectMylinksCom separates folder CAPTCHA, token form and signed redirect.
- 2009 LinkboxToCrawlerShorturls rewrites locally. LinkboxToCrawler and ../hoster/LinkboxTo.getBaseQuery use 50 rows, pageNo, scene and pid, emit f-detail and child folder URLs. F95zoneToCrawler requires an account before masked or thread requests.
- 2009 RapidcryptNet uses push_button blue, HubcloudFoo follows var url then FSL, hubcdn and pxl, LinkTl uses redirects, CAPTCHA forms or /d, GetToLink handles ouo expiry and article links.
- 2013 MirStkCm resolves indexed mirrors and shturl. 2015 SfLnkCnvCm decodes id or follows window.open, DownlInk evaluates nested atob. 2020 StreamCryptNet returns Location.

## Evidence and boundaries

A temporary Java harness compiled the original LinkboxToCrawler.createFolderURL and createFileURL bodies and DummyCNL.decrypt(byte[], byte[]) with a stub logger. For d/Test, child 12 and file 345 it emitted https://www.linkbox.to/a/d/Test?pid=12 and https://www.linkbox.to/f-detail/345. The synthetic AES vector in tests.rs filecrypt_mirrors_and_cnl yielded https://files.test/cnl. Rust containers.rs linkbox_entry and cnl matched those outputs. All other tests are custom offline hostweb fixtures or route checks. No full Java plugin or live replay.

routes.rs recognizes 47 domains. pages.rs and containers.rs use HTTPS, return off-site redirects without fetching them and restrict password submission to the original canonical origin. The anonymous options cannot supply an F95zone session. CAPTCHA challenges stop the crawl. No guessing, stored passwords, or arbitrary script execution. DownlInk accepts literal nested atob and location.replace. CNL accepts static keys using the private cloud folder AES source. DLC-only mirrors emit the container URL for download, without expanding the binary payload. Linkbox emits child URLs for subsequent crawling. External Hubcloud intermediate hosts, dynamic scripts and authenticated flows remain unverified or unsupported. Provider registration and application replay are outside this module.
