# Wave 6 F standalone hosters

JDownloader, Copyright (C) 2009, 2017 JD-Team support@jdownloader.org. GNU General Public License version 3 or later, without warranty. Original notices remain in the Java sources.

The reference classes below are in `svn_trunk/src/jd/plugins/hoster/`. Their annotations, domain lists, getFID and getLinkID feed the URL cases for `links::parse`. The default `jd/plugins/PluginForHost.java` getLinkID uses the original URL when no ID is set. The requestFileInformation and handleFree paths correspond to `Visit::extract`, `File::inspect` and `File::download`.

| Java class | Expected behavior exercised by synthetic inputs in tests.rs |
| --- | --- |
| SexbotCom | Embed 1 follows the matching video page and uses its slug and contentUrl |
| EfuktCom | Numeric title-page ID, GIF anchor, original URL ID for out.php |
| BundestagDe | ids=3 selects the date and subtitle with data-downloadUrl |
| PornhdCom | Embed 4 prefers 1080p over 240p |
| SexyAndFunnyCom | Gallery ID 5 and JPEG, watch ID 55 and MP4, one chunk |
| TrannytubeTv | Localized embed 6 opens the dummy slug and reads the player file |
| NinegagCom | Match X7 in JSON.parse posts, image_src fallback, no resume |
| DnbShareCom | Strip dlform- prefix, submit encoded token, switch play=1 to play=0 |
| FlyflvCom | Player 9 opens /movies/9 and uses fileUrl |
| AnimegalleriesNet | Photoholder image supplies the PNG filename |
| BigholestubeCom | Send ageCookieRemember and use the Open Graph title |
| PornSe | sexfilmer.nu maps to porn.se and derives the title from the slug |
| FondsfinanzDe | Redirect to dated S3 index and replace index.php with video.mp4 |
| HoodAmateursCom | Load the ID-specific Nuevo XML and read the CDATA file |
| MangatownCom | Keep book/c2/15 as the ID and disable resuming |
| Ti1caCom | French title and octet count with /get/ URL |

Offline Rust tests only. No Java runtime replay or live-site validation. The family uses HTTPS and scoped redirects, so HTTP-only media and unlisted external CDNs can fail. The shared transport provides GET and POST. Metadata probes read up to 512 bytes of a streamed GET in place of HEAD. Adaptive-only media returns Unsupported. DnbShare waits longer than a minute return a typed delay. File keeps its resolved URL in memory without a persistent Ti1ca direct-link cache. The common Info type has no 9GAG description field.
