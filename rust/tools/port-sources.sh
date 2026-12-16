#!/usr/bin/env bash
set -euo pipefail
for manifest in rust/ports/*/rust-anything.json; do
    jq -er 'select(.messages and (.root | startswith("../../../svn_"))) | (.root | ltrimstr("../../../")) + "/" + .unit' "$manifest"
done
