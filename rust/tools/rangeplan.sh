#!/usr/bin/env bash
set -euo pipefail
bin=${1:?jd-cli binary}
size=${2:-67108864}
delay=${3:-0.02}
shift $(( $# < 3 ? $# : 3 ))
expected=$(python3 -c "import hashlib; print(hashlib.sha256(bytes((97+i%26) for i in range($size))).hexdigest())")
digest=()
[ "${DIGEST:-0}" = 1 ] && digest=(--sha256 "$expected")
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
coproc server { python3 "$(dirname "$0")/javafirst/rangeplan_server.py" "$size" "$delay"; }
read -r port <&"${server[0]}"
"$bin" --state "$dir/state" add "http://127.0.0.1:$port/f.bin" --output "$dir/f.bin" "${digest[@]}" >/dev/null
start=$(date +%s.%N)
"$bin" --state "$dir/state" start "$@" >/dev/null 2>&1
end=$(date +%s.%N)
exec {server[1]}>&-
read -r line <&"${server[0]}"
actual=$(sha256sum "$dir/f.bin" | cut -d' ' -f1)
[ "$expected" = "$actual" ] && verdict=match || verdict=MISMATCH
echo "elapsed=$(python3 -c "print(round($end - $start, 3))") $line $verdict"
