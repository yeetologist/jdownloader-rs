import http.server, socketserver, sys, time, threading
SIZE = int(sys.argv[1]); DELAY = float(sys.argv[2])
DATA = bytes((ord('a') + i % 26) for i in range(SIZE))
LOG = []
class H(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *a): pass
    def do_GET(self):
        time.sleep(DELAY)
        r = self.headers.get("Range")
        LOG.append(r or "-")
        common = [("Content-Type","application/octet-stream"),("Accept-Ranges","bytes"),("ETag",'"v1"'),("Last-Modified","Mon, 01 Jan 2024 00:00:00 GMT")]
        if r and r.startswith("bytes="):
            a, b = r[6:].split("-")
            a = int(a); b = min(int(b), SIZE-1) if b else SIZE-1
            self.send_response(206)
            for k,v in common: self.send_header(k,v)
            self.send_header("Content-Range", f"bytes {a}-{b}/{SIZE}")
            self.send_header("Content-Length", str(b-a+1)); self.end_headers()
            self.wfile.write(DATA[a:b+1])
        else:
            self.send_response(200)
            for k,v in common: self.send_header(k,v)
            self.send_header("Content-Length", str(SIZE)); self.end_headers()
            self.wfile.write(DATA)
class S(socketserver.ThreadingMixIn, http.server.HTTPServer):
    daemon_threads = True
s = S(("127.0.0.1", 0), H)
print(s.server_address[1], flush=True)
threading.Thread(target=s.serve_forever, daemon=True).start()
sys.stdin.read()
print("REQUESTS", len(LOG), "first", LOG[:2], "sizes", sorted({(lambda a,b: (int(b) if b else SIZE-1)-int(a)+1)(*r[6:].split("-")) for r in LOG if r.startswith("bytes=")}), flush=True)
