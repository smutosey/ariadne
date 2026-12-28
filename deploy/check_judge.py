"""Run after check_labels.py on an isolated E5 + Qwen simulator."""
import json
import os
import secrets
from check_setup import login

if not __debug__ or int(os.environ["ARIADNE_TEST_PORT"]) < 10000:
    raise SystemExit("Use an isolated test port and enable assertions")

project = "projects/DESK"
labels = project + "/labels"
endpoint = labels + "/analyze"
admin = login("admin", os.environ["ARIADNE_ADMIN_PASSWORD"])
previous = admin(labels)["snapshot"]


def create(summary, component):
    return admin(project + "/simulator", dict(action="create", summary=summary, labels=[],
                 resolved=True, notify=False, outputs={"components": [component]}))["key"]


a, b = [create("Export my quarterly billing report", c) for c in ("net", "accounts")]
c = create("Please enable automatic email notification for invoice payments", "net")
d = create("Please disable automatic email notification for invoice payments", "accounts")
for n in range(12):
    last = create(f"Terminal diagnostics case {n}", "net")

before = admin(labels)
revision = admin(project)["revision"]
assert before["qwen_available"] and before["semantic_available"]
request = dict(snapshot=before["snapshot"], semantic=False, issues=[a, b, c, d])
admin(endpoint, request | dict(snapshot=previous), 409)
for issues in ([], [a, a], [last], ["OTHER-999999"], [str(i) for i in range(41)]):
    admin(endpoint, request | dict(issues=issues), 400)
try:
    admin(endpoint, request | dict(peer=b), 422)
except json.JSONDecodeError:
    pass  # Axum rejected the unexpected field with a plain-text 422.
account = dict(user="judge_" + secrets.token_hex(4), roles={"DESK": "ml_engineer"}, enabled=True)
password = secrets.token_hex(24)
admin("access/users", dict(account, password=password))
try:
    login(account["user"], password)(endpoint, request, 403)
finally:
    admin("access/users", dict(account, enabled=False))
for mode in (False, True):
    result = admin(endpoint, request | dict(semantic=mode))
    assert result["snapshot"] == before["snapshot"]
    rows = result["results"]
    assert [r["issue"] for r in rows] == [a, b, c, d]
    assert [r["peer"] for r in rows] == [b, a, d, c]
    for left, right in ((0, 1), (2, 3)):
        for field in ("action", "object", "verdict", "reason"):
            assert rows[left][field] == rows[right][field]
    print("E5" if mode else "Words", rows[0]["verdict"], rows[2]["verdict"])
assert admin(labels) == before and admin(project)["revision"] == revision
print("Qwen pair review, stale snapshot, access and non-mutation checks OK")
