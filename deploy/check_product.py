"""Mutating acceptance test. Only use a disposable simulator deployment."""
import http.cookiejar
import json
import os
import secrets
import time
import urllib.error
import urllib.request


def client(user=None, password=None, token=None):
    opener = urllib.request.build_opener(
        urllib.request.ProxyHandler({}),
        urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))
    headers = {"Content-Type": "application/json"}
    if token:
        headers["Authorization"] = "Bearer " + token
    else:
        headers["X-Ariadne"] = "1"

    def call(path, body=None, code=200, method=None):
        url = "http://127.0.0.1:" + os.getenv("ARIADNE_TEST_PORT", "8787") + "/api/" + path
        req = urllib.request.Request(url, None if body is None else json.dumps(body).encode(),
                                    headers, method=method)
        try:
            response = opener.open(req, timeout=30)
        except urllib.error.HTTPError as error:
            response = error
        with response:
            assert response.code == code, (path, response.code, code)
            return json.load(response)
    if user:
        call("login", {"user": user, "password": password})
    return call


admin = client("admin", os.environ["ARIADNE_ADMIN_PASSWORD"])
std = "projects/STD"
lab = "projects/LAB"
name = "test_" + secrets.token_hex(5)
password = secrets.token_hex(24)
account = dict(user=name, roles={"STD": "operator", "LAB": "viewer"}, enabled=True)
admin("access/users", dict(account, password=password))
operator = client(name, password)
assert operator(std + "/check", {"issue": "STD-101"})["route"] == "network"
operator(lab + "/check", {"issue": "LAB-101"}, 403)
operator(std + "/schedules/index", code=403)
operator("access", code=403)
operator(std + "/audit", code=403)
profile = admin(std)
if not profile["model"]:
    trained = admin(std + "/train", {"revision": profile["revision"]})
    profile = admin(std + "/activate", {"revision": trained["revision"],
                                        "model": trained["models"][0]["name"]})
feedback = std + "/feedback"
change = dict(issue="STD-103", route="network", revision=profile["revision"])
ref = operator(feedback, change)["id"]
operator(feedback, change, 409)
review = feedback + "/" + str(ref)
operator(review, {"accept": True}, 403)
admin(review, {"accept": True})
admin(review, {"accept": False}, 409)
assert admin(std + "/results/STD-103")["decision"] == "review"
assert admin(feedback)["items"][0]["status"] == "accepted"
admin("access/users", dict(account, enabled=False))
operator(std, code=401)
print("Project roles, feedback, original decision and session invalidation OK", flush=True)

token = admin("access/tokens", dict(name=name, scopes=["classify"], projects=["STD"], days=1))["token"]
api = client(token=token)
query = {"summary": "vpn access"}
assert "outputs" in api(std + "/classify", query)
api(lab + "/classify", query, 403)
api(std + "/search", query, 403)
api(std + "/train", {"revision": profile["revision"]}, 403)
token_id = next(t["id"] for t in admin("access")["tokens"] if t["name"] == name)
admin("access/tokens/" + token_id + "/revoke", {})
api(std + "/classify", query, 401)
print("Token isolation and revocation OK", flush=True)

index = std + "/index"
plan = std + "/schedules/index"
old = admin(plan)
rule = {"timezone": "Asia/Novosibirsk", "cron": "* * * * *"}
preview = admin(plan + "/preview", rule)["next"]
assert len(preview) == 5 and all(t.endswith("+07:00") for t in preview)
admin(plan + "/preview", dict(rule, timezone="Unknown/City"), 400)
edit = dict(rule, enabled=True, revision=old["revision"])
admin(index, {"polling": False}, method="PUT")
saved = admin(plan, edit, method="PUT")
try:
    admin(plan, edit, 409, "PUT")
    admin(plan + "/run", {})
    training = std + "/schedules/train"
    admin(training + "/run", {})
    for _ in range(90):
        runs = admin(plan)["runs"]
        if (any(r["source"] == "scheduled" and r["status"] == "succeeded"
                and r not in old["runs"] for r in runs)
                and any(r["source"] == "manual" and r["status"] == "succeeded"
                        and r not in old["runs"] for r in runs)
                and admin(training)["runs"][0]["status"] == "succeeded"):
            break
        time.sleep(1)
    else:
        raise AssertionError("Expected both manual and scheduled runs")
    assert admin(index)["snapshot"]["total"] == 16
    after = admin(std)
    assert after["model"] == profile["model"] and after["candidate"]
finally:
    admin(plan, {k: old[k] for k in ("enabled", "timezone", "cron")}
          | {"revision": saved["revision"]}, method="PUT")
    admin(index, {"polling": True}, method="PUT")
audit = admin(std + "/audit")
assert audit["entries"] and token not in json.dumps(audit) and password not in json.dumps(audit)
assert admin(std + "/stats")["completed"] == 5
print("Timezone preview, schedule concurrency, manual + timed jobs, snapshot, candidate and audit OK")
