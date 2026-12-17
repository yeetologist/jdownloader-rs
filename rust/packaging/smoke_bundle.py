import argparse
import hashlib
import subprocess
import sys
import tarfile
import tempfile
import zipfile
from pathlib import Path

TOOLS = Path(__file__).resolve().parent.parent / 'tools'


def verify(archive):
    expected = archive.with_name(archive.name + '.sha256').read_text().split()
    with archive.open('rb') as src:
        digest = hashlib.file_digest(src, 'sha256').hexdigest()
    if expected != [digest, archive.name]:
        raise SystemExit(f'checksum mismatch for {archive.name}')


def extract(archive, dest):
    if archive.suffix == '.zip':
        with zipfile.ZipFile(archive) as data:
            data.extractall(dest)
    else:
        with tarfile.open(archive) as data:
            data.extractall(dest, filter='data')
    (root,) = dest.iterdir()
    return root


def smoke(root, jobs):
    suffix = '.exe' if (root / 'jd-cli.exe').exists() else ''
    cli, desktop = root / f'jd-cli{suffix}', root / f'jd-desktop{suffix}'
    for name in ('README.md', 'LICENSE.txt', 'THIRD-PARTY.txt', 'BUILD.txt'):
        if not (root / name).is_file():
            raise SystemExit(f'missing {name}')
    with tempfile.TemporaryDirectory() as tmp:
        result = subprocess.run([str(desktop), 'unexpected'], cwd=tmp, capture_output=True, timeout=60)
        if result.returncode == 0 or b'panicked' in result.stderr.lower():
            raise SystemExit(f'jd-desktop argument check failed: {result}')
        state, out = Path(tmp) / 'state', Path(tmp) / 'out'
        out.mkdir()
        subprocess.run([str(cli), '--state', str(state), 'add', 'http://127.0.0.1:9/a.bin',
                        '--output', str(out / 'a.bin')], check=True, timeout=60)
        listed = subprocess.run([str(cli), '--state', str(state), 'list'], check=True,
                                capture_output=True, timeout=60).stdout
        if not listed.startswith(b'1 Queued '):
            raise SystemExit(f'unexpected list output: {listed!r}')
    subprocess.run([sys.executable, '-B', str(TOOLS / 'stress.py'), str(cli), '--jobs', str(jobs),
                    '--parallel', '8', '--repeat', '2'], check=True, timeout=1800)


def main():
    parser = argparse.ArgumentParser(description='Verify, extract and exercise a portable bundle offline.')
    parser.add_argument('archive', type=Path)
    parser.add_argument('--jobs', type=int, default=100)
    options = parser.parse_args()
    verify(options.archive)
    with tempfile.TemporaryDirectory() as tmp:
        smoke(extract(options.archive, Path(tmp)), options.jobs)
    print(f'bundle smoke passed: {options.archive.name}')


if __name__ == '__main__':
    main()
