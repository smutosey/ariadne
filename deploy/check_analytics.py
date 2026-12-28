"""Disposable hybrid CPU Compose. Uses fresh LAB and the STD history from check_review.py."""
import os
import secrets

import check_routing as routing
from check_setup import login

admin = routing.admin = login("admin", os.environ["ARIADNE_ADMIN_PASSWORD"])
lab, std = routing.LAB, routing.STD
path = lab + "/analytics"
study = path + "/measurements"
baseline = admin(path)
assert baseline["summary"]["completed"] == 5 and not baseline["summary"]["confirmed"]
assert baseline["impact"]["saved_seconds"] is None
assert baseline["summary"]["accuracy"] is None
assert baseline["health"]["database"] and baseline["health"]["simulator"]
assert baseline["health"]["jobs"] == {"failed": 0, "queued": 0, "running": 0}
for days in (0, 91):
    admin(path + "?days=" + str(days), code=400)
reviewed = admin(std + "/analytics")
assert reviewed["feedback"] == {"pending": 0, "accepted": 3, "rejected": 1}
assert reviewed["summary"]["confirmed"] == reviewed["summary"]["corrections"] == 2
assert sum(cell["count"] for cell in reviewed["matrix"]) == 2

sample = dict(source="observation", before_seconds=180, after_seconds=60,
              before_count=20, after_count=25, comparable=True)
account = dict(user="viewer_" + secrets.token_hex(4), roles={"LAB": "viewer"})
password = secrets.token_hex(20)
admin("access/users", dict(account, enabled=True, password=password))
try:
    viewer = login(account["user"], password)
    assert not viewer(path)["impact"]["editable"]
    viewer(study, dict(revision=0, sample=sample), 403, "PUT")
    viewer(std + "/analytics", code=403)
finally:
    admin("access/users", dict(account, enabled=False))

assert not admin(lab + "/routing")["global_enabled"]
routing.save(lab, routing.AUTO)
try:
    admin("routing/global", {"enabled": True}, method="PUT")
    first = routing.create()
    second = routing.create()
    for key in (first, second):
        routing.applied(lab, key, routing.REMOTE, "dispatch")
finally:
    admin("routing/global", {"enabled": False}, method="PUT")
    routing.save(lab, dict(routing.SEMI, enabled=False))

sim = lab + "/simulator"
admin(sim, dict(action="update", key=first, version=2, resolved=True))
assert admin(path)["summary"]["confirmed"] == 0
admin(sim, dict(action="update", key=second, version=2, resolved=True, outputs=routing.INVOICE))
third = routing.create()
routing.unchanged(lab, third)
admin(sim, dict(action="update", key=third, version=1, resolved=True, outputs=routing.REMOTE))
report = admin(path + "?days=7")
counts = report["summary"]
assert report["input"]["current"]["samples"] == 8
assert report["input"]["previous"]["mean_summary_chars"] is None
assert counts["completed"] == counts["total"] == 8
assert counts["dispatched"] == counts["applied"] == 2 and counts["automation_rate"] == 0.25
assert counts["correct"] == 1 and counts["confirmed"] == 2 and counts["accuracy"] == 0.5
assert sum(row["completed"] for row in report["daily"]) == 8
assert len(report["daily"]) == 7 and len(report["matrix"]) == 2
remote = next(row for row in report["routes"] if row["id"] == "remote")
assert (remote["precision"], remote["recall"], remote["f1"]) == (0.5, 1, 2/3)
assert all(key not in str(report) for key in (first, second, third))
assert report["impact"]["saved_seconds"] is None
for field, value in [("before_count", 0), ("after_seconds", -1), ("source", "unknown"),
                     ("comparable", False), ("before_seconds", 86401)]:
    admin(study, dict(revision=0, sample=dict(sample, **{field: value})), 400, "PUT")
assert admin(study, dict(revision=0, sample=sample), method="PUT")["revision"] == 1
admin(study, dict(revision=0, sample=sample), 409, "PUT")
assert admin(path)["impact"]["saved_seconds"] == 240
assert admin(std + "/analytics")["impact"]["saved_seconds"] is None
admin(sim, dict(action="update", key=second, version=3, readable=False))
hidden = admin(path)
assert hidden["summary"]["confirmed"] == 1 and hidden["summary"]["accuracy"] == 1
assert hidden["impact"]["saved_seconds"] == 120
admin(study, dict(revision=1, sample=dict(sample, after_seconds=210)), method="PUT")
assert admin(path)["impact"]["saved_seconds"] == -30
admin(study, dict(revision=2, sample=None), method="PUT")
assert admin(path)["impact"]["saved_seconds"] is None
assert sum(e["action"] == "analytics.measurements" for e in admin(lab + "/audit")["entries"]) == 3
print("Visibility, corrections, independent confirmations, matrix, RBAC and time estimates OK")
