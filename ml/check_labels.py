"""Conservative fixture audit. No issue text in reports, no relabeling."""
import argparse
from collections import Counter, defaultdict
import hashlib
import json
from pathlib import Path
import re
import shutil
import unicodedata

SNAPSHOTS = {
    "INT": "f545f55d6f3c1462e1debb42a0db80101e1b225e194c1788aa201eda5040b8e0",
    "WEB": "b3cfa0f3cc0940a1f7d15ca19789626594573d11011c81370c041ed7f881433e",
    "NS": "e1f1a61136a7f217c443ec55e41da117f3e56a6e6ae3b6ab3e5819a63083d593",
}
FLAGS = {
    "INT-2105": "pairing_context_unclear", "INT-2442": "transfer_or_sync",
    "INT-2882": "service_booking_or_calendar",
    "WEB-18": "unspecified_transfer_direction", "WEB-113": "unspecified_transfer_direction",
    "WEB-72": "unspecified_package", "WEB-124": "login_or_autofill",
    "WEB-142": "policy_or_network", "WEB-90": "local_save_or_download",
}
# Require positive evidence for the source intent. These rules are specific
# to the 14 English INT labels and never generate replacement labels.
EVIDENCE = {
    "C01": (r"account|bank", r"blocked|locked|hold|frozen|suspend|restrict|unable|can't|cannot|denied"),
    "C02": (r"\bpin\b|personal identification",),
    "C03": (r"account|bank", r"block|freeze|stop|hold|lock|frozen|suspend|disable"),
    "C04": (r"phone|cell|mobile", r"find|locat|lost|where|misplac|left|track|missing|look"),
    "C05": (r"phone|device|mobile|cell|bluetooth", r"connect|sync|pair|link|couple|tether"),
    "C06": (r"setting|factory|default", r"reset|revert|restore|back|original|default|factory"),
    "C07": (r"vacation|pto|time off|paid leave", r"left|more|remain|available|balance|saved|accru|still|have"),
    "C08": (r"vacation|pto|time off|days? off|leave", r"request|take|submit|apply|need|want|book"),
    "C09": (r"vacation|pto|time off|days? off|leave", r"status|approv|accepted|denied|update|hear|grant|decision|reject"),
    "C10": (r"vacation|pto|time off|days? off|leave", r"used|taken|take|spent|did i|gone|utiliz"),
    "C11": (r"\bmeet", r"when|what|time|today|scheduled|have|how many|any|next|list"),
    "C12": (r"\bmeet", r"schedul|book|arrange|set|add|plan|create|organize|reserve"),
    "C13": (r"calendar|event|schedul|appointment|plans",),
    "C14": (r"calendar|event|schedul|appointment", r"add|remove|cancel|change|clear|delete|move|put|erase|update|reschedule|schedule"),
}


def flag_int(label, text):
    if label is None:
        return None
    if label == "C12" and "room" in text:
        return "room_booking_or_meeting"
    if label == "C05" and re.search(r"disconnect|unsync|unpair|unlink|stop|no longer|forget|anymore", text):
        return "reverse_action"
    if label in ("C07", "C08") and re.search(r"\bused\b|approved|denied|request status", text):
        return "competing_leave_intent"
    if label == "C13" and re.search(r"\bmeet|delete|remove|cancel|add ", text):
        return "calendar_overlap"
    if label == "C03" and re.search(r"\bwhy\b|already|reason", text):
        return "account_status_or_action"
    if not all(re.search(pattern, text) for pattern in EVIDENCE[label]):
        return "insufficient_intent_evidence"
    return None


def audit(rows, targets, project):
    groups = defaultdict(list)
    flags = {}
    if len(rows) != len(targets) or {r["id"] for r in rows} != set(targets):
        raise ValueError("Invalid issue IDs")
    for row in rows:
        key = row["id"]
        label = targets[key]["route"]
        text = unicodedata.normalize("NFKC", row["features"]["summary"]).casefold()
        content = text + " " + row["features"]["description"].casefold()
        groups["".join(c for c in content if c.isalnum())].append(key)
        reason = FLAGS.get(key)
        if not reason and project == "INT":
            reason = flag_int(label, text)
        if reason:
            flags[key] = reason
    for keys in groups.values():
        if len(keys) > 1:
            conflict = len({targets[key]["route"] for key in keys}) != 1
            for key in keys:
                flags[key] = "conflicting_labels" if conflict else "duplicate"
    return flags


def check(path, output=None):
    def read(name):
        return json.loads((path / (name + ".json")).read_bytes())
    rows, targets, routes = read("issues"), read("targets"), read("routes")
    project = read("profile")["project"]
    digest = hashlib.sha256(json.dumps([rows, targets, routes], sort_keys=True).encode()).hexdigest()
    if SNAPSHOTS.get(project) != digest:
        raise ValueError("Fixture changed. Review labels before updating the snapshot.")
    flags = audit(rows, targets, project)
    removed = {key for key in flags if targets[key]["split"] == "train"}
    if output:
        if project == "NS" or read("relevance"):
            raise ValueError("Only INT and WEB support training quarantine")
        if {v["route"] for k, v in targets.items() if v["split"] == "train" and k not in removed} != set(routes):
            raise ValueError("A class would lose every training example")
        output.mkdir(parents=True, exist_ok=False)
        for name in ("profile.json", "routes.json", "relevance.json", "ATTRIBUTION.txt"):
            if (path / name).is_file():
                shutil.copyfile(path / name, output / name)
        for name, value in (("issues", [r for r in rows if r["id"] not in removed]),
                            ("targets", {k: v for k, v in targets.items() if k not in removed})):
            (output / (name + ".json")).write_text(json.dumps(value) + "\n", encoding="utf-8")
    return dict(project=project, snapshot=digest, total=len(rows), reasons=Counter(flags.values()),
                flagged_by_split=Counter(targets[k]["split"] for k in flags), flags=flags)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("fixture", type=Path)
    parser.add_argument("--quarantine", type=Path, help="New directory, keep evaluation sets intact")
    args = parser.parse_args()
    print(json.dumps(check(args.fixture, args.quarantine), indent=2))
