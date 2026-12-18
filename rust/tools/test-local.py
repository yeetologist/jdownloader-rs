#!/usr/bin/env python3
import argparse
import io
import os
import subprocess
import tempfile
import threading
import zipfile
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

RUST = Path(__file__).resolve().parents[1]
MESSAGE = b'Local download succeeded!\n'


class Sample(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path != '/sample.zip':
            self.send_error(404)
            return
        self.send_response(200)
        self.send_header('Content-Type', 'application/zip')
        self.send_header('Content-Length', str(len(self.server.payload)))
        self.end_headers()
        self.wfile.write(self.server.payload)


def launch(root, binaries, check):
    downloads = root / 'downloads'
    downloads.mkdir()
    state = ['--state', str(root / 'state')]
    cli, desktop = binaries
    env = dict(os.environ, JD_CLI=str(cli))
    print('Downloads:', downloads, flush=True)
    with ThreadingHTTPServer(('127.0.0.1', 0), Sample) as server:
        buf = io.BytesIO()
        with zipfile.ZipFile(buf, 'w') as archive:
            archive.writestr('hello.txt', MESSAGE)
        server.payload = buf.getvalue()
        url = f'http://127.0.0.1:{server.server_port}/sample.zip'
        subprocess.run([cli, *state, 'grab', '-'], cwd=downloads, input=url.encode(), check=True)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            if check:
                for args in (['add-links', 'all'], ['start', '--extract']):
                    subprocess.run([cli, *state, *args], cwd=downloads, check=True, timeout=60)
                if (downloads / 'sample' / 'hello.txt').read_bytes() != MESSAGE:
                    raise SystemExit('Extracted file differs from sample')
                print(MESSAGE.decode().strip())
            else:
                subprocess.run([desktop, *state], cwd=downloads, env=env, check=True)
        finally:
            server.shutdown()
            thread.join()


def main():
    parser = argparse.ArgumentParser(description='Launch JDownloader with an isolated queue and loopback sample.')
    parser.add_argument('--self-test', action='store_true', help='check download and extraction without opening a window')
    parser.add_argument('--bin-dir', type=Path, help='use a prebuilt pair instead of building with Cargo')
    args = parser.parse_args()
    binaries = []
    for name, cwd in [('jd-cli', RUST), ('jd-desktop', RUST / 'desktop')]:
        if args.bin_dir:
            directory = args.bin_dir.resolve()
        else:
            if not (args.self_test and name == 'jd-desktop'):
                subprocess.run(['cargo', 'build', '--locked', '--bin', name], cwd=cwd, check=True)
            directory = (cwd / os.environ.get('CARGO_TARGET_DIR', 'target') / 'debug').resolve()
        binaries.append(directory / (name + ('.exe' if os.name == 'nt' else '')))
    if args.self_test:
        with tempfile.TemporaryDirectory(prefix='jd-check-') as tmp:
            launch(Path(tmp), binaries, True)
    else:
        launch(Path(tempfile.mkdtemp(prefix='jd-preview-')), binaries, False)


if __name__ == '__main__':
    main()
