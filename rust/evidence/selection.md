# Parsed field metadata and preferred submit — custom Java replay

`FieldParser::parse_detailed_field` and `parse_detailed_fields` expose the original projected `InputField` plus a type and properties. The original methods now discard the additional metadata. Use the detailed methods for submit selection. See [the combined test](../crates/jd-form/tests/selection.rs) for the ordered view expected by `jd_form::submit`. The boolean is the parsed submit flag, not the enabled flag.

The reference job runs `bash rust/tools/verify.sh`. The script recompiles the original Java classes, compares each saved corpus byte for byte, then also tests fresh cases. Pass `FORM_SEED=1720123088` to repeat the checkpoint. No JNI or native rust-anything gate for this package.

| Corpus | Fixed | Fresh | Checks |
| --- | ---: | ---: | --- |
| metadata | 294 | 256 | Standalone and grouped parsing; key, value, enabled state, type, submit flag, 12 attribute lookups, internal value/checked/disabled properties, indexed select options |
| submit | 269 | 256 | Typed controls, initial choice, pairs of field setters, disable/restore, exact and substring requests, missing choices |
| selection | 256 | 256 | Raw HTML to index of default submit, comparing identity rather than equality for duplicate fields |

Java stores select option properties starting with the second value, retroactively including the first. An absent checked property does not establish checked state. A file control can be disabled without a disabled property. Metadata replay does not cover arbitrary property names or mutation sequences.

The field setter preserves the existing choice for an invalid candidate. The value setter starts cleared: a disabled match ends the search without selecting it. On a missing match clear the caller's stored choice and propagate `MissingSubmit`. Replay distinguishes failure from success but not the exception text. Only keep indices for a stable control order; clear or remap after insertion or removal. Java equality with detached fields, arbitrary Unicode case mapping and form payload construction are not verified.

## Timing sample

Four controls, parsing through default selection, Linux x86-64, JDK 21 and native release Rust. Median of five rounds after one warmup; 2,000 iterations per round with checksum 6000. Java 46,594 ns, Rust 3,266 ns per fragment. Java builds a Form and scans for the selected object's identity. Rust reuses compiled expressions and creates an ordered view. This is neither network submission nor an application speedup.

```sh
bash rust/tools/form-reference.sh selection bench
cargo run --manifest-path rust/Cargo.toml -p jd-form --release --example select
```
