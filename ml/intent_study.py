"""Synthetic pair diagnostic. Run from repository root with local E5 and Qwen ready."""
import json
from pathlib import Path
import subprocess
from review_pairs import CASES


def run(cmd, data):
    return json.loads(subprocess.check_output(
        ["docker", "run", "--rm", "-i", "--read-only", *cmd],
        input=(json.dumps(data) + "\n").encode(), timeout=600))


def study(rows):
    pairs = [{k: row[k] for k in ("left", "right")} for row in rows]
    directory = Path(__file__).resolve().parents[1] / ".local/e5"
    vectors = run(["--network", "none", "--entrypoint", "/usr/local/bin/python",
                   "--mount", f"type=bind,source={directory},target=/app/.local/e5,readonly",
                   "ariadne:local-e5", "-I", "-u", "ml/encoder.py", ".local/e5"],
                  [s + "\n" for p in pairs for s in p.values()])
    scores = [sum(x*y for x, y in zip(a, b, strict=True))
              for a, b in zip(vectors[::2], vectors[1::2], strict=True)]
    cmd = ["--network", "ariadne_workspace-inference", "-e", "ARIADNE_QWEN=1",
           "-e", "ARIADNE_QWEN_COMPOSE=1", "ariadne:local-e5", "judge-pairs"]
    response = run(cmd, pairs)
    reverse = run(cmd, [dict(left=p["right"], right=p["left"]) for p in pairs])
    classes = ["same_intent", "different_intent", "unclear"]
    output = dict(model=response["model"], order_changes=0, columns=classes)
    for group in ("all", "e5_at_least_0.94", "consensus", "e5_consensus"):
        output[group] = {label: [0]*3 for label in classes}
    for row, score, first, second in zip(rows, scores, response["results"], reverse["results"], strict=True):
        output["order_changes"] += first["verdict"] != second["verdict"]
        index = classes.index(first["verdict"])
        output["all"][row["expected"]][index] += 1
        agreed = index if first == second else 2
        output["consensus"][row["expected"]][agreed] += 1
        if score >= 0.94:
            output["e5_consensus"][row["expected"]][agreed] += 1
            output["e5_at_least_0.94"][row["expected"]][index] += 1
    return output


if __name__ == "__main__":
    contrast = [dict(left=a, right=t, expected=label) for a, b, c in CASES
                for t, label in ((b, "same_intent"), (c, "different_intent"))]
    holdout = json.loads(Path(__file__).with_name("intent_pairs.json").read_bytes())
    print(json.dumps(dict(contrast=study(contrast), holdout=study(holdout)), indent=2))
