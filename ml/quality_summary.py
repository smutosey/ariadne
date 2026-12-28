"""Summarize local synthetic evaluate and qwen reports without storing query text."""
from pathlib import Path
import json
import sys


def summarize(directory):
    def read(name):
        return json.loads((directory / f"quality-{name}.json").read_text(encoding="utf-8"))

    data = read("e5")
    report = {"dataset": data["project"], "selected_on_validation": data["selected"],
              "training_examples": data["train"], "classes": data["classes"]}
    for split in ["validation", "test", "blind", "challenge"]:
        llm = read("qwen-" + split)
        assert llm["examples"] and llm["split"] == split
        rows = data["models" if split == "validation" else split] + [llm]
        result = []
        for m in rows:
            quality = m["quality"]
            classes = quality["classes"]
            assert quality["split"] == split
            assert len(classes) == data["classes"]
            assert sum(c["support"] for c in classes) == llm["routable"]
            assert sum(c["predicted"] for c in classes) == m["accepted"]
            correct = sum(c["correct"] for c in classes)
            assert correct == m["accepted"] - m["missed_review"] - m.get("wrong_routes", m["accepted"] - m["correct"] - m["missed_review"])
            assert 0 <= correct <= m["correct"]
            summary = {
                "model": m.get("name", llm["model"] + " · few-shot"),
                "routable": llm["routable"], "total": llm["total"],
                "correct_first": m["correct"], "accepted": m["accepted"],
                "correct_accepted": correct, "missed_review": m["missed_review"],
                "max_predictions_per_class": max(c["predicted"] for c in classes),
                "candidates": [c["id"] for c in classes if c["status"] == "candidate"],
                "recommendations": quality["recommendations"]
            }
            if split == "validation" and "calibration" in m:
                for key in ["calibration", "normal", "raised", "threshold_source"]:
                    summary[key] = m[key]
            result.append(summary)
        report[split] = result
    return report


if __name__ == "__main__":
    print(json.dumps(summarize(Path(sys.argv[1])), indent=2, ensure_ascii=False))
