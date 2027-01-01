import http.server, json, ssl, sys, threading, time
start = time.time()
port, log_file, steps, pem = int(sys.argv[1]), sys.argv[2], json.load(open(sys.argv[3])), sys.argv[4]
log, n, lock = open(log_file, 'a'), [0], threading.Lock()
def say(*what):
    with lock: log.write(json.dumps(['%.1f s' % (time.time() - start), *what]) + '\n'); log.flush()
def unpacked(b, kind):
    if kind != 'zstd': return b
    try:
        from compression import zstd
        return zstd.decompress(b)
    except Exception as e: return b'{}'
class H(http.server.BaseHTTPRequestHandler):
    protocol_version = 'HTTP/1.1'
    def log_message(self, *a): pass
    def send(self, code, kind, b):
        self.send_response(code); self.send_header('content-type', kind); self.send_header('content-length', str(len(b))); self.end_headers(); self.wfile.write(b)
    def do_GET(self):
        up = self.headers.get('upgrade'); say('GET', self.path, up or '')
        self.send(426 if up else 404, 'application/json', b'{}')
    def do_POST(self):
        b = self.rfile.read(int(self.headers.get('content-length') or 0))
        kind = self.headers.get('content-encoding')
        if not self.path.endswith('/responses'):
            say('POST', self.path, len(b)); return self.send(404, 'application/json', b'{}')
        try: body = json.loads(unpacked(b, kind))
        except Exception: body = {}
        outs = [x for x in body.get('input', []) if 'output' in x.get('type', '')]
        aside = bool((body.get('text') or {}).get('format'))
        if aside: i, e = 99, {'type': 'message', 'content': [{'type': 'output_text', 'text': '{"title": "Look"}'}]}
        else:
            with lock: i = n[0]; n[0] += 1
            e = steps[i % len(steps)]
        if aside: say('aside', list(body), json.dumps(body.get('text'))[:200], len(body.get('tools') or []))
        say('POST', i, kind or '', len(b), body.get('model'), 'outputs %d' % len(outs), json.dumps(outs[-1]['output'])[:900] if outs else '', 'next', json.dumps(e)[:80])
        it = dict(e, id='i%d' % i)
        if it['type'] == 'message': it.update(role='assistant', status='completed')
        else: it['call_id'] = 'c%d' % i
        use = {"input_tokens": 10, "input_tokens_details": {"cached_tokens": 0}, "output_tokens": 5, "output_tokens_details": {"reasoning_tokens": 0}, "total_tokens": 15}
        ev = [{"type": "response.created", "response": {"id": "r%d" % i}}, {"type": "response.output_item.done", "output_index": 0, "item": it},
              {"type": "response.completed", "response": {"id": "r%d" % i, "object": "response", "created_at": 1, "model": "x", "status": "completed", "output": [it], "usage": use}}]
        self.send(200, 'text/event-stream', b''.join(('event: %s\ndata: %s\n\n' % (e['type'], json.dumps(e))).encode() for e in ev))
class S(http.server.ThreadingHTTPServer):
    def handle_error(self, *a): say('broken', str(sys.exc_info()[1])[:120])
s = S(('127.0.0.1', port), H)
if pem != '-':
    c = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER); c.load_cert_chain(pem)
    s.socket = c.wrap_socket(s.socket, server_side=True, do_handshake_on_connect=False)
say('ready'); s.serve_forever()
