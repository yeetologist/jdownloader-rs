# jd-cli

From the `rust/` workspace, build with `cargo build -p jd-cli`. The standalone executable accepts:

```text
jd-cli download URL --output PATH [--sha256 HEX]
```

For example, with a local fixture server on port 8000 serving the three bytes `abc` at `/file`:

```sh
cargo run -p jd-cli -- download http://127.0.0.1:8000/file --output sample.bin \
  --sha256 ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad
```

Use an HTTP(S) URL without embedded credentials. The CLI supplies no cookies or authorization headers and does not load account state. Avoid secrets in command-line arguments. The response must be an identity-encoded HTTP 200 with a known `Content-Length`. The optional SHA-256 is 64 hexadecimal digits, in either case.

Choose a new file in an existing trusted directory. Relative paths start at the working directory. The filename must be UTF-8 and pass the downloader's portable name checks. Bytes are staged in that directory and published without replacement only after length and any requested digest checks pass. Failures return a nonzero exit status. The queue database is temporary for each invocation. This command makes one attempt; it does not resume earlier downloads.

Run `cargo test --offline -p jd-cli` with dependencies cached. The smoke tests launch the executable with temporary directories and synthetic replies from ephemeral loopback listeners.
