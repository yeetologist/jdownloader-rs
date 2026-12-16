# Java dependencies to Rust candidates

All 39 import families were marked unknown by `analyze --whole-app`. This is a review queue, not a list of verified replacements. Check licenses per source (notably AppWork dual licensing), inputs, platform support, error semantics and transitive dependencies before adoption.

| Family | Candidate or boundary |
| --- | --- |
| jd.utils | `rapidfuzz` 0.5 verified for EditDistance only; use restricted OSA, not unrestricted Damerau |
| org.appwork, org.jdownloader, jd.controlling, jd.plugins, jd.PluginWrapper, jd.SecondLevelLaunch | Internal modules; Tokio runtime, native plugins and Wasmtime adapters |
| jd.http, com.btr, jd.websocket | reqwest/hyper + rustls, system proxy adapter, tokio-tungstenite |
| jd.parser, jd.nutils | scraper, url, regex, encoding_rs; check malformed HTML and Java regex behavior |
| jd.config | serde, embedded turso with default features disabled, keyring |
| jd.crypt, org.bouncycastle | RustCrypto and rustls by algorithm; verify protocol vectors |
| jd.gui, net.miginfocom, de.javasoft, com.github, jsyntaxpane.DefaultSyntaxKit, jsyntaxpane.actions, jsyntaxpane.syntaxkits | iced feasibility tests; replace Swing integration, not individual widgets |
| jd.captcha | Internal interfaces and user-facing prompts; no direct crate mapping |
| org.xml, org.w3c | quick-xml or roxmltree depending on DOM needs |
| org.seamless, org.fourthline | igd-next for gateway discovery subset; review remaining UPnP uses |
| net.sf, net.lingala, org.brotli | image (ICO), sevenz-rust2, zip, brotli |
| org.mozilla, net.sourceforge | boa_engine feasibility; HtmlUnit DOM not supplied by JS alone |
| com.jhlabs, com.kitfox | image, resvg |
| org.freedesktop, com.apple | zbus, objc2 behind OS adapters |
| org.schwering | irc |
| org.tmatesoft, org.objectweb | Review SVN tooling and JVM bytecode use before carrying forward |
