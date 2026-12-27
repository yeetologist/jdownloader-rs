# Wave 7 A standalone hosters

JDownloader, Copyright (C) 2008, 2009, 2010, 2012, 2014, 2017 JD-Team support@jdownloader.org. GNU General Public License version 3 or later, without warranty. The original notices remain in the Java sources.

The reference classes below live under `svn_trunk/src/jd/plugins/hoster/`. Their annotations, domain lists, `getFID` and `getLinkID` feed the behavior in `links.rs`. The Rust entry point `File::inspect` follows `requestFileInformation` and the anonymous paths in `handleFree`. The table records the source behavior and the corresponding synthetic cases in `tests.rs`.

| Java class | Rust path and fixture result |
| --- | --- |
| StaSh | `Visit::stash` reads the Open Graph title and image, yielding Art.jpg. The first Java capture is optional zip/, so ordinary links use the URL and ZIP links share the Java ID sta.sh://zip/. |
| RomsgamesNet | `Visit::roms` visits the slug, submits mediaId and hidden inputs, then uses downloadUrl and Rom.zip. |
| ThisAVCom | `Visit::video` and `packed_source` resolve HD and packed sources to a single MP4 BaseURL. Size follows the last mediaRange endpoint. |
| HdsexOrg | `links::parse` routes localized embeds to /video/42 on either domain. `Visit::video` accepts progressive MP4 and returns Unsupported for HLS-only playback. |
| GamesReveurDe | `Visit::game` exchanges the arithmetic result for a ticket, producing Game_7.rar without resume. |
| DociPl | `DociPlCrawler` supplies the public URL pattern. `Visit::doci` discovers docipl://22 and appends the ID and time to the payment_info URL. |
| MegagamesCom | `Visit::mega` follows /get/demo for Demo.zip. The alternate download form supplies Base64 from and req. |
| AnimeoutCom | `Visit::resolve` follows public.php and the JavaScript URL to show.mkv, with two chunks. |
| IcloudCom | The decrypter supplies folderid separately. Bare synthetic links return NotFound. `File::resolve_icloud` takes that folder ID and resolves photo.jpg via webasseturls. |
| ModTheSimsInfo | `links::parse` preserves the subdomain when replacing the base domain. The fixture yields modthesims://2_3 and mod.zip. |
| VdiskCn | `Visit::vdisk` reads the Chinese file metadata and keyed direct URL for disk.zip. |
| GameMapsCom | `Visit::maps` submits the mirror form, follows the redirect and resolves map.zip with ten chunks. |
| UploadsRu | `Visit::resolve` reads the viewing link for A.jpg. The reference has an inverted downloadable-content test. The Rust path accepts file bytes and rejects HTML as required. |
| SoundSnapCom | `Visit::probe` accepts sound.mp3 from the response and reports account-only HTML. |
| MultCloudCom | `Visit::share` posts the lowercase share ID and builds the encoded downloadShare URL for file.bin. |
| ZopharNet | `Visit::probe` reads game.zip from the direct response on the required www host. |

A custom Java regex check matched all 17 positive URL cases using the source annotations or generated patterns with escaped domain alternatives, including both HdsexOrg domains and the Doci crawler. Loopback HTTP exercises metadata, resolution, bytes, ranges, 404 and 403. These checks do not run the full Java download handlers or the application registry.

The shared HTTP API uses GET probes, including where Java uses HEAD. The transport limits redirects to the site family and explicit media domains. Unknown external mirrors can fail validation. No account login, captcha solving, HTML downloads, adaptive stream assembly, cached link persistence or provider registration is included.
