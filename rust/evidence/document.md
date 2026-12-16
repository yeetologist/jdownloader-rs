# Document forms — custom Java comparison

`DocumentParser::forms` removes comments and extracts forms, applies ordered attributes, decodes actions and parses fields. `ParsedForm::resolved_action` takes an optional HTTP(S) base. It distinguishes absent actions from bad bases and invalid locations. No network I/O, Browser base selection, request construction or submission. This is not a rust-anything Form gate.

Run `FORM_SEED=1910751274 bash rust/tools/verify.sh` with Java 21. The script compiles reference runners once in fresh temporary storage, regenerates and compares fixed fixtures, then tests both corpora. All 4,362 comparisons passed:

| Runner | Fixed | Fresh | Observations |
| --- | ---: | ---: | --- |
| extract | 31 | 256 | Exact source, order, comments and unterminated forms |
| header | 309 | 256 | Exact property map, decoded action, method and encoding |
| method | 570 | 256 | Defaults, duplicate keys, substring and line break behavior |
| entities | 1096 | 256 | Named and numeric references, trimming, terminal input, error classes |
| action | 559 | 256 | Relative and absolute URLs, query, fragment, HTTPS, missing inputs and exception classes |
| document | 256 | 256 | Zero to three forms per page, raw HTML, actions, settings, id, field keys, values and disabled flags |
| document errors | 5 | 0 | Invalid numeric actions fail before later duplicates |

Extra seeds 812734, 200034, 301010 and 947213 passed for headers, entities and actions, plus seed 42 for actions. Java exception classes, not messages, are compared. `entities::decode_utf16` preserves isolated surrogates exactly; the String API reports `UnpairedSurrogate` rather than silently replacing them. See [data attribution](../DEPENDENCIES.md).

The resolver models the HTTP(S) subset of `Form.getAction` and the relevant URLHelper behavior rather than WHATWG URL normalization: Java can retain a terminal `..`, host case or spaces in an unchanged base. This is not a general URL validator. IPv6 literals, non-HTTP schemes, unusual JDK URL modes and non-ASCII attribute case folding are not covered. Review AppWork terms before distribution. The edit distance gate passed separately (740 recorded, 565 additional fuzz cases, seed 94417660); Java held-out checking is skipped by the gate.

## Synthetic timing

Run `bash rust/tools/form-reference.sh document bench` and `cargo run --release --manifest-path rust/Cargo.toml -p jd-form --example document`. Two forms per page, relative and query actions, three fields; checksum 282000 per 2,000 pages on both sides. Excluding the first of six rounds, Java ns/page: 96114, 64339, 60914, 58664, 58769 (median 60914); native Rust: 13536, 17586, 17932, 15143, 14110 (median 15143). Rust reuses compiled expressions. This measures synthetic parsing and resolution, not full metadata parity, JNI or downloads.
