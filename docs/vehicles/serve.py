"""Shows the vehicle page on this PC, and only on this PC: http://localhost:8731

    python docs/vehicles/serve.py [port]

Python's own `python -m http.server` lets five callers wait in line and turns
the next ones away. The page asks for its parts and many pictures at once, so
now and then something was missing, once the whole page. Here 256 can wait, a
line stays open for the next question, and the browser asks each time whether a
file has changed, so a vehicle that was made again shows at once.
"""
import http.server
import os
import socket
import sys
import threading
from functools import partial
from pathlib import Path


class Page(http.server.SimpleHTTPRequestHandler):
    protocol_version = 'HTTP/1.1'
    timeout = 90

    def end_headers(self):
        self.send_header('Cache-Control', 'no-cache')
        super().end_headers()

    def log_message(self, *_):
        pass


class Server(http.server.ThreadingHTTPServer):
    request_queue_size = 256
    daemon_threads = True
    # On Windows a second server could take the same port without a word.
    allow_reuse_address = os.name != 'nt'

    def handle_error(self, request, client_address):
        # A browser that leaves in the middle of a picture is nothing to report.
        if not isinstance(sys.exc_info()[1], (ConnectionError, TimeoutError)):
            super().handle_error(request, client_address)


class Server6(Server):
    address_family = socket.AF_INET6


def main():
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 8731
    page = partial(Page, directory=str(Path(__file__).parent))
    servers = [Server(('127.0.0.1', port), page)]
    # "localhost" may mean either of the two.
    try:
        servers.append(Server6(('::1', port), page))
    except OSError:
        pass
    print(f'http://localhost:{port}', flush=True)
    for s in servers[1:]:
        threading.Thread(target=s.serve_forever, daemon=True).start()
    try:
        servers[0].serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == '__main__':
    main()
