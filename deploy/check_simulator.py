"""Destructive test of a disposable hybrid CPU Compose installation, with fresh volumes."""
import os
import secrets
import time
from check_setup import login

admin = login("admin", os.environ["ARIADNE_ADMIN_PASSWORD"])
std = "projects/STD"
sim = std + "/simulator"
state = admin(sim)
assert state["webhook"] and not state["issues"], "Use a fresh hybrid test installation"
admin("webhooks/jira", dict(key="STD-101", event="created"), 403)
user, password = "test_" + secrets.token_hex(4), secrets.token_hex(16)
admin("access/users", dict(user=user, password=password, roles={"STD":"project_admin"}, enabled=True))
limited = login(user, password)
limited(sim, code=403)
limited(sim, dict(action="create",summary="Blocked"),403)
admin(sim, dict(action="delete",key="LAB-106",version=1),403)
admin(sim, dict(action="delete",key="STD-1",version=1),404)


def wait_for(predicate, seconds=45):
    start = time.monotonic()
    while time.monotonic() - start < seconds:
        if predicate():
            return
        time.sleep(0.5)
    raise AssertionError("Timed out waiting for simulator result")


def completed(key):
    return any(item["issue"] == key and item["decision"] for item in admin(std+"/inbox")["items"])


def check(key):
    return admin(std+"/check", {"issue":key})


def change(ticket, **values):
    return admin(sim, dict(action="update", key=ticket["key"], version=ticket["version"], **values))


def refresh(count):
    admin(std+"/schedules/index/run",{})
    wait_for(lambda: (admin(std+"/index")["snapshot"] or {}).get("total")==count)


wait_for(lambda: admin(std+"/stats")["completed"]==5)
project=admin(std)
trained=admin(std+"/train",dict(revision=project["revision"],include_qwen=False))
admin(std+"/activate",dict(revision=trained["revision"],model="Char TF-IDF"))
admin(std+"/index",dict(polling=False),method="PUT")
summary="VPN unavailable"
target=admin(sim,dict(action="create",summary=summary,labels=["vpn"]))
assert target["delivery"]=="sent"
key=target["key"]
wait_for(lambda: completed(key),15)
first=admin(std+"/results/"+key)
assert first["route"]=="network"
poll=admin(sim,dict(action="create",summary="Payment details",labels=["payment"],notify=False))
assert poll["delivery"]=="skipped"
updated=change(target,labels=["payment"])
admin(sim,dict(action="update",key=key,version=1,labels=[]),409)
assert admin(sim,dict(action="replay",key=key))["delivery"]=="sent"
assert check(key)["route"]=="billing"
assert admin(std+"/results/"+key)==first
target=change(updated,labels=["vpn"])
wait_for(lambda: completed(poll["key"]))
assert admin(std+"/stats")["total"]==7
print("Authenticated webhook, polling recovery, version conflicts and deduplication OK",flush=True)

history=admin(sim,dict(action="create",summary=summary,labels=["vpn"],resolved=True,
                       outputs={"components":["net"]},notify=False))
hid=history["key"]
refresh(17)


def shown():
    result=check(key)
    return hid in {item["id"] for item in result["similar"]}


assert shown()
history=change(history,readers=["alice"])
assert not shown()
target=change(target,readers=["alice"])
assert shown()
target=change(target,readers=[])
assert not check(key)["similar"] and not check(key)["comment_preview"]
target=change(target,readers=["alice","bob"])
history=change(history,readers=["alice","bob"],readable=False)
admin(std+"/check",{"issue":hid},403)
assert not shown()
history=change(history,readable=True)
assert shown()
history=change(history,resolved=False)
assert not shown()
history=change(history,resolved=True)
admin(sim,dict(action="delete",key=hid,version=history["version"]))
assert not shown()
refresh(16)
target=change(target,readable=False)
admin(std+"/results/"+key,code=404)
target=change(target,readable=True)
assert admin(std+"/results/"+key)==first
assert summary not in str(admin(std+"/audit"))
print("Restricted, reopened and deleted history, common readers, empty audience and index refresh OK")
