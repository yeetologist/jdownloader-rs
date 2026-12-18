#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
export TMPDIR="$scratch"
cp=$(find svn_trunk/ressourcen/libs svn_trunk/ressourcen/libs_ext svn_browser/libs svn_utils/libs svn_utils/dev_libs svn_utils/ant/syntheticaBatik.jar -name '*.jar' ! -name '*sources*' | sort | sed "s|^|$PWD/|" | tr '\n' ':')
javac -proc:none -nowarn -encoding UTF-8 -J-Xmx4g -d "$scratch/classes" -cp "$cp" \
    -sourcepath svn_trunk/src:svn_browser/src:svn_utils/src:svn_MyJDownloaderClient/src \
    svn_trunk/src/org/jdownloader/controlling/MirrorPackage.java \
    svn_trunk/src/org/jdownloader/controlling/DownloadLinkAggregator.java \
    svn_trunk/src/jd/controlling/downloadcontroller/DownloadWatchDog.java \
    svn_trunk/src/org/jdownloader/plugins/MirrorLoading.java \
    rust/tools/mirrors_java/MirrorCases.java > "$scratch/javac.log" 2>&1 \
    || { cat "$scratch/javac.log"; exit 1; }
mkdir -p "$scratch/home"
(cd "$scratch/home" && timeout 120 java -Djava.awt.headless=true -Duser.home="$scratch/home" \
    -Djava.io.tmpdir="$scratch" -cp "$scratch/classes:$cp" MirrorCases "$scratch/home") > "$scratch/run.log" 2>&1 || { cat "$scratch/run.log"; exit 1; }
grep '^RESULT ' "$scratch/run.log" | sed 's/^RESULT //' > "$scratch/actual.txt"
if [ "${MIRRORS_JAVA_RECORD:-0}" = 1 ]; then
    cp "$scratch/actual.txt" rust/fixtures/mirrors-java.txt
fi
diff -u rust/fixtures/mirrors-java.txt "$scratch/actual.txt"
