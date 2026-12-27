# Wave 7 B

Behavioral references from svn_trunk/src/jd/plugins/hoster, copyright (C) 2009, 2010, 2012 JD-Team support@jdownloader.org, GNU GPL version 3 or later, without warranty.

Java HostPlugin, buildAnnotationUrls, correctDownloadLink and getLinkID define links.rs. PluginForHost.getLinkID defaults to the URL. requestFileInformation and handleFree define the following offline fixture expectations.

| Java class | Expected anonymous path |
|---|---|
| MicrosoftCom | direct binary, header name and length |
| LololyricsCom | free page then ftdownload MP3 |
| PostimagesOrg | image name, title size and dl=1 |
| SoundClickCom | popup metadata, delivery with stream fallback |
| SfileMobi | intermediate download page and k parameter |
| SevenTwoDjCom | play page cookies and down page, stream fallback or account |
| VideoBoxCom | decrypted scene requires premium |
| RufoxRu | category file or video code page |
| PrimeMusicRu | www page and Media-download redirect |
| AlphatvGr | AJAX player and dated MP4 |
| SnipboardIo | image MIME on i.snipboard.io |
| NFormationNet | NFO download path |
| MixUploadOrg | track info and anonymous player |
| MegafileCc | named download, no resume |
| LocalHostrCom | hostr.co file with warning=on |
| NippyShareCom | per-domain ID and d path |

## Offline comparison

A temporary Java harness ran the original annotation URL expressions and Plugin.buildHostsPatternPart with Java Pattern.CASE_INSENSITIVE against the 17 CASES URLs in tests.rs. All matched, including both Rufox forms. This checks recognition only. The Rust loopback fixtures exercise File::check, resolve, fetch and ranged get for the 15 anonymous plugins, plus VideoBox account rejection. Java network flows and live hosts remain unverified.

The family uses HTTPS for network requests and restricts redirects to related domains. VideoBox retains its HTTP-only synthetic input. The shared transport provides GET probes in place of HEAD for Microsoft, Lololyrics and Snipboard. Metadata omits Java hash hints and direct-link caching. Legacy GBK-only 72DJ titles may decode incorrectly. Lololyrics uses the numeric URL suffix because its annotation lacks the capture requested by getFID. Premium sessions, captcha solving and adaptive media are outside the anonymous interface.
