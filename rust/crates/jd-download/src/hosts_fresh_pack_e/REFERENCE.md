# Anonymous host workflows

Reference sources in `svn_trunk/src/jd/plugins/hoster/`, JD-Team, GPL-3.0-or-later. The synthetic cases in tests.rs exercise the native module directly. No live traffic or JVM replay. Registry, queue, credentials and crawler changes are outside this module.

| Java requestFileInformation and handleFree | Rust path and expected behavior |
|---|---|
| PlayhydraxCom | video::read checks title, offline messages and the outer Base64 envelope. Download returns Unsupported. No AES-CTR dependency is available to this module for the encrypted metadata and 2 MiB segment protocol. |
| XtremestreamCo | video uses player, /p/ and official JSON exchange. HLS fallback returns Unsupported. |
| BysejikuarCom and decrypter/FilemoonSxCrawler | video selects the largest download option and authorizes after countdown. XFS already owns every alias, so standalone parsing uses its domain table and excludes these from ALL_DOMAINS. |
| CumcamsCc | video checks DMCA and token API. HLS returns Unsupported. |
| PorncideOnline | video appends /0 to src_d. |
| AvxHmeW | Empty URL annotation, zero free slots, login only. Reject file routes. |
| FastPicRu | pages follows Continue to image or direct image. |
| FShareVn | forms initializes Vietnamese session and submits /download/get. |
| FilesMonsterCom and decrypter/FilesMonsterDecrypter | forms handles free tickets and single volumes. Multiple volumes need crawler selection. |
| DatoidCz | api checks file details then requests website and popup links. |
| AnonymfileCom | api checks v1/v3 metadata, resolves website URL. |
| ChipDe | chip handles video, EU interstitial and German web delivery. External targets unsupported. |
| VimmNet | pages uses mediaId and default format without crawler properties. |
| ImagepondNet | pages rewrites /videos/ and extracts /i/ download. |
| GooglePhotos | pages handles photo dimensions and video originals or stream fallback. |
| FilecatNet | api uses /file, /app session and /dwnldreq. |

HTTPS and per-site host validation apply to every network hop. Captchas and account restrictions surface to callers. Long waits return a retry delay. No persistent direct-link cache. Metadata can omit connection-derived sizes and filenames pending transfer.


## Offline comparisons

The tests use synthetic replies derived from the Java branches. In video_players, BysejikuarCom receives a 12-byte 720p and a 3-byte 360p option. The authorization POST must select 720p. In api_metadata_and_free, FilecatNet must send the session cookie from /app and DatoidCz must encode the normalized HTTP URL as an HTTPS API parameter. In timed_forms, FShareVn must post a literal plus as %2B, and FilesMonsterCom reads the single-volume ticket. In images_and_vault, GooglePhotos requests the 42 by 24 original, and VimmNet requests mediaId 23. In chip_endpoints, ChipDe selects deliver=web and decodes the HTML-encoded secure link. The shared media checks verify binary reads, HTML rejection and rejection of cross-site redirects. The provider contract tests exercise the existing registry only.
