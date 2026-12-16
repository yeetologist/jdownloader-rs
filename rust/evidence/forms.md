# Ordered form fields — custom Java comparison

`rust-anything bridge svn_browser/src/jd/parser/html Form.java` rejects the static exports (`Object` and `InputField`); `getBestVariable` is an instance method. Rather than stub either class, `tools/form-reference.sh` compiles the original Form, InputField, EditDistance and transitive dependencies with JDK 21, annotation processing off, and the bundled libraries. It uses the generated JSON writer, not the JNI implementation. `fixtures/forms.jsonl` was recorded before porting. This is not a rust-anything gate for Form.

Each input row contains indexed field insertions, a nearest-key query, a non-null literal lookup name, an update value and the two original snapshots before and after `put`. Each snapshot checks ordered keys/values/disabled flags, nearest key, first literal match by identity, presence, raw property string and variables map. Compare maps by content. Java name matching here is ASCII case-insensitive, treats null keys as empty and quotes regex characters. New values retain whitespace; updated values trim only code points through U+0020. Disabled fields participate in lookup but not serialization. Field names and values include Unicode, nulls, embedded NULs and delimiters. HTML parsing, arbitrary field types, null lookup names and malformed UTF-16 are outside this comparison.

`bash rust/tools/verify.sh` compares the original Java output byte-for-byte with all 256 saved scenarios (512 snapshots), then replays those and 256 further Java scenarios from a fresh seed. Set `FORM_SEED` to reproduce the second sample. Never hand-edit the saved expectations.

## Nearest-key timing

Linux x86-64, JDK 21 vs Cargo release, six ASCII fields, six rotating queries. Each benchmark prints a checksum and ns per full lookup over 100,000 iterations; discard the first round, take the median of five. Local checksum 766668 on every run. Java 1013 ns, initial Rust 1452 ns, optimized Rust 285 ns. The optimized path compares ASCII bytes directly (equivalent to UTF-16 units here), and stops at the first zero distance since ties retain the first field. Non-ASCII still uses UTF-16. This is a synthetic, native loop, not a JNI, HTML parsing or application speedup.

```sh
classes=$(mktemp -d)
cp='svn_browser/libs/*:svn_utils/libs/*:svn_utils/dev_libs/*'
javac -proc:none -encoding UTF-8 -classpath "$cp" -sourcepath svn_browser/src:svn_utils/src -d "$classes" rust/tools/FormWorkload.java
java -Duser.home="$classes" -cp "$classes:$cp" FormWorkload
rm -r "$classes"
cargo run --manifest-path rust/Cargo.toml -p jd-form --release --example nearest
```
