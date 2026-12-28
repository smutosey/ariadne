"""Exercise label review on a disposable CPU simulator with DESK unconfigured."""
import os
import secrets
from check_setup import login


if not __debug__ or int(os.environ["ARIADNE_TEST_PORT"]) < 10000:
    raise SystemExit("Use an isolated test port and enable assertions")

project = "projects/DESK"
labels = project + "/labels"
admin = login("admin", os.environ["ARIADNE_ADMIN_PASSWORD"])
assert "DESK" not in admin("session")["projects"]
routes = {"network": {"components": ["net"]}, "billing": {"components": ["accounts"]}}
profile = dict(project="DESK", issue_type="Incident", features=["summary", "description"],
               class_fields=["components"], rules=[], write_enabled=False, routes=routes)
admin("projects", {"profile": profile})
admin = login("admin", os.environ["ARIADNE_ADMIN_PASSWORD"])


def create(title, route):
    return admin(project + "/simulator", dict(action="create", summary=title, labels=[],
                 resolved=True, notify=False, outputs=routes[route]))["key"]


def row(key):
    result = admin(labels + "?filter=all&q=" + key)
    return next(r for r in result["rows"] if r["issue"] == key)


def decide(key, action, **options):
    previous = admin(labels)
    request = dict(snapshot=previous["snapshot"], issue=key, action=action, **options)
    assert admin(labels, request)["ok"]
    current = admin(labels)
    assert current["version"] == previous["version"] + 1
    assert current["snapshot"] != previous["snapshot"]
    admin(labels, dict(snapshot=previous["snapshot"], issue=key, action="approve"), 409)
    assert admin(labels)["snapshot"] == current["snapshot"]
    return current


def train():
    revision = admin(project)["revision"]
    trained = admin(project + "/train", dict(revision=revision, include_qwen=False))
    report = next(m for m in trained["models"] if m["name"] == "Char TF-IDF")
    assert report["dataset_id"] == admin(labels)["dataset_id"]
    counts = report["quality"]["classes"]
    return {r["id"]: r["training"] for r in counts}, {r["id"]: r["support"] for r in counts}


title = "Payment receipt missing after invoice settlement"
first = create(title, "network")
second = create(title, "billing")
# Chronological split keeps both conflicting rows in training.
for n in range(6):
    last = create(f"Router diagnostics for terminal {n}", "network")

initial = admin(labels)
assert initial["total"] == 24 and initial["flagged"] >= 2
assert initial["reviewed"] == initial["quarantined"] == 0
assert initial["matched"] == initial["flagged"]
for key, other in ((first, second), (second, first)):
    issue = row(key)
    assert issue["split"] == "train" and issue["reason"] == "conflict"
    assert issue["peer"]["issue"] == other
assert row(last)["split"] == "validation"

request = dict(snapshot=initial["snapshot"], issue=first, action="approve")
account = dict(user="labels_" + secrets.token_hex(4), roles={"DESK": "ml_engineer"}, enabled=True)
password = secrets.token_hex(24)
admin("access/users", dict(account, password=password))
try:
    engineer = login(account["user"], password)
    engineer(labels, code=403)
    engineer(labels, request, 403)
finally:
    admin("access/users", dict(account, enabled=False))

for invalid in (dict(action="unknown"), dict(action="correct"),
                dict(action="correct", route="missing"), dict(issue=last, action="quarantine"),
                dict(issue=last, action="correct", route="billing")):
    admin(labels, request | invalid, 400)
assert admin(labels)["snapshot"] == initial["snapshot"]

baseline, validation = train()
assert sum(baseline.values()) == 19 and sum(validation.values()) == 5
corrected = decide(first, "correct", route="billing")
assert corrected["dataset_id"] != initial["dataset_id"]
assert not admin(project)["candidate"]
assert corrected["comparison"] is None
assert row(first)["original"] == "network" and row(first)["route"] == "billing"
expected = dict(network=baseline["network"] - 1, billing=baseline["billing"] + 1)
assert train() == (expected, validation)
comparison = admin(labels)["comparison"]
assert comparison["model"] == "Char TF-IDF" and comparison["n"] == 5
assert all(0 <= comparison[k] <= 1 for k in ("before", "after"))
assert admin(labels + "?filter=reviewed")["matched"] == 1

held = decide(second, "quarantine")
assert held["quarantined"] == 1 and held["dataset_id"] != corrected["dataset_id"]
assert admin(labels + "?filter=quarantine")["rows"][0]["issue"] == second
assert train() == (dict(expected, billing=expected["billing"] - 1), validation)
restored = decide(second, "reset")
assert restored["quarantined"] == 0 and restored["dataset_id"] == corrected["dataset_id"]
assert decide(first, "reset")["dataset_id"] == initial["dataset_id"]
assert train() == (baseline, validation)
assert decide(second, "approve")["reviewed"] == 1
assert row(second)["action"] == "approve"
assert decide(second, "reset")["reviewed"] == 0
assert not admin(project + "/routing")["policy"]["enabled"]
print("Label conflicts, access, snapshots, correction, quarantine, reset and fixed validation OK")

# Edits in the simulator must not inherit decisions made for different content.
stale = decide(first, "correct", route="billing")
admin(project + "/simulator", dict(action="update", key=first, version=1,
      summary="Network adapter unavailable", notify=False))
admin(labels, dict(snapshot=stale["snapshot"], issue=first, action="approve"), 409)
assert row(first)["action"] is None and row(first)["route"] == "network"
assert train() == (baseline, validation)
assert admin(labels)["comparison"] is None
print("Matched validation metrics and source drift protection OK")
