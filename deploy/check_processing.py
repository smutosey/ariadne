"""Stage 3 acceptance test. Only use fresh disposable hybrid CPU Compose volumes."""
import os
import secrets
import time

from check_setup import login

admin = login("admin", os.environ["ARIADNE_ADMIN_PASSWORD"])
project = "projects/STD"
pipeline = project + "/processing"
sim = project + "/simulator"
feedback = project + "/feedback"
summary = "Synthetic VPN routing check"
assert admin(sim)["webhook"] and not admin(sim)["issues"]
assert not admin(pipeline)["enabled"]
name, password = "op_" + secrets.token_hex(4), secrets.token_hex(20)
admin("access/users", dict(user=name, password=password, roles={"STD":"operator"}, enabled=True))
op = login(name,password)
op(pipeline, {"enabled":True},403,"PUT")
op("projects/LAB/processing",code=403)


def get(key, state="completed"):
    for _ in range(90):
        rows = [r for r in admin(pipeline)["items"] if r["issue"] == key]
        if rows and rows[0]["state"] == state:
            return rows[0]
        time.sleep(0.25)
    raise AssertionError((key, state))


def create(labels, **extra):
    result=admin(sim,dict(action="create",summary=summary,labels=labels,**extra))
    assert result["delivery"]=="sent"
    return result["key"]


def edit(key,version,**fields):
    result=admin(sim,dict(action="update",key=key,version=version,**fields))
    assert result["delivery"]=="sent" and result["version"]==version+1


def activate(name):
    return admin(project+"/activate",dict(revision=admin(project)["revision"],model=name))


assert not get("STD-101")["shadow"]
admin(project+"/train",dict(revision=admin(project)["revision"],include_qwen=False))
active = activate("Char TF-IDF")
admin(pipeline,dict(enabled=True),method="PUT")
assert op(pipeline)["enabled"]
assert not get("STD-101")["shadow"]
broken=create(["vpn"],readable=False)
key=create(["vpn"])
initial=get(key)
assert initial["route"]=="network" and initial["model"]=="Char TF-IDF" and initial["shadow"]
assert initial["source_version"]==1 and initial["artifact"]
edit(key,1,outputs={"components":["net"]})
edit(key,2,outputs={"components":["accounts"]})
assert get(key)["actual"] is None
edit(key,3,resolved=True)
admin(sim,dict(action="replay",key=key))
changed=get(key)
assert [c["route"] for c in changed["history"]]==["network","billing","billing"]
assert changed["history"][1]["previous"]=="network"
assert changed["comparison"]=="mismatch" and changed["actual"]=="billing"
assert changed["attempt"]==1
edit(key,4,resolved=False)
assert get(key)["comparison"] is None
edit(key,5,resolved=True)
assert get(key)["comparison"]=="mismatch"
second=create(["payment"])
get(second)
for accepted in [False,True]:
    proposal=op(feedback,dict(issue=second,route="billing",revision=active["revision"]))
    assert get(second)["comparison"] is None
    admin(feedback+"/"+str(proposal["id"]),dict(accept=accepted))
    if not accepted:
        assert get(second)["actual"] is None
assert get(second)["source"]=="feedback" and get(second)["comparison"]=="match"
review=create(["payment","vpn"])
assert get(review)["decision"]=="review"
edit(review,1,outputs={"components":["net"]},resolved=True)
assert get(review)["comparison"]=="review"
premarked=create(["vpn"],outputs={"components":["net"]},resolved=True)
assert get(premarked)["actual"] is None
expected={"matched":1,"compared":2,"confirmed":3,"review":1}
assert admin(pipeline)["metrics"]==expected
assert summary not in str(admin(pipeline))
assert summary not in str(admin(project+"/audit"))
print("First decisions, route changes, reopen, replay, approvals and shadow denominator OK",flush=True)

failed=get(broken,"failed")
assert failed["attempt"]==3 and len(failed["attempt_log"])==3
assert failed["last_error"]=="access_denied"
assert all(row["issue"]!=broken for row in op(pipeline)["items"])
retry=dict(issue=broken,attempt=3)
op(pipeline+"/retry",retry,403)
admin(pipeline+"/retry",retry,404)
edit(broken,1,readable=True)
admin(pipeline+"/retry",dict(retry,attempt=2),409)
admin(pipeline+"/retry",retry)
admin(pipeline+"/retry",retry,409)
restored=get(broken)
assert restored["attempt"]==4 and restored["cycle_attempt"]==1
assert len(restored["attempt_log"])==3 and restored["route"]=="network"
assert admin(pipeline)["metrics"]==expected
print("Three failed attempts, project authorization, versioned retry and recovery OK",flush=True)

other=activate("Word TF-IDF")
assert get(key)["model"]=="Char TF-IDF"
admin(project+"/rollback",dict(revision=other["revision"]))
assert get(key)["revision"]==initial["revision"]
changed=admin(project)
p=changed["profile"]
p["routes"]["billing"],p["routes"]["network"]=p["routes"]["network"],p["routes"]["billing"]
admin(project,dict(profile=p,revision=changed["revision"]),method="PUT")
assert admin(pipeline)["metrics"]==expected
assert get(key)["actual"]=="billing"
admin(pipeline,dict(enabled=False),method="PUT")
assert not get(create(["vpn"]))["shadow"]
assert admin(pipeline)["metrics"]==expected
print("Model change, rollback, profile remapping and disabling shadow preserve past results OK")
