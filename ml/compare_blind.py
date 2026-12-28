"""Run from the repository root in the E5 environment. No threshold tuning."""
import io
import json
import subprocess

import numpy as np

from prototypes import Encoder, ROOT, load, metrics, score_matrices


def rubert(texts):
    env = ROOT / ".local" / "rubert-venv"
    python = env / "bin/python"
    worker = """
import sys, json, numpy as np
sys.path.insert(0, "ml")
from rubert_reference import encode
np.save(sys.stdout.buffer, encode(json.load(sys.stdin.buffer)).numpy(), allow_pickle=False)
"""
    raw = subprocess.check_output(
        [str(python), "-B", "-c", worker], cwd=ROOT, input=json.dumps(texts).encode()
    )
    return np.load(io.BytesIO(raw), allow_pickle=False)


def main():
    rows, labels, names = load()
    train = rows["train"]
    blind = ROOT / "examples" / "blind"
    issues = json.loads((blind / "issues.json").read_bytes())
    ids = [r["id"] for r in issues]
    if len(ids) != 80 or len(set(ids)) != 80 or set(ids) & {r[0] for r in train}:
        raise ValueError("Unexpected blind IDs")
    queries = [r["features"]["summary"] + "\n" + r["features"]["description"]
               for r in issues]
    bank = [r[3] for r in train]
    groups = [np.array([r[1] == label for r in train]) for label in labels]
    encoder = Encoder(ROOT / ".local" / "e5")

    def embed(texts):
        return np.asarray(encoder.encode(texts), dtype=np.float32)

    e5 = score_matrices(embed(bank), embed(queries), embed(names), groups)
    vectors = rubert(bank + queries)
    pairwise = vectors[len(bank):] @ vectors[:len(bank)].T
    scores = {
        "e5_1nn": e5["1nn"],
        "e5_blend": e5["blend"],
        "rubert_tiny_1nn": np.stack([pairwise[:, g].max(axis=1) for g in groups], axis=1),
    }

    targets = json.loads((blind / "targets.json").read_bytes())
    if set(targets) != set(ids):
        raise ValueError("Blind targets do not match queries")
    truth = np.array([labels.index(targets[key]) for key in ids])
    languages = np.array([r["language"] for r in issues])
    report = {}
    for model, matrix in scores.items():
        results = metrics(matrix, truth, languages)["validation"]
        report[model] = {
            lang: {key: values[key] for key in ("n", "correct", "accuracy", "macro_f1")}
            for lang, values in results.items()
        }
    print(json.dumps(report, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
