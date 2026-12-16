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

## Persistent queue

Use a dedicated, trusted, private local directory for state, not an output folder or a shared directory. `--state DIR` precedes the command and defaults to `.jd-state` under the working directory. For example, with your own local fixture server:

```sh
jd-cli --state ./queue add http://127.0.0.1:8000/file --output output.bin
jd-cli --state ./queue list
jd-cli --state ./queue pause 1
jd-cli --state ./queue resume 1
jd-cli --state ./queue start --jobs 3 --per-host 1
```

`add URL [--output PATH] [--sha256 HEX]` queues without contacting the server. Omit the output to derive a safe filename from the URL. Use an existing trusted parent outside the state directory. Each absolute destination is unique for the life of the catalog, even after cancellation. The Turso catalog stores URLs and paths in plaintext. Userinfo, queries and fragments are rejected; don't put secrets in paths either.

`start` drains a snapshot of queued jobs, with limits of 1–256 (defaults: three overall, one per hostname). The CLI prints bytes, speed and ETA to stderr. A failed job makes `start` exit nonzero. Same-origin redirects and per-job memory-only cookies are supported. Transient GET failures may retry up to three attempts with at most five seconds of scheduled waits per GET. Once body streaming starts, failures require another run. Responses still require a known length and identity encoding.

`pause ID` and `cancel ID` can be issued from a second terminal with the same state directory. While busy they acknowledge a request, not a committed state. Cancellation is cooperative; blocked reads can delay stopping, and completed publication wins. Other commands require the exclusive lock. After `start` exits, `resume ID` requeues a paused or failed job; run `start` again. Cancelled jobs are terminal. State can retain partial data; no purge command yet.

After a crash, the next command checks interrupted jobs against recorded file length and SHA-256. Unknown or mismatched output fails closed. Missing output is requeued unless stopped. Each transfer starts with a full GET for metadata. With an expected SHA-256, `Accept-Ranges: bytes` and a usable validator, the CLI switches to conditional 1 MiB ranges, reusing only committed segments of the same identity. The initial GET can send extra bytes. Changed range identities fail closed. Otherwise the CLI streams the full response from byte zero. Allow room for both partial data and publication staging. Abrupt process termination can leave temporary files.
