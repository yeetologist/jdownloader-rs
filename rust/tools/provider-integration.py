import http.server
import json
from pathlib import Path
import re
import runpy
import shutil
import subprocess as sp
import sys
import tempfile
import threading
import time
from urllib.parse import parse_qs, urlsplit


PERF = runpy.run_path(str(Path(__file__).with_name('desktop-perf.py')))
FIXTURES = Path(__file__).resolve().parents[1] / 'fixtures'
TEXT = '''https://uploadrar.com/urfile000001
https://katfile.biz/kffile000001
https://katfile.com/users/synthuser
https://lulu.st/lufile000001
https://drive.google.com/file/d/SynthDriveFile01/view
https://mediafire.com/file/synthfile000001
https://k2s.cc/file/aaa1111111111
https://turbobit.net/PremOnly0001.html
https://rapidgator.net/file/11111111111111111111111111111111
https://kvs-demo.com/video/422/crypted-demo/
https://streamcash.to/watch/AbCd123456
https://my3cloud.com/e/guard1234567'''
DATA = bytes(range(256)) * 32768
RULES = {'schema_version': 2, 'deny_filters': [{'name': 'Tiny', 'id': 'tiny',
         'enabled': True, 'conditions': {'size': {'op': 'max', 'bytes': 1000}}}],
         'packagizer': [{'name': 'Set priority', 'id': 'priority', 'enabled': True,
                         'conditions': {'filename': {'op': 'contains', 'pattern': 'resume'}},
                         'action': {'priority': 'high'}}]}


class Site(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, data, mime='text/html', code=200, extra=None):
        if isinstance(data, dict):
            data, mime = json.dumps(data).encode(), 'application/json'
        self.send_response(code)
        self.send_header('Content-Type', mime)
        self.send_header('Content-Length', str(len(data)))
        self.send_header('Connection', 'close')
        for k, v in (extra or {}).items():
            self.send_header(k, v)
        self.end_headers()
        try:
            if len(data) >= 65536:
                for pos in range(0, len(data), 65536):
                    self.wfile.write(data[pos:pos+65536])
                    time.sleep(.018)
            else:
                self.wfile.write(data)
        except OSError:
            pass

    def payload(self):
        extra = {'ETag': '"synth"', 'Accept-Ranges': 'bytes',
                 'Content-Disposition': 'attachment; filename="resume.bin"'}
        match = re.fullmatch(r'bytes=(\d+)-(\d*)', self.headers.get('Range', ''))
        if not match:
            return self.reply(DATA, 'application/octet-stream', 200, extra)
        start, end = match.groups()
        start = int(start)
        end = min(int(end or len(DATA)), len(DATA) - 1)
        self.server.ranges.append(start)
        extra['Content-Range'] = f'bytes {start}-{end}/{len(DATA)}'
        return self.reply(DATA[start:end+1], 'application/octet-stream', 206, extra)

    def do_GET(self):
        route = urlsplit(self.path)
        p = route.path
        self.server.calls.append(p)
        if p == '/file/' + '1'*32:
            return self.payload()
        if p == '/uc':
            return self.reply({'fileName': 'drive.bin', 'sizeBytes': len(DATA),
                               'downloadUrl': 'https://drive.usercontent.google.com/download?id=SynthDriveFile01',
                               'scanResult': 'CLEAN_FILE'})
        if p == '/api/1.5/file/get_info.php':
            return self.reply({'response': {'result': 'Success', 'file_info': {
                'quickkey': 'synthfile000001', 'filename': 'mf.bin', 'size': str(len(DATA)) if isinstance(self, RecoverySite) else '512',
                'privacy': 'public', 'password_protected': 'no'}}})
        if p == '/api/v2/getfilesinfo':
            return self.reply({'status': 'success', 'code': 200, 'files': [{
                'id': 'aaa1111111111', 'name': 'api.bin', 'size': len(DATA),
                'is_available': True, 'is_folder': False, 'access': 'public'}]})
        if p == '/api/download/info':
            return self.reply({'file': {'id': 'PremOnly0001', 'name': 'prem.bin', 'size': 4096},
                               'premiumOnlyDownload': True, 'freeDownloadSize': 1048576})
        if p.startswith('/get_file/'):
            return self.reply(bytes(1024), 'video/mp4')
        page = parse_qs(route.query).get('page', ['1'])[0]
        if p.startswith('/users/synthuser/77/'):
            name = {'1': 'kf_sub', '2': 'kf_sub_p2', '3': 'empty_fragment'}.get(page)
        else:
            name = {'/urfile000001': 'ur_landing', '/kffile000001': 'kf_landing',
                    '/users/synthuser': 'kf_users_p2' if page == '2' else 'kf_users',
                    '/lufile000001': 'lu_landing', '/d/lufile000001': 'lu_d'}.get(p)
        if name:
            return self.reply((FIXTURES / 'xfs' / (name+'.html')).read_bytes())
        name = {'/video/422/crypted-demo/': 'kvs_crypted.html', '/e/guard1234567': 'dood_turnstile.html',
                '/watch/AbCd123456': 'sc_watch.html', '/hls/AbCd123456/index.m3u8': 'sc_master.m3u8'}.get(p)
        if name:
            page = (FIXTURES / 'video' / name).read_bytes()
            if name == 'dood_turnstile.html':
                page += b"<div class='cf-turnstile'></div><video></video>'/pass_md5/synthetic'"
            return self.reply(page)
        self.reply(b'', code=404)

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get('Content-Length', 0)))
        if self.path.startswith('/users/'):
            self.path = urlsplit(self.path).path + '?' + body.decode('ascii')
        self.do_GET()


class Pages(Site):
    def do_GET(self):
        p = urlsplit(self.path)
        args = parse_qs(p.query)
        self.server.calls.append(p.path)
        if p.path.startswith('/users/limit'):
            child = p.path + '/next'
            return self.reply(f'<a href="{child}">next</a><a href="https://katfile.com/kfrow0000001/first.bin.html">one</a>'.encode())
        if p.path == '/downloadfolder/gridFile':
            if args['page'] == ['2']:
                return self.reply(b'', code=429, extra={'Retry-After': '90000'})
            return self.reply({'total': 2, 'records': 101, 'rows': [{'id': 'AbCdEf123456'}]*100})
        if p.path == '/api/1.5/folder/get_info.php':
            return self.reply({'response': {'result': 'Success', 'folder_info': {'name': 'Demo', 'file_count': '2'}}})
        if p.path == '/api/1.5/folder/get_content.php':
            if args['chunk'] == ['2']:
                return self.reply({'response': {'result': 'Error', 'error': 173}})
            return self.reply({'response': {'folder_content': {'more_chunks': 'yes', 'files': [
                {'quickkey': 'synthfile000001', 'filename': 'demo.bin', 'size': '512'}]}}})
        if p.path.startswith('/drive/folders/'):
            return self.reply(b'<title>Demo - Google Drive</title>"AIzaSySynthKey123456","AIzaSyOtherVal123456",null')
        if p.path.startswith('/drive/v2beta/files'):
            if 'pageToken' in args:
                return self.reply(b'', code=403)
            return self.reply({'nextPageToken': 'second', 'items': [
                {'kind': 'drive#file', 'id': 'SynthDriveFile01', 'title': 'drive.bin', 'fileSize': '128'}]})
        return self.reply(b'', code=404)

    def do_POST(self):
        params = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        if params['offset']:
            return self.reply(b'', code=403)
        return self.reply({'status': 'success', 'code': 200, 'name': 'Demo', 'files': [
            {'id': 'aaa1111111111', 'name': 'public.bin', 'is_folder': False, 'size': 512}]*50})


def partial_pages(cli):
    links = '''https://katfile.com/users/limit
https://drive.google.com/drive/folders/SynthDriveRoot01
https://mediafire.com/folder/root123456789
https://keep2share.cc/folder/ROOT111111111
https://turbobit.net/download/folder/100'''
    with tempfile.TemporaryDirectory() as home, http.server.ThreadingHTTPServer(('127.0.0.1', 0), Pages) as site:
        site.calls = []
        threading.Thread(target=site.serve_forever, daemon=True).start()
        env = {'PATH': '/usr/bin:/bin', 'HOME': home}
        for key in 'XFS GOOGLEDRIVE MEDIAFIRE K2S TURBOBIT'.split():
            env['JD_'+key+'_LOOPBACK_PORT'] = str(site.server_port)
        cmd = [cli, '--state', Path(home) / 'state']
        added = sp.run([*cmd, 'grab', '-', '--expand', '--json'], input=links, text=True, cwd=home, env=env,
                       capture_output=True, timeout=30)
        assert added.returncode == 1
        rows = json.loads(sp.check_output([*cmd, 'links', '--json'], cwd=home, env=env))['links']
        files = [r['route']['provider'] for r in rows if r['meta']['availability'] == 'online']
        failed = {r['route']['provider']: r['meta'].get('restriction') for r in rows if r['route']['kind'] == 'container'}
        count = sum(p.startswith('/users/limit') for p in site.calls)
        print('partial listings', files, failed, 'KatFile requests', count)
        assert count == 9 and len(files) == 5 and sorted(files) == sorted(failed)
        assert failed == {'katfile': 'unsupported', 'google_drive': 'private', 'mediafire': 'private',
                          'keep2share': 'private', 'turbobit': 'rate_limited'}
        site.shutdown()


class RecoverySite(Site):
    def do_GET(self):
        p = urlsplit(self.path).path
        if p == '/api/v2/geturl':
            return self.reply({'status': 'success', 'code': 200, 'url': 'https://dl1.k2s.cc/tmp/data'})
        if p == '/api/download/info':
            return self.reply({'file': {'id': 'AbCdEf123456', 'name': 'tb.bin', 'size': len(DATA)},
                               'premiumOnlyDownload': False, 'freeDownloadSize': len(DATA)})
        if p == '/api/download/free/init':
            return self.reply({'downloadUrl': 'https://dl1.turbobit.net/dl/tb.bin'})
        if p.startswith('/file/synthfile000001'):
            return self.reply(b'<a href="https://download101.mediafire.com/tmp/synthfile000001/mf.bin" id="downloadButton">DL</a>')
        if p.startswith(('/download', '/tmp/', '/dl/', '/get_file/', '/media/', '/d/k7synth', '/d/kfsynth', '/d/lusynth')):
            if self.server.throttle:
                self.server.calls.append('backoff')
                return self.reply(b'', code=429, extra={'Retry-After': '90000'})
            return self.payload()
        if p == '/e/abc123def456':
            return self.reply((FIXTURES / 'video/dood_embed.html').read_bytes())
        if p.startswith('/pass_md5/'):
            return self.reply((FIXTURES / 'video/dood_pass_my3.txt').read_bytes(), 'text/plain')
        if p == '/d/lufile000001_o':
            return self.reply((FIXTURES / 'xfs/lu_d_o.html').read_bytes())
        return super().do_GET()

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get('Content-Length', 0)))
        p = urlsplit(self.path).path
        if p in ('/urfile000001', '/kffile000001', '/d/lufile000001_o'):
            op = parse_qs(body.decode('ascii'))['op'][0]
            name = {'/urfile000001': 'ur', '/kffile000001': 'kf', '/d/lufile000001_o': 'lu'}[p]
            step = {'download1': 'dl2', 'download2': 'link', 'download_orig': 'link'}[op]
            return self.reply((FIXTURES / 'xfs' / f'{name}_{step}.html').read_bytes())
        self.do_GET()


class TransportSite(Site):
    def do_GET(self):
        if self.path.endswith('/high.m3u8'):
            return self.reply(b'#EXTM3U\n#EXTINF:1,\npiece.ts\n#EXT-X-ENDLIST\n', 'application/vnd.apple.mpegurl')
        if self.path.endswith('/piece.ts'):
            self.server.calls.append('segment')
            return self.reply(self.server.segment, 'video/mp2t')
        return super().do_GET()


def recover_hls(cli):
    with tempfile.TemporaryDirectory() as home, http.server.ThreadingHTTPServer(('127.0.0.1', 0), TransportSite) as site:
        root = Path(home)
        state, output = root / 'state', root / 'result.mp4'
        env = {'HOME': home, 'PATH': '/usr/bin:/bin', 'JD_VIDEO_LOOPBACK_PORT': str(site.server_port),
               'JD_FFMPEG': shutil.which('ffmpeg')}
        site.calls = []
        site.segment = sp.check_output([env['JD_FFMPEG'], '-v', 'error', '-f', 'lavfi', '-i',
                                        'testsrc2=size=1920x1080:rate=25:duration=1', '-c:v', 'mpeg2video',
                                        '-q:v', '2', '-f', 'mpegts', 'pipe:1'], cwd=root, env=env)
        threading.Thread(target=site.serve_forever, daemon=True).start()
        command = [cli, '--state', state]
        sp.run([*command, 'add', TEXT.splitlines()[10], '--output', output], cwd=root, env=env,
               timeout=30, capture_output=True, check=True)
        with PERF['child']([*command, 'start'], env, stdout=sp.DEVNULL, stderr=sp.DEVNULL) as child:
            PERF['wait'](lambda: any(p.stat().st_size > 65536 for p in state.rglob('segments.ts')), 15)
            assert child.poll() is None
            child.kill()
            child.wait()
        assert not output.exists()
        sp.run([*command, 'start'], cwd=root, env=env, timeout=30, capture_output=True, check=True)
        assert site.calls.count('segment') == 2
        info = sp.check_output([shutil.which('ffprobe'), '-v', 'error', '-show_entries', 'stream=width,height,nb_frames',
                                '-of', 'json', output], cwd=root, env=env)
        stream, = json.loads(info)['streams']
        assert (stream['width'], stream['height'], int(stream['nb_frames'])) == (1920, 1080, 25)
        print('streamcash restarted static HLS from scratch, remux verified 25 synthetic frames')
        site.shutdown()


def restart(cli, env, site, provider, url):
    with tempfile.TemporaryDirectory() as home:
        root = Path(home)
        state, output = root / 'state', root / 'result.bin'
        env = dict(env, HOME=home)

        def run(*args):
            proc = sp.run([cli, '--state', state, *args], env=env, cwd=root, capture_output=True, text=True, timeout=40)
            if proc.returncode:
                raise RuntimeError(provider, args[0], proc.returncode)
            return proc.stdout

        site.ranges.clear()
        site.throttle = provider == 'cooldown'
        run('add', url, '--output', output)
        if site.throttle:
            run('start', '--defer')
            wait, = json.loads(run('waits', '--json'))['waits']
            print(provider, wait['scope'], wait['remaining_secs'])
            assert wait['scope'] == 'host' and wait['remaining_secs'] > 89900
            refused = sp.run([cli, '--state', state, 'resume', '1'], env=env, cwd=root, capture_output=True, timeout=30)
            assert refused.returncode == 1
            assert json.loads(run('waits', '--json'))['waits'][0]['until_ms'] == wait['until_ms']
            run('start', '--defer')
            assert site.calls.count('backoff') == 1 and not output.exists()
            return
        with PERF['child']([cli, '--state', state, 'start'], env, stdout=sp.DEVNULL, stderr=sp.DEVNULL) as child:
            def interrupted():
                if child.poll() is not None:
                    raise RuntimeError(provider, child.returncode)
                return any(p.stat().st_size >= 2621440 for p in root.rglob('*') if p.is_file() and
                           (p.suffix == '.part' or state not in p.parents) and p != output)
            PERF['wait'](interrupted, 30)
            child.kill()
            child.wait()
        assert not output.exists()
        site.ranges.clear()
        run('start')
        assert output.read_bytes() == DATA
        if provider == 'katfile':
            assert not site.ranges
        else:
            assert len(site.ranges) >= 2 and site.ranges[1] > 0, (provider, site.ranges)
        assert 'Completed' in run('list')
        print(provider, 'recovered', len(DATA), 'ranges', site.ranges)


def recovery_matrix(cli):
    inputs = TEXT.splitlines()
    cases = {'cooldown': inputs[6], 'keep2share': inputs[6], 'turbobit': 'https://turbobit.net/AbCdEf123456.html',
             'googledrive': inputs[4], 'mediafire': inputs[5], 'kvs': inputs[9],
             'my3cloud': 'https://my3cloud.com/e/abc123def456', 'uploadrar': inputs[0],
             'lulustream': inputs[3], 'katfile': inputs[1]}
    with http.server.ThreadingHTTPServer(('127.0.0.1', 0), RecoverySite) as site:
        site.ranges, site.calls = [], []
        threading.Thread(target=site.serve_forever, daemon=True).start()
        env = {'PATH': '/usr/bin:/bin'}
        for key in 'XFS VIDEO RAPIDGATOR GOOGLEDRIVE MEDIAFIRE K2S TURBOBIT'.split():
            env['JD_'+key+'_LOOPBACK_PORT'] = str(site.server_port)
        for provider, url in cases.items():
            restart(cli, env, site, provider, url)
        site.shutdown()


def send_batch(screen, text=TEXT):
    def click(x, y):
        screen.move(x, y)
        time.sleep(.12)
        screen.send()
        time.sleep(.35)

    def modifier(code, down):
        screen.test.XTestFakeKeyEvent(screen.d, code, int(down), 0)
        screen.x.XFlush(screen.d)
        time.sleep(.025)

    time.sleep(1.4)
    click(235, 136)
    click(70, 216)
    for char in text:
        shift = char.isupper() or char == ':'
        if shift:
            modifier(50, True)
        key = ord(char.lower()) if char != '\n' else 0xff0d
        code = screen.x.XKeysymToKeycode(screen.d, key)
        assert code > 5
        screen.send(code)
        time.sleep(.009)
        if shift:
            modifier(50, False)
    time.sleep(.5)
    modifier(37, True)
    screen.send(36)
    modifier(37, False)


class BlockingFolder(Site):
    def do_GET(self):
        self.server.started.set()
        self.server.release.wait(15)
        self.reply((FIXTURES / 'xfs/kf_users.html').read_bytes())


def cancel_crawl(cli, desktop):
    with tempfile.TemporaryDirectory() as tmp, http.server.ThreadingHTTPServer(('127.0.0.1', 0), BlockingFolder) as site:
        site.started, site.release = threading.Event(), threading.Event()
        threading.Thread(target=site.serve_forever, daemon=True).start()
        root = Path(tmp)
        state = root / 'state'
        command = [cli, '--state', state]
        with PERF['session'](root) as (env, screen):
            env.update(JD_CLI=str(cli), JD_XFS_LOOPBACK_PORT=str(site.server_port))
            sp.run([*command, 'grab', '-'], input=TEXT.splitlines()[0], text=True, cwd=root, env=env,
                   capture_output=True, check=True, timeout=20)
            assert not site.started.is_set()
            with PERF['child']([desktop, '--state', state], env, stdout=sp.DEVNULL, stderr=sp.DEVNULL) as app:
                send_batch(screen, TEXT.splitlines()[2])
                assert site.started.wait(12)
                time.sleep(.6)
                pixels = screen.pixels(1330, 380, 100, 40)
                points = [(i // 4 % 100, i // 400) for i in range(0, len(pixels), 4)
                          if pixels[i+2] > 140 and pixels[i+2] - max(pixels[i], pixels[i+1]) > 64]
                assert len(points) > 100, len(points)
                x, y = (sum(axis) // len(axis) for axis in zip(*points))
                screen.move(1330+x, 380+y)
                time.sleep(.15)
                screen.send()
                PERF['wait'](lambda: PERF['pixel_diff'](pixels, screen.pixels(1330, 380, 100, 40)) > 1000)
                time.sleep(.6)
                site.release.set()
                time.sleep(1.5)
                assert app.poll() is None
                rows = json.loads(sp.check_output([*command, 'links', '--json'], cwd=root, env=env))['links']
                assert len(rows) == 1 and rows[0]['route']['provider'] == 'uploadrar'
                assert not sp.check_output([*command, 'list'], cwd=root, env=env).strip()
        site.shutdown()
        print('desktop cancelled blocked folder, saved row kept, queue empty')


def queue_selected(jd, screen):
    def click(x, y):
        screen.move(x, y)
        time.sleep(.15)
        screen.send()
        time.sleep(.4)

    click(250, 214)
    for char in 'rapidgator':
        screen.send(screen.x.XKeysymToKeycode(screen.d, ord(char)))
        time.sleep(.06)
    time.sleep(.4)
    click(400, 321)
    x, _ = PERF['locate_queue_selected'](screen)
    click(x, 976)
    PERF['wait'](lambda: 'Queued' in jd('list'), 15)
    rows = jd('list').splitlines()
    assert len(rows) == 1 and 'resume.bin' in rows[0]
    print('desktop search, select and queue one good row OK')


def recover(jd, root, state, site):
    jd('pause', '1')
    assert 'rapidgator' in jd('troubleshoot', '--json').lower()
    jd('resume', '1')
    partial = state / '1'
    with jd('daemon', background=True) as worker:
        PERF['wait'](lambda: sum(f.stat().st_size for f in partial.glob('**/*') if f.is_file()) > 2621440, 30)
        jd('limit', '2000000')
        assert 'Running' in jd('list')
        worker.kill()
        worker.wait()
    assert not (root / 'resume.bin').exists()
    print("staged ranges", site.ranges)
    site.ranges.clear()
    with jd('daemon', '--auto', background=True):
        PERF['wait'](lambda: 'Completed' in jd('list'), 60)
    print("restart ranges", site.ranges)
    assert len(site.ranges) >= 2 and site.ranges[1] > 0 and (root / 'resume.bin').read_bytes() == DATA
    assert 'rapidgator' in jd('history', '--json').lower()
    print('queue diagnostics + live limit + interruption + restart + range + exact bytes + history OK')


def verify(jd, site):
    rows = json.loads(jd('links', '--json'))['links']
    print('rows', len(rows), 'loopback calls', len(site.calls))
    for row in rows:
        m = row['meta'] or {}
        print(row['route']['provider'], m.get('availability'), m.get('restriction'), bool(m.get('variant')))
    assert len(rows) == 16 and len({r['route']['id'] for r in rows}) == 16
    assert {r['route']['provider'] for r in rows} == set('uploadrar katfile lulustream google_drive mediafire keep2share turbobit rapidgator kvs-demo streamcash my3cloud'.split())
    assert all(r['route']['backend'] == 'native' for r in rows)
    by = {r['route']['provider']: r for r in rows}
    assert by['my3cloud']['meta']['restriction'] == 'captcha'
    assert not any(p.startswith('/pass_md5/') for p in site.calls)
    assert by['turbobit']['meta']['restriction'] == 'premium'
    assert sum(r['meta']['availability']=='online' for r in rows) == 14
    assert '720' in by['kvs-demo']['meta']['variant']
    assert '1080' in by['streamcash']['meta']['variant']
    assert '1920' in by['lulustream']['meta']['variant']
    assert any('Sub' in (r['meta'].get('folder') or '') for r in rows)
    assert not jd('list').strip()
    assert 'Tiny' in jd('filtered')
    ident = str(by['rapidgator']['id'])
    assert re.search(r'priority=[1-9]', jd('check', ident))
    jd('grab', '-', data='https://rg.to/file/'+'1'*32+'\nhttps://uploadrar.net/urfile000001')
    assert len(json.loads(jd('links', '--json'))['links']) == len(rows)
    print('12-input single Add + nested + variants + partial + alias + post-check OK')


def main(cli, desktop):
    with tempfile.TemporaryDirectory() as tmp, http.server.ThreadingHTTPServer(('127.0.0.1', 0), Site) as site:
        site.ranges, site.calls = [], []
        threading.Thread(target=site.serve_forever, daemon=True).start()
        root = Path(tmp)
        state = root / 'state'
        state.mkdir()
        with PERF['session'](root) as (env, screen):
            env['JD_CLI'] = str(cli)
            for key in 'XFS VIDEO RAPIDGATOR GOOGLEDRIVE MEDIAFIRE K2S TURBOBIT'.split():
                env['JD_'+key+'_LOOPBACK_PORT'] = str(site.server_port)

            def jd(*args, data=None, background=False):
                cmd = [cli, '--state', state, *args]
                if background:
                    return PERF['child'](cmd, env, stdout=sp.DEVNULL, stderr=sp.DEVNULL)
                p = sp.run(cmd, input=data, env=env, cwd=root, capture_output=True, text=True, timeout=30)
                if p.returncode:
                    raise RuntimeError(args[0], p.returncode)
                return p.stdout

            (root / 'rules.json').write_text(json.dumps(RULES))
            jd('collection', 'import', 'rules.json')
            with PERF['child']([desktop, '--state', state], env, stdout=sp.DEVNULL, stderr=sp.DEVNULL) as app:
                send_batch(screen)
                PERF['wait'](lambda: (state / 'link_meta.db').exists(), 25)
                time.sleep(1.5)
                verify(jd, site)
                queue_selected(jd, screen)
                assert app.poll() is None
            recover(jd, root, state, site)
        site.shutdown()


if __name__ == '__main__':
    cli, *desktop = (Path(arg).resolve() for arg in sys.argv[1:])
    if desktop:
        main(cli, *desktop)
        cancel_crawl(cli, *desktop)
    partial_pages(cli)
    recovery_matrix(cli)
    recover_hls(cli)
