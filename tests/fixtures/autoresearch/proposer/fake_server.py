"""Scripted stand-in for an OpenAI-compatible server (AH-I011-S02 fixture).

Binds 127.0.0.1 only. The n-th chat request ever logged gets line n of the
answers file, so the script goes on across the restarts the hooks make.
"""

import argparse
import json
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path


class Handler(BaseHTTPRequestHandler):
    answers: list[dict]
    log: Path

    def reply(self, status: int, payload: dict) -> None:
        body = json.dumps(payload).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self) -> None:
        if self.path != "/v1/models":
            return self.reply(404, {"error": "not found"})
        self.reply(200, {"object": "list", "data": [{"id": "fixture-model"}]})

    def do_POST(self) -> None:
        if self.path != "/v1/chat/completions":
            return self.reply(404, {"error": "not found"})
        request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        n = len(self.log.read_text().splitlines()) if self.log.exists() else 0
        with self.log.open("a") as log:
            log.write(json.dumps(request) + "\n")
        if n >= len(self.answers):
            return self.reply(500, {"error": "no scripted answer left"})
        answer = self.answers[n]
        time.sleep(answer.get("delay_s", 0))
        message = {"role": "assistant", "content": answer["content"]}
        self.reply(200, {"choices": [{"index": 0, "message": message, "finish_reason": "stop"}]})

    def log_message(self, *_args: object) -> None:
        pass


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--port", type=int, required=True)
    parser.add_argument("--answers", type=Path, required=True)
    parser.add_argument("--log", type=Path, required=True)
    args = parser.parse_args()
    Handler.answers = [json.loads(line) for line in args.answers.read_text().splitlines()]
    Handler.log = args.log
    ThreadingHTTPServer(("127.0.0.1", args.port), Handler).serve_forever()


if __name__ == "__main__":
    main()
