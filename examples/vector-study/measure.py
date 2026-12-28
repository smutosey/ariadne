"""Measure serial warm top-3 queries against the same vectors."""
from load import api
import json
import math
import subprocess
import sys
import time
from itertools import islice


def worker(*cmd):
    return subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)


def call(proc, line):
    print(line, file=proc.stdin, flush=True)
    return proc.stdout.readline().strip()


def query(engine, q, mode):
    if engine == "rust":
        return json.loads(call(rust, f"{q} {mode}"))
    fields = {}
    if mode:
        fields["ok"] = 1
    if mode == 2:
        fields["cls"] = q % 40
    if engine == "pg":
        cond = " AND ".join(f"{k}={v}" for k, v in fields.items()) or "true"
        line = call(pg, f"SELECT array_to_json(ARRAY(SELECT id FROM ns_study "
                        f"WHERE {cond} ORDER BY v <#> '{vectors[q]}' LIMIT 3));")
        return json.loads(line)
    spec = {"params": {"exact": not ann, "hnsw_ef": 100}, "limit": 3}
    if fields:
        spec["filter"] = {"must": [{"key": k, "match": {"value": v}}
                                   for k, v in fields.items()]}
    body = json.dumps(spec)[:-1] + ',"query":' + vectors[q] + '}'
    return [p["id"] for p in api("POST", "/points/query", body)["points"]]


ann = sys.argv[1] == "indexed"
with open("vectors.txt") as f:
    vectors = [line.strip().split("|")[-1] for line in islice(f, 50000, None)]
info = api("GET", "")
assert info["points_count"] == 50000 and info["status"] == "green"
assert bool(info["indexed_vectors_count"]) == ann
rust = worker("./scan")
pg = worker("psql", "-XAtq", "-v", "ON_ERROR_STOP=1")
assert call(pg, "SELECT count(*) FROM ns_study;") == "50000"
assert call(pg, "SELECT count(*) FROM pg_indexes WHERE tablename='ns_study' "
            "AND indexdef LIKE '%USING hnsw%';") == str(int(ann))
if ann:
    call(pg, "SET hnsw.ef_search=100; SET hnsw.iterative_scan=strict_order; SELECT 1;")
report = {"qdrant_indexed": info["indexed_vectors_count"], "runs": []}
for mode in range(3):
    reference = []
    for engine in ("rust", "pg", "qdrant"):
        times, hits, short = [], 0, 0
        for q in range(55):
            start = time.perf_counter_ns()
            ids = query(engine, q, mode)
            elapsed = (time.perf_counter_ns() - start) / 1e6
            assert len(ids) == len(set(ids)) <= 3
            assert all(1 <= i <= 50000 and (not mode or i % 7)
                       and (mode != 2 or i % 40 == q % 40) for i in ids)
            if engine == "rust":
                assert len(ids) == 3
                reference.append(set(ids))
            if q >= 5:
                times.append(elapsed)
                hits += len(reference[q].intersection(ids))
                short += len(ids) < 3
        def percentile(p):
            return round(sorted(times)[math.ceil(p * len(times)) - 1], 3)
        row = dict(engine=engine, mode=mode, p50_ms=percentile(.5),
                   p95_ms=percentile(.95), hits_of_150=hits, short=short)
        print(row, flush=True)
        report["runs"].append(row)
for proc in (rust, pg):
    proc.stdin.close()
    assert proc.wait() == 0
with open(sys.argv[1] + ".json", "w") as out:
    print(json.dumps(report, indent=2), file=out)
