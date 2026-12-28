"""Disposable hybrid CPU simulator after check_simulator.py. Only synthetic updates."""
import os
import time
from check_setup import login

if not __debug__ or int(os.environ["ARIADNE_TEST_PORT"]) < 10000:
    raise SystemExit("Use a disposable local workspace with assertions enabled")
admin = login("admin", os.environ["ARIADNE_ADMIN_PASSWORD"])
std = "projects/STD"
index = std + "/index"
sim = std + "/simulator"
initial = admin(index)
assert initial["events_available"] and initial["mode"] == "schedule"
assert initial["snapshot"]["total"] == 16
before = admin(std + "/stats")["total"]


def select(mode):
    settings = admin(index, dict(mode=mode), method="PUT")
    assert settings["mode"] == mode and settings["polling"] == (mode == "hybrid")
    assert settings == admin(index)


def snapshot():
    return admin(index)["snapshot"]


def edit(ticket, action="update", **values):
    result = admin(sim, dict(action=action, key=ticket["key"], version=ticket["version"], **values))
    assert result["delivery"] == ("sent" if values.get("notify", True) else "skipped")
    return result


admin(index, dict(mode="events", polling=True), 400, method="PUT")
select("training")
item = admin(sim, dict(action="create", summary="VPN unavailable", labels=["vpn"],
                       resolved=True, outputs={"components": ["net"]}, notify=False))
item = edit(item, description="A")
assert snapshot() == initial["snapshot"]
select("schedule")
item = edit(item, description="B")
assert snapshot() == initial["snapshot"]
select("events")
item = edit(item, description="C")
added = snapshot()
assert added["total"] == 17 and added["changed"] == 1 and added["actor"] == "webhook"
item = edit(item, description="D")
assert snapshot()["total"] == 17 and snapshot()["changed"] == 1
item = edit(item, resolved=False)
assert snapshot()["total"] == 16 and snapshot()["removed"] == 1
item = edit(item, resolved=True, outputs={"components": ["net"]})
assert snapshot()["total"] == 17
item = edit(item, readable=False)
assert snapshot()["total"] == 16
item = edit(item, readable=True, notify=False)
assert snapshot()["total"] == 16
select("hybrid")
deadline = time.monotonic() + 75
while snapshot()["total"] != 17:
    if time.monotonic() > deadline:
        raise AssertionError("Missed change was not reconciled")
    time.sleep(0.5)
assert snapshot()["actor"] == "poll"
edit(item, "delete")
assert snapshot()["total"] == 16 and snapshot()["removed"] == 1
assert admin(std + "/stats")["total"] == before
print("Four index modes, events, access loss, missed update, deletion and unchanged intake OK")
