#!/usr/bin/env python3
"""Run the one-second budget against the tracked Pages site in a real Chrome.

Serve compressed files from the checkout, so PRs measure their own bytes.
The dashboard is a template for local reports, never a standalone site page.
"""
import gzip
import mimetypes
import subprocess
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import quote, unquote, urlsplit

ROOT = Path(__file__).resolve().parents[2]


def main(chrome: str) -> int:
    tracked = subprocess.check_output(["git", "ls-files", "-z"], cwd=ROOT).decode().split("\0")
    pages = [p for p in tracked if p.lower().endswith((".html", ".htm")) and p != "src/dashboard/page.html"]
    if not {"index.html", "MANUAL.html"}.issubset(pages):
        sys.exit("Missing landing page or manual")
    files = {}
    for name in tracked:
        if not name:
            continue
        path = ROOT / name
        kind = mimetypes.guess_type(name)[0] or ""
        if not (name in pages or kind.startswith(("image/", "font/")) or
                path.suffix in (".css", ".js", ".mjs", ".vtt")):
            continue
        if path.is_symlink() or not path.resolve().is_relative_to(ROOT):
            sys.exit(f"Invalid site asset: {name}")
        files[name] = path.read_bytes()
    result = measure(chrome, pages, files)
    sys.stdout.write(result.stdout)
    sys.stderr.write(result.stderr)
    return result.returncode


def measure(chrome: str, pages: list[str], files: dict[str, bytes]) -> subprocess.CompletedProcess:
    """Use the same server and slow browser profile for the site and planted defects."""
    assets = {}
    for name, data in files.items():
        kind = mimetypes.guess_type(name)[0] or "application/octet-stream"
        compress = kind.startswith("text/") or kind in ("image/svg+xml", "application/javascript")
        assets["/" + name] = kind, gzip.compress(data, compresslevel=6) if compress else data, compress

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            key = unquote(urlsplit(self.path).path)
            if key not in assets:
                self.send_error(404)
                return
            kind, body, compressed = assets[key]
            self.send_response(200)
            self.send_header("Content-Type", kind)
            self.send_header("Content-Length", str(len(body)))
            if compressed:
                self.send_header("Content-Encoding", "gzip")
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *args):
            pass

    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            return subprocess.run([
                "node", "scripts/perf/pageload.mjs", chrome, f"http://127.0.0.1:{server.server_port}/",
                "3", "1000", "--slow-flows", *map(quote, pages),
            ], cwd=ROOT, timeout=600, text=True, capture_output=True)
        finally:
            server.shutdown()


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("usage: site.py <chrome>")
    sys.exit(main(sys.argv[1]))
