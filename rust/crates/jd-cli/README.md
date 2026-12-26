# jd-cli

From the `rust/` workspace, build with `cargo build -p jd-cli`. The standalone executable accepts:

```text
jd-cli download URL --output PATH [--sha256 HEX]
```

For example, with a local fixture server on port 8000 serving the three bytes `abc` at `/file`:

```sh
cargo run -p jd-cli -- download http://127.0.0.1:8000/file --output sample.bin \
  --sha256 ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad
```

Use an HTTP(S) URL without embedded credentials. The CLI supplies no cookies or authorization headers and does not load account state. Avoid secrets in command-line arguments. The response must be an identity-encoded HTTP 200 with a known `Content-Length`. The optional SHA-256 is 64 hexadecimal digits, in either case.

Choose a new file in an existing trusted directory. Relative paths start at the working directory. The filename must be UTF-8 and pass the downloader's portable name checks. Bytes are staged in that directory and published without replacement only after length and any requested digest checks pass. Failures return a nonzero exit status. The queue database is temporary for each invocation. This command makes one attempt; it does not resume earlier downloads.

Run `cargo test --offline -p jd-cli` with dependencies cached. The smoke tests launch the executable with temporary directories and synthetic replies from ephemeral loopback listeners.

## Persistent queue

Use a dedicated, trusted, private local directory for state, not an output folder or a shared directory. `--state DIR` precedes the command and defaults to `.jd-state` under the working directory. For example, with your own local fixture server:

```sh
jd-cli --state ./queue add http://127.0.0.1:8000/file --output output.bin
jd-cli --state ./queue list
jd-cli --state ./queue pause 1
jd-cli --state ./queue resume 1
jd-cli --state ./queue start --jobs 3 --per-host 1
```

`add URL [--output PATH] [--sha256 HEX]` queues direct files without contacting the server. Bunkr file pages require resolution first. Omit the output to derive a safe filename from the URL. Use an existing trusted parent outside the state directory. Each absolute destination is unique for the life of the catalog, even after cancellation. The Turso catalog stores URLs and paths in plaintext. Userinfo, queries and fragments are rejected; don't put secrets in paths either.

`start` drains queued jobs, including jobs added while transfers are active, with limits of 1–256 (defaults: three overall, one per hostname). The CLI prints bytes, speed and ETA to stderr. A failed job makes `start` exit nonzero. Same-origin redirects and per-job memory-only cookies are supported. Transient GET failures default to three attempts with up to five seconds of scheduled waits per GET. Set `--retries` (1–100 total attempts), `--retry-window` (1–86400 seconds), `--connect-timeout` and `--stall-timeout` (1–3600 seconds each; defaults 10 and 30). A preflight space check is not a reservation. Once body streaming starts, failures require another run. Identity encoding is required. Queued full responses without a known length stream to staging until EOF and restart from zero on interruption. For close-delimited files, provide a digest to detect a prematurely closed connection.

`pause ID` and `cancel ID` can be issued from a second terminal with the same state directory. While busy they acknowledge a request, not a committed state. Cancellation is cooperative; blocked reads can delay stopping, and completed publication wins. `status`, `events` and `limit` also work during a run. Collection, promotion and queue edits can proceed during a transfer. `resume ID` requeues a paused or failed job. If `start` has exited, run it again. Cancelled jobs are terminal. `history` lists terminal records. `forget ID` releases a completed or cancelled job and its output reservation, removes known partial data, package binding and monitor snapshot, and keeps the published file and history. Stop transfers before using these commands.

`logs [JOB_ID]` reads the latest 512 sanitized job outcomes across the queue, optionally filtered by ID. This is a rolling diagnostic log, not a complete history of individual HTTP requests.

For continuous processing, run `jd-cli --state ./queue daemon` in a dedicated process. One worker per state directory checks for queued work between batches. Use `daemon-status` or `daemon-stop` with the same state directory. Stop waits for the current batch. Before each batch the worker reads limits and extraction preferences from desktop-settings.json if present; otherwise it uses CLI defaults. Invalid queue settings stop the worker. It does not install a service or restart itself at login.

After a crash, the next catalog operation checks interrupted jobs against recorded file length and SHA-256. Unknown or mismatched output fails closed. Missing output is requeued unless stopped. Allow room for both partial data and publication staging. Abrupt termination can leave temporary files.

### Waits and background restarts

The daemon (and `start --defer`) turns retryable failures into timed waits instead of `Failed`: HTTP 503/504/408 wait 15 minutes for that file, 429 waits 5 minutes for the whole host, network errors 15 seconds, and Bunkr, Filester, Pixeldrain and CyberFile use their Java plugin waits. A longer `Retry-After` is always honoured in full. Waiting jobs stay `Queued`, do not use a slot and keep their countdown across restarts. `waits` (or `waits --json`) lists them; `waits clear JOB_ID|--host HOST|--all` or `resume JOB_ID` retries now. `daemon --auto` starts only if the previous background session ended while running; the desktop uses it at launch. Details: [engine evidence](../../evidence/daily-engine.md).

### Existing files and forced downloads

Before a queued download sends any request, an existing regular file at its output is handled by `policy if-exists`: `ask` (default) keeps the file and records a conflict, `skip` fails the job and keeps the file, `rename` picks `name_2.ext`, `name_3.ext`… like JDownloader, and `reuse` completes the job without downloading only if the file matches the job's `--sha256`. `conflicts` (or `conflicts --json`) lists pending conflicts; `conflicts JOB skip|rename|reuse` or `conflicts JOB replace --confirm` decides one and requeues a failed job. Replacement swaps in the complete new file and is refused if the existing file changed after you confirmed. The daemon keeps undecided jobs queued without using a slot; one-shot `start` fails them. `queue force-start JOB…` lets the daemon start those jobs in up to `policy forced N` (default 5, 1–40) slots beyond the normal limit. The desktop Logs tab offers the same choices. Details: [engine evidence](../../evidence/daily-engine.md).

## Collect links and group downloads

```sh
jd-cli grab links.txt
jd-cli grab page.html --base https://example.test/files/
printf '%s\n' 'https://example.test/archive.zip' | jd-cli grab -
jd-cli links
jd-cli add-package "My Downloads" --folder ./downloads --priority 10
jd-cli packages
jd-cli add-link 1 --package "My Downloads"
jd-cli list
jd-cli start --jobs 5 --per-host 2 --connections 4
```

`grab FILE` reads up to 1 MiB of UTF-8 text or HTML locally. It does not run scripts or access the clipboard. Use `-` for standard input. Supply `--base` to resolve relative links. The built-in HTTP(S) plugin plans downloads offline. The Turso inbox retains unique normalized URLs in discovery order. `links` prints them in full. Link IDs are one-based and independent of job IDs. Adding a link does not remove it. Both `add` and `add-link` accept `--package NAME`, `--output` and `--sha256`. Set an output explicitly if no safe filename can be derived.

For mixed input, `jd-cli grab - --expand` or `jd-cli grab FILE --expand` detects Bunkr albums and GoFile shares, contacts the providers to expand them and deduplicates results alongside direct links. Review `links` before promotion. Omit `--expand` to stay offline.

Package folders default to the current directory and are created if necessary. When assigning a package, `--output` must be a single filename. Higher signed priorities run first among eligible jobs; unpackaged jobs default to zero. Job limits still apply. Package bindings and the catalog use separate databases, not a shared transaction.

## Add links with metadata (desktop pipeline)

```sh
printf '%s\n' 'https://gofile.io/d/CODE' 'https://www.youtube.com/watch?v=ID' | jd-cli grab - --expand --json
jd-cli links --json
jd-cli media-items set 1 --quality 720p --audio mp3_192 --subtitles en
jd-cli media-items queue 1-3 --package Clips
jd-cli media-items playlist 2
jd-cli media-items retry all
jd-cli media-items remove all
jd-cli grab saved-listing.json --base https://gofile.io/d/CODE --json
```

`grab --json` prints the usual lines and then one JSON summary per batch: `added`, `refreshed`, `duplicates`, `filtered`, `replaced`, `folders` (`source`, `files`, `failed_subfolders`), `media_added`, `media_failed`, `media_offline_skipped` and `failures` (`source`, `reason`). With `--expand`, a folder whose crawl fails becomes an inbox row with the failure reason instead of disappearing, a failed GoFile subfolder keeps its siblings, and a raw folder row left by an earlier offline `grab` is replaced once its expansion succeeds. Without `--expand` nothing is contacted and media pages are only counted.

Listing metadata is stored in `link_meta.db` (schema 1) next to `links.db`, keyed by the inbox URL: display name, exact size, package and relative folder, provider and provider ID, MIME type, availability (`unknown`, `online`, `offline`, `error`) with reason, MD5/SHA-256 when the provider lists one, the safe source page (no query, fragment or credentials), flagged state, variant, discovery and check times. Signed URLs and tokens are never stored. `links.db` is unchanged, so older binaries keep working and ignore the sidecar; deleting `link_meta.db` only drops the extra columns. GoFile, Pixeldrain, Filester and CyberFile listings fill it directly from the folder listing, without one request per file; online state is recorded only when the listing says so.

Media pages, manifests and playlists on hosts that no native provider handles are inspected with yt-dlp (`media inspect` rules: public HTTP(S) only, no credentials, at most 256 per batch). Native providers always win. A URL with both a video and a playlist adds the single video and marks it so `media-items playlist ID` can add the whole list. Missing tools create an `error` row that says to set up Settings > Media tools; native links in the same batch are unaffected. `media-items queue` hands items to `media add` with the stored quality, audio and subtitles and removes them from the list; failed items are refused. `links --json` prints `{version, links:[{id,url,folder,meta}], media:[{id,url,meta}]}`; plain `links` output is unchanged.

A saved GoFile folder response (`grab FILE --base https://gofile.io/d/CODE`) is parsed offline; nested folders stay as expandable rows.

## Transfer modes

Queued downloads request `bytes=0-0` first. A server that ignores the range and returns a full 200 response is streamed directly. For a valid partial response with a usable validator and total length, transfers normally use conditional 1 MiB ranges. Single-connection GoFile and Bunkr file-page jobs without a supplied SHA-256 request the entire remaining range once and checkpoint each 1 MiB block locally. Restarting rechecks the durable prefix and requests only the remaining bytes. A missing or weak validator can require a fresh full GET. Changed range identities fail closed.

- Default: one connection per job. After an interruption, sequential downloads can reuse a committed prefix. Without an expected digest the CLI hashes local data and checks the server validator. This detects local corruption but does not independently authenticate the file.
- `--connections N` (1–16, jobs × connections ≤ 256): parallel assembly normally requires a supplied SHA-256 and negotiated ranges. GoFile also supports conditional parallel ranges for files of at least 16 MiB with a provider MD5. Without either checksum the transfer stays sequential. Each segment inherits cookies from the probe; later cookie changes are isolated. For supplied SHA-256 jobs, after interruption repeat the parallel start command to reuse matching complete segments, including out-of-order segments. Publication still requires the whole-file digest. `--per-host` counts jobs, not connections.
- The configured connection count is a ceiling. GoFile entries use at most three connections and Bunkr file pages use one, including when a SHA-256 is supplied. Ordinary direct URLs retain the configured limit. These rules follow `GofileIo.getMaxChunks`, `Bunkr.getMaxChunks` and `BrowserAdapter` in the Java mirror.
- GoFile single-stream ranged transfers without a supplied SHA-256 check the provider MD5 when available, including after resume. Parallel GoFile MD5 mode schedules 4 MiB ranges. Slow streams can hand off their remaining bytes in 256 KiB ranges. Restart reuses the verified contiguous prefix only; out-of-order data beyond a gap is fetched again. MD5 checks accidental corruption, not authenticity. Publication also rechecks the locally computed SHA-256.

Parallel transfers can use roughly three times the file size: cached chunks and a full assembly in the state directory plus staged output at the destination. Allow additional free space for metadata and concurrent jobs. Preflight is not an exclusive reservation. On Unix, demands on the same device are combined. See the [loopback tests](../../evidence/e2e.md).

## Live inspection and rate limits

```sh
jd-cli status
jd-cli events
jd-cli limit 5MB
jd-cli limit 512KiB --job 1
jd-cli limit 0 --job 1
jd-cli limit 0
```

Use the same state directory in a second terminal. `status` reads the last published snapshot without locking the queue; it can be stale after a crash until reconciliation. `events` prints the last 128 updates, not a continuous stream. Neither includes URLs. Limits persist and apply to queued response bodies, including parallel segments. Rates are bytes per second (`MB` decimal, `MiB` binary); zero removes that limit. Both global and per-job limits apply. One-shot `download` is independent.

## GoFile public shares

Run `jd-cli grab https://gofile.io/d/CODE`, then `jd-cli links`, `jd-cli add-link ID` and `jd-cli start`. Use the same state directory throughout. `grab -` only collects text locally; it does not expand shares.

The importer visits nested folders (up to depth 8, 64 folders and 10,000 files). This does not recreate the folder tree on disk. For a protected share set `JD_GOFILE_PASSWORD` in the importing and downloading processes, then unset it. Do not mix shares needing different passwords in a single run. Private accounts and premium access are unsupported. Inbox URLs under `/d/CODE/file/ID/NAME` are internal references, not browser links. Checks and transfers resolve them again using an in-process guest session with bounded rate-limit backoff and renewal of stale credentials and CDN links. Guest credentials and temporary download URLs are not stored. Live import, a range probe and queue promotion passed on one public share; full transfer and resume remain unverified.

## Bunkr albums and public file pages

```sh
jd-cli grab https://bunkr.cr/a/ALBUM_ID
jd-cli links
jd-cli add-link 1
jd-cli start
```

Album import collects distinct `/f/` pages without fetching each item. Use the ID from `links`. `add-link` checks the file page and, if needed, one recognized intermediate page for a file link or supported download button. `add https://bunkr.cr/f/FILE_ID` skips the inbox. `grab` on a file page collects a static URL or the stable page for dynamic files. Use `grab saved.html --base PAGE_URL` for offline parsing of either page type. HTML input is limited to 1 MiB.

The resolver prefers explicit download anchors and otherwise accepts an MP4 source or an “Enlarge image” link. It requires a supported file extension and HTTPS on `bunkr.cr` or a subdomain of `bunkr.cr`, `bunkr.ru` or `bunkr.is`. For a matching `dl.bunkr.cr/file/ID` download button, Rust requests file metadata from Bunkr and validates the storage path and CDN origin. The queue stores the public file page and output name, not a temporary URL. Checking availability, starting and resuming obtain fresh signatures. A queued transfer can renew once per request, either before using a stale signature or after HTTP 401, 403 or 410. Maintenance targets and changed file identities are rejected. No pagination or script execution. User-supplied links with queries cannot be queued. Unsupported file pages return an error instead of queuing the page itself.


For an already available, authorized direct Bunkr HTTPS file URL, `jd-cli download-temporary --output PATH` reads one URL from standard input (8 KiB maximum including newline). It permits a query for that single request only. The URL is not entered in the inbox, queue or diagnostics. It requires a full response with known length; no redirects, resume or retries. Do not put private URLs in shell history.

## Inbox and package operations

```sh
jd-cli links host:example.test
jd-cli check 1
jd-cli add-links 1,3-5 --package Documents
jd-cli remove-links text:sample
jd-cli edit-package Documents --name Papers --folder ./papers --priority 20
jd-cli unbind 1
jd-cli remove-package Papers
```

`links`, `add-links` and `remove-links` accept `all`, `host:HOST`, `text:TEXT` or comma-separated positions and inclusive ranges. Positions change after removal. Review selections before bulk changes. Promotion keeps successful jobs even if other links fail and reports failures separately. `check` requests the first byte for metadata without saving the body; the server can ignore the range. It does not queue the link.

Renames preserve job bindings. Priority changes apply to bound jobs; folder changes only apply to future jobs. `unbind` takes a job ID, not an inbox position. Only empty packages can be removed.

## Collection rules, file pass and duplicates

```sh
jd-cli collection import rules.json --dry-run
jd-cli collection import rules.json
jd-cli collection rules
jd-cli collection move tiny 1
jd-cli collection disable tiny
jd-cli collection rollback
jd-cli collection preview https://example.test/a.zip --name a.zip --size 2048
jd-cli check 3
jd-cli collection explain 3
jd-cli collection confirm --dry-run
jd-cli collection state
```

`collection-ruleset.json` (schema 2) holds ordered Packagizer rules, deny filters and accept exceptions. It is evaluated after the desktop editor's `collection-rules.json` and imported Java rules. Conditions are ANDed unless `match_any` is set. Regular expressions use the linear-time `regex` crate with size limits; templates such as `<jd:orgfilename:1>` take bounded captures. Import accepts schema 2, library bundles (schema 1) and desktop editor bundles. It validates every rule, prints a diff and keeps the previous document for a one-step `rollback`. Edits apply to the next command without a restart.

`grab` applies URL rules. `check ID` records the file name, size and availability in `collection.db` and runs the file pass: accept exceptions, deny filters on size, type or name, then Packagizer. A link filtered by the file pass stays at its inbox position, appears in `filtered` and is skipped by `add-links` until `restore-filtered`, which bypasses only that rule. `clear-filtered` removes such links from the inbox. A Packagizer `extraction` action overrides `start --extract` for that job. `collection confirm` queues only links whose matching rule explicitly sets `auto_confirm`, that were checked available, are not filtered and have no strong duplicate.

Duplicate identity uses a trusted SHA-256, then a stable Pixeldrain, Filester or CyberFile file ID, then the URL without its fragment (query and scheme kept). A link whose identity matches a queued or completed job is moved to `filtered` as `Duplicate` and can be restored. Matching file names and sizes are reported only as hints. `collection state` prints a versioned JSON view of the inbox, facts, filtered entries, duplicate matches, queue and history records, and rules for other tools.

## Local monitoring and archive extraction

`jd-cli serve 0` prints an available IPv4 loopback address; specify a port instead of zero for a fixed address. Use a local HTTP/1.1 client with the printed address for `GET /status`, `GET /events` or `GET /subscribe` (server-sent events). This read-only interface has no authentication. Use it only on a trusted machine. Browser-originated requests are rejected. `serve PORT --start` drains one queue snapshot with default limits and exits when done. It does not watch for new jobs or install a system service.

`jd-cli extract ARCHIVE NEW_DIRECTORY` extracts stored or deflated ZIP, TAR, gzip-compressed TAR and 7z archives to a new directory under a trusted parent. Limits include 4,096 entries, 256 MiB per file and 512 MiB total. Extraction is off by default. Use `start --extract` to queue successful `.zip`, `.tar`, `.tar.gz` and `.7z` downloads for extraction into new sibling directories named after each archive without its suffix. The persistent queue (`extraction.db`) runs beside transfers, one archive at a time by default, and waits until every numbered part (e.g. `.7z.001`, `.zip.002`) has finished, even across runs. Use `extraction list [--json]`, `extraction settings [--concurrency N] [--cleanup keep|trash|delete] [--existing fail|skip|rename] [--template TEXT]`, `extraction enqueue ARCHIVE`, `extraction run [--passwords-stdin]` and `extraction retry|cancel|remove ID`. Passwords are read only as JSON lines on stdin (`{"scope":"file|package|session","key":...,"password":...}`) and are never stored. Templates accept `%PACKAGENAME%`, `%ARCHIVENAME%`, `%HOSTER%`, `%SUBFOLDER%` and `$DATE:yyyy-MM-dd$`. Trash or delete happens only when enabled and only after the volumes are unchanged since extraction. RAR files are listed as blocked; see [extraction evidence](../../evidence/extraction-queue.md). Existing destinations are not replaced. Extraction errors make the command fail but leave the archive and completed job intact. Use `extract` with a fresh destination to retry.

Manual `extract` accepts `--existing fail|skip|rename` (default `fail`), repeatable `--password TEXT` for supported encrypted archives and `--delete-archive` for cleanup after successful extraction. These policies apply to extraction, not download collisions. Password arguments may be visible in process listings and shell history. Omit cleanup to keep the source volumes.

## CyberFile

`grab` and `grab - --expand` recognize `cyberfile.me` and `cyberfile.su` (optionally `www.`): files `/<ID>` or `/<ID>/<name>` (IDs are case-sensitive), shared collections `/shared/<ID>`, folder hashes `/folder/<32 hex>` and legacy `/folder/<digits>[/<name>][?sharekey=…]`. `/folder`, `/shared`, `/account`, `/upgrade`, `/faq` and `/register` prefixes are never files. Collect stays offline; `--expand` crawls collections (100 per page, at most 200 pages, depth 16, 256 folders, 20,000 files, cycle-safe), keeps the folder hierarchy and records listing names and sizes as collection facts. Failed subfolders are reported on stderr by name while the rest is collected, and the command exits non-zero (desktop code 71). `check` reads the info page; queueing resolves the file through `file_details`; transfers use one connection, resume only with validated ranges and renew an expired download token through the stable file ID. Final names are the download URL name, as in Java.

Passwords are never stored or accepted as arguments. Put `--cyberfile-passwords-stdin` right after `--state DIR` (or first) and send JSON lines `{"url":"…","password":"…"}` followed by an empty line on stdin, before any normal `grab -` input. A password applies only to the CyberFile file or collection URL it names. When a protected folder is crawled, `grab` prints `cyberfile-protected FILE_URL INDEX` (the 0-based line of the password that unlocked it) so a caller can add file-scoped lines for `add-link` and `start`/`daemon`. Exit codes with `JD_DESKTOP_ERRORS=1`: 60 request, 61 unexpected page, 62 missing, 63 password, 64 empty, 65 rate limit, 66 temporarily unavailable, 67 import bounds, 68 use expansion, 69 private/premium, 70 CAPTCHA, 71 partial collection.

## Pixeldrain and Filester

`grab - --expand` recognizes Pixeldrain (`/u/`, `/l/`, `/d/`, `/api/file/`, `/api/filesystem/`, and `pixeldrain.eu.cc/#album=ID[&item=N]`) and Filester (`/d/`, `/f/`) alongside direct, Bunkr and GoFile links. Use `grab - --expand --selected` to resolve only the selected `#item=N` from a `pixeldrain.eu.cc` album link, while `grab - --expand` enumerates the entire alternative album and deduplicates across frontends by official file ID. `grab -` stays offline. Set `JD_FILESTER_PASSWORD` in the process environment for password-protected Filester folders or files; passwords are not persisted.
