#!/usr/bin/env python3
"""Run from the repo root after copying build-wasm/daw_spike.* into web/public/spike/. Static server with the COOP/COEP headers the engine needs (cross-origin isolation)."""
import functools, http.server, sys
class H(http.server.SimpleHTTPRequestHandler):
    def end_headers(self):
        self.send_header('Cross-Origin-Opener-Policy', 'same-origin')
        self.send_header('Cross-Origin-Embedder-Policy', 'require-corp')
        self.send_header('Cache-Control', 'no-store')
        super().end_headers()
port = int(sys.argv[1]) if len(sys.argv) > 1 else 8080
http.server.ThreadingHTTPServer(('127.0.0.1', port), functools.partial(H, directory=sys.argv[2] if len(sys.argv) > 2 else 'web/public/spike')).serve_forever()
