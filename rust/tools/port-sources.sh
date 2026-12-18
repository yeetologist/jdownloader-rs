#!/usr/bin/env bash
set -euo pipefail
if (( $# == 0 )); then set -- rust/ports/*/rust-anything.json; fi
for manifest in "$@"; do
    jq -er 'select(.messages and (.root | startswith("../../../svn_"))) | (.root | ltrimstr("../../../")) + "/" + .unit' "$manifest"
done
