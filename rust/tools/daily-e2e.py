#!/usr/bin/env python3
import argparse
import hashlib
import http.server
import io
import json
import os
import signal
import socketserver
import subprocess
import sys
import tempfile
import threading
import time
import zipfile
from pathlib import Path


def blob(seed, size):
    out = bytearray()
    counter = 0
    while len(out) < size:
        out += hashlib.sha256(f"{seed}:{counter}".encode()).digest()
        counter += 1
    return bytes(out[:size])


def archive():
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED) as zf:
        zf.writestr("inner/readme.txt", "synthetic archive\n")
        zf.writestr("inner/data.bin", blob("inner", 200_000))
    return buf.getvalue()


FILES = {
    "big.bin": blob("big", 6 * 1024 * 1024),
    "data.zip": archive(),
    "tool.exe": blob("tool", 4096),
    "old.bin": blob("old", 8192),
    "cool.bin": blob("cool", 65536),
    "m.bin": blob("mirror", 32768),
    "late.bin": blob("late", 16384),
    "watch.bin": blob("watch", 4096),
    "conflict.bin": blob("conflict", 12288),
}
SLOW = {"big.bin"}


class Server(socketserver.ThreadingMixIn, http.server.HTTPServer):
    daemon_threads = True
    allow_reuse_address = True


class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    log = []
    cool = {"remaining": 1_000_000}
    lock = threading.Lock()

    def log_message(self, *args):
        return

    def do_HEAD(self):
        self.serve(False)

    def do_GET(self):
        self.serve(True)

    def serve(self, body):
        host = self.server.server_address[0]
        with Handler.lock:
            Handler.log.append((host, self.command, self.path, self.headers.get("Range")))
        kind, _, name = self.path.strip("/").partition("/")
        if kind == "down":
            return self.fail(503, None)
        if kind == "cool":
            with Handler.lock:
                if Handler.cool["remaining"] > 0:
                    Handler.cool["remaining"] -= 1
                    return self.fail(503, "3")
        data = FILES.get(name)
        if data is None:
            return self.fail(404, None)
        start, end, status = 0, len(data) - 1, 200
        rng = self.headers.get("Range")
        if rng and rng.startswith("bytes="):
            first, _, last = rng[6:].partition("-")
            start = int(first) if first else 0
            end = int(last) if last else len(data) - 1
            status = 206
        chunk = data[start : end + 1]
        self.send_response(status)
        self.send_header("Content-Length", str(len(chunk)))
        self.send_header("Accept-Ranges", "bytes")
        self.send_header("ETag", '"' + hashlib.sha256(data).hexdigest()[:16] + '"')
        self.send_header("Last-Modified", "Mon, 01 Jan 2024 00:00:00 GMT")
        if status == 206:
            self.send_header("Content-Range", f"bytes {start}-{end}/{len(data)}")
        self.send_header("Content-Type", "application/octet-stream")
        self.end_headers()
        if not body:
            return
        step = 65536
        try:
            for offset in range(0, len(chunk), step):
                self.wfile.write(chunk[offset : offset + step])
                if name in SLOW:
                    time.sleep(0.05)
        except (BrokenPipeError, ConnectionResetError):
            return

    def fail(self, code, retry_after):
        self.send_response(code)
        if retry_after:
            self.send_header("Retry-After", retry_after)
        self.send_header("Content-Length", "0")
        self.end_headers()


def serve(host):
    server = Server((host, 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


class Run:
    def __init__(self, cli, base):
        self.cli = cli
        self.base = base
        self.state = base / "state"
        self.steps = []
        self.procs = []

    def jd(self, *args, stdin=None, ok=True):
        proc = subprocess.run(
            [self.cli, "--state", str(self.state), *args],
            cwd=self.base,
            input=stdin,
            capture_output=True,
            text=True,
            timeout=120,
        )
        if ok and proc.returncode != 0:
            raise AssertionError(f"jd-cli {' '.join(args)} -> {proc.returncode}: {proc.stderr.strip()}")
        return proc

    def out(self, *args, **kw):
        return self.jd(*args, **kw).stdout

    def check(self, name, condition, detail=""):
        self.steps.append({"step": name, "ok": bool(condition), "detail": str(detail)[:400]})
        print(("PASS " if condition else "FAIL ") + name + ("" if condition else f" :: {detail}"), flush=True)
        if not condition:
            raise AssertionError(name)

    def wait(self, name, probe, timeout=60):
        deadline = time.time() + timeout
        last = None
        while time.time() < deadline:
            last = probe()
            if last:
                self.check(name, True)
                return last
            time.sleep(0.25)
        self.check(name, False, f"timeout; last={last}")


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def rules(archives):
    return {
        "schema_version": 2,
        "deny_filters": [
            {"id": "blocked", "name": "Blocked source", "enabled": True,
             "conditions": {"source_url": {"op": "contains", "pattern": "blocked"}}},
            {"id": "exe", "name": "Executables", "enabled": True,
             "conditions": {"filename": {"op": "regex", "pattern": "\\.exe$"}}},
        ],
        "packagizer": [
            {"id": "zips", "name": "Archives", "enabled": True,
             "conditions": {"filename": {"op": "regex", "pattern": "\\.zip$"}},
             "action": {"package_name": "Archives", "download_folder": str(archives),
                        "extraction": "enable"}},
        ],
    }


def links(run):
    return {line.split()[1]: int(line.split()[0]) for line in run.out("links").splitlines() if line.strip()}


def path_of(run, name):
    for line in run.out("list").splitlines():
        parts = line.split(None, 2)
        if len(parts) == 3 and Path(parts[2]).name == name:
            return Path(parts[2])
    return run.base / name


def jobs(run):
    rows = {}
    for line in run.out("list").splitlines():
        parts = line.split(None, 2)
        if len(parts) == 3:
            rows[Path(parts[2]).name] = (int(parts[0]), parts[1])
    return rows


def collect(run, a, out):
    run.jd("add", f"{a}/f/old.bin", "--output", str(out / "old.bin"))
    run.jd("start")
    run.check("baseline download completed", jobs(run).get("old.bin", (0, ""))[1] == "Completed", jobs(run))
    (run.base / "rules.json").write_text(json.dumps(rules(out / "archives")))
    run.jd("collection", "import", "rules.json")
    pasted = "\n".join([
        f"{a}/f/big.bin", f"{a}/f/data.zip", f"{a}/f/tool.exe", f"{a}/blocked/x.bin",
        f"{a}/f/old.bin", f"{a}/f/big.bin", f"{a}/f/late.bin",
    ]) + "\n"
    grabbed = run.out("grab", "-", stdin=pasted)
    found = links(run)
    run.check("url pass filters blocked source", not any("blocked" in u for u in found), found)
    run.check("history duplicate filtered at collection", f"{a}/f/old.bin" not in found, grabbed)
    run.check("pasted duplicates collapse", list(found).count(f"{a}/f/big.bin") == 1, found)
    for url, ident in found.items():
        run.jd("check", str(ident))
    filtered = run.out("filtered")
    run.check("post-check file rule filters executable", "tool.exe" in filtered, filtered)
    run.check("filtered list keeps duplicate reason", "old.bin" in filtered and "Duplicate" in filtered, filtered)
    explained = run.out("collection", "explain", str(found[f"{a}/f/data.zip"]))
    run.check("packagizer explains archive placement", "Archives" in explained, explained)


def promote(run, a, c, down, out):
    (out / "archives").mkdir()
    run.jd("add-links", "all", ok=False)
    rows = jobs(run)
    run.check("promotion queues allowed links only", {"big.bin", "data.zip", "late.bin"} <= set(rows) and "tool.exe" not in rows, rows)
    run.check("packagizer destination applied", (out / "archives" / "data.zip").as_posix() in run.out("list"), run.out("list"))
    tree = json.loads(run.out("pkg", "tree", "--json"))
    run.check("package tree exposes Archives", "Archives" in json.dumps(tree), tree)
    run.jd("add", f"{c}/cool/cool.bin", "--output", str(out / "cool.bin"))
    digest = hashlib.sha256(FILES["m.bin"]).hexdigest()
    run.jd("mirror", "add", f"{down}/down/m.bin", "--output", str(out / "m.bin"), "--sha256", digest, "--priority", "10")
    run.jd("mirror", "add", f"{a}/f/m.bin", "--output", str(out / "m.bin"), "--sha256", digest)
    disk = json.loads(run.out("disk", "--json"))
    run.check("disk overview counts pending work", disk.get("total_known_required_bytes", 0) >= 0 and disk.get("volumes"), disk)


def daemon(run, auto=False):
    log = open(run.base / f"daemon-{len(run.steps)}.log", "w")
    args = [run.cli, "--state", str(run.state), "daemon"] + (["--auto"] if auto else [])
    proc = subprocess.Popen(args, cwd=run.base, stdout=log, stderr=subprocess.STDOUT, start_new_session=True)
    run.procs.append(proc)
    return proc


def staged_bytes(run, ident):
    folder = run.state / str(ident)
    if not folder.is_dir():
        return 0
    return sum(p.stat().st_size for p in folder.rglob("*") if p.is_file())


def interrupt_and_resume(run, a, out):
    big = jobs(run)["big.bin"][0]
    proc = daemon(run)
    run.wait("daemon starts the big transfer", lambda: staged_bytes(run, big) > 1024 * 1024, 60)
    run.jd("limit", "4000000")
    run.jd("pkg", "rename", "Archives", "Archives-E2E")
    renamed = json.loads(run.out("pkg", "tree", "--json"))
    run.check("package rename applies while running", "Archives-E2E" in json.dumps(renamed), renamed)
    before = staged_bytes(run, big)
    os.killpg(proc.pid, signal.SIGKILL)
    proc.wait()
    run.check("forced interruption left a partial", before > 0 and jobs(run)["big.bin"][1] != "Completed", before)
    session = json.loads((run.state / "engine-session.json").read_text())
    run.check("session survives forced kill", session.get("running") is True, session)
    proc = daemon(run, auto=True)
    cool = jobs(run)["cool.bin"][0]
    waits = run.wait("server failure deferred into waits.json",
                     lambda: [w for w in json.loads(run.out("waits", "--json"))["waits"] if w["target"] in (cool, "127.0.0.2")], 90)
    run.check("wait honours at least the server deadline", all(w["remaining_secs"] >= 3 for w in waits), waits)
    trouble = json.loads(run.out("troubleshoot", "--json"))
    item = [i for i in trouble.get("items", []) if i.get("job_id") == cool]
    run.check("troubleshooting shows countdown and actions", item and item[0].get("cooldown_until_ms") and item[0].get("actions"), item)
    run.check("waiting job does not occupy a slot", jobs(run)["cool.bin"][1] == "Queued", jobs(run))
    with Handler.lock:
        Handler.cool["remaining"] = 0
    res = run.out("resume", str(cool))
    after_resume = [w for w in json.loads(run.out("waits", "--json"))["waits"] if w["target"] == cool]
    run.check("resume preserves binding server deadline without waiting full local cooldown",
              ("Waiting server-deadline" in res and all(w["remaining_secs"] <= 4 for w in after_resume)) or not after_resume,
              (res, after_resume))
    run.wait("wait clears once binding server deadline passes",
             lambda: not [w for w in json.loads(run.out("waits", "--json"))["waits"] if w["target"] == cool], 15)
    run.wait("restarted daemon completes queue", lambda: all(s == "Completed" for _, (i, s) in jobs(run).items()), 120)
    ranges = [r for h, m, p, r in Handler.log if p.endswith("/big.bin") and m == "GET" and r and not r.startswith("bytes=0-")]
    run.check("resume continued with a range request", ranges, Handler.log[-10:])
    run.check("big.bin integrity", sha(path_of(run, "big.bin")) == hashlib.sha256(FILES["big.bin"]).hexdigest())
    run.check("cooldown job completed after wait", sha(out / "cool.bin") == hashlib.sha256(FILES["cool.bin"]).hexdigest())
    run.check("mirror fallback published verified copy", sha(out / "m.bin") == hashlib.sha256(FILES["m.bin"]).hexdigest())
    run.check("waits cleared after success", not json.loads(run.out("waits", "--json"))["waits"])
    return proc, waits


def conflicts(run, a, out):
    policy = json.loads(run.out("policy", "--json"))
    run.check("existing-file default is ask", policy.get("if_exists") == "ask", policy)
    target = out / "conflict.bin"
    run.jd("add", f"{a}/f/conflict.bin", "--output", str(target))
    target.write_bytes(b"user data")
    ident = jobs(run)["conflict.bin"][0]
    rows = run.wait("daemon defers the existing-file conflict",
                    lambda: json.loads(run.out("conflicts", "--json"))["conflicts"], 60)
    run.check("conflicted file kept untouched", target.read_bytes() == b"user data", rows)
    refused = run.jd("conflicts", str(ident), "replace", ok=False)
    run.check("replace without confirmation is refused", refused.returncode != 0 and target.read_bytes() == b"user data", refused.stderr)
    run.jd("conflicts", str(ident), "replace", "--confirm")
    run.wait("confirmed replacement completes", lambda: jobs(run)["conflict.bin"][1] == "Completed", 60)
    run.check("replacement published the verified download", sha(target) == hashlib.sha256(FILES["conflict.bin"]).hexdigest())


def extraction(run, out):
    target = out / "archives"
    done = run.wait("extraction queue finished", lambda: "done" in run.out("extraction", "list"), 90)
    listing = run.out("extraction", "list")
    extracted = [p for p in target.rglob("data.bin")]
    run.check("archive extracted beside package folder", extracted and sha(extracted[0]) == hashlib.sha256(blob("inner", 200_000)).hexdigest(), listing)
    run.check("original archive preserved", (target / "data.zip").is_file(), done)


def insights(run, a):
    history = json.loads(run.out("history", "--json"))
    names = json.dumps(history)
    run.check("history lists completed downloads", "big.bin" in names and "data.zip" in names, history.get("matched_count"))
    disk = json.loads(run.out("disk", "--json"))
    run.check("disk overview after completion", disk.get("volumes"), disk)


def automation(run, a, out):
    run.jd("schedule", "add", "--name", "e2e-note", "--trigger", "daily", "--time", "23:30", "--tz", "UTC",
           "--missed", "run-once", "--max-delay", "1800", "--action", "notify", "--title", "E2E", "--message", "done")
    tick = run.out("schedule", "tick", "--now", "2099-08-01T23:30:10Z", "--boot-id", "e2e")
    notes = run.out("schedule", "notifications")
    run.check("scheduler notification recorded", "E2E" in notes, tick + notes)
    watch = run.base / "watch"
    watch.mkdir()
    run.jd("watch", "add", str(watch), "--destination", str(out / "watched"), "--stability", "0")
    (watch / "drop.urls").write_text(f"{a}/f/watch.bin\n{a}/f/big.bin\n")
    scan = json.loads(run.out("watch", "scan", "--root", "1", "--json"))
    staged = links(run)
    run.check("watch stages new link in LinkGrabber", f"{a}/f/watch.bin" in staged and scan.get("imported") == 1, scan)
    lines = run.out("links").splitlines()
    run.check("watch does not restage a known download", sum(l.endswith("/f/big.bin") for l in lines) == 1, lines)
    run.check("watch does not queue hidden downloads", "watch.bin" not in jobs(run), jobs(run))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("cli")
    parser.add_argument("--report")
    args = parser.parse_args()
    servers = [serve("127.0.0.1"), serve("127.0.0.2"), serve("127.0.0.3")]
    a, c, down = (f"http://{s.server_address[0]}:{s.server_address[1]}" for s in servers)
    base = Path(tempfile.mkdtemp(prefix="daily-e2e-"))
    out = base / "out"
    out.mkdir()
    run = Run(os.path.abspath(args.cli), base)
    proc = None
    status = 0
    try:
        collect(run, a, out)
        promote(run, a, c, down, out)
        proc, _ = interrupt_and_resume(run, a, out)
        conflicts(run, a, out)
        extraction(run, out)
        insights(run, a)
        automation(run, a, out)
    except AssertionError as error:
        status = 1
        print(f"STOPPED: {error}", flush=True)
    finally:
        if any(p.poll() is None for p in run.procs):
            run.jd("daemon-stop", ok=False)
        for p in run.procs:
            try:
                p.wait(timeout=15)
            except subprocess.TimeoutExpired:
                os.killpg(p.pid, signal.SIGKILL)
    summary = {"base": str(base), "passed": sum(s["ok"] for s in run.steps), "failed": sum(not s["ok"] for s in run.steps), "steps": run.steps}
    if args.report:
        Path(args.report).write_text(json.dumps(summary, indent=1))
    print(f"E2E {'OK' if status == 0 else 'FAILED'} passed={summary['passed']} failed={summary['failed']} base={base}")
    return status


if __name__ == "__main__":
    sys.exit(main())
