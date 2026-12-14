"""Local stand-in for an OpenAI-compatible server (LM Studio, llama.cpp...), for checking Orbit's Custom provider.
usage: py -3.13 -I scripts/mock_openai_server.py [port]   then use http://127.0.0.1:<port>/v1 in Settings.
Logs only the path and whether a key was sent, never the text."""
import json, sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

MODELS = ["mock/fast-model", "mock/smart-model"]


class H(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def do_GET(self):
        if self.path.rstrip("/") != "/v1/models":
            self.send_error(404)
            return
        body = json.dumps({"object": "list", "data": [{"id": m, "object": "model"} for m in MODELS]}).encode()
        self.send_response(200)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
        print("GET models, key sent:", "authorization" in {k.lower() for k in self.headers.keys()}, flush=True)

    def do_POST(self):
        if self.path != "/v1/chat/completions":
            self.send_error(404)
            return
        req = json.loads(self.rfile.read(int(self.headers.get("content-length", 0))) or b"{}")
        print("POST chat, model:", req.get("model"), "stream:", bool(req.get("stream")), "max_tokens:", "max_tokens" in req,
              "key sent:", "authorization" in {k.lower() for k in self.headers.keys()}, flush=True)
        words = ["Mock ", "server ", "says ", "OK."]
        if req.get("stream"):
            self.send_response(200)
            self.send_header("content-type", "text/event-stream")
            self.end_headers()
            for w in words:
                self.wfile.write(f"data: {json.dumps({'choices': [{'delta': {'content': w}}]})}\n\n".encode())
                self.wfile.flush()
            self.wfile.write(b"data: [DONE]\n\n")
        else:
            body = json.dumps({"choices": [{"message": {"content": "".join(words)}}]}).encode()
            self.send_response(200)
            self.send_header("content-type", "application/json")
            self.send_header("content-length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)


port = int(sys.argv[1]) if len(sys.argv) > 1 else 18080
print(f"mock OpenAI-compatible server on http://127.0.0.1:{port}/v1", flush=True)
ThreadingHTTPServer(("127.0.0.1", port), H).serve_forever()
