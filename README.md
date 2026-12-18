JDownloader mirror
==================

Description
-----------
A daily auto-updated mirror of the JDownloader [SVN server](https://jdownloader.org/knowledge/wiki/development/get-started)


Credits & Licence
-----------------
The very same as https://jdownloader.org/  
I am neither affiliated with the (awesome) JDownloader project, nor with the [company making it](https://jdownloader.org/impressum)

## Unofficial Rust migration

This branch keeps the four Java reference trees intact. The [Rust workspace](rust/)
currently provides edit-distance and partial HTML form-field parsing and lookup libraries, **not a runnable downloader**.
See the [port map](rust/PORT_MAP.md) and [developer handoff](rust/HANDOFF.md).
Run `cargo test --locked --manifest-path rust/Cargo.toml` for the native tests or
`bash rust/tools/verify.sh` for the isolated Java comparison with rust-anything.
