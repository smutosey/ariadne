"""Offline synthetic Northstar benchmark. Read only the pinned public safetensors."""
import hashlib
import json
import os
from collections import Counter
from pathlib import Path

os.environ["HF_HUB_OFFLINE"] = "1"
os.environ["TRANSFORMERS_OFFLINE"] = "1"
os.environ["HF_HUB_DISABLE_TELEMETRY"] = "1"

import torch
import transformers
from transformers import BertModel, BertTokenizerFast

MODEL = Path(".local/rubert")
DATA = Path("examples/northstar")
REVISION = "5441c5ea8026d4f6d7505ec004845409f1259fb1"
SHA256 = "69a21c123d486ce14f4d466a4a8966cd96c40d05e1fd961acd3e1373d1637e6a"


@torch.inference_mode()
def encode(texts):
    with (MODEL / "model.safetensors").open("rb") as f:
        if hashlib.file_digest(f, "sha256").hexdigest() != SHA256:
            raise ValueError("Unexpected RuBERT weights")
    tokenizer = BertTokenizerFast.from_pretrained(MODEL, local_files_only=True)
    model = BertModel.from_pretrained(
        MODEL, use_safetensors=True, local_files_only=True
    ).cpu().eval()
    batches = []
    for start in range(0, len(texts), 16):
        inputs = tokenizer(texts[start:start + 16], padding=True, truncation=True,
                           max_length=512, return_tensors="pt")
        cls = model(**inputs).last_hidden_state[:, 0, :]
        batches.append(torch.nn.functional.normalize(cls, dim=1))
    result = torch.cat(batches)
    if not torch.allclose(result.norm(dim=1), torch.ones(len(texts)), atol=1e-5):
        raise ValueError("Invalid normalized embedding")
    return result


def evaluate(query_ids, train_ids, vectors, targets, relevance):
    actual, predicted, correct, hits = Counter(), Counter(), Counter(), 0
    languages = {}
    bank = torch.stack([vectors[i] for i in train_ids])
    for q in query_ids:
        scores = (bank @ vectors[q]).tolist()
        ranked = sorted(zip(train_ids, scores), key=lambda x: (-x[1], x[0]))
        best_id, score = ranked[0]
        candidate = targets[best_id]["route"]
        truth = targets[q]["route"]
        actual[truth] += 1
        valid = score > 0 and not any(
            targets[k]["route"] != candidate and s == score for k, s in ranked[1:]
        )
        if valid:
            predicted[candidate] += 1
        ok = valid and candidate == truth
        if ok:
            correct[truth] += 1
        counts = languages.setdefault(query_ids[q], [0, 0])
        counts[0] += int(ok)
        counts[1] += 1
        hits += int(any(k in relevance[q] for k, _ in ranked[:3]))
    labels = sorted(set(actual) | set(predicted))
    return {
        "n": len(query_ids),
        "correct": correct.total(),
        "accuracy": correct.total() / len(query_ids),
        "macro_f1": sum(2 * correct[k] / (actual[k] + predicted[k]) for k in labels) / len(labels),
        "hits_at_3": hits,
        "recall_at_3": hits / len(query_ids),
        "language_correct_total": languages,
    }


def main():
    files = {k: (DATA / f"{k}.json").read_bytes() for k in ("issues", "targets", "relevance")}
    targets, relevance = json.loads(files["targets"]), json.loads(files["relevance"])
    rows = [r for r in json.loads(files["issues"]) if targets[r["id"]]["split"] != "challenge"]
    rows.sort(key=lambda r: (r["created_at"], r["id"]))
    splits = {s: {r["id"]: r["language"] for r in rows if targets[r["id"]]["split"] == s}
              for s in ("train", "validation", "test")}
    if [len(s) for s in splits.values()] != [52, 52, 52] or len(rows) != 156:
        raise ValueError("Unexpected Northstar split")
    train = list(splits["train"])
    for q in list(splits["validation"]) + list(splits["test"]):
        if len(relevance[q]) != 1 or relevance[q][0] not in train:
            raise ValueError("Expected one train reference per query")
    texts = [r["features"]["summary"] + "\n" + r["features"]["description"] for r in rows]
    vectors = {r["id"]: vector for r, vector in zip(rows, encode(texts), strict=True)}
    report = {
        "model": "cointegrated/rubert-tiny",
        "revision": REVISION,
        "sha256": SHA256,
        "torch": torch.__version__,
        "transformers": transformers.__version__,
        "input_sha256": {k: hashlib.sha256(v).hexdigest() for k, v in files.items()},
        "train": len(train),
    }
    for split in ("validation", "test"):
        report[split] = evaluate(splits[split], train, vectors, targets, relevance)
    print(json.dumps(report, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
