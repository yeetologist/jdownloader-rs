#!/usr/bin/env python3
import argparse
import hashlib
import statistics
import subprocess
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

MIB = 1 << 20
ETAG = '"synthetic-v1"'
MODES = ('download', 'queue-full', 'queue-1', 'queue-4')


class Fixture(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        data = self.server.payload
        span = self.headers.get('Range')
        request = (self.path, span, self.headers.get('If-Range'))
        with self.server.lock:
            if request not in self.server.pending:
                self.server.unexpected.append(request)
                self.send_error(400)
                return
            self.server.pending.remove(request)
            ranges = self.server.ranges
        if ranges and span:
            first, last = map(int, span.removeprefix('bytes=').split('-'))
            self.send_response(206)
            self.send_header('Content-Range', f'bytes {first}-{last}/{len(data)}')
            data = data[first:last + 1]
        else:
            self.send_response(200)
        self.send_header('Content-Length', str(len(data)))
        self.send_header('Accept-Ranges', 'bytes' if ranges else 'none')
        self.send_header('ETag', ETAG)
        self.end_headers()
        self.wfile.write(data)


def trial(binary, server, mode, digest):
    path = '/fixture.bin'
    url = f'http://127.0.0.1:{server.server_port}{path}'
    with tempfile.TemporaryDirectory() as directory:
        def cli(*args):
            result = subprocess.run([binary, *args], cwd=directory, capture_output=True,
                                    stdin=subprocess.DEVNULL, timeout=120)
            if result.returncode:
                raise RuntimeError(f'{mode} {args[0]}: {result.stderr.decode(errors="replace")}')
            return result.stdout

        if mode == 'download':
            args = ('download', url, '--sha256', digest, '--output', 'fixture.bin')
            expected = {(path, None, None)}
        else:
            cli('add', url, '--sha256', digest)
            args = ('start', '--connections', '4' if mode == 'queue-4' else '1')
            expected = {(path, 'bytes=0-0', None)}
            if mode != 'queue-full':
                expected.update((path, f'bytes={i}-{i + MIB - 1}', ETAG)
                                for i in range(0, len(server.payload), MIB))
        with server.lock:
            server.pending = expected
            server.ranges = mode != 'queue-full'
        begin = time.perf_counter()
        cli(*args)
        elapsed = time.perf_counter() - begin
        with server.lock:
            if server.pending or server.unexpected:
                raise RuntimeError((server.pending, server.unexpected))
        output = Path(directory) / 'fixture.bin'
        if output.read_bytes() != server.payload:
            raise RuntimeError('published bytes differ')
        if mode != 'download' and not cli('list').startswith(b'1 Completed '):
            raise RuntimeError('job did not complete')
        return elapsed


def main():
    parser = argparse.ArgumentParser(description='Measure verified jd-cli publication over loopback.')
    parser.add_argument('binary', type=Path, help='path to built jd-cli')
    parser.add_argument('--mib', type=int, default=16)
    parser.add_argument('--runs', type=int, default=8)
    options = parser.parse_args()
    if not 1 <= options.mib <= 256 or options.runs < 1:
        parser.error('use 1–256 MiB and at least one measured run')
    binary = options.binary.resolve(strict=True)
    payload = hashlib.shake_256(b'standalone-bench').digest(options.mib * MIB)
    digest = hashlib.sha256(payload).hexdigest()
    samples = {mode: [] for mode in MODES}
    with ThreadingHTTPServer(('127.0.0.1', 0), Fixture) as server:
        server.lock = threading.Lock()
        server.payload = memoryview(payload)
        server.pending = set()
        server.unexpected = []
        thread = threading.Thread(target=server.serve_forever)
        thread.start()
        try:
            for run in range(options.runs + 1):
                offset = run % len(MODES)
                for mode in MODES[offset:] + MODES[:offset]:
                    elapsed = trial(binary, server, mode, digest)
                    if run:
                        samples[mode].append(elapsed)
        finally:
            server.shutdown()
            thread.join()
    print(f'{options.mib} MiB, {options.runs} measured runs after one warmup per mode')
    for mode, times in samples.items():
        median = statistics.median(times)
        values = ', '.join(f'{t * 1000:.1f}' for t in times)
        print(f'{mode}: [{values}] ms; median {median * 1000:.1f} ms; '
              f'{options.mib / median:.2f} MiB/s')


if __name__ == '__main__':
    main()
