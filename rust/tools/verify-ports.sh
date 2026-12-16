#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
export TMPDIR="$scratch"
bash rust/tools/port-sources.sh > "$scratch/sources"
git ls-files -z rust/ports rust/crates rust/Cargo.toml rust/Cargo.lock rust/clippy.toml | tar --null -T - -cf - | tar -xf - -C "$scratch"
while IFS= read -r source; do
    mkdir -p "$scratch/$(dirname "$source")"
    cp "$source" "$scratch/$source"
done < "$scratch/sources"
cd "$scratch"
for manifest in rust/ports/*/rust-anything.json; do
    port=${manifest%/*}
    echo "Verifying $port"
    if [[ -f $port/native/Cargo.toml ]]; then
        (cd "$port/native" && cargo fmt -- --check && cargo clippy --locked --all-targets -- -D warnings && cargo test --locked)
    fi
    rust-anything map "$port" --crates rust/ports --check
    rust-anything build "$port"
    rust-anything diff "$port"
    rust-anything fuzz "$port"
    rust-anything gate "$port"
done
