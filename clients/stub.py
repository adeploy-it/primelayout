"""What the real API cannot be made to answer on demand, for the tests.

The first part of the path chooses the answer, so a test sets it as the
address of the service: http://127.0.0.1:PORT/busy, and so on.
"""

import json
import sys
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


class Stub(BaseHTTPRequestHandler):
    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        case, _, rest = self.path.lstrip("/").partition("/")
        if rest != "v1/render" or self.headers["Content-Type"] != "application/json":
            return self.fail(404, "request", f"wrong request to {self.path}")
        if case == "echo":  # the request itself, as if it were the report
            request = json.loads(body)
            kind = "text/html" if request["format"] == "html" else "application/pdf"
            headers = {k.lower(): v for k, v in self.headers.items()}
            return self.answer(
                200, kind, json.dumps({"headers": headers, "body": request})
            )
        if case == "busy":
            return self.fail(429, "limits", "slow down", {"Retry-After": "7"})
        if case == "gateway":
            return self.answer(502, "text/html", "<h1>Bad gateway</h1>")
        if case == "website":
            return self.answer(200, "text/plain", "hello")
        if case == "redirect":
            return self.answer(302, "text/plain", "", {"Location": "/echo/v1/render"})
        if case == "slow":
            time.sleep(2)
        self.fail(500, "internal", "no such case")

    def do_GET(self):
        self.answer(200, "text/plain", "ok")

    def fail(self, status, stage, message, headers=None):
        error = {"error": {"stage": stage, "message": message}}
        self.answer(status, "application/json", json.dumps(error), headers)

    def answer(self, status, kind, text, headers=None):
        body = text.encode()
        try:
            self.send_response(status)
            self.send_header("Content-Type", kind)
            self.send_header("Content-Length", str(len(body)))
            for name, value in (headers or {}).items():
                self.send_header(name, value)
            self.end_headers()
            self.wfile.write(body)
        except ConnectionError:
            pass  # the test on timeouts has already left

    def log_message(self, *args):
        pass


ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), Stub).serve_forever()
