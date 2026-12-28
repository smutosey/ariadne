"""Reproduce the local Qwen comparison or verify and summarize cached CLI output."""
import argparse
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
DATA = {
    "clinc-study": ("INT", ROOT / ".local/clinc-study"),
    "browser-study": ("WEB", ROOT / ".local/browser-study"),
    "ns": ("NS", ROOT / "examples/northstar"),
}
KEYS = ("model", "limit", "total", "routable", "correct", "accepted", "unnecessary_review",
        "review_correct", "missed_review", "mean_prompt_tokens", "max_prompt_tokens",
        "mean_ms", "p95_ms", "prompt_sha256", "adapter_sha256")


def predict(path, mode, split, limit):
    cmd = ["docker", "run", "--rm", "--network", "ariadne_workspace-inference", "--read-only",
           "-e", "ARIADNE_QWEN=1", "-e", "ARIADNE_QWEN_COMPOSE=1",
           "--mount", f"type=bind,source={path},target=/app/study,readonly",
           "ariadne:local", "qwen-scale", "/app/study", split, mode, str(limit)]
    if mode in ("all", "lora"):
        cmd = ["docker", "exec", "ariadne-lab-1", "ariadne", "qwen-scale",
               "examples/northstar", split, mode]
    return subprocess.check_output(cmd)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--summarize", action="store_true", help="Read reports only, without inference")
    parser.add_argument("--with-lora", action="store_true", help="Include NS full prompt and adapter")
    parser.add_argument("--quarantine", action="store_true", help="Repeat retrieval on screened INT and WEB")
    args = parser.parse_args()
    if not args.summarize:
        args.directory.mkdir(parents=True, exist_ok=False)
    results = {}
    for name, (project, path) in DATA.items():
        if args.quarantine and project == "NS":
            continue
        if args.quarantine:
            path = path.with_name(path.name + "-strict")
        prefix = "strict" if args.quarantine else "sc"
        modes = {"retrieved": 5} if args.quarantine else {"static": 1, "retrieved": 5}
        if args.with_lora and project == "NS":
            modes.update(all=None, lora=None)
        labels = json.loads((path / "targets.json").read_bytes()).values()
        results[project] = {}
        digests = {}
        for split in ("test", "challenge"):
            part = [r for r in labels if r["split"] == split]
            n = sum(r["route"] is not None for r in part)
            rows = results[project][split] = {}
            for mode, limit in modes.items():
                target = args.directory / f"{prefix}-{name}-{split}-{mode}.json"
                if not args.summarize:
                    target.write_bytes(predict(path, mode, split, limit))
                r = json.loads(target.read_bytes())
                if not (r["project"] == project and r["split"] == split and r["strategy"] == mode
                        and r.get("limit") == limit and r["total"] == len(part) and r["routable"] == n
                        and r["review_correct"] + r["missed_review"] == len(part) - n
                        and r["accepted"] + r["unnecessary_review"] == n + r["missed_review"]
                        and sum(c["correct"] for c in r["quality"]["classes"]) == r["correct"]
                        and (r["accuracy"] is None) == (n == 0)
                        and digests.setdefault(mode, r["prompt_sha256"]) == r["prompt_sha256"]
                        and 0 < r["mean_prompt_tokens"] <= r["max_prompt_tokens"] <= 4096):
                    raise ValueError(f"Inconsistent report {name}/{split}/{mode}")
                rows[mode] = {k: r[k] for k in KEYS if k in r}
        if "lora" in modes and digests["lora"] != digests["all"]:
            raise ValueError("Adapter and base must use the same prompt")
    print(json.dumps(results, indent=2, ensure_ascii=True))


if __name__ == "__main__":
    main()
