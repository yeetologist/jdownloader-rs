#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
export TMPDIR="$scratch"
runner=FormCases
if [[ ${1:-} == parser ]]; then
    runner=ParserCases
    shift
fi
cp='svn_browser/libs/*:svn_utils/libs/*:svn_utils/dev_libs/*'
javac -proc:none -encoding UTF-8 -d "$scratch/classes" -classpath "$cp" \
    -sourcepath svn_browser/src:svn_utils/src "rust/tools/$runner.java" \
    rust/ports/edit-distance/java/rustanything/RustAnythingJson.java
java -Djava.awt.headless=true -Duser.home="$scratch" -Djava.io.tmpdir="$scratch" \
    -cp "$scratch/classes:$cp" "$runner" "$@"
