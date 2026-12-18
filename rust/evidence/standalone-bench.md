# Standalone CLI loopback benchmark

Custom offline measurement, not a migration gate. From `rust/` with cached dependencies and Python 3.9+:

```sh
cargo build --offline --locked --release -p jd-cli
python3 tools/standalone-bench.py target/release/jd-cli --mib 16 --runs 8
```

The standard-library server binds an ephemeral IPv4 loopback port and serves a deterministic SHAKE-256 payload from memory over plain HTTP/1.0. Each trial uses a fresh working directory and queue. All transfers specify the expected SHA-256.

| Mode | Command timed | Expected requests per 16 MiB |
| --- | --- | --- |
| `download` | `download` | One full GET (200) |
| `queue-full` | `start --connections 1` | One probe answered with the entire file (200) |
| `queue-1` | `start --connections 1` | One byte probe then 16 conditional 1 MiB ranges (206) |
| `queue-4` | `start --connections 4` | Same ranges, up to four connections |

Wall time includes spawning the CLI, storage, HTTP, verification, publication and process exit. It excludes fixture creation, persistent `add`, and post-run checks. Each trial requires the expected GET paths, ranges and `If-Range` values without repeats, successful exit, exact output bytes and, for queued modes, `Completed` on reopening with `list`. One discarded warmup round precedes eight measured rounds with rotating order. Throughput is file size divided by median wall time, not wire speed.

## Local results

Linux 7.3.5 x86-64, Ryzen 9 8945H, rustc 1.99.1 release build, Python 3.14.10, temporary files on tmpfs. CLI source at `29dbfae3`.

```text
16 MiB, 8 measured runs after one warmup per mode
download: [26.7, 27.5, 26.2, 26.9, 26.8, 24.3, 26.0, 26.8] ms; median 26.7 ms; 598.64 MiB/s
queue-full: [28.1, 29.3, 29.6, 28.9, 28.1, 30.0, 29.5, 27.5] ms; median 29.1 ms; 550.45 MiB/s
queue-1: [89.3, 84.7, 85.0, 80.8, 76.9, 81.1, 81.3, 77.7] ms; median 81.2 ms; 197.02 MiB/s
queue-4: [62.9, 61.3, 61.7, 61.2, 61.9, 71.4, 63.3, 59.5] ms; median 61.8 ms; 258.72 MiB/s
```

Four connections took about 24% less median time than one on the ranged path. Both ranged paths were slower than a single full response here. These are different transfer and recovery paths, not a controlled measurement of connection count alone.

The Python server shares a busy machine with the client and closes each connection. Thread scheduling, cache effects and process startup matter at these durations. Loopback and tmpfs omit WAN latency, TLS and persistent disk flush costs. The checks confirm request coverage, not simultaneous socket utilization. This small sample is a local baseline, not a regression threshold, a live-site prediction or a Java comparison.
