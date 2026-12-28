"""Review acceptance on disposable STD with no prior proposals for STD-103/104."""
import os
import secrets
import time

from check_setup import login

admin = login("admin", os.environ["ARIADNE_ADMIN_PASSWORD"])
std = "projects/STD"
feedback = std + "/feedback"
policy = feedback + "/policy"
for _ in range(90):
    if admin(std + "/stats")["completed"] >= 5:
        break
    time.sleep(0.5)
assert not any(c["issue"] in ("STD-103", "STD-104") for c in admin(feedback)["items"])
original = admin(std + "/results/STD-103")
project = admin(std)
revision = project["revision"]
initial = admin(policy)
assert initial == dict(mode="all", revision=0, high_confidence=True, repeated=True, threshold=0.8)
selective = dict(initial, mode="selective", confirm_auto=True)
admin(policy, dict(selective, confirm_auto=False), 400, "PUT")
admin(policy, dict(selective, repeated=False, high_confidence=False), 400, "PUT")
admin(policy, dict(selective, threshold=1.1), 400, "PUT")

account = dict(user="review_" + secrets.token_hex(4), roles={"STD": "operator"})
password = secrets.token_hex(20)
admin("access/users", dict(account, enabled=True, password=password))
try:
    operator = login(account["user"], password)
    operator(policy, selective, 403, "PUT")
    assert operator(policy) == initial
    operator(std + "/activate", dict(revision=revision, model="Char TF-IDF"), 403)
    operator(std + "/rollback", dict(revision=revision), 403)
    unchanged = admin(std)
    for field in ("revision", "model", "candidate", "previous"):
        assert unchanged[field] == project[field]

    def submit(issue, route, status, reasons):
        body = dict(issue=issue, route=route, revision=revision)
        item_id = operator(feedback, body)["id"]
        row = next(c for c in admin(feedback)["items"] if c["id"] == item_id)
        assert row["status"] == status and row["reasons"] == reasons
        assert row["policy_revision"] == admin(policy)["revision"]
        assert row["reviewer"] is None
        return feedback + "/" + str(item_id)

    first = submit("STD-103", "network", "pending", ["all"])
    operator(first, dict(accept=True), 403)
    second = admin(policy, selective, method="PUT")
    admin(policy, selective, 409, "PUT")
    # A stale edit and a new operator session must preserve the project override.
    operator = login(account["user"], password)
    operator(policy, dict(second, mode="all"), 403, "PUT")
    assert operator(policy) == second == dict(initial, mode="selective", revision=1)
    admin(first, dict(accept=False))
    repeated = submit("STD-103", "billing", "pending", ["repeated"])
    auto = submit("STD-104", "network", "accepted", ["auto"])
    admin(auto, dict(accept=False), 409)
    third = admin(policy, dict(second, mode="off", confirm_auto=True), method="PUT")
    operator(feedback, dict(issue="STD-103", route="network", revision=revision), 409)
    admin(repeated, dict(accept=True))
    submit("STD-103", "network", "accepted", ["auto"])
    assert admin(policy) == third == dict(second, mode="off", revision=2)
    admin(policy, dict(initial, revision=third["revision"]), method="PUT")
    assert admin(std + "/results/STD-103") == original
    assert admin("projects/LAB/feedback/policy") == initial
    actions = {entry["action"] for entry in admin(std + "/audit")["entries"]}
    assert {"feedback.policy", "feedback.accepted", "feedback.rejected"} <= actions
    print("Review policy, permissions, history, pending protection and audit OK")
finally:
    admin("access/users", dict(account, enabled=False))
