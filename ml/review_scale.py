"""Measure E5 review on INT and a local repeated-history stress fixture."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
LOCAL = ROOT / ".local"


def scan(path):
    start = time.perf_counter()
    raw = subprocess.check_output([
        "docker", "run", "--rm", "--network", "none", "--read-only",
        "--mount", f"type=bind,source={LOCAL / 'e5'},target=/app/.local/e5,readonly",
        "--mount", f"type=bind,source={path},target=/app/study,readonly",
        "ariadne:local-e5", "audit-labels", "/app/study", "e5",
    ])
    elapsed = time.perf_counter() - start
    return json.loads(raw)["findings"], round(elapsed, 2)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--unique", action="store_true", help="Use 48,321 different device IDs")
    args = parser.parse_args()
    source = LOCAL / "clinc-study"
    def read(name):
        return json.loads((source / (name + ".json")).read_bytes())

    issues, targets, routes = read("issues"), read("targets"), read("routes")
    subset = [r for r in issues if targets[r["id"]]["split"] in ("train", "validation")]
    if len(subset) != 1679 or "CLI-PRINT" in routes:
        raise ValueError("Expected the pinned INT study")
    exact, seconds = scan(source)
    # Preserve the original benchmark. Repeated print incidents add one new
    # class and change the vector center without changing the INT split.
    routes["CLI-PRINT"] = dict(team="Workplace", level1="Devices", level2="Printing", system="Office")
    for n in range(50_000 - len(subset)):
        key = f"LOAD-{n}"
        row = dict(id=key, language="en", created_at="2024-01-01T00:00:00+00:00",
                   features=dict(summary=f"Printer {n if args.unique else n % 320} has a paper jam", description=""))
        issues.append(row)
        subset.append(row)
        targets[key] = dict(route="CLI-PRINT", split="train", action="suggest")
    with tempfile.TemporaryDirectory(dir=LOCAL) as folder:
        path = Path(folder)
        for key, value in dict(profile=read("profile"), issues=issues, targets=targets,
                               routes=routes, relevance={}).items():
            (path / (key + ".json")).write_text(json.dumps(value), encoding="utf-8")
        large, duration = scan(path)
    def semantic(hits):
        return {key: v["peer"] for key, v in hits.items()
                if key.startswith("INT-") and v["reason"] == "semantic"}
    base, approx = semantic(exact), semantic(large)
    print(json.dumps(dict(rows=len(subset), distinct_texts=len({
        (r["features"]["summary"], r["features"]["description"]) for r in subset}),
        reference_rows=1679, reference_seconds=seconds, expanded_seconds=duration,
        reference_semantic_rows=len(base), expanded_semantic_rows=len(approx),
        retained_rows=len(base.keys() & approx.keys()),
        identical_peers=sum(approx.get(k) == v for k, v in base.items())), indent=2))


if __name__ == "__main__":
    main()
