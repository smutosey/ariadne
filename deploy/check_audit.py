"""Verify section-only history on an untrained STD in a disposable simulator."""
import json
import os
import secrets
from check_setup import login

if not __debug__ or int(os.environ["ARIADNE_TEST_PORT"]) < 10000:
    raise SystemExit("Use an isolated test port and enable assertions")

admin = login("admin", os.environ["ARIADNE_ADMIN_PASSWORD"])
path = "projects/STD"
before = admin(path)
assert not before["model"] and not before["trained"] and not before["candidate"]
profile = before["profile"]
revision = before["revision"]
marker = "audit_probe_" + secrets.token_hex(8)
modified = dict(profile, training_jql="labels = " + marker,
                search=dict(limit=3, comment_template=marker + " {issues}"))
user = "audit_" + secrets.token_hex(5)
password = secrets.token_hex(24)
account = dict(user=user, roles={"STD": "project_admin"}, enabled=True)
admin("access/users", dict(account, password=password))
try:
    editor = login(user, password)
    editor(path + "/audit", code=403)
    change = dict(profile=modified, revision=revision)
    editor(path, change, method="PUT")
    editor(path, change, 409, "PUT")
    editor(path, dict(change, revision=revision + 1), method="PUT")
    restored = admin(path, dict(profile=profile, revision=revision + 2), method="PUT")
    assert restored["profile"] == profile
    log = admin(path + "/audit?category=settings")
    assert marker not in json.dumps(log)
    assert not admin(path + "/audit?q=" + marker)["entries"]
    saves = [entry for entry in log["entries"]
             if entry["action"] == "save" and entry["details"]["revision"] > revision]
    assert len(saves) == 3
    for i, entry in enumerate(reversed(saves), 1):
        assert entry["actor"] == ("admin" if i == 3 else user)
        assert entry["details"]["revision"] == revision + i
        assert entry["details"]["changed_sections"] == ([] if i == 2 else ["training_jql", "search"])
    print("Profile history, section allowlist, no-op save, stale revision and audit access OK")
finally:
    admin("access/users", dict(account, enabled=False))
