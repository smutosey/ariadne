"""Routing acceptance. Mutates a fresh, disposable hybrid CPU simulator installation."""
import os
import secrets
import time

from check_setup import login


LAB = "projects/LAB"
STD = "projects/STD"
AREA = "customfield_101"
SERVICE = "customfield_102"
REMOTE = {AREA: "access", SERVICE: "tunnel"}
INVOICE = {AREA: "finance", SERVICE: "invoice"}
SUMMARY = "VPN unavailable"
SEMI = dict(enabled=True, mode="semi", fields=[AREA], transitions={}, publish=False,
            fill_threshold=0.5, transition_threshold=0.9)
AUTO = dict(SEMI, mode="auto", fields=[AREA, SERVICE], transitions={"remote": "dispatch"})


def wait_for(read, label):
    deadline = time.monotonic() + 45
    while time.monotonic() < deadline:
        result = read()
        if result:
            return result
        time.sleep(0.25)
    raise AssertionError(("Timed out", label))


def save(project, policy):
    path = project + "/routing"
    update = dict(revision=admin(path)["revision"], policy=policy)
    result = admin(path, update, method="PUT")
    assert result["policy"] == policy
    return update


def issue(project, key):
    return next(row for row in admin(project + "/simulator")["issues"] if row["key"] == key)


def completed(project, key):
    return wait_for(lambda: next((row for row in admin(project + "/processing")["items"]
                                  if row["issue"] == key and row["state"] == "completed"), None), key)


def create(project=LAB, labels=("vpn",), **kwargs):
    ticket = admin(project + "/simulator", dict(action="create", summary=SUMMARY,
                                                 labels=labels, **kwargs))
    assert ticket["delivery"] == "sent"
    completed(project, ticket["key"])
    return ticket["key"]


def outcome(project, key):
    return wait_for(lambda: next((r for r in admin(project + "/routing")["recent"]
                                  if r["issue"] == key and r["status"] != "pending"), None), key)


def unchanged(project, key):
    result = outcome(project, key)
    assert result["status"] in ("review", "skipped"), (key, result["status"])
    row = issue(project, key)
    assert (row["version"], row["outputs"], row["automation"]) == (1, None, None), key
    return result


def applied(project, key, outputs, dispatch=None):
    result = outcome(project, key)
    assert result["status"] == "applied", (key, result["status"], result["reason"])
    row = issue(project, key)
    assert row["version"] == 2 and row["outputs"] == outputs and not row["resolved"]
    record = row["automation"]
    assert sorted(record["applied"]) == sorted(result["fields"]) == sorted(outputs)
    assert record["transition"] == result["transition"] == dispatch
    assert record["commented"] == result["commented"] == bool(record["comment"])
    assert not completed(project, key)["history"]
    return record


def switches():
    path = LAB + "/routing"
    account = dict(user="route_" + secrets.token_hex(4), roles={"LAB": "project_admin"}, enabled=True)
    password = secrets.token_hex(20)
    admin("access/users", dict(account, password=password))
    try:
        limited = login(account["user"], password)
        limited("routing/global", {"enabled": True}, 403, "PUT")
        limited(path, code=403)
        limited(path + "/preview", dict(issue="LAB-101", policy=SEMI), 403)
        limited(path, dict(policy=SEMI, revision=admin(path)["revision"]), 403, "PUT")
        limited(STD + "/routing", code=403)
    finally:
        admin("access/users", dict(account, enabled=False))
    admin(LAB + "/simulator", dict(action="apply", key="LAB-101"), 400)
    for bad in [dict(AUTO, fields=[AREA]), dict(AUTO, transitions={"unknown": "dispatch"}),
                dict(AUTO, transitions={"remote": "resolve"}),
                dict(SEMI, fields=["summary"]), dict(AUTO, mode="adaptive", fill_threshold=0.99)]:
        admin(path, dict(revision=admin(path)["revision"], policy=bad), 400, "PUT")
    old = save(LAB, SEMI)
    admin(path, old, 409, "PUT")
    key = create()
    unchanged(LAB, key)
    save(LAB, dict(SEMI, enabled=False))
    admin("routing/global", {"enabled": True}, method="PUT")
    assert admin(path)["global_enabled"]
    unchanged(LAB, create())
    preview = admin(path + "/preview", dict(issue=key, policy=AUTO))
    assert preview["status"] == "planned" and preview["transition"] == "dispatch"
    assert preview["route"] == "remote" and sorted(preview["fields"]) == sorted(REMOTE)
    assert not admin(path)["policy"]["enabled"]
    unchanged(LAB, key)
    save(LAB, dict(SEMI, mode="recommend", fields=[]))
    unchanged(LAB, create())
    print("Default stops, permissions, policy validation, stale revision and draft preview OK", flush=True)


def routing():
    save(LAB, SEMI)
    assert not applied(LAB, create(), {AREA: "access"})["commented"]
    save(LAB, AUTO)
    key = create()
    record = applied(LAB, key, REMOTE, "dispatch")
    # This route permits field updates but is outside the dispatch allowlist.
    payment = create(labels=["payment"])
    restricted = applied(LAB, payment, INVOICE)
    admin(LAB + "/simulator", dict(action="replay", key=payment))
    assert applied(LAB, payment, INVOICE) == restricted
    conflict = create(labels=["vpn", "payment"])
    assert completed(LAB, conflict)["decision"] == "review"
    unchanged(LAB, conflict)
    admin(LAB + "/simulator", dict(action="update", key=key, version=2, outputs=INVOICE))
    admin(LAB + "/simulator", dict(action="replay", key=key))
    save(LAB, dict(AUTO, mode="adaptive", fill_threshold=0, transition_threshold=0))
    unscored = create()
    assert admin(LAB + "/results/" + unscored)["confidence"] is None
    assert unchanged(LAB, unscored)["reason"] == "confidence_unavailable"
    row = issue(LAB, key)
    assert row["version"] == 3 and row["outputs"] == INVOICE and row["automation"] == record
    original = completed(LAB, key)
    assert original["attempt"] == 1 and original["route"] == "remote"
    assert [edit["route"] for edit in original["history"]] == ["invoice"]
    save(LAB, AUTO)
    admin(LAB + "/processing", dict(enabled=True), method="PUT")
    assert admin(LAB + "/routing")["shadow"]
    shadow = create()
    assert completed(LAB, shadow)["shadow"]
    unchanged(LAB, shadow)
    admin(LAB + "/processing", dict(enabled=False), method="PUT")
    current = admin(LAB)
    current["profile"]["rules"] = [r for r in current["profile"]["rules"] if r["route"] != "invoice"]
    admin(LAB, dict(profile=current["profile"], revision=current["revision"]), method="PUT")
    assert not admin(LAB + "/routing")["policy"]["enabled"]
    unchanged(LAB, create())
    print("Partial fill, dispatch allowlist, review, manual edit, replay, missing score, shadow "
          "and policy reset after profile changes OK", flush=True)


def comments():
    trained = admin(STD + "/train", dict(revision=admin(STD)["revision"], include_qwen=False))
    admin(STD + "/activate", dict(revision=trained["revision"], model="Char TF-IDF"))
    admin(STD + "/index", dict(polling=False), method="PUT")
    net = {"components": ["net"]}
    sim = STD + "/simulator"
    history = dict(action="create", summary=SUMMARY, labels=["vpn"], outputs=net,
                   resolved=True, notify=False)
    public = admin(sim, history)["key"]
    private = admin(sim, dict(history, readers=["alice"]))["key"]
    admin(STD + "/schedules/index/run", {})
    # 16 resolved seed issues and the two fresh references.
    wait_for(lambda: (admin(STD + "/index")["snapshot"] or {}).get("total") == 18, "index")
    save(STD, dict(SEMI, fields=["components"], publish=True))
    shared = None
    for readers, include_private in [(["alice"], True), (["alice", "bob"], False), ([], False)]:
        key = create(STD, readers=readers)
        text = applied(STD, key, net)["comment"]
        if readers:
            assert text.startswith("Найдены похожие заявки") and SUMMARY in text and "%" in text
            assert public in text and (private in text) == include_private
            if not include_private:
                shared = key
        else:
            assert text is None
    admin(sim, dict(action="update", key=public, version=1, readers=["alice"]))
    assert issue(STD, shared)["automation"]["comment"] is None
    admin(sim, dict(action="replay", key=shared))
    row = issue(STD, shared)
    assert row["version"] == 2 and row["automation"]["comment"] is None
    assert SUMMARY not in str(admin(STD + "/audit"))
    print("Trained model, refreshed index, published comments, shared visibility and empty audience OK")


if __name__ == "__main__":
    admin = login("admin", os.environ["ARIADNE_ADMIN_PASSWORD"])
    for project in [STD, LAB]:
        state = admin(project + "/simulator")
        settings = admin(project + "/routing")
        assert state["webhook"] and not state["issues"], "Use fresh hybrid test volumes"
        assert not settings["global_enabled"] and not settings["policy"]["enabled"]
        assert not settings["shadow"] and not admin(project)["model"]
        wait_for(lambda: admin(project + "/stats")["completed"] == 5, project)
    try:
        switches()
        routing()
        comments()
    finally:
        admin("routing/global", {"enabled": False}, method="PUT")
    assert not admin(LAB + "/routing")["global_enabled"]
    unchanged(STD, create(STD))
    print("Global stop blocks an enabled project OK")
