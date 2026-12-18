# Offline end-to-end reliability harness

`tools/e2e.py` drives the built `jd-cli` executable as a user would, against a synthetic loopback HTTP/1.1 fixture. It uses no real URLs and creates every state, output and scratch directory under a fresh temporary directory that is deleted afterwards. This is a custom standalone check, not a Java gate or app replay.

```sh
cargo build --release -j1 -p jd-cli
python3 -B tools/test_e2e.py
python3 -B tools/e2e.py target/release/jd-cli --report /tmp/jd-e2e.json
python3 -B tools/e2e.py target/release/jd-cli --only packaging faults concurrent resume
```

Synthetic bodies are generated on demand from a 1 MiB SHAKE-256 pattern rotated per block, so a file larger than 4 GiB is streamed without being held in memory or stored on the server side. The expected SHA-256 is computed independently by the harness and passed to the CLI. Results are JSON with a verdict per scenario; the exit status is nonzero if any verdict fails.

| Scenario | What it does | Pass condition |
| --- | --- | --- |
| `large` | `add --sha256` then `start --connections N` for a 4.25 GiB + 4097 B file | exit 0, published SHA-256 equals expected, `Completed`, no leftover files; reports peak RSS (VmHWM), peak filesystem usage increase (including unrelated writes), throughput and request count |
| `resume` | SIGKILL of the process group after 40% of the body is served, then `start` again, for one and four connections | restart completes with matching digest, issues non-zero-offset ranges and re-fetches less than the full body |
| `concurrent` | `grab -`, `add-links all`, `start --jobs 8 --per-host 8` | all jobs `Completed` and byte-identical |
| `faults` | two 503 replies; a truncated body; a stalled range with `--stall-timeout 1`; an ETag that changes after the first reply; a wrong expected digest; a 404 | transient faults succeed after retry or `resume` + `start`; integrity faults fail closed with no published output |
| `packaging` | runs the supplied binary's one-shot `download` with `--sha256` | exit 0 and matching digest |

`--scratch DIR` selects the temporary parent; the harness refuses to start a `large` run with less than 3.5 × the file size free, because cached segments, assembly and publication can coexist. Use a disk-backed directory rather than tmpfs for the large file. `--large-gib`, `--resume-mib`, `--concurrent` and `--connections` bound runtime.

The portable archive smoke test remains `packaging/smoke_bundle.py`; this harness only exercises the binary it is given.

## Results

Peak RSS is sampled every 50 ms from `/proc`, so it is Linux-only.

Linux debug build at `335cbccb`, four parallel connections, loopback only: all 11 verdicts passed. The 4,563,406,849-byte file took 329.575 s (13.2 MiB/s, 4,354 requests). Peak CLI RSS was 63,209,472 bytes (60.3 MiB); the filesystem grew by up to 14,501,081,088 bytes during concurrent builds. This measures a single run, not a memory limit or internet throughput. The independent and published SHA-256 values matched: `b85afa5e55eb1a709cc78b8830aec76232f6767d0f82f16eeca91be8a03ce098`.

Both 256 MiB jobs survived a forced kill and reverified. After restart, the fixture served 160,432,129 bytes with one connection and 164,626,433 with four, less than the full body in each case. All eight concurrent files matched. The 503s and stall recovered within one start; the truncated body needed an explicit resume and second start. A changed validator, wrong digest and missing file did not publish output.

The run exposed an undercount in disk preflight: cached ranges, assembly and destination staging can coexist. After `fb0e7947` corrected that estimate and swept interrupted assemblies, all 11 scenarios passed again with `--large-gib 0.05`. The full-size measurement above predates that correction. Provider expiry and mixed-link detection are covered separately by synthetic Rust tests, not by this loopback run.
