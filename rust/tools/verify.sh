#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
export TMPDIR="$scratch"
export JD_REFERENCE_CLASSES="$scratch/classes"
bash rust/tools/form-reference.sh > "$scratch/recorded.jsonl"
cmp rust/fixtures/forms.jsonl "$scratch/recorded.jsonl"
seed=${FORM_SEED:-$RANDOM$RANDOM}
echo "Form scenario seed: $seed"
bash rust/tools/form-reference.sh "$seed" > "$scratch/fresh.jsonl"
cargo test --locked --manifest-path rust/Cargo.toml -p jd-form --test replay
JD_FRESH_FORMS="$scratch/fresh.jsonl" cargo test --locked --manifest-path rust/Cargo.toml -p jd-form --test replay
bash rust/tools/form-reference.sh parser > "$scratch/parser.jsonl"
web_cases="$scratch/parser-mixed.jsonl"
bash rust/tools/form-reference.sh parser mixed > "$web_cases"
cmp rust/fixtures/parser.jsonl "$scratch/parser.jsonl"
cmp rust/fixtures/parser-mixed.jsonl "$web_cases"
bash rust/tools/form-reference.sh parser "$seed" > "$scratch/fresh-parser.jsonl"
JD_PARSER_CASES="$scratch/fresh-parser.jsonl" cargo test --locked --manifest-path rust/Cargo.toml -p jd-form --test parser
bash rust/tools/form-reference.sh document errors > "$scratch/document-errors.jsonl"
cmp rust/fixtures/document-errors.jsonl "$scratch/document-errors.jsonl"
for kind in metadata submit selection payload image upload parts extract header method entities action document \
    context getquery postvars routing headers postmode boundary variable binary postedit plan \
    mixed relative redirect fallback inherit scope filebytes delimiter setcookie \
    responseheaders status mediatype length disposition expiry jar response exchange \
    chunked fixedbody bodymode gzip deflate brotlidecode streaming browserflow; do
    args=()
    if [[ $kind == selection ]]; then args=(65001); fi
    bash rust/tools/form-reference.sh "$kind" "${args[@]}" > "$scratch/$kind.jsonl"
    if [[ $kind == submit ]]; then
        bash rust/tools/form-reference.sh submit 20261216 >> "$scratch/$kind.jsonl"
    fi
    cmp "rust/fixtures/$kind.jsonl" "$scratch/$kind.jsonl"
    bash rust/tools/form-reference.sh "$kind" "$seed" > "$scratch/fresh-$kind.jsonl"
    test "$(wc -l < "$scratch/fresh-$kind.jsonl")" -eq 256
    env "JD_${kind^^}_CASES=$scratch/fresh-$kind.jsonl" \
        cargo test --locked --manifest-path rust/Cargo.toml -p jd-form --test "$kind"
done
bash rust/tools/rangeflow.sh
python3 -B rust/tools/test_progress.py
python3 -B rust/tools/progress.py --check
bash rust/tools/verify-ports.sh
