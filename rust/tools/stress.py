#!/usr/bin/env python3
import argparse
import hashlib
import json
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path


def body(seed, index):
    size = 1 + int.from_bytes(hashlib.sha256(f'{seed}:size:{index}'.encode()).digest()[:2]) % 8192
    return hashlib.shake_256(f'{seed}:body:{index}'.encode()).digest(size)


class Fixture(BaseHTTPRequestHandler):
    protocol_version = 'HTTP/1.1'

    def log_message(self, *args):
        pass

    def do_GET(self):
        name = self.path.removeprefix('/')
        index = int(name.removeprefix('f').removesuffix('.bin')) if name.startswith('f') else -1
        if not 0 <= index < self.server.jobs or name != f'f{index:04}.bin':
            self.send_error(404)
            return
        data = body(self.server.seed, index)
        span = self.headers.get('Range')
        with self.server.lock:
            self.server.requests += 1
        if span:
            first, last = map(int, span.removeprefix('bytes=').split('-'))
            last = min(last, len(data) - 1)
            self.send_response(206)
            self.send_header('Content-Range', f'bytes {first}-{last}/{len(data)}')
            data = data[first:last + 1]
        else:
            self.send_response(200)
        self.send_header('Content-Length', str(len(data)))
        self.send_header('Accept-Ranges', 'bytes')
        self.send_header('ETag', f'"{self.server.seed}-{index}"')
        self.end_headers()
        self.wfile.write(data)


def run(binary, root, args, stdin=None, timeout=900):
    result = subprocess.run([str(binary), '--state', str(root / 'state'), *args], cwd=root / 'downloads',
                            input=stdin, capture_output=True, timeout=timeout)
    if result.returncode:
        raise RuntimeError(f'{args[0]} failed: {result.stderr.decode(errors="replace")[-2000:]}')
    return result.stdout.decode()


def stress(binary, jobs, parallel, seed):
    with tempfile.TemporaryDirectory(prefix='jd-stress-') as tmp, \
            ThreadingHTTPServer(('127.0.0.1', 0), Fixture) as server:
        root = Path(tmp)
        (root / 'downloads').mkdir()
        server.seed, server.jobs, server.requests = seed, jobs, 0
        server.lock = threading.Lock()
        server.daemon_threads = True
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            base = f'http://127.0.0.1:{server.server_port}'
            links = ''.join(f'{base}/f{i:04}.bin\n' for i in range(jobs)).encode()
            begin = time.perf_counter()
            run(binary, root, ['grab', '-'], links)
            run(binary, root, ['add-links', 'all'])
            queued = time.perf_counter()
            run(binary, root, ['start', '--jobs', str(parallel), '--per-host', str(parallel)])
            done = time.perf_counter()
            states = [line.split(' ', 2)[1] for line in run(binary, root, ['list']).splitlines()]
        finally:
            server.shutdown()
            thread.join()
        manifest = hashlib.sha256()
        mismatched = []
        for i in range(jobs):
            path = root / 'downloads' / f'f{i:04}.bin'
            data = path.read_bytes() if path.is_file() else None
            if data != body(seed, i):
                mismatched.append(i)
            manifest.update(f'f{i:04}.bin {hashlib.sha256(data or b"").hexdigest()}\n'.encode())
        stray = sorted(p.name for p in (root / 'downloads').iterdir() if not p.name.startswith('f'))
        return {
            'jobs': jobs, 'parallel': parallel, 'seed': seed,
            'completed': states.count('Completed'), 'listed': len(states),
            'mismatched': mismatched[:10], 'stray': stray[:10],
            'manifest_sha256': manifest.hexdigest(),
            'bytes': sum(len(body(seed, i)) for i in range(jobs)),
        }, {'queue_s': round(queued - begin, 3), 'transfer_s': round(done - queued, 3),
            'requests': server.requests}


def main():
    parser = argparse.ArgumentParser(description='Offline loopback stress of the jd-cli queue.')
    parser.add_argument('binary', type=Path)
    parser.add_argument('--jobs', type=int, default=1000)
    parser.add_argument('--parallel', type=int, default=16)
    parser.add_argument('--seed', default='jd-stress-v1')
    parser.add_argument('--repeat', type=int, default=1)
    options = parser.parse_args()
    if not 1 <= options.jobs <= 9999 or not 1 <= options.parallel <= 256 or options.repeat < 1:
        parser.error('use 1-9999 jobs, 1-256 parallel and at least one repeat')
    binary = options.binary.resolve(strict=True)
    results = []
    for _ in range(options.repeat):
        result, timing = stress(binary, options.jobs, options.parallel, options.seed)
        print(json.dumps(result | timing, sort_keys=True))
        results.append(result)
    ok = all(r['completed'] == r['listed'] == options.jobs and not r['mismatched'] and not r['stray']
             for r in results) and all(r == results[0] for r in results)
    print('reproducible' if ok else 'FAILED')
    return 0 if ok else 1


if __name__ == '__main__':
    sys.exit(main())
