"""Disposable installation only. Exercise atomic reviews and the E5 training report on LAB."""
import os
from check_setup import login

if not __debug__ or int(os.environ["ARIADNE_TEST_PORT"]) < 10000:
    raise SystemExit("Use an isolated test port and enable assertions")
api = login("admin", os.environ["ARIADNE_ADMIN_PASSWORD"])
lab = "projects/LAB"
labels = lab + "/labels"
initial = api(labels + "?filter=all")
assert initial["semantic_available"]
policy = dict(lexical=0.87, semantic=0.92, auto_scan=True)
for failures in (dict(lexical=0.49), dict(semantic=1.01)):
    api(labels, dict(policy, snapshot=initial["snapshot"]) | failures, 400, "PUT")
update = dict(policy, snapshot=initial["snapshot"])
api(labels, update, method="PUT")
api(labels, update, 409, "PUT")
current = api(labels + "?filter=all&semantic=true")
assert current["policy"] == policy
assert current["dataset_id"] == initial["dataset_id"]
assert current["rows"] == api(labels + "?filter=all&semantic=true")["rows"]
ids = [r["issue"] for r in current["rows"] if r["split"] == "train"][:2]
heldout = next(r["issue"] for r in current["rows"] if r["split"] == "validation")
assert len(ids) == 2
payload = dict(snapshot=current["snapshot"], action="quarantine", issues=ids)
for bad in (dict(issue=ids[0]), dict(issues=[]), dict(issues=ids * 51), dict(issues=ids * 2),
            dict(issues=[ids[0], heldout]), dict(issues=[ids[0], "STD-1"])):
    api(labels, payload | bad, 400)
assert api(labels)["snapshot"] == current["snapshot"]
api(labels, payload)
api(labels, payload, 409)
held = api(labels + "?semantic=true")
assert held["version"] == current["version"] + 2
assert held["quarantined"] == 2
trained = api(lab + "/train", dict(revision=api(lab)["revision"], include_qwen=False))
assert trained["candidate"]
report = trained["models"][0]["data_quality"]
assert report["total"] == held["total"] and report["quarantined"] == 2
assert report["version"] == held["version"]
assert report["semantic"] and report["lexical_threshold"] == 0.87 and report["semantic_threshold"] == 0.92
assert report["flagged"] == sum(report["counts"].values()) == held["flagged"]
assert report == api(lab + "/experiments")["runs"][0]["report"]["data_quality"]
api(labels, dict(payload, action="reset", snapshot=api(labels)["snapshot"]))
restored = api(labels)
assert restored["dataset_id"] == initial["dataset_id"] and restored["quarantined"] == 0
api(labels, dict(initial["policy"], snapshot=restored["snapshot"]), method="PUT")
print("E5 review, thresholds, atomic batch, stale version, pre-training evidence and restoration OK")
