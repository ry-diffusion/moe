import http.server,sys
class H(http.server.SimpleHTTPRequestHandler):
    def end_headers(self):
        self.send_header("Cross-Origin-Opener-Policy","same-origin")
        self.send_header("Cross-Origin-Embedder-Policy","require-corp")
        super().end_headers()
http.server.test(H,port=int(sys.argv[1]) if len(sys.argv)>1 else 8099,bind="127.0.0.1")
