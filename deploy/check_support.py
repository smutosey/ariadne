"""Disposable synthetic installation with DESK not yet configured and local Qwen."""
import os
from check_setup import login

if not __debug__ or int(os.environ["ARIADNE_TEST_PORT"]) < 10000:
    raise SystemExit("Use an isolated test port and enable assertions")
admin = login("admin", os.environ["ARIADNE_ADMIN_PASSWORD"])
assert "DESK" not in admin("session")["projects"]
profile = dict(project="DESK", issue_type="Incident", features=["summary", "description"],
               class_fields=["components"], training_jql="", rules=[], write_enabled=False,
               routes={"network":{"components":["net"]}, "billing":{"components":["accounts"]},
                       "help":{"components":["support"]}})
admin("projects", {"profile": profile})
admin = login("admin", os.environ["ARIADNE_ADMIN_PASSWORD"])
p = "projects/DESK"


def train(**options):
    return admin(p+"/train", {"revision":admin(p)["revision"], "include_qwen":False} | options)


def support(bundle):
    row = next(m for m in bundle["models"] if m["name"] == "Char TF-IDF")
    route = next(c for c in row["quality"]["classes"] if c["id"] == "help")
    return route["training"], route["support"]


def add(component, number):
    admin(p+"/simulator", dict(action="create", summary=f"Access request number {number}",
          resolved=True, labels=[], notify=False, outputs={"components":[component]}))


initial = train()
assert support(initial) == (0, 0)
baseline = admin(p+"/activate", dict(revision=initial["revision"], model="Word TF-IDF"))
policy = dict(model="Char TF-IDF", min_samples=1, min_accuracy=0.01,
              min_macro_f1=0.01, min_train_per_route=1)
admin(p+"/activation", dict(revision=baseline["revision"], activation=policy), method="PUT")
add("support", 0)
pending = train()
assert support(pending) == (0, 1)
assert pending["evaluation"]["result"] == "training_support"
assert pending["evaluation"]["smallest_train"] == 0
assert pending["model"] == "Word TF-IDF" and pending["candidate"]
for i in range(1, 7):
    add("net" if i%2 else "accounts", i)
more = train()
assert support(more) == (1, 0)
assert more["evaluation"]["smallest_train"] == 1
assert more["evaluation"]["result"] != "training_support"
assert not admin(p+"/routing")["policy"]["enabled"]
print("Zero, validation-only and singleton training support verified")

p = "projects/STD"
rev = admin(p)["revision"]
for args in ({"qwen_per_route":0},{"qwen_per_route":9},{"qwen_per_route":1,"include_lora":True},
             {"qwen_per_route":1,"include_qwen":False}):
    admin(p+"/train", {"revision":rev,"include_qwen":True} | args, 400)
base = train(include_qwen=True)
default = next(r for r in base["models"] if r["name"] == base["qwen_name"])
baseline = admin(p+"/activate", dict(revision=base["revision"],model="Word TF-IDF"))
admin(p+"/activation", dict(revision=baseline["revision"], activation=policy), method="PUT")
trial = train(include_qwen=True, qwen_per_route=1)
assert trial["evaluation"]["result"] == "manual" and trial["candidate"]
row = next(r for r in trial["models"] if r["name"] == trial["qwen_name"])
assert row["prompt_sha256"] != default["prompt_sha256"]
assert row["qwen_per_route"] == 1
assert sum(c["training"] for c in row["quality"]["classes"]) == 12
history = admin(p+"/experiments")["runs"][0]["report"]
assert any(m["qwen_per_route"] == 1 and m["prompt_sha256"] == row["prompt_sha256"] for m in history["models"])
active = admin(p+"/activate", dict(revision=trial["revision"],model=trial["qwen_name"]))
assert admin(p+"/check", {"issue":"STD-102"})["model"] == trial["qwen_name"]
admin(p+"/rollback",dict(revision=active["revision"]))
print("Qwen cap, prompt identity, manual activation and rollback verified")

# Confirm the candidate includes a frozen retrieval index across artifact reload.
admin(p+"/activation", dict(revision=admin(p)["revision"], activation=policy), method="PUT")
rag = train(include_qwen=True, qwen_neighbors=5)
assert rag["candidate"] and rag["evaluation"]["result"] == "manual"
retrieved = next(r for r in rag["models"] if r["name"] == rag["qwen_name"])
assert retrieved["qwen_neighbors"] == 5 and retrieved["qwen_per_route"] is None
assert 0 < retrieved["mean_prompt_tokens"] <= retrieved["max_prompt_tokens"] < 4096
assert retrieved["prompt_sha256"] != row["prompt_sha256"]
chosen = admin(p+"/activate", dict(revision=rag["revision"], model=rag["qwen_name"]))
assert admin(p+"/check", {"issue":"STD-102"})["model"] == rag["qwen_name"]
assert admin(p)["model"] == rag["qwen_name"]
admin(p+"/rollback", dict(revision=chosen["revision"]))
print("Qwen retrieval, prompt budget, candidate activation, prediction and rollback verified")
