#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
mode="${1:-verify}"
family="${2:-xfs}"
if [ "$family" != "xfs" ]; then
    echo "unsupported family: $family" >&2
    exit 2
fi
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
export TMPDIR="$scratch"
cp=$(find svn_trunk/ressourcen/libs svn_trunk/ressourcen/libs_ext svn_browser/libs svn_utils/libs svn_utils/dev_libs svn_utils/ant/syntheticaBatik.jar -name '*.jar' ! -name '*sources*' | sort | sed "s|^|$PWD/|" | tr '\n' ':')
src=svn_trunk/src/jd/plugins
mkdir -p "$scratch/classes" "$scratch/shim-classes" "$scratch/home"
javac -proc:none -nowarn -encoding UTF-8 -J-Xmx6g -d "$scratch/classes" -cp "$cp" \
    -sourcepath svn_trunk/src:svn_browser/src:svn_utils/src:svn_MyJDownloaderClient/src \
    "$src"/hoster/{UploadrarCom,KatfileCom,LulustreamCom}.java \
    "$src"/decrypter/GenericXFileShareProFolder.java \
    rust/tools/jd-host/jdhost/*.java > "$scratch/javac.log" 2>&1 \
    || { cat "$scratch/javac.log"; exit 1; }
javac -proc:none -nowarn -encoding UTF-8 -J-Xmx6g -d "$scratch/shim-classes" \
    -cp "$scratch/classes:$cp" \
    rust/tools/jd-host/shim/jd/plugins/BrowserAdapter.java rust/tools/jd-host/shim/jd/plugins/hoster/*.java rust/tools/jd-host/shim/jd/plugins/decrypter/*.java rust/tools/jd-host/shim/jd/controlling/downloadcontroller/*.java > "$scratch/shim-javac.log" 2>&1 \
    || { cat "$scratch/shim-javac.log"; exit 1; }
fixtures="$PWD/rust/fixtures/xfs"
recorded="$PWD/rust/fixtures/xfs/cases"
out="$scratch/cases"
(cd "$scratch/home" && timeout 45 java -Djava.awt.headless=true -Duser.home="$scratch/home" \
    -Djava.io.tmpdir="$scratch" \
    -cp "$scratch/shim-classes:$scratch/classes:$cp" \
    jdhost.Main "$family" "$fixtures" "$out") > "$scratch/run.log" 2>&1 \
    || { cat "$scratch/run.log"; exit 1; }
case "$mode" in
    record)
        rm -rf "$recorded"
        mkdir -p "$recorded"
        cp "$out"/*.json "$recorded/"
        echo "recorded $(ls "$recorded"/*.json | wc -l) cases to rust/fixtures/xfs/cases"
        ;;
    verify)
        if [ ! -d "$recorded" ]; then
            echo "missing committed cases directory: $recorded" >&2
            exit 1
        fi
        diff -ru "$recorded" "$out"
        echo "verified $(ls "$recorded"/*.json | wc -l) cases against unmodified Java"
        ;;
    *)
        echo "usage: $0 [record|verify] xfs" >&2
        exit 2
        ;;
esac
