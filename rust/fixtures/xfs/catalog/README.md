# Offline XFS catalog checks

Run `python3 rust/tools/jd-host/xfs_catalog.py --check` from the repository root. Without the flag the script regenerates `rust/crates/jd-download/src/xfs/catalog.rs`. The Java reference is `svn_trunk/src/jd/plugins/hoster/` plus the Voe and Filemoon crawlers, `decrypter/GenericXFileShareProFolder.java`, and `svn_trunk/src/org/jdownloader/plugins/components/XFileSharingProBasic.java`. The catalog covers 316 direct subclasses and NovaFileCom via XFileSharingProBasicSpecialFilejoker. TakefileLink registers 56 virtual hosts. The four existing Rust constants remain in `xfs/sites.rs`.

A custom offline Java reflection check compared the ordered arrays returned by `getPluginDomains` with the source extraction before conflict resolution. All 359 groups from the 301 compilable classes matched. The following 16 sources failed to compile against this snapshot, including obsolete overrides of `checkErrors` and `scanInfo`. Their entries were checked from source only.

CloudvideoTv, FilelionsTo, FilericeCom, GounlimitedTo, HighstreamTv, RacatyNet, StreamhideCom, StreamhubTo, StreamsbNet, UploadbankCom, UploadhubIo, UplodNet, UseruploadNet, WolfstreamTv, WyslijNet, YouWatchOrg.

The generator prints the 22 competing claims with the selected owner first. Primary names win over aliases, followed by class filename order. HexloadCom, SendCm and VtubeNetwork supply the policies for the three shared primary names. VtubeTo declares one anonymous chunk and disables HTML size checks, while the selected VtubeNetwork policy allows the direct chunk cap and HTML size checks. Dead aliases from both registrations are retained. The single label `mexashare` is excluded. The folder-only names `powvideo.net` and `free-uploading.com` have no matching hoster. Dead names absent from the registered domains (`pooop.online`, `uqload.c`) do not add routes.

A second custom probe called the unmodified Java plugins with an anonymous account and synthetic URLs from `xfs/tests.rs::catalog_matches_anonymous_java_policies`. For the following inputs the scheme was HTTP, the host had a www prefix and the ID was `abc123def456`. The table omits www from both columns. Java returned HTTPS and the original path from `getContentURL`. Each `getLinkID` used the primary domain and this ID.

| Input host and path prefix | Content host | Primary | Resume | Chunks | Simultaneous |
| --- | --- | --- | --- | ---: | ---: |
| api.ddl.to/ | api.ddownload.com | ddownload.com | yes | 1 | 1 |
| usersfiles.com/ | send.now | send.now | yes | 1 | 10 |
| uploadydl.com/ | uploady.io | uploady.io | no | 1 | 1 |
| datanodes.to/ | datanodes.to | datanodes.to | yes | 0 | -1 |
| videzz.net/e/ | videzz.net | vidoza.net | yes | 1 | 5 |
| filemoon.eu/e/ | filemoon.sx | filemoon.sx | yes | 0 | -1 |
| voe-unblock.com/embed- | voe-unblock.com | voe.sx | yes | 0 | -1 |
| hexupload.net/ | hexupload.net | hexload.com | yes | 1 | -1 |
| dropapk.to/ | drop.download | drop.download | yes | -4 | -1 |

Rust maps nonpositive chunk counts to DIRECT_MAX_CHUNKS and nonpositive simultaneous limits to None. The fixtures here exercise `File::open` and `File::fetch` on Ddownload, Uploady and Vidoza, including cross-site redirect rejection. These are synthetic Rust flows. The existing Java tape suite covers its original hosts only. Site-specific forms, player scripts, CDN permissions and live availability across the expanded catalog remain unverified. Provider dispatch outside XFS is separate.
