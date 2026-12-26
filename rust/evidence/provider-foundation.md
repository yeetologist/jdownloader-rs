# Provider foundation (Wave 0)

Branch `families/foundation-2jAsnFPf` from `b1fe43f5`. One provider registry and contract kit for the existing native providers (GoFile, Bunkr, Pixeldrain, Filester, CyberFile), plus Direct and media routing. No new provider is enabled. No live requests were made.

## Workflows and acceptance checks

| Workflow | Acceptance check |
|---|---|
| Add links / `grab -` (inbox) routes every link once, native before generic | `jd-cli/tests/provider_contract.rs::offline_add_routes_every_case_through_links_json_without_network` |
| Aliases dedupe across repeat add and Folder Watch; distinct files stay | `…::aliases_dedupe_across_repeat_add_and_folder_watch_while_distinct_links_stay` |
| Failed folder keeps a typed row beside good rows; retry is independent | `…::failed_container_keeps_a_typed_row_beside_good_rows_and_retries_independently` |
| Host limits and diagnostics explain routing | `…::provider_limits_and_diagnostics_explain_routing` |
| Registry, IDs, aliases, lookalikes, media, waits, history | `jd-download/tests/provider_contract.rs` (6 tests) |
| Desktop details and folder detection use CLI routes | `desktop/src/inbox/meta.rs::cli_routes_mark_alias_folders_and_typed_restrictions` |

## Java behavior recorded first (read-only `svn_trunk`, GPLv3: file headers or `ressourcen/license.txt`)

- `LinkCrawler.distribute` (L2151–2470): crawler plugins first, then host plugins, then `directhttp://` / generic HTTP (`DirectHTTPPermission.ALWAYS` by default), then deep decrypt. `getSortedLazyHostPlugins` orders by usage, with `FEATURE.GENERIC` last.
- `PluginFinder._assignHost` resolves `rewriteHost` chains to the main domain. An unknown host is cached as unassignable and falls back to the fallback plugin.
- `Plugin.buildHostsPatternPart` plus each plugin's `getPluginDomains()` (for example `PixeldrainCom`: 7 domains, the first is the main one) define the aliases.
- `PluginForHost` defaults: `getMaxSimultanFreeDownloadNum()=1`, `isResumeable=false`, `getLinkID()` = set link ID or pattern matcher. `LinkCollector` dupes by `getLinkID()` (`dupeCheckMap`).
- Per-plugin identity: `Bunkr.getLinkID` = `bunkr://<fid>` whatever the mirror. `GoFileIoCrawler`/`GofileIo` identify a file by share code plus `#file=<id>`.
- Rust intentionally differs: unknown hosts stay offline Direct. There is no generic deep crawl and no remote calls for unknown URLs. Usage-based sorting is not ported, because native domains are disjoint.

## Duplicate provider lists

| Location | Before | Now |
|---|---|---|
| `collection::ProviderKind::detect`, `extract_provider_id` | own chain | `providers::classify` / `Spec::link_id` |
| `insights::Provider::classify` | own chain + host heuristics (missed 6 Pixeldrain and 3 Filester aliases) | registry, then `providers::passive_provider` |
| `waits::Provider` enum + `jd-cli engine::provider` | duplicate enum + chain | alias of `ProviderKind`; native *file* routes only (unchanged semantics) |
| `collection::identity::provider_id` | Pixeldrain/Filester/CyberFile only | every native file route |
| `profiles::HARD_MAX_CHUNKS_*` | literals | `Spec::max_chunks` (same values) |
| `jd-media::routing` GoFile/Bunkr hosts and `KNOWN_MEDIA_HOSTS` | own lists | `providers::passive_provider`, `providers::MEDIA_SITES`; other natives → new `NativeProvider` |
| `jd-cli unified::key` | literal `bunkr.cr`/`gofile.io` | `providers::host_provider` (aliases) |
| desktop `grid::is_folder_link` | host list (missed aliases) | CLI `route.kind`; the host list is kept only for legacy line listings |
| Kept on purpose | `PASSIVE_MEDIA_HOSTS` (clipboard capture) vs `MEDIA_SITES` (explicit yt-dlp routing): different user-visible policies, contract checks the subset relation. Desktop `cli::page` (unreachable from the UI since Add links, test-only), CyberFile password-prompt hosts, history filter chips, default Packagizer rules (user data). |

## Shared files and APIs

- `crates/jd-download/src/providers.rs`:
  - `Spec` with these fields: `id`, `name`, `java`, `domains`, `max_chunks`, `max_simultaneous`, `features`, `file`, `container`, `link_id`, `passive_host`.
  - `NATIVE` (dispatch order), `classify(&Url) -> Route { provider, kind: File|Container|Media|Direct, backend: Native|Media|Direct, id }`, `Route::explain/max_chunks/spec`.
  - `host_provider` (strict aliases), `passive_provider` (CDN hints, only for already-obtained URLs; never grants native routing).
  - `Restriction` (password, captcha, account, premium, rate_limited, removed, private, unavailable, unsupported).
- `Spec::features` describes what each existing module already implements (per the PORT_MAP rows). Nothing gates on it yet.
- `linkmeta::Meta.restriction` is optional and omitted when empty. Sidecar schema stays 1, and older binaries ignore the field.
- `jd-cli diagnostics::restriction(&Error)` maps typed provider errors and diagnostics categories.
- `links --json` rows add `route {provider, kind, backend, id, explain}`. `troubleshoot --json` items add `routing`. Both are additive.
- Desktop: LinkGrabber details show `Restriction:` and `Route:`. The diagnostics card appends the route to its existing Source line. No new panels and no layout change.

## Adding a provider (adapter agents)

1. Trace the Java plugin (`getPluginDomains`, patterns, `getLinkID`, `getMaxChunks`, `getMaxSimultanFreeDownloadNum`, errors). Record it in your own evidence page.
2. Add a module in `jd-download` with pure `is_file`, `is_container` and `link_id` (`<javahost>://<fid>`, matching Java `getLinkID`), plus `DOMAINS`. Add a `ProviderKind` variant. The compiler then lists every exhaustive match: `label`, `insights::Provider` `From`, and the CLI `Error` mappings.
3. Add one `Spec` to `providers.rs` and put it in `NATIVE`. Domains must be disjoint, and the contract test enforces this.
4. Add one `Case` to `crates/jd-download/tests/support/provider_cases.rs`: valid files/containers with expected IDs, alias pairs, distinct pairs, invalid and lookalike URLs, and the Java chunk cap. Both kits fail until the case exists.
5. Wire crawling and resolution into `jd-cli` (`unified::Kind`, `queued.rs` expand and collect, `transfer.rs`), map errors in `diagnostics::restriction` and `engine::provider_wait`, and add loopback CLI tests. Do not enable a provider without these paths.

## Regression commands

From `rust/`:

```sh
cargo test -p jd-download --test provider_contract
cargo test -p jd-cli --test provider_contract
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
(cd desktop && cargo clippy --all-targets -- -D warnings && cargo test && JD_DESKTOP_TEST_CLI=<built jd-cli> cargo test -- --ignored)
```

From the repository root: `bash rust/tools/javafirst.sh`, `bash rust/tools/javafirst-providers.sh`, `bash rust/tools/verify.sh`, `python3 rust/tools/daily-e2e.py <jd-cli>`.

## Defects fixed (reproduced on base `b1fe43f5` with synthetic inputs and loopback only)

| Defect | Base | Now |
|---|---|---|
| Bunkr mirror/trailing-slash aliases and renamed GoFile entries re-added as new rows (Java dupes by `getLinkID`) | 5 rows for 2 files | 2 rows |
| Failed top-level folder silently dropped by `unified::gather` (its placeholder shared the input key) | 0 rows, exit 1 | error row with `restriction: removed`, siblings kept, exit 1 |
| Desktop folder detection missed `pixeldrain.net` and other aliases | not a folder | folder via CLI route |
| GoFile entry ID used the file name (`gofile:<name>`), so same-named files in different shares collided once metadata was applied | collision | `gofile:<code>/<fileid>` |

## Compatibility and limits

- Serialized enums are unchanged: `ProviderKind` snake_case, and `insights::Provider` kebab-case via `From`. Profile caps are unchanged (3/1/1/4/1, Direct 20, Pixeldrain 5 simultaneous).
- The GoFile collection dedupe key changes for entries after metadata is applied. Rows stored with the old key are not matched once. No data is lost.
- Clipboard extraction still keys on host+path. Alias dedupe happens in the identity tiers on add, as in the app. Container (folder) aliases with different URLs are not identity-deduped across separate adds.
- A native-domain URL with a manifest-like path no longer goes to yt-dlp (`NativeProvider` before media).
- Not covered: live checks, Swing replay, browser-extension ingestion (it uses the same CLI `grab` path but was not run here), Bunkr album/file ID namespace overlap (improbable, preserved), no Java replay of the registry itself (patterns are the existing Java-replayed modules).
