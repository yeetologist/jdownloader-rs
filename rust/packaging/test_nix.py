import configparser
import os
import shutil
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ElementTree
from pathlib import Path

HERE = Path(__file__).resolve().parent


def entry(path):
    parser = configparser.ConfigParser(interpolation=None)
    parser.optionxform = str
    parser.read_string(path.read_text(encoding='utf-8'))
    return parser['Desktop Entry']


def check_assets(share):
    desktop = share / 'applications/jd-desktop.desktop'
    fields = entry(desktop)
    assert fields['Type'] == 'Application', fields
    assert fields['Exec'] == 'jd-desktop' and fields['Icon'] == 'jd-desktop', fields
    assert fields['Terminal'] == 'false' and 'Network;' in fields['Categories'], fields
    icon = share / 'icons/hicolor/scalable/apps/jd-desktop.svg'
    assert ElementTree.parse(icon).getroot().tag.endswith('svg')
    if shutil.which('desktop-file-validate'):
        subprocess.run(['desktop-file-validate', str(desktop)], check=True)


def check_wrapper(desktop):
    wrapper = (desktop / 'bin/jd-desktop').read_text(errors='replace')
    if sys.platform.startswith('linux'):
        for library in ('libxkbcommon', 'wayland', 'libx11', 'libxcursor', 'vulkan-loader', 'libglvnd', 'fontconfig'):
            assert library in wrapper, library
    assert (desktop / 'bin/jd-cli').resolve().is_file()
    with tempfile.TemporaryDirectory() as tmp:
        env = {'PATH': os.environ.get('PATH', ''), 'HOME': tmp}
        result = subprocess.run([str(desktop / 'bin/jd-desktop'), 'unexpected'], cwd=tmp, env=env,
                                capture_output=True, timeout=30)
        assert result.returncode != 0 and b'Panicked' not in result.stderr, result


def check_media_wrapper(pkg, binary):
    wrapper = (pkg / 'bin' / binary).read_text(errors='replace')
    assert 'yt-dlp' in wrapper and 'ffmpeg' in wrapper, wrapper


def check_cli(cli):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        state = root / 'state'
        (root / 'out').mkdir()

        def run(*args):
            return subprocess.run([str(cli), '--state', str(state), *args], cwd=root,
                                  capture_output=True, check=True, timeout=30).stdout

        run('add', 'http://127.0.0.1:9/one.bin', '--output', str(root / 'out/one.bin'))
        assert run('list').startswith(b'1 Queued '), run('list')


def main():
    args = [Path(p) for p in sys.argv[1:]]
    desktop, cli = args[0], args[1]
    check_assets(desktop / 'share')
    check_wrapper(desktop)
    check_cli(cli / 'bin/jd-cli')
    check_cli(desktop / 'bin/jd-cli')
    if len(args) >= 4:
        desktop_media, cli_media = args[2], args[3]
        check_assets(desktop_media / 'share')
        check_media_wrapper(desktop_media, 'jd-desktop')
        check_media_wrapper(desktop_media, 'jd-cli')
        check_media_wrapper(cli_media, 'jd-cli')
        check_cli(cli_media / 'bin/jd-cli')
        check_cli(desktop_media / 'bin/jd-cli')
    print('nix package checks passed')


if __name__ == '__main__':
    main()
