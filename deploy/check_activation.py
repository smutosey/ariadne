"""M4. Run on a disposable STD fixture before first activation."""
import os
import secrets
import time
from check_setup import login

if not __debug__ or os.environ.get("ARIADNE_TEST_PORT", "8787") in ("8787", "8788"):
    raise SystemExit("Use an isolated test port with assertions enabled")
admin = login("admin", os.environ["ARIADNE_ADMIN_PASSWORD"])
p = "projects/STD"
policy = dict(model="Char TF-IDF", min_samples=4, min_accuracy=1, min_macro_f1=1)
assert admin(p)["model"] is None and admin(p)["activation"] is None
lab = admin("projects/LAB")["revision"]
routing = admin(p+"/routing")
assert not routing["global_enabled"] and not routing["policy"]["enabled"]


def edit(current, value, code=200, client=admin):
    return client(p+"/activation", dict(revision=current["revision"], activation=value), code, "PUT")


def train(current, client=admin):
    return client(p+"/train", dict(revision=current["revision"], include_qwen=False))


def version(expected):
    d = admin(p+"/check", {"issue": "STD-102"})
    assert d["model"] == expected and d["artifact"]
    issue = admin(p+"/simulator", dict(action="create", summary="Synthetic service access", labels=[]))
    assert issue["delivery"] == "sent"
    for _ in range(120):
        for row in admin(p+"/processing")["items"]:
            if row["issue"] == issue["key"] and row["state"] == "completed":
                assert row["model"] == expected and row["artifact"] == d["artifact"]
                return d["artifact"]
        time.sleep(0.25)
    raise AssertionError("New issue did not complete")


edit(admin(p), policy, 400)
first = train(admin(p))
assert first["candidate"] and first["model"] is None
active = admin(p+"/activate", dict(revision=first["revision"], model="Word TF-IDF"))
a = version("Word TF-IDF")
pending = train(active)
assert pending["candidate"] and version("Word TF-IDF") == a
manual = admin(p+"/activate", dict(revision=pending["revision"], model="Char TF-IDF"))
assert version("Char TF-IDF") != a
restored = admin(p+"/rollback", dict(revision=manual["revision"]))
assert version("Word TF-IDF") == a

name, password = "ml_"+secrets.token_hex(4), secrets.token_hex(24)
admin("access/users", dict(user=name, password=password, roles={"STD":"ml_engineer"}, enabled=True))
ml = login(name, password)
edit(restored, policy, 403, ml)
for invalid in (dict(min_samples=0), dict(min_accuracy=1.1), dict(model="unknown"), dict(min_macro_f1=0)):
    edit(restored, policy | invalid, 400)
strict = edit(restored, policy | dict(min_samples=5))
edit(restored, None, 409)
failed = train(strict)
assert failed["candidate"] and failed["evaluation"]["result"] == "samples"
assert version("Word TF-IDF") == a
enabled = edit(failed, policy)
limited = train(enabled, ml)
assert limited["candidate"] and limited["evaluation"]["result"] == "manual"
assert version("Word TF-IDF") == a
admin(p+"/schedules/train/run", {})
for _ in range(120):
    runs = admin(p+"/schedules/train")["runs"]
    if runs and runs[0]["status"] == "succeeded":
        break
    time.sleep(0.25)
auto = admin(p)
assert auto["evaluation"]["result"] == "passed" and not auto["candidate"]
assert auto["revision"] == limited["revision"] + 1 and version("Char TF-IDF") != a
back = admin(p+"/rollback", dict(revision=auto["revision"]))
assert back["activation"] is None and version("Word TF-IDF") == a
assert admin("projects/LAB")["revision"] == lab
assert admin(p+"/routing")["policy"] == routing["policy"] and not admin(p+"/routing")["global_enabled"]
assert any(e["action"] == "auto_activate" and e["details"]["evaluation"]["result"] == "passed"
           for e in admin(p+"/audit")["entries"])
print("Manual and scheduled promotion, rejection, permissions, audit and rollback on new issues OK")
