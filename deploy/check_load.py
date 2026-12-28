"""D4 accelerated synthetic pilot. Only run with deploy/load.yaml on a disposable stack."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import http.cookiejar
import json
import math
import os
from pathlib import Path
import subprocess
import sys
from time import monotonic, sleep
from urllib.request import build_opener, HTTPCookieProcessor, ProxyHandler, Request

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "examples" / "jira"))
from mock import load_ticket

STD = "projects/STD"
MODEL = "Word TF-IDF"


def docker(service, *command):
    args = ["docker", "compose", "exec", "-T", service, *command]
    return subprocess.check_output(args, text=True, timeout=30, stderr=subprocess.DEVNULL)


def session():
    root = f"http://127.0.0.1:{int(os.environ['ARIADNE_TEST_PORT'])}/api/"
    opener = build_opener(ProxyHandler({}), HTTPCookieProcessor(http.cookiejar.CookieJar()))

    def api(path, body=None, method=None):
        req = Request(root + path, None if body is None else json.dumps(body).encode(),
                      {"Content-Type": "application/json", "X-Ariadne": "1"}, method=method)
        with opener.open(req, timeout=1200 if path.endswith("/train") else 60) as response:
            return json.load(response)

    api("login", dict(user="admin", password=os.environ["ARIADNE_ADMIN_PASSWORD"]))
    return api


def distribution(values):
    values = sorted(values)
    if not values:
        return None
    return {f"p{p}": round(values[math.ceil(p * len(values) / 100) - 1], 3) for p in (50, 95, 100)}


def resources():
    readings = {}
    for service in ("workspace", "fixture", "db"):
        try:
            text = docker(service, "sh", "-c",
                          "cd /sys/fs/cgroup && cat memory.peak memory.current cpu.stat")
            peak, current, *stats = text.splitlines()
            usage = dict(row.split() for row in stats)["usage_usec"]
            readings[service] = dict(lifetime_peak_mib=round(int(peak)/2**20, 1),
                                     current_mib=round(int(current)/2**20, 1),
                                     cpu_seconds=int(usage)/1e6)
        except (ValueError, KeyError, subprocess.SubprocessError):
            readings[service] = None
    return readings


def sample(api, output):
    output["analytics_ms"] = []
    for _ in range(5):
        start = monotonic()
        report = api(STD + "/analytics?days=30")
        assert not report["unavailable"]
        output["analytics_ms"].append(round(1000 * (monotonic() - start), 2))
    output["analytics_ms"] = distribution(output["analytics_ms"])


def train(api):
    revision = api(STD)["revision"]
    start = monotonic()
    result = api(STD + "/train", dict(revision=revision, include_qwen=False))
    end = monotonic()
    assert result["candidate"] and all(row["n"] == 10000 for row in result["models"])
    return start, end, result["revision"]


def prepare(api, reuse, output):
    # Verify both the target of HTTP mutations and the Compose project.
    assert os.environ["COMPOSE_PROJECT_NAME"] != "ariadne"
    assert docker("fixture", "sh", "-c", 'echo "$ARIADNE_MOCK_LOAD"').strip() == "1"
    assert not api(STD + "/routing")["global_enabled"]
    assert api(STD + "/simulator")["webhook"]
    api(STD + "/check", {"issue": "STD-2000000"})
    assert not api("projects/LAB/routing")["policy"]["enabled"]
    if not reuse:
        assert not api(STD)["trained"] and not api(STD + "/simulator")["issues"]
        api(STD + "/index", {"polling": False}, "PUT")
        print("Training on 50,000 resolved issues", flush=True)
        start, end, revision = train(api)
        output["initial_train_s"] = round(end-start, 3)
        api(STD + "/activate", dict(revision=revision, model=MODEL))
        start = monotonic()
        api(STD + "/schedules/index/run", {})
        while not api(STD + "/index")["snapshot"]:
            if monotonic()-start > 600:
                raise TimeoutError("Index not ready")
            sleep(1)
        output["index_s"] = round(monotonic()-start, 3)
    assert api(STD)["model"] == MODEL and api(STD + "/index")["snapshot"]["total"] == 50000
    path = STD + "/routing"
    policy = dict(enabled=True, mode="semi", fields=["components"], transitions={},
                  publish=True, fill_threshold=0.8, transition_threshold=0.95)
    api(path, dict(policy=policy, revision=api(path)["revision"]), "PUT")


def run(args, output):
    port = subprocess.check_output(["docker", "compose", "port", "workspace", "8787"],
                                   text=True, timeout=30).strip()
    if not __debug__ or port != "127.0.0.1:" + os.environ["ARIADNE_TEST_PORT"]:
        raise SystemExit("Require assertions and the selected Compose workspace port")
    api = session()
    prepare(api, args.reuse, output)
    monitor, trainer = session(), session()
    start_resources = resources()
    expected, starts, depths = {}, [], []
    sim = STD + "/simulator"
    print(f"Submitting {args.count} issues with background training", flush=True)
    api("routing/global", {"enabled": True}, "PUT")
    try:
        with ThreadPoolExecutor(max_workers=1) as pool:
            training = pool.submit(train, trainer)
            for i in range(args.count):
                if starts:
                    sleep(max(0, starts[-1]+args.interval-monotonic()))
                fields = load_ticket(i % 256)["fields"]
                starts.append(monotonic())
                row = api(sim, dict(action="create", summary=fields["summary"],
                                    description=fields["description"], labels=fields["labels"]))
                expected[row["key"]] = fields["components"][0]["id"]
                output["webhook_failures"] += int(row["delivery"] != "sent")
                counts = monitor(STD + "/stats")
                depths.append(counts["total"] - counts["completed"])
            deadline = monotonic() + args.timeout
            while True:
                rows = {r["key"]: r for r in monitor(sim)["issues"] if r["key"] in expected}
                if all(rows.get(k, {}).get("automation") for k in expected) or monotonic() > deadline:
                    break
                sleep(0.5)
                counts = monitor(STD + "/stats")
                depths.append(counts["total"] - counts["completed"])
            begin, end, _ = training.result()
    finally:
        api("routing/global", {"enabled": False}, "PUT")
    output.update(training_s=round(end-begin, 3), arrivals_during_training=sum(begin <= t <= end for t in starts),
                  observed_peak_unfinished=max(depths), submission_span_s=round(starts[-1]-starts[0], 3),
                  actual_interval_s=distribution([b-a for a,b in zip(starts, starts[1:])]))
    # PostgreSQL timestamps include queueing and the final acknowledgement, without client clock skew.
    sql = """SELECT issue_id,extract(epoch from completed_at-received_at),
        extract(epoch from routed_at-received_at),routing_outcome->>'status'
        FROM ariadne.imports WHERE project_key='STD'"""
    results = docker("db", "psql", "-XAt", "-U", "ariadne", "-d", "ariadne", "-c", sql)
    delays, actions = [], []
    for line in results.splitlines():
        key, ready, final, status = line.split("|")
        if key not in expected:
            continue
        if ready:
            delays.append(float(ready))
        row = rows.get(key, {})
        receipt = row.get("automation") or {}
        if (status == "applied" and final and row.get("outputs") == {"components": [expected[key]]}
                and receipt.get("commented") and receipt.get("comment") and row["version"] == 2):
            actions.append(float(final))
    output.update(ready_s=distribution(delays), applied_s=distribution(actions),
                  within_15s=sum(d <= 15 for d in actions), over_15s=sum(d > 15 for d in actions),
                  errors=args.count-len(actions), resources=resources())
    for name, usage in output["resources"].items():
        if usage and start_resources[name]:
            usage["cpu_seconds"] = round(usage["cpu_seconds"] - start_resources[name]["cpu_seconds"], 3)
    sample(api, output)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--count", type=int, default=100, choices=(100, 200))
    parser.add_argument("--interval", type=float, default=0.25)
    parser.add_argument("--timeout", type=int, default=300)
    parser.add_argument("--reuse", action="store_true")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    report = dict(history=50000, requested=args.count, min_interval_s=args.interval, webhook_failures=0)
    try:
        run(args, report)
    except Exception as error:
        report["failure"] = type(error).__name__
        raise
    finally:
        text = json.dumps(report, indent=2)
        print(text)
        if args.output:
            args.output.write_text(text + "\n", encoding="utf-8")
    if report["errors"] or report["webhook_failures"] or report["over_15s"]:
        sys.exit(1)
