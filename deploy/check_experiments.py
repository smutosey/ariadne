"""Only on disposable installations with the standard synthetic projects."""
import json
import os
import secrets
from check_setup import login

if not __debug__ or int(os.environ["ARIADNE_TEST_PORT"]) < 10000:
    raise SystemExit("Use a disposable installation and enable assertions")
api = login("admin", os.environ["ARIADNE_ADMIN_PASSWORD"])
p = "projects/STD"
runs = p + "/experiments"
lab = api("projects/LAB/experiments")
tuning = dict(min_df=1, quantile=0.25, hybrid=True)


def train(settings=None, code=200):
    args = dict(revision=api(p)["revision"], include_qwen=False)
    if settings:
        args["tuning"] = settings
    return api(p+"/train", args, code)


def add(text):
    return api(p+"/simulator", dict(action="create", summary=text, labels=[],
               outputs={"components":["net"]}, resolved=True, notify=False))["key"]


assert not api(p)["activation"]
first = train()
base = api(p+"/activate", dict(revision=first["revision"], model="Word TF-IDF"))
for change in [dict(min_df=0), dict(quantile=1.1), dict(min_df=1000)]:
    train(tuning | change, 400)
assert api(p)["revision"] == base["revision"]
pending = train(tuning)
assert pending["model"] == "Word TF-IDF" and pending["candidate"]
args = dict(revision=pending["revision"], model="Hybrid TF-IDF")
api(runs, args, 400)
api(runs, args | dict(revision=base["revision"]), 409)
history = api(runs)["runs"]
assert history[0]["report"]["tuning"] == tuning
assert history[0]["report"]["dataset_id"] == history[1]["report"]["dataset_id"]
assert len(history[0]["report"]["models"]) == 3
user, password = "observer_"+secrets.token_hex(4), secrets.token_hex(20)
api("access/users", dict(user=user, password=password, roles={"STD":"viewer"}, enabled=True))
viewer = login(user, password)
assert viewer(runs)["runs"] == history
sft = runs + "/sft"
viewer(sft, dict(revision=pending["revision"]), 403)
api(sft, dict(revision=0), 409)
data = api(sft, dict(revision=pending["revision"]))
assert data["project"] == "STD"
assert sum(row["split"]=="train" for row in data["rows"])==history[0]["report"]["train"]
assert all(("system" in row)==(row["split"]=="train") for row in data["rows"])
source = api("projects/LAB")
pool = dict(revision=pending["revision"], source="LAB", source_revision=source["revision"],
            mapping={"signin":"network"}, model="Word TF-IDF", tuning=tuning)
viewer(runs+"/pool", pool, 403)
api(runs+"/pool", pool | dict(mapping={"bad":"network"}), 400)
api(runs+"/pool", pool | dict(source_revision=0), 409)
trial=api(runs+"/pool",pool)
assert trial["added"]>0 and trial["pooled"]["n"]==trial["baseline"]["n"]
assert api(runs)["runs"] == history
viewer(runs, args, 403)
viewer("projects/LAB/experiments", code=403)
marker = "VPN connection failed "+secrets.token_hex(5)
key = add(marker)
add(marker.upper()+"!!")
pair = api(runs, args)
assert pair["duplicates"] == 1
assert [m["name"] for m in pair["models"]] == ["Word TF-IDF","Hybrid TF-IDF"]
for m in pair["models"]:
    assert all(c["status"]=="insufficient" for c in m["quality"]["classes"])
    assert m["n"] == 1 and m["judged"] == 0 and m["recall_at_3"] is None
assert pair == api(runs, args)
rel = api(p+"/relevance")
reference = next(x["key"] for x in rel["issues"] if x["split"]=="train" and x["route"]=="network")
api(p+"/relevance",dict(revision=rel["revision"], snapshot=rel["snapshot"],pairs={key:[reference]}),method="PUT")
judged = api(runs,args)
assert all(m["judged"] == 1 and m["recommendations"]["mrr"] is not None for m in judged["models"])
assert judged["dataset_id"] != pair["dataset_id"]
assert api(p)["revision"] == pending["revision"] and api(p)["candidate"]
assert api("projects/LAB/experiments") == lab
assert marker not in json.dumps(api(runs)) and "examples" not in json.dumps(api(runs))
active=api(p+"/activate",args)
assert api(p+"/check",dict(issue="STD-102"))["model"] == args["model"]
api(p+"/rollback",dict(revision=active["revision"]))
print("Tuning, history, isolation, frozen comparison, deduplication, relevance and hybrid rollback OK")
