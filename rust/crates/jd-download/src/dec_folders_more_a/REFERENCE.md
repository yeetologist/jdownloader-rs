# Folder and album references

JDownloader, Copyright (C) 2008, 2009, 2012, 2013 JD-Team support@jdownloader.org.
GNU GPL version 3 or later, without warranty, including merchantability or fitness for a particular purpose. See https://www.gnu.org/licenses/.

Source baseline in svn_trunk/src/jd/plugins/decrypter, annotation patterns and decryptIt, including domains inherited from sibling hoster classes. Names below omit Folder unless specified.

* CloudSaikoanimesNet checks sharing before following links.next and nested data.attributes. DownloadSaikoanimesNet uses shareable-links, folderChildren and link.entry for single files. FShareVn uses current, items and _links.next. FilerNet retries code 201 with a password and rejects 506.
* EasyuploadIo pairs data-url with columns or delegates a single page. EmloadCom, JumploadsCom and KsharedCom use file anchors and h2 metadata. FileUploadNet filters gallery links through the host plugin. FileconvoyCom reads gf.php rows. FilesFm combines objFilesData with /u/ children.
* FilefactoryCom splits fi: shares locally and reads CSV, legacy rows or Next data. FilesMonsterCom advances offsets by 50. FilesflyCc posts folder tokens. FireloadCom posts nodeId and lists dtfullurl items. FourShareVn separates /d/ and /f/. FourSharedCom unlocks the form before changeDir. GigapetaCom uses dirpass and p pages. MeocloudPt filters child paths and pairs sizes.
* FreeFr resolves each path separately. FromsmashCom resolves account token, target, preview and nine-item cursors. LiveDriveCom lists public shares by Base64 directory ID. KoofrNet resolves links and password-protected bundles. IdriveCom distinguishes resourceType 0 folders from files. HighWayMeFolder2 and HighWayMeFolder3 require account login before listing.
* HulkShareCom splits playlist IDs or pages user tracks. LusciousNetAlbum uses the active ZIP redirect and PictureListInsideAlbum flow, preferring video, original, then xMax or tallest thumbnail.

## Offline comparison

A temporary Java harness compiled the original sources, read DecrypterPlugin.urls or getAnnotationUrls and matched HTTPS inputs case-insensitively. The 51 results in tests.rs ROUTES cover all 28 classes and 36 declared domains and aliases. Tests exercise routes.rs and the same execute path as crawl through hostweb::Api.

Loopback decryptIt comparisons used a fresh Java home and synthetic responses. Relative links were compared by path because the fixture rewrote requests to loopback.

* factory.rs and api.rs produced the two FileFactory fi:a,fi:b targets, FShare ABC file AA (a.bin, 9 bytes) and child BB (Sub), and Filer hash abc (x.bin, 12 bytes). Rust additionally exercises password code 201 before the Filer success response.
* listings.rs matched Gigapeta /dl/0123456789, 4shared x/Root file aa and Root/Sub, Filesfly track a and HulkShare playlist ID 22. html.rs matched Easyupload /abc, Emload /file/abc, Fileconvoy /gf.php?id=a, Files.fm /down.php, FilesMonster /download.php, Kshared /file/aa and Meocloud /a. Java returned 1000 bytes for 1 KB and 2000000 for 2 MB. These measurements determine decimal size parsing.
* FourShareVn rejected the loopback host after redirection. Its extraction and the other unlisted cases have synthetic Rust coverage only. No live, provider registry, CLI, transfer or full application parity claim.

## Integration limits

The anonymous API has no account store. High-Way account lists and cloud access stop at AccountRequired. Login challenges are surfaced without attempting account workarounds. Protected Files.fm, Meocloud and FileFactory pages report PasswordRequired. A supplied password replaces interactive prompts where the Java plugin supports submission.

Rust uses HTTPS, scoped redirects, sanitized paths, bounded pages and partial results. Easyupload, Koofr and LiveDrive file URLs use jd-file fragments to distinguish files from broad container patterns. shares.rs emits FromSmash download targets and IDrive EVS download URLs because Entry has no Java host-plugin properties. Token refresh and authenticated transfer cookies require host integration. IDrive uses a scoped GET for the EVS token because Session lacks HEAD. HulkShare retains the internal decrypted host. The 4shared API returns child URLs with .html suffixes outside its strict annotation. DownloadSaikoanimesNet retains the share prefix and actual child hash at depth instead of the Java literal hash replacement. Fireload advances pageStart within the caller limit.
