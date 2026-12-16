# Ordered form data — custom Java replay

`jd_form::form_data(&fields, preferred)` accepts detailed parsed fields and a stored preference from the [submit setters](selection.md), not a raw candidate index. Keep the order stable after choosing. The result is an ordered sequence of `FormPart::Variable` and `FormPart::File`, not a map or HTTP body. `None` for a variable value is distinct from an empty string.

The reference is `Form.getFormData` with unmodified `InputField` and `jd.http.requests.FormData`. Run `FORM_SEED=2171414429 bash rust/tools/verify.sh` from the root with JDK 21. Each saved fixture is regenerated and compared byte-for-byte before replay with an additional seeded corpus. The ordinary and mixed suites start from HTML and apply a candidate submit choice before comparing output.

| Runner | Recorded | Fresh | Coverage |
| --- | ---: | ---: | --- |
| payload | 256 | 256 | Null values, unnamed and disabled controls, duplicate keys, submit preference and order |
| image | 507 | 256 | Per-control x then y, missing coordinates, duplicate names and collisions even with disabled controls |
| upload | 273 | 256 | Standalone file fields, enable/disable, missing and empty values, synthetic paths, names and basenames |
| parts | 256 | 256 | Combined HTML to ordered type, key, value or filename, and optional file path |

The image runner isolates one control at a time by disabling its peers without removing them. The combined runner also exercises enabled peers. Name collisions use ASCII-insensitive matching. Arbitrary post-parse property changes and general Unicode folding are not verified.

Parsed file controls start disabled. The combined runner explicitly enables only file controls named `f` with a synthetic path. The upload runner uses Java File objects without opening files. Rust models Linux JDK path strings (collapsing repeated slashes without resolving dot segments), not native Windows semantics. A returned path is metadata, not authorization to read it. No actual upload, multipart encoding, filesystem access by the port, or network request is involved. No native rust-anything gate for Form.

## Timing sample

Linux x86-64, JDK 21 and native release Rust, four controls including one image and one explicitly enabled file. Parse HTML, assemble parts, sum key and value or filename lengths. Checksum 40000 for each 2000-iteration round. Median after discarding one warmup round: Java 95019 ns and Rust 6147 ns per fragment over five rounds. Rust reuses compiled patterns. This sample does not measure I/O or downloader performance.

```sh
bash rust/tools/form-reference.sh parts bench
cargo run --manifest-path rust/Cargo.toml -p jd-form --release --example parts
```
