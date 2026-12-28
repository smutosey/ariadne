"""Quality acceptance. Use a disposable CPU installation with default STD, no active model."""
import os
import secrets

from check_setup import login

admin = login("admin", os.environ["ARIADNE_ADMIN_PASSWORD"])
project = "projects/STD"
path = project + "/relevance"


def train():
    current = admin(project)
    result = admin(project + "/train", dict(revision=current["revision"], include_qwen=False))
    assert result["candidate"] and not result["model"]
    for row in result["models"]:
        quality = row["quality"]
        assert quality["split"] == "validation"
        assert all(c["status"] == "validation_only" for c in quality["classes"])
        assert sum(c["support"] for c in quality["classes"]) == row["n"]
        assert sum(c["predicted"] for c in quality["classes"]) == row["accepted"]
    return result["models"]


assert not admin(project)["trained"], "Use a fresh disposable installation"
initial = admin(path)
assert initial["revision"] == 0 and not initial["pairs"]
for model in train():
    assert model["threshold_source"] == "fallback"
    assert model["quality"]["recommendations"]["mrr"] is None

queries = [r for r in initial["issues"] if r["split"] == "validation"]
pairs = {}
for q in queries[:2]:
    rows = [r["key"] for r in initial["issues"]
            if r["split"] == "train" and r["route"] == q["route"]]
    pairs[q["key"]] = rows[:2]
assert sum(map(len, pairs.values())) == 4
payload = dict(revision=0, snapshot=initial["snapshot"], pairs=pairs)
query = queries[0]["key"]
for invalid in [[], ["LAB-1"], [query], [pairs[query][0]] * 2, pairs[queries[1]["key"]]]:
    admin(path, dict(payload, pairs={query: invalid}), 400, "PUT")
admin(path, dict(payload, revision=1), 409, "PUT")
admin(path, dict(payload, snapshot="stale"), 409, "PUT")
assert admin("projects/LAB/relevance")["pairs"] == {}

for role in ["operator", "ml_engineer"]:
    user = "quality_" + secrets.token_hex(4)
    password = secrets.token_hex(20)
    account = dict(user=user, roles={"STD": role})
    admin("access/users", dict(account, enabled=True, password=password))
    try:
        session = login(user, password)
        session("projects/LAB/relevance", code=403)
        if role == "operator":
            session(path, code=403)
            session(path, payload, 403, "PUT")
        else:
            assert session(path)["snapshot"] == initial["snapshot"]
            assert session(path, payload, method="PUT")["revision"] == 1
    finally:
        admin("access/users", dict(account, enabled=False))

admin(path, payload, 409, "PUT")
assert admin(path)["pairs"] == pairs
for model in train():
    assert model["labels_revision"] == 1
    assert model["calibration"]["queries"] == 2 and model["calibration"]["pairs"] == 4
    assert model["threshold_source"] == "validation"
    rec = model["quality"]["recommendations"]
    assert rec["judged"] == 2 and all(0 <= rec[k] <= 1 for k in ["mrr", "recall", "hit_rate"])
    assert model["normal"] <= model["raised"]
print("Pair scope, split, roles, conflicts, fallback and calibration OK", flush=True)

admin(project + "/simulator", dict(action="create", summary="Synthetic VPN failure",
      outputs={"components": ["net"]}, resolved=True, notify=False))
changed = admin(path)
assert changed["stale"] and not changed["pairs"]
admin(path, dict(payload, revision=1), 409, "PUT")
for model in train():
    assert model["threshold_source"] == "fallback" and model["labels_revision"] == 0
    assert model["dataset_id"] != initial["snapshot"]
admin(path, dict(revision=1, snapshot=changed["snapshot"], pairs={}), method="PUT")
assert not admin(path)["stale"]
assert not admin(project + "/routing")["global_enabled"]
print("Changed history excludes stale labels and preserves disabled writes OK")
