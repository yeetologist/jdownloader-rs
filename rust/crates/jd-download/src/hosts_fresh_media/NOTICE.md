# Java references for anonymous media downloads

Copyright (C) 2009, 2012, 2017, 2026 JD-Team <support@jdownloader.org>.
The Java plugins in `svn_trunk/src/jd/plugins/hoster/` and these Rust adaptations
are distributed under the GNU General Public License, version 3 or later,
without any warranty, including the implied warranties of merchantability
or fitness for a particular purpose. See <https://www.gnu.org/licenses/gpl-3.0.html>.

The table records the source behavior of `requestFileInformation` and
`handleFree` and the corresponding paths in this module. The inputs in
`tests.rs` are synthetic offline cases. They do not establish Java replay
or live service compatibility.

| Java plugin | Anonymous path in Rust |
| --- | --- |
| HqqTv | `links::parse` rewrites Waaw links. `players::resolve` stops at the CAPTCHA before HLS playback. |
| YoukuCom | `extract::resolve` accepts the hoster's direct segment links. No crawler properties are available to refresh expired URLs. Playlist links report unsupported. |
| PornCom | `players::porn` checks the video page and falls back to the embed. Quality selection uses the highest enabled standard resolution and the JSON streams fallback. |
| TrendypornCom | `players::trendy` ranks progressive sources by label and falls back to an MP4 source. |
| WickedsickTv, TrannyOne | `players::resolve` reads the source element or video data attributes. |
| ServePornCom | `players::serve` reads localized pages and signed CDN links. `links::parse` normalizes the Muchoporno path. |
| VideosectionCom | `players::resolve` reads name and content URL metadata. Java uses HLS. Only progressive URLs can be fetched here. |
| HentaiAnimestigmaCom | `players::resolve` accepts tagged direct links on the plugin domain and follows the MP4 source fallback. The Java wildcard for unrelated hosts is excluded. |
| Upload18To | `extract::upload` checks the iframe and player configuration. The playlist is HLS only. |
| ServusCom | `extract::servus` uses the active Red Bull player API, episode naming and playability restrictions. HLS, DASH and live playback are unsupported. |
| VixeoIo | `extract::vixeo` reads the player configuration and reversed hexadecimal MP4 URL. |
| PeestreamCom, StreamclClick | `players::resolve` checks the embed message ID. `extract::resolve` posts the Streamcl slug. Both Java downloads use HLS. |
| ManyvidsCom | The hoster has no URL pattern and requires an account. `extract::manyvids` follows the free video branch of `../decrypter/ManyvidsComCrawler.java`, preferring the transcoded path. Paid content and preview substitution are excluded. |
| FeemooCom | `extract::resolve` posts the file code for metadata. Java requires an account before the obsolete timer code, so Rust returns a private download error without sleeping. |

`check_with` uses a one-byte range request where the shared HTTP interface
has no HEAD method. `File::download` enforces HTTPS and site-specific media
domains at every redirect. Additional third-party CDNs require separate evidence.
