import hashlib
import unittest
import urllib.error
import urllib.request

if __package__:
    from . import e2e
else:
    import e2e


def fetch(url, **headers):
    with urllib.request.urlopen(urllib.request.Request(url, headers=headers), timeout=10) as reply:
        return reply.status, dict(reply.headers), reply.read()


class BodyTests(unittest.TestCase):
    def test_chunks_match_whole_body(self):
        body = e2e.Body('t', 3 * e2e.BLOCK + 5)
        whole = b''.join(body.chunks(0, body.size - 1))
        self.assertEqual(len(whole), body.size)
        self.assertEqual(hashlib.sha256(whole).hexdigest(), body.sha256())
        for first, last in ((0, 0), (5, e2e.BLOCK + 3), (e2e.BLOCK - 1, body.size - 1)):
            self.assertEqual(b''.join(body.chunks(first, last)), whole[first:last + 1])

    def test_blocks_differ(self):
        body = e2e.Body('t', 2 * e2e.BLOCK)
        self.assertNotEqual(body.block(0), body.block(1))


class FixtureTests(unittest.TestCase):
    def test_ranges_validators_and_faults(self):
        body = e2e.Body('f', e2e.BLOCK + 9)
        whole = b''.join(body.chunks(0, body.size - 1))
        with e2e.Server() as server:
            url = server.add('a', body)
            status, headers, data = fetch(url)
            self.assertEqual((status, data), (200, whole))
            etag = headers['ETag']
            status, headers, data = fetch(url, Range='bytes=10-19', **{'If-Range': etag})
            self.assertEqual((status, data, headers['Content-Range']),
                             (206, whole[10:20], f'bytes 10-19/{body.size}'))
            status, _, data = fetch(url, Range='bytes=10-19', **{'If-Range': '"stale"'})
            self.assertEqual((status, len(data)), (200, body.size))
            flaky = server.add('b', body, ('unavailable',))
            for _ in range(2):
                with self.assertRaises(urllib.error.HTTPError) as error:
                    fetch(flaky)
                error.exception.close()
            self.assertEqual(fetch(flaky)[0], 200)
            self.assertEqual(len(server.resource('b').log), 3)
            short = server.add('c', body, ('truncate',))
            with self.assertRaises(Exception):
                fetch(short)
            self.assertEqual(fetch(short)[2], whole)


if __name__ == '__main__':
    unittest.main()
