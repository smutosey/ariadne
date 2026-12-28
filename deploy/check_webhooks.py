"""Exercise both webhook contracts on a fresh disposable hybrid CPU simulator."""
import json
import os
import secrets
import time
import urllib.error
import urllib.request

from check_setup import login

port = int(os.environ["ARIADNE_TEST_PORT"])
secret = os.environ["ARIADNE_WEBHOOK_SECRET"]
if not __debug__ or port <= 10000 or not secret:
    raise SystemExit("Enable assertions and use a disposable hybrid installation")
admin = login("admin", os.environ["ARIADNE_ADMIN_PASSWORD"])
project = "projects/STD"
sim = project + "/simulator"
state = admin(sim)
assert state["webhook"] and not state["issues"] and not admin(project)["model"]
opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
marker = secrets.token_hex(18)


def post(body, code=200, token=secret):
    headers = {"Content-Type": "application/json"}
    if token is not None:
        headers["X-Ariadne-Webhook"] = token
    req = urllib.request.Request(f"http://127.0.0.1:{port}/api/webhooks/jira",
                                 json.dumps(body).encode(), headers)
    try:
        response = opener.open(req, timeout=15)
    except urllib.error.HTTPError as error:
        response = error
    with response:
        assert response.status == code, (response.status, code)
        data = response.read()
        assert marker.encode() not in data
        return json.loads(data)


def wait_for(predicate):
    deadline = time.monotonic() + 40
    while not predicate():
        if time.monotonic() > deadline:
            raise AssertionError("Timed out waiting for synthetic decisions")
        time.sleep(0.3)


wait_for(lambda: admin(project + "/stats")["completed"] == 5)
created = admin(sim, dict(action="create", summary="Synthetic VPN support",
                          labels=["vpn"], notify=False))
key = created["key"]
# False labels in the webhook must never influence the first decision.
payload = dict(timestamp=1735689600000, webhookEvent="jira:issue_created",
               issue=dict(key=key, fields=dict(labels=["payment"], summary=marker)),
               user=dict(displayName=marker), changelog=dict(items=[]))
legacy = dict(key=key, event="created")
post(payload, 403, None)
post(payload, 403, secrets.token_hex(24))
for invalid in (dict(payload, key=key), dict(payload, event="created"),
                dict(payload, fields=None), dict(payload, issue={}),
                dict(payload, webhookEvent=marker), dict(payload, issue={"key": "STD-invalid"}),
                dict(payload, issue=[key]), dict(legacy, extra=marker)):
    post(invalid, 400)
# Polling may win the initial insert. Both sources share one queue entry.
assert post(payload)["status"] in ("queued", "duplicate")
assert post(payload)["status"] == post(legacy)["status"] == "duplicate"
wait_for(lambda: admin(project + "/stats")["completed"] == 6)
first = admin(project + "/results/" + key)
assert first["route"] == "network" and marker not in json.dumps(first)
changed = admin(sim, dict(action="update", key=key, version=created["version"],
                          labels=["payment"], notify=False))
assert post(dict(payload, webhookEvent="jira:issue_updated")) == dict(status="ignored", index_changed=False)
assert admin(project + "/results/" + key) == first
assert admin(project + "/check", {"issue": key})["route"] == "billing"
admin(sim, dict(action="delete", key=key, version=changed["version"], notify=False))
assert post(dict(payload, webhookEvent="jira:issue_deleted")) == dict(status="ignored", index_changed=False)
assert marker not in json.dumps(admin(project + "/audit"))
assert admin(project + "/stats")["total"] == 6
print("Jira-style webhooks, authentication, envelope isolation, duplicate suppression and minimal intake OK")
