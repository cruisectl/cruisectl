import http.server, json, sys
port, log_file, steps = int(sys.argv[1]), sys.argv[2], json.load(open(sys.argv[3]))
log = open(log_file, 'a')
class H(http.server.BaseHTTPRequestHandler):
    protocol_version = 'HTTP/1.0'
    def do(self, b=b''):
        try: body = json.loads(b) if b else None
        except Exception: body = None
        say = [self.command, self.path]
        if body and '/v1/messages' in self.path and 'count' not in self.path:
            n = 0
            for m in body.get('messages', []):
                c = m.get('content')
                for part in c if isinstance(c, list) else []:
                    if part.get('type') == 'tool_result':
                        n += 1; last = part
            main = bool(body.get('tools')) and len(body['tools']) > 3
            say += ['tools %d' % len(body.get('tools') or []), 'results %d' % n, 'model %s' % body.get('model')]
            if n and main: say += ['error=%s' % last.get('is_error'), json.dumps(last.get('content'))[:900]]
            if main and n == 0:
                import re
                text = json.dumps(body)
                say += [text[max(0, m.start() - 60):m.end() + 60] for m in re.finditer('(?i)git repository|gitStatus|current branch', text)][:6]
            if main and n == 0: say += [sorted(t['name'] for t in body['tools'])]
            part, delta, stop = {'type': 'text', 'text': ''}, {'type': 'text_delta', 'text': 'ALL DONE HERE' if main else 'Hello'}, 'end_turn'
            if main and n < len(steps):
                name, value = steps[n]
                part = {'type': 'tool_use', 'id': 'toolu_%d' % n, 'name': name, 'input': {}}
                delta, stop = {'type': 'input_json_delta', 'partial_json': json.dumps(value)}, 'tool_use'
            usage = {'input_tokens': 1, 'output_tokens': 1}
            ev = [('message_start', {'message': {'id': 'msg_%d' % n, 'type': 'message', 'role': 'assistant', 'model': body.get('model', 'x'), 'content': [], 'stop_reason': None, 'stop_sequence': None, 'usage': usage}}),
                  ('content_block_start', {'index': 0, 'content_block': part}), ('content_block_delta', {'index': 0, 'delta': delta}),
                  ('content_block_stop', {'index': 0}), ('message_delta', {'delta': {'stop_reason': stop, 'stop_sequence': None}, 'usage': {'output_tokens': 2}}), ('message_stop', {})]
            self.send_response(200); self.send_header('content-type', 'text/event-stream'); self.end_headers()
            for k, d in ev: self.wfile.write(('event: %s\ndata: %s\n\n' % (k, json.dumps({'type': k, **d}))).encode())
        else:
            self.send_response(404); self.send_header('content-length', '2'); self.end_headers()
            if self.command != 'HEAD': self.wfile.write(b'{}')
        log.write(json.dumps(say) + '\n'); log.flush()
    def do_GET(self): self.do()
    def do_HEAD(self): self.do()
    def do_POST(self): self.do(self.rfile.read(int(self.headers.get('content-length') or 0)))
    def log_message(self, *a): pass
http.server.ThreadingHTTPServer(('127.0.0.1', port), H).serve_forever()
