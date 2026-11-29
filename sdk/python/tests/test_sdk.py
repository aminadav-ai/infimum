"""Unit tests for the Infimum RT Python SDK."""

import json
import threading
import unittest
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from infimum_rt import ExecuteResponse, SidecarClient


class _MockSidecarHandler(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/healthz":
            body = json.dumps({"status": "ok", "capsules_loaded": 1}).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(body)
        else:
            self.send_response(404)
            self.end_headers()

    def do_POST(self):
        length = int(self.headers.get("Content-Length", "0"))
        _ = self.rfile.read(length)
        resp = {
            "ok": True,
            "output_json": json.dumps({"status": "ok", "total_cents": 10800}),
            "error_code": None,
            "fuel_consumed": 5409,
            "elapsed_us": 420,
            "http_requests_made": 0,
            "passport_root_hash": "abcd",
            "audit": {
                "timestamp_unix_ms": 1700000000000,
                "capsule_blake3": "0" * 64,
                "passport_root_hash": "abcd",
                "passport_verified": True,
                "passport_signer_pubkey": "1" * 64,
                "z3_obligations_proved": 261,
                "fuel_budget": 5000000,
                "fuel_consumed": 5409,
                "memory_limit_bytes": 2097152,
                "peak_memory_bytes": 524288,
                "duration_us": 420,
                "egress_events": [],
                "status": "ok",
                "error": None,
            },
        }
        body = json.dumps(resp).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, format, *args):
        return


class TestPythonSdk(unittest.TestCase):
    def test_sidecar_client_roundtrip(self):
        srv = HTTPServer(("127.0.0.1", 0), _MockSidecarHandler)
        port = srv.server_address[1]
        t = threading.Thread(target=srv.serve_forever, daemon=True)
        t.start()
        try:
            client = SidecarClient(f"http://127.0.0.1:{port}")
            self.assertEqual(client.health()["status"], "ok")
            res = client.execute("fintech_pricing", {"amount": 100.0})
            self.assertIsInstance(res, ExecuteResponse)
            self.assertTrue(res.ok)
            self.assertEqual(res.output()["total_cents"], 10800)
            self.assertIsNotNone(res.audit)
            self.assertEqual(res.audit.z3_obligations_proved, 261)
        finally:
            srv.shutdown()
            srv.server_close()


if __name__ == "__main__":
    unittest.main()
