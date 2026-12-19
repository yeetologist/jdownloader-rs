#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
export TMPDIR="$scratch"
cp=$(find svn_trunk/ressourcen/libs svn_trunk/ressourcen/libs_ext svn_browser/libs svn_utils/libs svn_utils/dev_libs svn_utils/ant/syntheticaBatik.jar -name '*.jar' ! -name '*sources*' | sort | sed "s|^|$PWD/|" | tr '\n' ':')
javac -proc:none -nowarn -encoding UTF-8 -J-Xmx6g -d "$scratch/classes" -cp "$cp" \
    -sourcepath svn_trunk/src:svn_browser/src:svn_utils/src:svn_MyJDownloaderClient/src \
    svn_trunk/src/jd/plugins/hoster/RapidGatorNet.java \
    rust/tools/javafirst_rapidgator/RapidgatorCases.java > "$scratch/javac.log" 2>&1 \
    || { cat "$scratch/javac.log"; exit 1; }
mkdir -p "$scratch/home"
(cd "$scratch/home" && timeout 600 java -Djava.awt.headless=true -Duser.home="$scratch/home" \
    -Djava.io.tmpdir="$scratch" -cp "$scratch/classes:$cp" RapidgatorCases) > "$scratch/run.log" 2>&1 || true
grep '^RESULT ' "$scratch/run.log" | sed 's/^RESULT /RapidgatorCases /' > "$scratch/actual.txt"
if [ "${JAVAFIRST_RECORD:-0}" = 1 ]; then
    cp "$scratch/actual.txt" rust/fixtures/javafirst-rapidgator.txt
fi
diff -u <(sort rust/fixtures/javafirst-rapidgator.txt) <(sort "$scratch/actual.txt")
