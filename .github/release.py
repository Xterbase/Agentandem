"""A stand-in for the releases page on GitHub: release.py FOLDER PORT. The latest version is in FOLDER/latest."""
import pathlib
import sys
from http.server import BaseHTTPRequestHandler, HTTPServer

folder = pathlib.Path(sys.argv[1])


class Releases(BaseHTTPRequestHandler):
    def do_GET(self):
        name = self.path.rsplit("/", 1)[1]
        if self.path == "/releases/latest":
            self.send_response(302)
            self.send_header("Location", "/releases/tag/v" + (folder / "latest").read_text().strip())
            self.end_headers()
            return
        file = folder / name
        body = file.read_bytes() if file.is_file() else b""
        self.send_response(200 if body or "/tag/" in self.path else 404)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        if self.command == "GET":
            self.wfile.write(body)

    do_HEAD = do_GET


HTTPServer(("127.0.0.1", int(sys.argv[2])), Releases).serve_forever()
