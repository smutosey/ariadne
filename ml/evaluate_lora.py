"""Compare the project's llama.cpp LoRA adapter to its base on synthetic data.

Start a dedicated loopback llama-server with --lora-scaled FILE:0.
Name adapters PROJECT.gguf. A single adapter may also be named adapter.gguf.
The server must expose GET /lora-adapters and support per-request lora scales.
See https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md
"""
import argparse
from collections import Counter
import hashlib
from http.client import HTTPConnection, HTTPException
import json
from pathlib import Path
import re
import sys
import time


SPLITS = ("validation", "test", "blind", "challenge")
PARAMS = {"temperature": 0, "seed": 731, "max_tokens": 12, "cache_prompt": True}
REVIEW = "REVIEW"


class EvaluationError(Exception):
    """Only fixed messages may reach the console."""


def nonempty(value):
    return isinstance(value, str) and bool(value.strip())


def validate(data, splits):
    if not splits or len(set(splits)) != len(splits) or not set(splits) <= set(SPLITS):
        raise EvaluationError("Choose distinct evaluation splits")
    if not isinstance(data, dict) or not all(nonempty(data.get(k)) for k in ("project", "system", "grammar")):
        raise EvaluationError("Missing catalog")
    allowed = data.get("allowed")
    if (not isinstance(allowed, list) or not allowed or REVIEW in allowed
            or not all(nonempty(s) for s in allowed) or len(set(allowed)) != len(allowed)):
        raise EvaluationError("Invalid route catalog")
    if not isinstance(data.get("rows"), list):
        raise EvaluationError("Missing evaluation rows")
    groups = {name: [] for name in splits}
    seen = set()
    for row in data["rows"]:
        if (not isinstance(row, dict) or not nonempty(row.get("id")) or row["id"] in seen
                or row.get("split") not in (*SPLITS, "train") or not nonempty(row.get("user"))
                or row.get("answer") not in [*allowed, REVIEW]):
            raise EvaluationError("Invalid or duplicate row")
        seen.add(row["id"])
        if row["split"] in groups:
            groups[row["split"]].append(row)
    if not all(groups.values()):
        raise EvaluationError("An evaluation split is empty")
    return groups


class Server:
    def __init__(self, url):
        match = re.fullmatch(r"http://127\.0\.0\.1:([0-9]{1,5})/?", url)
        if not match or not 1 <= int(match[1]) <= 65535:
            raise EvaluationError("Use http://127.0.0.1:PORT")
        self.port = int(match[1])

    def request(self, path, body=None):
        # Direct loopback connection. No proxy discovery or HTTP redirects.
        connection = HTTPConnection("127.0.0.1", self.port, timeout=60)
        try:
            if body is None:
                connection.request("GET", path)
            else:
                connection.request("POST", path, json.dumps(body, ensure_ascii=False).encode(),
                                   {"Content-Type": "application/json"})
            response = connection.getresponse()
            if response.status != 200:
                raise EvaluationError("Local llama.cpp request failed")
            return json.loads(response.read(1024 * 1024))
        finally:
            connection.close()

    def adapter(self, project):
        adapters = self.request("/lora-adapters")
        if not isinstance(adapters, list):
            raise EvaluationError("Missing adapter list")
        seen, matches = set(), []
        for item in adapters:
            if (not isinstance(item, dict) or not nonempty(item.get("path"))
                    or type(item.get("id")) is not int or item["id"] < 0 or item["id"] in seen
                    or type(item.get("scale")) not in (int, float) or item["scale"] != 0):
                raise EvaluationError("Expected distinct adapter IDs and zero initial scales")
            seen.add(item["id"])
            name = item["path"].replace("\\", "/").rsplit("/", 1)[-1]
            if name == f"{project}.gguf" or (len(adapters) == 1 and name == "adapter.gguf"):
                matches.append((item["id"], item["path"]))
        if len(matches) != 1:
            raise EvaluationError("Expected exactly one adapter matching the project")
        return matches[0]

    def predict(self, data, user, adapter_id, scale):
        response = self.request("/v1/chat/completions", {
            **PARAMS,
            "grammar": data["grammar"],
            "messages": [{"role": "system", "content": data["system"]},
                         {"role": "user", "content": user}],
            "lora": [{"id": adapter_id, "scale": scale}],
        })
        try:
            label = response["choices"][0]["message"]["content"]
        except (KeyError, TypeError, IndexError):
            raise EvaluationError("Missing completion") from None
        if not nonempty(label) or label.strip() not in [*data["allowed"], REVIEW]:
            raise EvaluationError("Invalid completion")
        return label.strip()


def metrics(truth, predictions):
    """Match catalog_llm.rs. REVIEW is an abstention, never a route class."""
    actual = Counter(x for x in truth if x != REVIEW)
    predicted = Counter(x for x in predictions if x != REVIEW)
    hits = Counter(a for a, b in zip(truth, predictions, strict=True) if a == b)
    reviews = hits.pop(REVIEW, 0)
    n, accepted, correct = actual.total(), predicted.total(), hits.total()
    labels = sorted(actual.keys() | predicted.keys())
    f1 = [2 * hits[k] / (actual[k] + predicted[k]) for k in labels]
    total = len(truth)
    return {
        "total": total, "routable": n, "correct": correct, "accepted": accepted,
        "review_correct": reviews, "missed_review": total - n - reviews,
        "unnecessary_review": total - accepted - reviews,
        "accuracy": correct / n if n else None,
        "macro_f1": sum(f1) / len(f1) if f1 else None,
        "coverage": accepted / total,
        "precision_accepted": correct / accepted if accepted else None,
        "accuracy_including_review": (correct + reviews) / total,
    }


def evaluate(raw, url, splits):
    data = json.loads(raw)
    groups = validate(data, splits)
    server = Server(url)
    adapter = server.adapter(data["project"])
    report = {
        "project": data["project"], "dataset_sha256": hashlib.sha256(raw).hexdigest(),
        "adapter": {"id": adapter[0], "loaded": True, "initial_scale": 0.0},
        "base": {}, "lora": {}, "paired": {},
    }
    # Keep one scale active for a full pass to allow prefix caching.
    baseline = {}
    for mode, scale in (("base", 0.0), ("lora", 1.0)):
        for split, rows in groups.items():
            elapsed, predictions = [], []
            for row in rows:
                start = time.perf_counter_ns()
                predictions.append(server.predict(data, row["user"], adapter[0], scale))
                elapsed.append((time.perf_counter_ns() - start) // 1_000_000)
            truth = [row["answer"] for row in rows]
            result = metrics(truth, predictions)
            result["p95_ms"] = sorted(elapsed)[(95 * len(rows) - 1) // 100]
            report[mode][split] = result
            if mode == "base":
                baseline[split] = predictions
            else:
                # Paired correctness includes correctly predicting REVIEW.
                changes = [(a == t, b == t) for t, a, b in zip(
                    truth, baseline[split], predictions, strict=True) if a != b]
                report["paired"][split] = {
                    "changed": len(changes),
                    "improved": changes.count((False, True)),
                    "regressed": changes.count((True, False)),
                }
        if server.adapter(data["project"]) != adapter:
            raise EvaluationError("Adapter changed during evaluation")
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--data", type=Path, required=True)
    parser.add_argument("--url", required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--splits", nargs="+", choices=SPLITS, default=["validation"])
    args = parser.parse_args()
    try:
        if args.output.exists():
            raise EvaluationError("Choose a new report path")
        report = evaluate(args.data.read_bytes(), args.url, args.splits)
        with args.output.open("x", encoding="utf-8") as out:
            json.dump(report, out, indent=2, allow_nan=False)
            out.write("\n")
    except EvaluationError as exc:
        sys.exit(str(exc))
    except (OSError, ValueError, HTTPException, RecursionError):
        sys.exit("Unable to read data, contact local llama.cpp or write the report")


if __name__ == "__main__":
    main()
