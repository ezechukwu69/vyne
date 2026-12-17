#!/usr/bin/env python3
"""A web server for the GUI check of the HTTP client: GET /users answers a fixed JSON text with a few
headers (one a cookie), as canned bytes on a port of this machine. Prints the port, then serves until killed."""
import json
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

USERS = {"page": 1, "total": 2, "users": [
    {"id": 7, "name": "Ada Lovelace", "roles": ["admin", "author"], "active": True},
    {"id": 9, "name": "Grace Hopper", "roles": [], "active": False}]}


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        body = json.dumps(USERS, separators=(",", ":")).encode()
        # No Server or Date header: they would change from run to run.
        self.send_response_only(200)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("X-Request-Id", "req-1")
        self.send_header("Set-Cookie", "session=abc123def456; HttpOnly")
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass


server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
print(server.server_address[1], flush=True)
server.serve_forever()
