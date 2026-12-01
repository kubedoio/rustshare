import http.server
import json
import os
import tempfile
import threading
import unittest
import uuid
from pathlib import Path

from scripts import h53_performance as perf


class FakeRustShare(http.server.BaseHTTPRequestHandler):
    user_id = "user-synthetic"
    deleted = []
    notes = {}
    files = {}
    drop_note_response = False

    def log_message(self, *_args):
        pass

    def _send(self, status, value=None, content_type="application/json"):
        body = b"" if value is None else (value if isinstance(value, bytes) else json.dumps(value).encode())
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def _body(self):
        return self.rfile.read(int(self.headers.get("Content-Length", "0")))

    def do_POST(self):
        if self.path == "/api/v1/auth/login":
            value = json.loads(self._body())
            if value["email"].startswith("h53-perf-") and value["email"].endswith(".test"):
                body = json.dumps({"user": {"id": self.user_id}}).encode()
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(body)))
                self.send_header("Set-Cookie", "rustshare_csrf_token=fake-csrf; Path=/")
                self.end_headers()
                self.wfile.write(body)
                return
            self._send(401, {})
            return
        if self.path == "/api/v1/auth/logout":
            self._send(204)
        elif self.path == "/api/v1/notes":
            value = json.loads(self._body())
            note_id = str(uuid.uuid4())
            self.notes[note_id] = {"id": note_id, "owner_id": self.user_id, **value}
            if self.drop_note_response:
                self.close_connection = True
                return
            self._send(201, {"id": note_id})
        elif self.path == "/api/v1/files/upload":
            body = self._body()
            name = body.split(b'name\r\n\r\n', 1)[-1].split(b'\r\n', 1)[0].decode()
            file_id = str(uuid.uuid4())
            self.files[file_id] = {"id": file_id, "owner_id": self.user_id, "name": name}
            self._send(200, {"id": file_id})
        else:
            self._send(404, {})

    def do_GET(self):
        if self.path.startswith("/api/v1/files?"):
            self._send(200, list(self.files.values()))
        elif self.path.startswith("/api/v1/notes?"):
            self._send(200, list(self.notes.values()))
        elif self.path.startswith("/api/v1/notes/"):
            row = self.notes.get(self.path.rsplit("/", 1)[-1])
            self._send(200 if row else 404, row or {})
        elif self.path.startswith("/api/v1/files/") and self.path.endswith("/content"):
            self._send(200, b"synthetic", "application/octet-stream")
        else:
            self._send(404, {})

    def do_PUT(self):
        note_id = self.path.rsplit("/", 1)[-1]
        if note_id in self.notes:
            self.notes[note_id].update(json.loads(self._body()))
            self._send(200, self.notes[note_id])
        else:
            self._send(404, {})

    def do_DELETE(self):
        kind, item_id = self.path.split("/")[-2:]
        resource = self.notes if kind == "notes" else self.files
        row = resource.get(item_id)
        if row and row["owner_id"] == self.user_id:
            del resource[item_id]
            self.deleted.append((kind, item_id))
            self._send(204)
        else:
            self._send(403, {})


class RedirectReceiver(http.server.BaseHTTPRequestHandler):
    requests = []

    def log_message(self, *_args):
        pass

    def _record(self):
        body = self.rfile.read(int(self.headers.get("Content-Length", "0")))
        type(self).requests.append((self.command, self.path, dict(self.headers), body))
        self.send_response(200)
        self.end_headers()

    do_GET = _record
    do_POST = _record


class RedirectSource(http.server.BaseHTTPRequestHandler):
    receiver_url = ""

    def log_message(self, *_args):
        pass

    def _redirect(self):
        if self.command == "POST":
            self.rfile.read(int(self.headers.get("Content-Length", "0")))
        self.send_response(307)
        self.send_header("Location", self.receiver_url)
        self.send_header("Content-Length", "0")
        self.end_headers()

    do_GET = _redirect
    do_POST = _redirect


class HarnessTests(unittest.TestCase):
    def test_disposable_guard(self):
        with self.assertRaises(ValueError):
            perf.require_disposable_environment({})
        perf.require_disposable_environment({"H53_DISPOSABLE_ENVIRONMENT": "true"})

    def test_credentials_require_private_synthetic_users(self):
        path = Path(tempfile.mktemp())
        try:
            path.write_text(json.dumps({"users": [{"email": "h53-perf-one@example.com", "password": "synthetic", "tenant_id": str(uuid.uuid4())}]}))
            path.chmod(0o600)
            with self.assertRaises(ValueError):
                perf.load_users(path, 1)
            path.write_text(json.dumps({"users": [{"email": "h53-perf-one@tenant.test", "password": "synthetic", "tenant_id": str(uuid.uuid4())}]}))
            self.assertEqual(len(perf.load_users(path, 1)), 1)
            path.chmod(0o644)
            with self.assertRaises(ValueError):
                perf.load_users(path, 1)
        finally:
            path.unlink(missing_ok=True)

    def test_target_requires_tls_off_loopback(self):
        approved = ["localhost", "127.0.0.1", "::1", "disposable.example.test"]
        self.assertEqual(
            perf.validate_target("http://localhost:3000", approved),
            "http://localhost:3000",
        )
        self.assertEqual(
            perf.validate_target("https://disposable.example.test", approved),
            "https://disposable.example.test",
        )
        for target in (
            "https://other.example.test",
            "https://disposable.example.test.evil.test",
            "http://disposable.example.test",
            "http://127.0.0.2:3000",
        ):
            with self.subTest(target=target), self.assertRaises(ValueError):
                perf.validate_target(target, approved)

    def test_target_rejects_unsafe_url_forms(self):
        approved = ["localhost", "disposable.example.test"]
        for target in (
            "https://user:password@disposable.example.test",
            "https://disposable.example.test:8443",
            "https://disposable.example.test/api",
            "https://disposable.example.test/?token=secret",
            "https://disposable.example.test/?",
            "https://disposable.example.test/#fragment",
            "https://disposable.example.test/#",
            "https://disposable.example.test:",
        ):
            with self.subTest(target=target), self.assertRaises(ValueError):
                perf.validate_target(target, approved)
        with self.assertRaises(ValueError):
            perf.validate_target("https://disposable.example.test", [])

    def test_fake_api_cycle_and_owned_cleanup(self):
        FakeRustShare.deleted = []
        FakeRustShare.notes = {}
        FakeRustShare.files = {}
        FakeRustShare.notes["foreign"] = {"id": "foreign", "owner_id": "somebody", "name": "h53-perf-run-foreign"}
        FakeRustShare.notes["preexisting-same-prefix"] = {
            "id": "preexisting-same-prefix", "owner_id": FakeRustShare.user_id,
            "title": "h53-perf-run-preexisting-note",
        }
        FakeRustShare.notes["same-owner-other-run"] = {"id": "same-owner-other-run", "owner_id": FakeRustShare.user_id, "name": "h53-perf-another-run-note"}
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), FakeRustShare)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            measurements = perf.Measurements()
            api = perf.ApiUser(f"http://127.0.0.1:{server.server_port}", {
                "email": "h53-perf-one@tenant.test", "password": "synthetic", "tenant_id": str(uuid.uuid4())
            }, "h53-perf-run-", measurements, 2)
            self.assertTrue(api.login())
            perf.run_cycle(api, "h53-perf-run-", 1, b"synthetic file", "synthetic note", True)
            self.assertTrue(api.list_and_cleanup_owned())
            self.assertNotIn("foreign", [item_id for _, item_id in FakeRustShare.deleted])
            self.assertNotIn("preexisting-same-prefix", [item_id for _, item_id in FakeRustShare.deleted])
            self.assertNotIn("same-owner-other-run", [item_id for _, item_id in FakeRustShare.deleted])
            self.assertIn("preexisting-same-prefix", FakeRustShare.notes)
            self.assertTrue(all("synthetic" not in item_id for _, item_id in FakeRustShare.deleted))
            self.assertGreater(measurements.summary(1)["total_operations"], 0)
        finally:
            server.shutdown()
            server.server_close()
            thread.join(timeout=2)

    def test_ambiguous_create_marks_incomplete_without_prefix_cleanup(self):
        FakeRustShare.deleted = []
        FakeRustShare.notes = {
            "preexisting-same-prefix": {
                "id": "preexisting-same-prefix", "owner_id": FakeRustShare.user_id,
                "title": "h53-perf-run-preexisting-note",
            }
        }
        FakeRustShare.files = {}
        FakeRustShare.drop_note_response = True
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), FakeRustShare)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            measurements = perf.Measurements()
            api = perf.ApiUser(f"http://127.0.0.1:{server.server_port}", {
                "email": "h53-perf-one@tenant.test", "password": "synthetic", "tenant_id": str(uuid.uuid4())
            }, "h53-perf-run-", measurements, 2)
            self.assertTrue(api.login())
            perf.run_cycle(api, "h53-perf-run-", 2, b"synthetic file", "synthetic note", True)
            self.assertTrue(api.list_and_cleanup_owned())
            self.assertTrue(api.ambiguous_creation)
            self.assertGreater(measurements.summary(1)["cleanup_failures"], 0)
            self.assertIn("preexisting-same-prefix", FakeRustShare.notes)
            self.assertNotIn("preexisting-same-prefix", [item_id for _, item_id in FakeRustShare.deleted])
            self.assertEqual(len(FakeRustShare.notes), 2)
            # Only the upload created in this invocation is eligible for cleanup.
            self.assertEqual([kind for kind, _ in FakeRustShare.deleted], ["files"])
        finally:
            FakeRustShare.drop_note_response = False
            server.shutdown()
            server.server_close()
            thread.join(timeout=2)

    def test_api_redirect_does_not_forward_synthetic_credentials(self):
        RedirectReceiver.requests = []
        receiver = http.server.ThreadingHTTPServer(("127.0.0.1", 0), RedirectReceiver)
        receiver_thread = threading.Thread(target=receiver.serve_forever, daemon=True)
        receiver_thread.start()
        RedirectSource.receiver_url = f"http://127.0.0.1:{receiver.server_port}/collect"
        source = http.server.ThreadingHTTPServer(("127.0.0.1", 0), RedirectSource)
        source_thread = threading.Thread(target=source.serve_forever, daemon=True)
        source_thread.start()
        try:
            api = perf.ApiUser(
                f"http://127.0.0.1:{source.server_port}",
                {"email": "h53-perf-one@tenant.test", "password": "synthetic-secret",
                 "tenant_id": str(uuid.uuid4())},
                "h53-perf-run-", perf.Measurements(), 2,
            )
            body = b'{"email":"h53-perf-one@tenant.test","password":"synthetic-secret"}'
            ok, _ = api.request(
                "auth_login", "POST", "/api/v1/auth/login", body=body,
                content_type="application/json", expected=(200,),
            )
            self.assertFalse(ok)
            self.assertEqual(RedirectReceiver.requests, [])
        finally:
            source.shutdown()
            source.server_close()
            source_thread.join(timeout=2)
            receiver.shutdown()
            receiver.server_close()
            receiver_thread.join(timeout=2)

    def test_prometheus_redirect_does_not_forward_bearer_token(self):
        RedirectReceiver.requests = []
        receiver = http.server.ThreadingHTTPServer(("127.0.0.1", 0), RedirectReceiver)
        receiver_thread = threading.Thread(target=receiver.serve_forever, daemon=True)
        receiver_thread.start()
        RedirectSource.receiver_url = f"http://127.0.0.1:{receiver.server_port}/collect"
        source = http.server.ThreadingHTTPServer(("127.0.0.1", 0), RedirectSource)
        source_thread = threading.Thread(target=source.serve_forever, daemon=True)
        source_thread.start()
        try:
            result = perf.prometheus_snapshot(
                f"http://127.0.0.1:{source.server_port}", "synthetic-bearer-token"
            )
            self.assertEqual(result["status"], "PARTIAL")
            self.assertEqual(RedirectReceiver.requests, [])
        finally:
            source.shutdown()
            source.server_close()
            source_thread.join(timeout=2)
            receiver.shutdown()
            receiver.server_close()
            receiver_thread.join(timeout=2)

    def test_percentiles(self):
        values = [1.0, 2.0, 3.0, 4.0, 5.0]
        self.assertEqual(perf.percentile(values, .5), 3.0)
        self.assertEqual(perf.percentile(values, .99), 5.0)


if __name__ == "__main__":
    unittest.main()
