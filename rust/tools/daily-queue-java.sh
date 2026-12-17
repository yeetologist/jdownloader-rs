#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
export TMPDIR="$scratch"
cp=$(find svn_trunk/ressourcen/libs svn_trunk/ressourcen/libs_ext svn_browser/libs svn_utils/libs svn_utils/dev_libs svn_utils/ant/syntheticaBatik.jar -name '*.jar' ! -name '*sources*' | sort | sed "s|^|$PWD/|" | tr '\n' ':')
javac -proc:none -nowarn -encoding UTF-8 -J-Xmx6g -d "$scratch/classes" -cp "$cp" \
    -sourcepath svn_trunk/src:svn_browser/src:svn_utils/src:svn_MyJDownloaderClient/src \
    svn_trunk/src/org/jdownloader/controlling/Priority.java \
    svn_trunk/src/org/jdownloader/settings/GeneralSettings.java \
    svn_trunk/src/jd/controlling/downloadcontroller/DownloadSession.java \
    svn_trunk/src/jd/controlling/downloadcontroller/DownloadWatchDog.java \
    rust/tools/daily_queue_java/DailyQueueCases.java > "$scratch/javac.log" 2>&1 \
    || { cat "$scratch/javac.log"; exit 1; }
mkdir -p "$scratch/home"
(cd "$scratch/home" && timeout 120 java -Djava.awt.headless=true -Duser.home="$scratch/home" \
    -Djava.io.tmpdir="$scratch" -cp "$scratch/classes:$cp" DailyQueueCases) > "$scratch/run.log" 2>&1
grep '^RESULT ' "$scratch/run.log" | sed 's/^RESULT //' > "$scratch/actual.txt"
cat "$scratch/actual.txt"
if [ "${DAILY_QUEUE_RECORD:-0}" = 1 ]; then
    cp "$scratch/actual.txt" rust/fixtures/daily-queue-java.txt
fi
diff -u rust/fixtures/daily-queue-java.txt "$scratch/actual.txt"
