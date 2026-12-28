"""Run against a disposable CPU simulator with DESK unconfigured."""
import os
import time
from check_setup import login

if not __debug__ or int(os.environ["ARIADNE_TEST_PORT"]) < 10000:
    raise SystemExit("Use an isolated test port and enable assertions")
admin = login("admin", os.environ["ARIADNE_ADMIN_PASSWORD"])
assert "DESK" not in admin("session")["projects"]
path = "projects/DESK"
support = {"components": ["support"]}
profile = dict(project="DESK", issue_type="Incident", features=["summary", "description"],
               class_fields=["components"], rules=[], write_enabled=False,
               routes={"network": {"components": ["net"]}, "billing": {"components": ["accounts"]}})
admin("projects", {"profile": profile})
admin = login("admin", os.environ["ARIADNE_ADMIN_PASSWORD"])


def train():
    return admin(path+"/train", dict(revision=admin(path)["revision"], include_qwen=False))


def configure(mode, minimum=2, excluded=(), code=200):
    policy = dict(mode=mode, minimum=minimum, excluded=list(excluded))
    return admin(path, dict(revision=admin(path)["revision"],
                            profile=dict(profile, new_classes=policy)), code, "PUT")


def add(n):
    admin(path+"/simulator", dict(action="create", summary=f"Assistance number {n}",
          resolved=True, labels=[], notify=False, outputs=support))


def unchanged(p):
    assert p["profile"]["routes"] == profile["routes"]


add(1)
unchanged(train())
configure("unknown", code=400)
configure("threshold", 0, code=400)
configure("next", excluded=[profile["routes"]["billing"]], code=400)
configure("next", excluded=[support, support], code=400)
configure("next", excluded=[support])
unchanged(train())
configure("threshold")
first = train()
unchanged(first)
active = admin(path+"/activate", dict(revision=first["revision"], model="Word TF-IDF"))
add(2)
expanded = train()
assert expanded["model"] == active["model"] == "Word TF-IDF" and expanded["candidate"]
routes = expanded["profile"]["routes"]
new, = set(routes) - set(profile["routes"])
assert routes[new] == support
assert admin(path+"/experiments")["runs"][0]["report"]["added_routes"] == [new]
assert train()["profile"]["routes"] == routes
assert not admin(path+"/routing")["policy"]["enabled"]
configure("next", 99)
admin(path+"/schedules/train/run", {})
for _ in range(60):
    status = admin(path+"/schedules/train")["runs"][0]["status"]
    if status in ("succeeded", "failed"):
        break
    time.sleep(1)
assert status == "succeeded"
after = admin(path)
assert support in after["profile"]["routes"].values()
assert new not in after["profile"]["routes"]
assert not after["profile"]["write_enabled"]
print("Manual, exclusions, threshold boundary, retained active model, idempotency and scheduler OK")
