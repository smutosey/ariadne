"""Summarize paired Northstar runs. Only class counts and metrics leave the reports."""
import json
from pathlib import Path
import sys
from collections import Counter


def summarize(e5, qwen, targets):
    counts = Counter(row["route"] for row in targets.values() if row["split"] == "train")
    assert len(counts) == e5["classes"] and sum(counts.values()) == e5["train"]
    result = {"training":e5["train"], "classes_per_training_count":dict(Counter(counts.values()))}
    for split in ("validation","test","blind","challenge"):
        rows = e5["models" if split=="validation" else split]
        models = {r["name"]:r for r in rows if r["name"] in ("E5 + catalog","E5 + centered catalog")}
        assert len(models) == 2
        for mode in ("all","one"):
            models["Qwen "+mode] = qwen[mode][split]
        reference = qwen["all"][split]
        result[split] = {}
        for name, row in models.items():
            classes = row["quality"]["classes"]
            assert row["quality"]["split"] == split
            assert len(classes) == len(counts) and {c["id"] for c in classes} == set(counts)
            assert all(c["training"] == counts[c["id"]] for c in classes)
            assert sum(c["support"] for c in classes) == reference["routable"]
            assert sum(c["predicted"] for c in classes) == row["accepted"]
            accepted_correct = sum(c["correct"] for c in classes)
            assert accepted_correct <= row["correct"]
            first = {c["id"]:row["confusion"].get(c["id"],{}).get(c["id"],0)
                     if "confusion" in row else c["correct"] for c in classes}
            assert sum(first.values()) == row["correct"]
            strata = {}
            for size in sorted(set(counts.values())):
                group = [c for c in classes if c["training"] == size]
                strata[size] = {"routable":sum(c["support"] for c in group),
                                "correct_first":sum(first[c["id"]] for c in group),
                                "predicted_into_group":sum(c["predicted"] for c in group),
                                "correct_accepted":sum(c["correct"] for c in group)}
            result[split][name] = {
                "total":reference["total"], "routable":reference["routable"],
                "correct_first":row["correct"], "correct_accepted":accepted_correct,
                "accepted":row["accepted"], "missed_review":row["missed_review"],
                "prompt_sha256":row.get("prompt_sha256"), "by_training_count":strata}
    return result


if __name__ == "__main__":
    def read(path):
        return json.loads(Path(path).read_text(encoding="utf-8-sig"))
    print(json.dumps(summarize(read(sys.argv[1]),read(sys.argv[2]),
          read("examples/northstar/targets.json")),indent=2))
