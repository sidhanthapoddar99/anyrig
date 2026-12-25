"""A stand-in for a program that serves a model. It reads what to do from the files beside it, listens only on this
computer, and writes down what it was asked."""
import os
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

HERE = Path(__file__).parent


def text(name):
    try:
        return (HERE / name).read_text()
    except FileNotFoundError:
        return None


class Model(BaseHTTPRequestHandler):
    def do_GET(self):
        with open(HERE / "asked", "a") as asked:
            asked.write(self.path + "\n")
        key = os.environ.get("VLLM_API_KEY")
        if self.path == "/v1/models" and key and self.headers["Authorization"] != f"Bearer {key}":
            return self.says(401, "no key")
        if self.path == "/health":
            return self.says(200 if text("well") else 503, "")
        if self.path == "/metrics":
            numbers = text("numbers")
            return self.says(200 if numbers else 404, numbers or "")
        if self.path == "/die":
            print("out of memory", flush=True)
            os._exit(9)
        self.says(200, "a model")

    def says(self, code, body):
        self.send_response(code)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body.encode())

    def log_message(self, *_):
        pass


# What a careless program prints.
print("loading with", os.environ.get("HF_TOKEN", "nothing"), flush=True)
if text("breaks"):
    sys.exit("no such model")
with open(HERE / "began", "a") as began:
    began.write(f"{os.getpid()}\n")
ThreadingHTTPServer(("127.0.0.1", int(os.environ.get("ANYRIG_PORT") or sys.argv[1])), Model).serve_forever()
