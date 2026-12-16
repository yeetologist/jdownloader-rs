#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
export TMPDIR="$scratch"
repo=$PWD
git ls-files -z rust/ports rust/crates rust/Cargo.toml rust/Cargo.lock rust/clippy.toml | tar --null -T - -cf - | tar -xf - -C "$scratch"
cd "$scratch"
for manifest in rust/ports/*/rust-anything.json; do
    port=${manifest%/*}
    source=$(bash "$repo/rust/tools/port-sources.sh" "$manifest")
    mkdir -p "$(dirname "$source")"
    cp "$repo/$source" "$source"
    echo "Verifying $port"
    if [[ -f $port/native/Cargo.toml ]]; then
        (cd "$port/native" && cargo fmt -- --check && cargo clippy --locked --all-targets -- -D warnings && cargo test --locked)
    fi
    rust-anything map "$port" --crates rust/ports --check
    rust-anything build "$port"
    rust-anything diff "$port"
    rust-anything fuzz "$port"
    if [[ -f $port/fuzz_inputs.py ]]; then
        rust-anything fuzz "$port" --generator "python3 $port/fuzz_inputs.py" --cases 1024
    fi
    rust-anything gate "$port"
    if [[ -n ${PORT_AUDITS:-} ]]; then
        tail -1 "$(dirname "$source")/rust/audit.jsonl" > "$PORT_AUDITS/${port##*/}-audit.jsonl"
    fi
    rm "$source"
done
