#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
export TMPDIR="$scratch"
cp=$(find svn_trunk/ressourcen/libs svn_trunk/ressourcen/libs_ext svn_browser/libs svn_utils/libs svn_utils/dev_libs svn_utils/ant/syntheticaBatik.jar -name '*.jar' ! -name '*sources*' | sort | sed "s|^|$PWD/|" | tr '\n' ':')
javac -proc:none -nowarn -encoding UTF-8 -J-Xmx6g -d "$scratch/classes" -cp "$cp" \
    -sourcepath svn_trunk/src:svn_browser/src:svn_utils/src:svn_MyJDownloaderClient/src \
    rust/tools/daily_collection_java/DailyCollectionCases.java > "$scratch/javac.log" 2>&1 \
    || { cat "$scratch/javac.log"; exit 1; }
mkdir -p "$scratch/home"
(cd "$scratch/home" && timeout 120 java -Djava.awt.headless=true -Duser.home="$scratch/home" \
    -Djava.io.tmpdir="$scratch" -cp "$scratch/classes:$cp" DailyCollectionCases) > "$scratch/run.log" 2>&1 \
    || { cat "$scratch/run.log"; exit 1; }
grep '^CASE ' "$scratch/run.log" | sed 's/^CASE //' > "$scratch/actual.jsonl"
if [ "${DAILY_COLLECTION_RECORD:-0}" = 1 ]; then
    cp "$scratch/actual.jsonl" rust/fixtures/daily-collection.jsonl
fi
diff -u rust/fixtures/daily-collection.jsonl "$scratch/actual.jsonl"
