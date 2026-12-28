"""Adapt selected CLINC150 intents for local evaluation. See external-study.md."""
import hashlib
import json
from datetime import datetime, timedelta, timezone
from pathlib import Path
import sys
import unicodedata

SHA256 = "36923c3705a59e08fe9c3883d8bc2dd966ef93e22cb78ac41171782a698d56e0"
TEAMS = {
    "Identity": ("account_blocked", "pin_change", "freeze_account"),
    "Workplace": ("find_phone", "sync_device", "reset_settings"),
    "People": ("pto_balance", "pto_request", "pto_request_status", "pto_used"),
    "Collaboration": ("meeting_schedule", "schedule_meeting", "calendar", "calendar_update"),
}


def generate(data):
    routes, intents = {}, {}
    for team, labels in TEAMS.items():
        for label in labels:
            route = f"C{len(routes)+1:02}"
            intents[label] = route
            routes[route] = dict(team=team, level1=team, level2=label.replace("_", " "), system="Support")
    seen, issues, targets = set(), [], {}
    for part, split in (("train", "train"), ("val", "validation"), ("test", "test"),
                        ("oos_test", "challenge")):
        for text, intent in data[part]:
            if intent not in intents and not (part == "oos_test" and intent == "oos"):
                continue
            key = "".join(c for c in unicodedata.normalize("NFKC", text).casefold() if c.isalnum())
            if not key or key in seen:
                continue
            seen.add(key)
            issue = f"INT-{len(issues)+1}"
            stamp = datetime(2025, 1, 1, tzinfo=timezone.utc) + timedelta(minutes=len(issues))
            issues.append(dict(id=issue, language="en", created_at=stamp.isoformat(),
                               features=dict(summary=text, description="")))
            targets[issue] = dict(route=intents.get(intent), split=split,
                                  action="review" if intent == "oos" else "suggest")
    profile = dict(project="INT", features=["summary", "description"], route_catalog="routes.json",
                   automatic_routes=[], write_enabled=False,
                   search=dict(history_split="train", exclude_self=True))
    return dict(profile=profile, routes=routes, issues=issues, targets=targets, relevance={})


if __name__ == "__main__":
    from collections import Counter
    if len(sys.argv) != 3:
        sys.exit("Usage: python ml/clinc_study.py DATA_FULL_JSON NEW_DIRECTORY")
    source = Path(sys.argv[1]).read_bytes()
    if hashlib.sha256(source).hexdigest() != SHA256:
        sys.exit("Unexpected CLINC150 source revision")
    payload = generate(json.loads(source))
    output = Path(sys.argv[2])
    output.mkdir(parents=True, exist_ok=False)
    for name, value in payload.items():
        (output / f"{name}.json").write_text(json.dumps(value, ensure_ascii=False) + "\n",
                                             encoding="utf-8", newline="\n")
    (output / "ATTRIBUTION.txt").write_text(
        "Adapted from CLINC150 by Larson et al. (2019), https://github.com/clinc/oos-eval\n"
        "CC BY 3.0 https://creativecommons.org/licenses/by/3.0/\n"
        "Selected intents, deduplicated and converted to synthetic Ariadne records.\n",
        encoding="utf-8", newline="\n")
    print(dict(Counter(row["split"] for row in payload["targets"].values())))
