"""Compare frozen E5 class representations on Northstar train and validation only."""
import hashlib
import json
from pathlib import Path

import numpy as np

from encoder import Encoder, FILES


ROOT = Path(__file__).resolve().parents[1]
DATA = ROOT / "examples" / "northstar"
SPLITS = ("train", "validation")
COVERAGES = (1.0, 0.75, 0.50, 0.25)


def load():
    targets = json.loads((DATA / "targets.json").read_bytes())
    allowed = {key: t for key, t in targets.items() if t["split"] in SPLITS}
    # Northstar stores the two development splits first, in chronological order.
    # Decode just those records. Refuse to continue if this ordering changes.
    rows = {name: [] for name in SPLITS}
    parser = json.JSONDecoder()
    with (DATA / "issues.json").open(encoding="utf-8") as source:
        if source.readline().strip() != "[":
            raise ValueError("Expected Northstar issue array")
        for _ in range(len(allowed)):
            text = ""
            for line in source:
                text += line
                try:
                    row, _end = parser.raw_decode(text.lstrip())
                except json.JSONDecodeError:
                    continue
                break
            else:
                raise ValueError("Incomplete issue")
            target = allowed.pop(row["id"])
            fields = row["features"]
            rows[target["split"]].append((
                row["id"], target["route"], row["language"],
                fields["summary"] + "\n" + fields["description"],
            ))
    if allowed or any(len(rows[s]) != 52 for s in SPLITS):
        raise ValueError("Unexpected Northstar split")
    routes = json.loads((DATA / "routes.json").read_bytes())
    labels = sorted({item[1] for item in rows["train"]})
    names = [" ".join(routes[label][k] for k in ("team", "level1", "level2"))
             for label in labels]
    return rows, labels, names


def unit(matrix):
    norms = np.linalg.norm(matrix, axis=1, keepdims=True)
    if not np.all(np.isfinite(norms) & (norms > 0)):
        raise ValueError("Expected finite nonzero vectors")
    return matrix / norms


def score_matrices(train, queries, metadata, groups):
    def centers(x):
        return unit(np.stack([x[g].mean(axis=0) for g in groups]))

    def nearest(x, q):
        # Collapse training neighbours to one maximum per distinct route.
        pairwise = q @ x.T
        return np.stack([pairwise[:, g].max(axis=1) for g in groups], axis=1)

    means = centers(train)
    origin = train.mean(axis=0)
    centered_train = unit(train - origin)
    centered_queries = unit(queries - origin)
    return {
        "1nn": nearest(train, queries),
        "centroid": queries @ means.T,
        "centered_1nn": nearest(centered_train, centered_queries),
        "centered_centroid": centered_queries @ centers(centered_train).T,
        "route_text": queries @ metadata.T,
        "blend": queries @ unit(0.5 * means + 0.5 * metadata).T,
    }


def metrics(scores, truth, languages):
    # Columns follow sorted route IDs. Stable sort gives deterministic ties.
    order = np.argsort(-scores, axis=1, kind="stable")
    ranked = np.take_along_axis(scores, order[:, :2], axis=1)
    margin = ranked[:, 0] - ranked[:, 1]
    predicted = order[:, 0]
    correct = predicted == truth
    masks = {"all": np.ones(len(truth), dtype=bool)}
    masks.update({lang: languages == lang for lang in sorted(set(languages))})

    def breakdown(mask, accepted):
        n = int(mask.sum())
        chosen = mask & accepted
        count = int(chosen.sum())
        hits = int(correct[chosen].sum())
        return dict(n=n, accepted=count, correct=hits, coverage=count / n,
                    precision=hits / count if count else None)

    def summarize(mask):
        classes = np.union1d(truth[mask], predicted[mask])
        f1 = [2 * (mask & correct & (truth == c)).sum() /
              ((mask & (truth == c)).sum() + (mask & (predicted == c)).sum())
              for c in classes]
        return dict(n=int(mask.sum()), correct=int(correct[mask].sum()),
                    accuracy=float(correct[mask].mean()), macro_f1=float(np.mean(f1)),
                    median_margin=float(np.median(margin[mask])))

    curve = []
    for fraction in COVERAGES:
        threshold = np.sort(margin)[-int(np.ceil(len(margin) * fraction))]
        curve.append(dict(target=fraction, min_margin=float(threshold),
                          groups={k: breakdown(m, margin >= threshold) for k, m in masks.items()}))
    return dict(validation={k: summarize(m) for k, m in masks.items()}, curve=curve)


def main():
    rows, labels, names = load()
    worker = Encoder(ROOT / ".local" / "e5")

    def embed(texts):
        return np.asarray(worker.encode(texts), dtype=np.float32)

    train = rows["train"]
    validation = rows["validation"]
    groups = [np.array([r[1] == label for r in train]) for label in labels]
    matrices = score_matrices(embed([r[3] for r in train]), embed([r[3] for r in validation]),
                              embed(names), groups)
    truth = np.array([labels.index(r[1]) for r in validation])
    languages = np.array([r[2] for r in validation])
    inputs = json.dumps([rows, labels, names], ensure_ascii=False).encode("utf-8")
    report = dict(encoder="intfloat/multilingual-e5-small", files=FILES,
                  input_sha256=hashlib.sha256(inputs).hexdigest(),
                  train=len(train), validation=len(validation), classes=len(labels),
                  methods={k: metrics(v, truth, languages) for k, v in matrices.items()})
    print(json.dumps(report, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
