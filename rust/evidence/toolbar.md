# Toolbar watch button — offline Java comparison

Source: `svn_trunk/src/org/jdownloader/api/toolbar/specialurls/YouTubeSpecialUrlHandling.java` (only Java file needed). No file-level license or adjacent notice. JDownloader's `svn_trunk/ressourcen/licenses/jdownloader.license` and `svn_trunk/ressourcen/license.txt` contain GPL v3. This is not a license determination for AppWork or other components.

`jd-toolbar` exposes `WATCH_BUTTON_SCRIPT` as inert static text. The JNI adapter accepts a nullable URL because the original ignores even null. No DOM, script execution, URL processing, browser or app integration. Isolated UTF-16 surrogates are not established through the bridge.

## Verification

Linux x86-64, OpenJDK 21, rust-anything 6.1.0. In scratch, with the original at the relative path above, generated the bridge and set the relative root. Recorded Java **before** implementation via `rust-anything record rust/ports/toolbar --messages --inputs rust/ports/toolbar/inputs.jsonl`. Default generation plus eight inputs covering null, empty, watch, short link, shorts, embed, Unicode/quotes and malformed text. Refreshed the bridge for nullable input.

The original run matched 219/219 recorded and 137/137 fresh inputs (seed 16122046). Gate passed; six annotated unsafe sites are generated JNI, not a proof of safety. In a noisy benchmark under high CPU load, Java took 491 ns, native Rust 32 ns and Rust including the bridge 43,810 ns per call (89.1× slower than Java). This constant is not a reason to introduce a runtime JNI dependency.
