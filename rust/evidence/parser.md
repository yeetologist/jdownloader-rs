# Form field parsing — custom Java replay

`rust-anything bridge` refuses InputField.parse because it returns a Java object. The native `jd_form::FieldParser` projects `InputField.parse` and `Form.parseInputFields` to ordered `(key, value, disabled)` fields. It is not a complete Java API replacement. It uses `regex` to mirror Java's lexical rules, not a DOM repair pass, and `form_urlencoded` for UTF-8 output. Reuse one parser for multiple calls.

`bash rust/tools/verify.sh` regenerates both saved corpora from unmodified Java, compares bytes and checks Rust against those snapshots and 256 new fragments. The first run of the full chain matched 296 fixed + 174 mixed + 256 fresh inputs (seed 2628010569), each through both paths. The mixed set exposed apostrophes swallowing subsequent double-quoted attributes and nonbreaking spaces being treated as ASCII whitespace. The fix pairs double quotes first, then single quotes in the gaps. Values are restored by position, not sentinel text.

Java's whole-form path masks quoted strings, removes comments and lowercase script blocks, and processes selects last. It takes the first option value in the fixture even if a later option is selected. Literal entities are encoded, not decoded. Standalone parsing treats single quotes and unchecked checkboxes differently. These behaviors were preserved rather than corrected. Tests do not establish parity for all malformed markup, raw property maps, type metadata, diagnostic stderr, or complete form submission.

## Narrow timing sample

Linux x86-64, JDK 21 and native release Rust, 2,000 iterations per round. Discard first round and take median of five. Three controls repeated, checksum 32000 per round. Java 78002 ns vs Rust 3160 ns per fragment. Rust reuses compiled expressions and constructs fewer fields of metadata than Java. Not an equivalent full-parser benchmark or application speedup.

```sh
classes=$(mktemp -d)
cp='svn_browser/libs/*:svn_utils/libs/*:svn_utils/dev_libs/*'
javac -proc:none -encoding UTF-8 -classpath "$cp" -sourcepath svn_browser/src:svn_utils/src -d "$classes" rust/tools/ParserWorkload.java
java -Duser.home="$classes" -cp "$classes:$cp" ParserWorkload
rm -r "$classes"
cargo run --manifest-path rust/Cargo.toml -p jd-form --release --example parse
```
