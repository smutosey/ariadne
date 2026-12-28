"""Run with python -B -m unittest discover -s ml -p test_evaluate_lora.py."""
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import unittest
from unittest.mock import patch

import evaluate_lora as ev


def catalog():
    return {
        "project": "SYN", "system": "private-system", "allowed": ["A", "B"],
        "grammar": 'root ::= "REVIEW" | "A" | "B"',
        "rows": [
            {"id": "0", "split": "train", "user": "excluded", "answer": "A"},
            {"id": "1", "split": "validation", "user": "private-1", "answer": "A"},
            {"id": "2", "split": "validation", "user": "private-2", "answer": "B"},
            {"id": "3", "split": "challenge", "user": "private-3", "answer": "REVIEW"},
        ],
    }


@contextmanager
def simulator(labels):
    calls, registrations = [], []
    answers = iter(labels)

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def send_json(self, data):
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(json.dumps(data).encode())

        def do_GET(self):
            registrations.append(self.path)
            self.send_json([{"path": "/private/STD.gguf", "id": 0, "scale": 0.0},
                            {"path": "/private/SYN.gguf", "id": 1, "scale": 0.0}])

        def do_POST(self):
            body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            calls.append((self.path, body))
            self.send_json({"choices": [{"message": {"content": next(answers, None)}}]})

    with HTTPServer(("127.0.0.1", 0), Handler) as http:
        worker = threading.Thread(target=http.serve_forever, args=(0.01,))
        worker.start()
        try:
            yield f"http://127.0.0.1:{http.server_port}", calls, registrations
        finally:
            http.shutdown()
            worker.join()


class EvaluationTests(unittest.TestCase):
    def run_cli(self, url, directory):
        source = Path(directory) / "data.json"
        report = Path(directory) / "report.json"
        source.write_text(json.dumps(catalog()), encoding="utf-8")
        result = subprocess.run([
            sys.executable, "-B", ev.__file__, "--url", url, "--data", str(source),
            "--output", str(report), "--splits", "validation", "challenge",
        ], capture_output=True, timeout=15)
        self.assertNotIn(b"private", result.stderr + result.stdout)
        return result.returncode, report

    def test_scales_and_blind_outputs(self):
        with simulator(["B", "B", "A", " A ", "REVIEW", "REVIEW"]) as (url, calls, checks):
            with tempfile.TemporaryDirectory() as directory:
                code, path = self.run_cli(url, directory)
                self.assertEqual(code, 0)
                self.assertNotIn(b"private", path.read_bytes())
                report = json.loads(path.read_bytes())
        self.assertEqual(checks, ["/lora-adapters"] * 3)
        self.assertEqual(len(calls), 6)
        for i, (path, body) in enumerate(calls):
            self.assertEqual(path, "/v1/chat/completions")
            self.assertEqual(body, {
                "temperature": 0, "max_tokens": 12, "seed": 731, "cache_prompt": True,
                "grammar": catalog()["grammar"],
                "messages": [{"role": "system", "content": "private-system"},
                             {"role": "user", "content": f"private-{1 + i % 3}"}],
                "lora": [{"id": 1, "scale": float(i // 3)}],
            })
        self.assertEqual(report["adapter"]["id"], 1)
        self.assertEqual(report["paired"]["validation"], {"changed": 2, "improved": 1, "regressed": 1})
        self.assertEqual(report["paired"]["challenge"]["improved"], 1)
        self.assertEqual(report["base"]["challenge"]["missed_review"], 1)
        self.assertEqual(report["lora"]["challenge"]["review_correct"], 1)
        self.assertEqual(report["lora"]["validation"]["unnecessary_review"], 1)

    def test_bad_output_is_not_review_or_logged(self):
        with simulator(["private-invalid"]) as (url, _, _):
            with tempfile.TemporaryDirectory() as directory:
                code, report = self.run_cli(url, directory)
                self.assertNotEqual(code, 0)
                self.assertFalse(report.exists())

    def test_abstention_denominators(self):
        result = ev.metrics(["A", "A", "B", "REVIEW", "REVIEW"], ["A", "REVIEW", "A", "B", "REVIEW"])
        self.assertEqual(result["accuracy"], 1 / 3)
        self.assertEqual(result["precision_accepted"], 1 / 3)
        self.assertEqual(result["coverage"], 3 / 5)
        self.assertEqual(result["accuracy_including_review"], 2 / 5)
        self.assertEqual(result["macro_f1"], 0.25)
        for key in ("unnecessary_review", "review_correct", "missed_review"):
            self.assertEqual(result[key], 1)
        reviews = ev.metrics(["REVIEW"], ["REVIEW"])
        self.assertEqual(reviews["coverage"], 0)
        for key in ("precision_accepted", "accuracy", "macro_f1"):
            self.assertIsNone(reviews[key])

    def test_rejects_missing_wrong_and_replaced_adapters(self):
        url = "http://127.0.0.1:12345"
        valid = {"id": 0, "path": "adapter.gguf", "scale": 0}
        project = dict(valid, path="SYN.gguf", id=1)
        with patch.object(ev.Server, "request", return_value=[valid]):
            self.assertEqual(ev.Server(url).adapter("SYN"), (0, "adapter.gguf"))
        for payload in ([], [valid, valid], [dict(valid, path="LAB.gguf")],
                        [valid, dict(project, path="LAB.gguf")],
                        [project, dict(project, id=2)], [project, dict(valid, scale=1)], [{}]):
            with patch.object(ev.Server, "request", return_value=payload):
                with self.assertRaises(ev.EvaluationError):
                    ev.Server(url).adapter("SYN")
        with patch.object(ev.Server, "adapter", side_effect=[(0, "a"), (0, "b")]), \
                patch.object(ev.Server, "predict", return_value="A"):
            with self.assertRaises(ev.EvaluationError):
                ev.evaluate(json.dumps(catalog()).encode(), url, ["validation"])

    def test_evaluation_boundary(self):
        for url in ("http://example.org:8080", "http://127.0.0.1:80@host", "http://127.0.0.1:0"):
            with self.assertRaises(ev.EvaluationError):
                ev.Server(url)
        for selection in (["train"], ["test"], ["validation", "validation"]):
            with self.assertRaises(ev.EvaluationError):
                ev.validate(catalog(), selection)
        data = catalog()
        data["rows"].append(data["rows"][0])
        with self.assertRaises(ev.EvaluationError):
            ev.validate(data, ["validation"])


if __name__ == "__main__":
    unittest.main()
