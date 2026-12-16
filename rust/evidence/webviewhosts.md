# WebView2UrlFilter — host extraction only

[Source](../../svn_utils/src/org/appwork/utils/os/windows/webview2/WebView2UrlFilter.java), © 2009–2026 AppWork GmbH. The [AppWork Utilities notice](../ports/webviewhosts/native/LICENSE) limits the AGPL option to non-commercial use. Commercial use, including indirect income or commercial interest, requires a commercial license. No blanket GPL relicensing.

On Linux with JDK 21 and rust-anything 6.1.0, recorded the unchanged Java source before porting with `--messages --inputs rust/ports/webviewhosts/inputs.jsonl`. Only `hostOf` is exported. The initial replay exposed a nonbreaking-space mismatch: Java `String.trim()` removes characters through U+0020, not all Unicode whitespace. Corrected the Rust implementation, not the recording. Three native tests passed, [gate](webviewhosts-audit.jsonl) matched 270/270 with no drops, and separate fuzz seed 949194409 matched 135/135. The Java gate itself skips held-out generation. Generated JNI has six unsafe uses; the native library forbids unsafe code.

`rust-anything bench` reported 35 ns/call Java, 25 ns Rust alone and 3,938 ns including the crossing, **113.4× slower** end to end. This is verification only. No CLI integration, WebView execution or package completion. `isLocalNetworkHost` and `isLocalAddress` remain Java. Unicode case mapping may differ between runtime versions.
