# Offline request checks, multipart files, cookies and redirects

Ten concurrent Freehand sessions, Claude Opus 5.5 medium, each in a separate worktree. `FORM_SEED=16122027 bash rust/tools/verify.sh` on JDK 21 regenerated the fixed recordings byte-for-byte and added 256 cases per Java suite. These are custom checks, not HTTP gates. Original Java sources unchanged.

| Session | Work | Fixed | Fresh |
| --- | --- | ---: | ---: |
| 5f0162 | Browser.getURL fallback, optional current request | 918 | 256 |
| 1cf205 | HTTP(S) destination syntax with `url` | Rust policy | — |
| 4f94b0 | Browser.mergeHeaders precedence and order | 267 | 256 |
| 2720bd | Header and length validation with `http` | Rust policy | — |
| 75c6e1 | Multipart delimiter shape, `getrandom` | 84 | 256 |
| 3ebeda | Boundary token validation and collision rejection | Rust policy | — |
| 2a4256 | FILE bytes via isolated Java temporary files | 407 | 256 |
| 2a756c | Single synthetic Set-Cookie header | 303 | 256 |
| fffcf7 | Cookie URL scope and path | 759 | 256 |
| d4fb66 | Absolute Location and method transitions | 1,323 | 256 |
| Coordinator | Relative POST redirects | 60 | 256 |
| Coordinator | Mixed multipart messages | 9 | 256 |
| Total | Nine recording suites | 4,130 | 2,304 |

Of 6,434 rows, 6,094 compare deterministic outcomes. The other 340 include 232 structural delimiter comparisons, not equality of random or clock values, and 108 malformed Java constructor cases checked for fixture consistency only. Rust's generator takes no URL. Java cookie diagnostics go to stderr so they do not contaminate the JSON records. No live traffic or personal data. Previous suites passed. EditDistance gate passed (740 recorded); separate fuzz matched 555 cases, seed 34214311. Built-in Java held-out checks are skipped. Workspace: 91 tests, formatting and strict Clippy passed.

## API boundaries

- `ParsedForm::plan` remains a compatibility snapshot. `multipart` accepts a full delimiter and ordered explicit attachments matched by key and filename to enabled fields. `checked_plan` generates the delimiter for multipart, rejects collisions, validates the resulting HTTP(S) URL and checks outgoing header syntax and body length. No implicit file reads. In-memory bodies only, default file MIME. No automatic retry on collision. The checks are not a network authorization policy: no DNS, IP restrictions, proxy rules, origin permissions or transport.
- Header inheritance is separate from form generation. Validate again after any edits. `redirect::from_location` models Location for GET, HEAD and POST, not refresh headers, cloned request state, loop limits or authorization. Browser fallback does not track source locations.
- Cookie parsing and `Cookie::matches` model an ASCII subset with domain, path, host-only, Secure and SameSite extraction. Not a cookie jar: no expiry, public suffix enforcement, international hostname parity, SameSite sending policy or persistence. Never use this subset to authorize sending cookies.

## Regression timing

Reran the [previous POST benchmark](requests.md#timing) during verification, median of the last five of six rounds: Java 108,803 ns and release Rust 9,556 ns per plan, checksum 98,000 every round. This measures the existing compatibility path, not the new checked path or network transfers. The Java harness includes reflection and an adapter; Rust reuses the parser. No HTTP JNI bridge exists. See [EditDistance](edit-distance.md) for bridge-inclusive results.
