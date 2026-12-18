# Browser redirect flow — offline differential

`BrowserflowCases` recorded 18 fixed two-hop flows before Rust replay. Regeneration matched byte for byte. Seed `16122044` added 256 flows (548 total hop snapshots). Reproduce from the repository root with `bash rust/tools/form-reference.sh browserflow 16122044` redirected to a temporary file, then set `JD_BROWSERFLOW_CASES` to its absolute path for `cargo test --offline --locked --manifest-path rust/Cargo.toml -p jd-form --test browserflow`.

Java 21 reads synthetic HTTP bytes through `URLConnectionAdapterDirectImpl` backed by a memory stream. The probe attaches it to the original request and calls `Cookies.parseSetCookies`, `Browser.updateCookies`, `createRedirectFollowingRequest`, `forwardCookies` and `mergeHeaders`. Each hop checks the method, resolved URL, ordered header spelling and values, and nullable cookie string. Cases cover GET/HEAD/POST, 201/301/302/303/307/308, relative and cross-host destinations, port changes, dominant merges, default paths, path boundaries, sibling domains and returns to the original host.

**Observed difference:** Java `Cookies.add` checks the source protocol when replacing a Secure cookie. An HTTPS response can replace it with a cookie lacking Secure. Rust `Jar::add` retains the original. The test asserts that divergence explicitly, then projects the parsed replacement into a copy for the second-hop Java snapshot only. It never changes the live Rust jar or the fixture. This is not full cookie parity.

Custom comparison only. Keys are unique except for same-scope replacement. Header inputs use the common forwarding allowlist. No request transmission, POST body replay, automatic referrer generation, cookie expiry, duplicate-key ranking, downgrade policy, formal gate or app replay.
