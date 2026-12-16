#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
export TMPDIR="$scratch"
runner=FormCases
case ${1:-} in
    responseheaders|status|mediatype|length|disposition|expiry|jar|response|exchange|browserflow|streaming|chunked|bodymode|fixedbody|gzip|deflate|brotlidecode) runner=${1^}Cases; shift ;;
    context|getquery|postvars|routing|headers|postmode|boundary|variable|binary|postedit|plan|mixed|relative|redirect|fallback|inherit|scope|filebytes|delimiter|setcookie) runner=${1^}Cases; shift ;;
    parser) runner=ParserCases; shift ;;
    metadata) runner=MetadataCases; shift ;;
    submit) runner=SubmitCases; shift ;;
    selection) runner=SelectionCases; shift ;;
    parts) runner=PartsCases; shift ;;
    extract) runner=ExtractCases; shift ;;
    method) runner=MethodCases; shift ;;
    header) runner=HeaderCases; shift ;;
    action) runner=ActionCases; shift ;;
    entities) runner=EntitiesCases; shift ;;
    document) runner=DocumentCases; shift ;;
    payload) runner=PayloadCases; shift ;;
    image) runner=ImageCases; shift ;;
    upload) runner=UploadCases; shift ;;
esac
cp='svn_browser/libs/*:svn_utils/libs/*:svn_utils/dev_libs/*'
classes=${JD_REFERENCE_CLASSES:-$scratch/classes}
if [[ ! -d $classes ]]; then
    javac -proc:none -encoding UTF-8 -d "$classes" -classpath "$cp" \
        -sourcepath svn_browser/src:svn_utils/src rust/tools/*Cases.java \
        rust/ports/edit-distance/java/rustanything/RustAnythingJson.java
fi
java -Djava.awt.headless=true -Duser.home="$scratch" -Djava.io.tmpdir="$scratch" \
    -cp "$classes:$cp" "$runner" "$@"
