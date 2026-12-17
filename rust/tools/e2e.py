#!/usr/bin/env python3
import argparse
import hashlib
import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

BLOCK = 1 << 20
GIB = 1 << 30


class Body:
    def __init__(self, seed, size):
        pattern = hashlib.shake_256(f'jd-e2e:{seed}'.encode()).digest(BLOCK)
        self.ring, self.size, self.seed = pattern + pattern, size, seed

    def block(self, index):
        start = (index * 4099 + 17) % BLOCK
        return self.ring[start:start + BLOCK]

    def chunks(self, first, last):
        offset = first
        while offset <= last:
            index, inner = divmod(offset, BLOCK)
            piece = self.block(index)[inner:inner + min(BLOCK - inner, last - offset + 1)]
            yield piece
            offset += len(piece)

    def sha256(self):
        digest = hashlib.sha256()
        for piece in self.chunks(0, self.size - 1):
            digest.update(piece)
        return digest.hexdigest()


class Resource:
    def __init__(self, body, faults=()):
        self.body, self.faults = body, dict.fromkeys(faults, 0)
        self.etag, self.served, self.log = f'"{body.seed}-v1"', 0, []


class Fixture(BaseHTTPRequestHandler):
    protocol_version = 'HTTP/1.1'

    def handle(self):
        try:
            super().handle()
        except (BrokenPipeError, ConnectionResetError):
            self.close_connection = True

    def log_message(self, *args):
        pass

    def fault(self, resource, name, limit=1):
        with self.server.lock:
            if name in resource.faults and resource.faults[name] < limit:
                resource.faults[name] += 1
                return True
        return False

    def span(self, resource):
        size, raw = resource.body.size, self.headers.get('Range')
        condition = self.headers.get('If-Range')
        if not raw or (condition is not None and condition != resource.etag):
            return 0, size - 1, False
        first, _, last = raw.removeprefix('bytes=').partition('-')
        return int(first), min(int(last) if last else size - 1, size - 1), True

    def do_GET(self):
        resource = self.server.resources.get(self.path.removeprefix('/'))
        if resource is None:
            self.send_error(404)
            return
        with self.server.lock:
            resource.log.append((self.headers.get('Range'), self.headers.get('If-Range')))
        if self.fault(resource, 'unavailable', 2):
            self.send_error(503)
            return
        first, last, partial = self.span(resource)
        if last - first > BLOCK // 2 and self.fault(resource, 'stall'):
            time.sleep(self.server.stall)
        self.send_response(206 if partial else 200)
        if partial:
            self.send_header('Content-Range', f'bytes {first}-{last}/{resource.body.size}')
        self.send_header('Content-Length', str(last - first + 1))
        self.send_header('Accept-Ranges', 'bytes')
        self.send_header('ETag', resource.etag)
        self.end_headers()
        if self.fault(resource, 'etag-change'):
            resource.etag = f'"{resource.body.seed}-v2"'
        truncate = last - first > BLOCK // 2 and self.fault(resource, 'truncate')
        self.stream(resource, first, last, truncate)

    def stream(self, resource, first, last, truncate):
        sent = 0
        for piece in resource.body.chunks(first, last):
            if truncate and sent + len(piece) > (last - first) // 2:
                self.close_connection = True
                self.wfile.write(piece[:len(piece) // 2])
                return
            self.wfile.write(piece)
            sent += len(piece)
            with self.server.lock:
                resource.served += len(piece)


class Server:
    def __init__(self, stall=3.0):
        self.httpd = ThreadingHTTPServer(('127.0.0.1', 0), Fixture)
        self.httpd.daemon_threads, self.httpd.lock = True, threading.Lock()
        self.httpd.resources, self.httpd.stall = {}, stall
        self.thread = threading.Thread(target=self.httpd.serve_forever, daemon=True)

    def __enter__(self):
        self.thread.start()
        return self

    def __exit__(self, *exc):
        self.httpd.shutdown()
        self.thread.join()
        self.httpd.server_close()

    def add(self, name, body, faults=()):
        self.httpd.resources[name] = Resource(body, faults)
        return f'http://127.0.0.1:{self.httpd.server_port}/{name}'

    def resource(self, name):
        return self.httpd.resources[name]


class Workspace:
    def __init__(self, binary, root, name):
        self.binary, self.root = binary, root / name
        self.state, self.out = self.root / 'state', self.root / 'out'
        self.out.mkdir(parents=True)

    def command(self, *args):
        if args[0] in ('--help', 'download'):
            return [str(self.binary), *args]
        return [str(self.binary), '--state', str(self.state), *args]

    def run(self, *args, timeout=600, watch=None):
        began = time.perf_counter()
        process = subprocess.Popen(self.command(*args), cwd=self.out, stdout=subprocess.PIPE,
                                   stderr=subprocess.PIPE, start_new_session=True)
        waiter = threading.Thread(target=watch, args=(process,), daemon=True) if watch else None
        if waiter:
            waiter.start()
        try:
            stdout, stderr = process.communicate(timeout=timeout)
        except subprocess.TimeoutExpired:
            os.killpg(process.pid, signal.SIGKILL)
            stdout, stderr = process.communicate()
        return {'code': process.returncode, 'stdout': stdout.decode(errors='replace'),
                'stderr': stderr.decode(errors='replace')[-600:],
                'seconds': round(time.perf_counter() - began, 3)}

    def states(self):
        listed = self.run('list')['stdout'].splitlines()
        return [line.split(' ', 2)[1] for line in listed if line.strip()]

    def leftovers(self, keep):
        return sorted(p.name for p in self.out.iterdir() if p.name not in keep)


def file_sha256(path):
    if not path.is_file():
        return None
    with path.open('rb') as src:
        return hashlib.file_digest(src, 'sha256').hexdigest()


def peak_rss(pid, peak, stop):
    status = Path(f'/proc/{pid}/status')
    while not stop.is_set():
        try:
            for line in status.read_text().splitlines():
                if line.startswith('VmHWM:'):
                    peak[0] = max(peak[0], int(line.split()[1]) * 1024)
        except OSError:
            return
        stop.wait(0.05)


def disk_peak(path, peak, stop):
    base = shutil.disk_usage(path).used
    while not stop.is_set():
        peak[0] = max(peak[0], shutil.disk_usage(path).used - base)
        stop.wait(0.25)


def metered(work, *args, kill_after=None, served=None, **kw):
    rss, disk, stop = [0], [0], threading.Event()
    killed = [False]

    def watch(process):
        threading.Thread(target=peak_rss, args=(process.pid, rss, stop), daemon=True).start()
        while kill_after is not None and process.poll() is None:
            if served() >= kill_after:
                os.killpg(process.pid, signal.SIGKILL)
                killed[0] = True
                return
            time.sleep(0.02)

    sampler = threading.Thread(target=disk_peak, args=(work.root, disk, stop), daemon=True)
    sampler.start()
    result = work.run(*args, watch=watch, **kw)
    stop.set()
    sampler.join()
    return result | {'peak_rss_bytes': rss[0], 'peak_disk_bytes': disk[0], 'killed': killed[0]}


def published(work, name, body, digest, result):
    path = work.out / name
    actual = file_sha256(path)
    return result | {'expected_sha256': digest, 'actual_sha256': actual, 'size': body.size,
                     'published_size': path.stat().st_size if path.is_file() else None,
                     'states': work.states(), 'leftovers': work.leftovers({name})}


def large(binary, root, server, size, connections):
    body = Body('large', size)
    digest = body.sha256()
    work = Workspace(binary, root, 'large')
    url = server.add('large.bin', body)
    work.run('add', url, '--output', str(work.out / 'large.bin'), '--sha256', digest)
    result = metered(work, 'start', '--connections', str(connections), timeout=3600)
    result = published(work, 'large.bin', body, digest, result)
    result['requests'] = len(server.resource('large.bin').log)
    result['mib_per_s'] = round(size / BLOCK / max(result['seconds'], 1e-9), 1)
    result['ok'] = result['code'] == 0 and result['actual_sha256'] == digest and \
        result['states'] == ['Completed'] and not result['leftovers']
    return result


def interrupted(binary, root, server, size, connections):
    body = Body(f'resume-{connections}', size)
    digest = body.sha256()
    name = f'resume{connections}.bin'
    work = Workspace(binary, root, f'resume{connections}')
    url = server.add(name, body)
    resource = server.resource(name)
    work.run('add', url, '--output', str(work.out / name), '--sha256', digest)
    first = metered(work, 'start', '--connections', str(connections),
                    kill_after=size * 2 // 5, served=lambda: resource.served)
    before, requests = resource.served, len(resource.log)
    second = metered(work, 'start', '--connections', str(connections))
    resumed = [r for r, _ in resource.log[requests:] if r and not r.startswith('bytes=0-')]
    result = published(work, name, body, digest, {'first': first, 'second': second})
    result |= {'served_before_kill': before, 'served_after_restart': resource.served - before,
               'resumed_ranges': len(resumed), 'first_resumed_range': resumed[:1]}
    result['ok'] = first['killed'] and second['code'] == 0 and result['actual_sha256'] == digest \
        and result['states'] == ['Completed'] and resource.served - before < size and bool(resumed)
    return result


def concurrent(binary, root, server, count, size):
    work = Workspace(binary, root, 'concurrent')
    bodies, links = {}, []
    for index in range(count):
        name = f'c{index:02}.bin'
        bodies[name] = Body(name, size + index * 4099)
        links.append(server.add(name, bodies[name]))
    process = subprocess.run(work.command('grab', '-'), cwd=work.out, input=''.join(
        f'{link}\n' for link in links).encode(), capture_output=True, timeout=120)
    work.run('add-links', 'all')
    result = metered(work, 'start', '--jobs', str(count), '--per-host', str(count))
    mismatched = [n for n, b in bodies.items() if file_sha256(work.out / n) != b.sha256()]
    states = work.states()
    result |= {'grab_code': process.returncode, 'files': count, 'states': states,
               'mismatched': mismatched, 'leftovers': work.leftovers(set(bodies))}
    result['ok'] = result['code'] == 0 and states.count('Completed') == count and not mismatched \
        and not result['leftovers']
    return result


FAULTS = {
    'unavailable_retried': (('unavailable',), True, (), True),
    'truncated_then_restart': (('truncate',), True, (), True),
    'stall_timeout_then_restart': (('stall',), True, ('--stall-timeout', '1'), True),
    'validator_changed': (('etag-change',), True, (), False),
    'wrong_digest': ((), False, (), False),
    'missing_resource': ((), True, (), False),
}


def fault(binary, root, server, label, size):
    faults, honest, extra, recoverable = FAULTS[label]
    body = Body(label, size)
    digest = body.sha256()
    work = Workspace(binary, root, label)
    url = server.add(label, body, faults)
    if label == 'missing_resource':
        url += '-absent'
    claimed = digest if honest else hashlib.sha256(b'wrong').hexdigest()
    work.run('add', url, '--output', str(work.out / 'f.bin'), '--sha256', claimed)
    runs = [work.run('start', '--retry-window', '2', *extra, timeout=120)]
    if runs[0]['code'] and recoverable:
        work.run('resume', '1')
        runs.append(work.run('start', *extra, timeout=120))
    result = published(work, 'f.bin', body, digest, {'runs': [
        {k: r[k] for k in ('code', 'seconds', 'stderr')} for r in runs]})
    result['requests'] = len(server.resource(label).log)
    result['injected'] = server.resource(label).faults
    if recoverable:
        result['ok'] = runs[-1]['code'] == 0 and result['actual_sha256'] == digest
    else:
        result['ok'] = runs[-1]['code'] != 0 and result['actual_sha256'] is None \
            and result['states'] != ['Completed']
    result['ok'] = result['ok'] and all(result['injected'].values())
    return result


def packaging(binary, root, server):
    work = Workspace(binary, root, 'packaging')
    version = work.run('--help', timeout=30)
    body = Body('package', 3 * BLOCK + 1)
    digest = body.sha256()
    url = server.add('package.bin', body)
    run = work.run('download', url, '--output', str(work.out / 'p.bin'), '--sha256', digest)
    actual = file_sha256(work.out / 'p.bin')
    return {'binary': str(binary), 'binary_bytes': binary.stat().st_size,
            'help_code': version['code'], 'download_code': run['code'],
            'actual_sha256': actual, 'ok': version["code"] == 0 and run["code"] == 0 and actual == digest}


SCENARIOS = ('packaging', 'faults', 'concurrent', 'resume', 'large')


def execute(options, root, server):
    report = {}
    if 'packaging' in options.only:
        report['packaging'] = packaging(options.binary, root, server)
    if 'faults' in options.only:
        report['faults'] = {k: fault(options.binary, root, server, k, 2 * BLOCK + 4097) for k in FAULTS}
    if 'concurrent' in options.only:
        report['concurrent'] = concurrent(options.binary, root, server, options.concurrent, 3 * BLOCK)
    if 'resume' in options.only:
        report['resume'] = [interrupted(options.binary, root, server, options.resume_mib * BLOCK, n)
                            for n in (1, 4)]
    if 'large' in options.only:
        report['large'] = large(options.binary, root, server, int(options.large_gib * GIB) + 4097,
                                options.connections)
    return report


def verdicts(report):
    for key, value in report.items():
        if isinstance(value, list):
            yield from ((f'{key}[{i}]', v['ok']) for i, v in enumerate(value))
        elif 'ok' in value:
            yield key, value['ok']
        else:
            yield from ((f'{key}.{k}', v['ok']) for k, v in value.items())


def main():
    parser = argparse.ArgumentParser(description='Offline end-to-end reliability harness for jd-cli.')
    parser.add_argument('binary', type=Path)
    parser.add_argument('--only', nargs='+', choices=SCENARIOS, default=list(SCENARIOS))
    parser.add_argument('--large-gib', type=float, default=4.25)
    parser.add_argument('--connections', type=int, default=4)
    parser.add_argument('--resume-mib', type=int, default=256)
    parser.add_argument('--concurrent', type=int, default=8)
    parser.add_argument('--scratch', type=Path, default=None)
    parser.add_argument('--report', type=Path, default=None)
    options = parser.parse_args()
    options.binary = options.binary.resolve(strict=True)
    needed = int((options.large_gib * GIB + 4097) * 3.5) if 'large' in options.only else GIB
    with tempfile.TemporaryDirectory(prefix='jd-e2e-', dir=options.scratch) as tmp:
        free = shutil.disk_usage(tmp).free
        if free < needed:
            parser.error(f'need {needed} free bytes in scratch, have {free}')
        with Server() as server:
            report = execute(options, Path(tmp), server)
    results = dict(verdicts(report))
    text = json.dumps(report | {'verdicts': results}, indent=1, sort_keys=True)
    if options.report:
        options.report.write_text(text + '\n')
    print(text)
    print('e2e passed' if all(results.values()) else 'e2e FAILED')
    return 0 if all(results.values()) else 1


if __name__ == '__main__':
    sys.exit(main())
