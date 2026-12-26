#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
export TMPDIR="$scratch"
cp=$(find svn_trunk/ressourcen/libs svn_trunk/ressourcen/libs_ext svn_browser/libs svn_utils/libs svn_utils/dev_libs svn_utils/ant/syntheticaBatik.jar -name '*.jar' ! -name '*sources*' | sort | sed "s|^|$PWD/|" | tr '\n' ':')
src=svn_trunk/src/jd/plugins
javac -proc:none -nowarn -encoding UTF-8 -J-Xmx6g -d "$scratch/classes" -cp "$cp" \
    -sourcepath svn_trunk/src:svn_browser/src:svn_utils/src:svn_MyJDownloaderClient/src \
    "$src"/hoster/{PixeldrainCom,FilesterMe,CyberfileSu,UploadrarCom,KatfileCom,LulustreamCom,KvsDemoCom,StreamcashTo,DoodstreamCom}.java "$src"/decrypter/{PixeldrainComFolder,FilesterMeFolder,GenericYetiShareFolder,GenericXFileShareProFolder}.java \
    rust/tools/javafirst_providers/*.java > "$scratch/javac.log" 2>&1 \
    || { cat "$scratch/javac.log"; exit 1; }
: > "$scratch/actual.txt"
fixtures="$PWD/rust/fixtures/cyberfile"
xfs_fixtures="$PWD/rust/fixtures/xfs"
video_fixtures="$PWD/rust/fixtures/video"
for case in ${JAVAFIRST_CASES:-$(cd rust/tools/javafirst_providers && ls *Cases.java | sed 's/\.java$//')}; do
    mkdir -p "$scratch/home-$case"
    (cd "$scratch/home-$case" && timeout 600 java -Djava.awt.headless=true -Duser.home="$scratch/home-$case" \
        -Djava.io.tmpdir="$scratch" -Dcyberfile.fixtures="$fixtures" -Dxfs.fixtures="$xfs_fixtures" -Dvideo.fixtures="$video_fixtures" -cp "$scratch/classes:$cp" "$case" "$scratch/home-$case") > "$scratch/$case.log" 2>&1 || true
    grep '^RESULT ' "$scratch/$case.log" | sed "s/^RESULT /$case /" >> "$scratch/actual.txt"
done
if [ "${JAVAFIRST_RECORD:-0}" = 1 ]; then
    cp "$scratch/actual.txt" rust/fixtures/javafirst-providers.txt
fi
diff -u <(sort rust/fixtures/javafirst-providers.txt) <(sort "$scratch/actual.txt")
