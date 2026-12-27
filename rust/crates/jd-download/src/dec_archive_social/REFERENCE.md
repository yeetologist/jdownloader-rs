# Public archive and social collections

Java references under svn_trunk/src/jd/plugins/decrypter, JD-Team copyright 2009 and 2011, GPL-3.0-or-later. Source review before implementation, using getAnnotationUrls and decryptIt plus the methods below.

* ArchiveOrgCrawler reads metadata.files, keeps item and folder paths, and pages search by cursor. ArchiveOrgWaybackMachine and WebArchiveOrg check if_ playback and embedded captures.
* RedditComCrawler maps galleries and comments to comments/ID/.json and uses after for listings. RedditComCrawlerRedditMedia prioritizes iframe, seek preview and HLS. KemonoPartyCrawler uses API v1 posts in batches of 50 and post.file followed by attachments.
* SourceForgeNet and SourceForgeNetCrawler read net.sf.files and distinguish folders from download_url. ModDbComDecrypter delegates mirror checks to hoster/ModDbCom.getSinglemirrorpage. NexusmodsComCrawler.generatePluginPatternMatcher uses file and game IDs from the files tab.
* ArtstationComCrawler reads projects and users JSON. ArtStationComProjects translates portfolio paths to artwork. DeviantArtComCrawler.crawlPagination uses gallection contents and nextOffset. DeviantartShortlinks follows fav.me.
* FlickrComCrawler uses the public site key and REST photosets and galleries. FivehundretPxComCrawler.parsePhoto emits photo pages with user, name and ID.

## Verification and limits

A custom offline OpenJDK 21 harness evaluated the literal annotation regexes and extracted Java annotation builders with Plugin.buildHostsPatternPart. All 17 plugin/input pairs from tests.rs routing_and_mirrors matched in Java and Rust site_host. The two Wayback classes shared one wildcard capture, both SourceForge classes shared mirror_choices, and ArchiveOrgCrawler covered details and view_archive.php. The separate v.redd.it case was exercised in Rust.

The synthetic hostweb fixtures call run through the same Session and parsers as crawl. They cover metadata paths, cursor and item limits, playback, posts, redirects, attachments, code and mod links, art and photo albums, cancellation and partial errors. max_pages counts requests including metadata setup. The 23 domain strings include the Java subdomain.archive.org label and Reddit image and video hosts. i.redd.it images are leaves.

These checks do not replay Java network responses or the full application. No live access, provider registration or account integration. Reddit's current Java implementation requires login for JSON access. Anonymous requests can fail. BookReader, archive playlists, collection search, specialized Wayback video recovery, configurable naming and revisions, restricted media and additional deviation images remain outside the verified paths. ModDB and SourceForge hand off to their existing host plugins. NexusMods uses the anonymous files tab. Flickr needs a public site key or photo links in the response.
