"""Smoke checks for the isolated pilot with its three test accounts enabled."""
import http.cookiejar
import json
import os
import urllib.error
import urllib.request


def client(name):
    opener = urllib.request.build_opener(
        urllib.request.ProxyHandler({}),
        urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()),
    )

    def call(path, body=None, status=200, method=None, marker=True):
        url = "http://127.0.0.1:" + os.getenv("ARIADNE_TEST_PORT", "8788") + "/api/"
        headers = {"Content-Type": "application/json"}
        if marker:
            headers["X-Ariadne"] = "1"
        request = urllib.request.Request(
            url + path, None if body is None else json.dumps(body).encode(),
            headers, method=method,
        )
        try:
            response = opener.open(request, timeout=30)
        except urllib.error.HTTPError as error:
            response = error
        with response:
            assert response.code == status, (path, response.code, status)
            return json.load(response)

    call("session", status=401)
    credentials = {"user": name, "password": os.environ[f"ARIADNE_{name.upper()}_PASSWORD"]}
    call("login", credentials, status=403, marker=False)
    assert call("login", credentials)["role"] == name
    return call


admin = client("admin")
operator = client("operator")
viewer = client("viewer")
std, lab = "projects/STD", "projects/LAB"
assert operator("session")["projects"] == ["STD"]
viewer(std, status=403)
operator(lab, status=403)
viewer(lab + "/check", {"issue": "LAB-101"}, 403)
operator(std + "/train", {"revision": 1}, 403)
operator(std, {"revision": 0, "yaml": ""}, 403, "PUT")
operator(std + "/check", {"issue": "LAB-101"}, 400)
assert operator(std + "/check", {"issue": "STD-101"})["route"] == "network"
assert admin(lab + "/check", {"issue": "LAB-101"})["route"] == "remote"
for key in ["STD", "LAB"]:
    project = "projects/" + key
    rows = admin(project + "/inbox")["items"]
    assert len(rows) == 5 and all(row["issue"].startswith(key + "-") for row in rows)
    first = admin(project + "/results/" + key + "-101")
    assert "similar" not in first
    conflict = admin(project + "/check", {"issue": key + "-103"})
    assert conflict["decision"] == "review" and not conflict["outputs"]
    previous = admin(project)
    for _ in range(2):
        admin(project, {"revision": previous["revision"], "yaml": "write_enabled: true"}, 400, "PUT")
    assert admin(project)["revision"] == previous["revision"]
if os.environ.get("ARIADNE_QWEN") == "1":
    record = admin(lab)
    trained = admin(lab + "/train", {"revision": record["revision"]})
    assert trained["candidate"] and trained["model"] == record["model"]
    qwen = next(m for m in trained["models"] if m["name"].startswith("Qwen3"))
    active = admin(lab + "/activate", {"revision": trained["revision"], "model": qwen["name"]})
    assert active["model"] == qwen["name"] and not active["candidate"]
    suggestion = admin(lab + "/check", {"issue": "LAB-102"})
    assert suggestion["route"] == "invoice" and suggestion["reason"] == "model_match"
    assert admin(lab + "/check", {"issue":"LAB-103"})["decision"] == "review"
    print("Qwen activation, invoice prediction and conflicting rules OK.")
for call in (admin, viewer, operator):
    call("logout", {})
    call("session", status=401)
print("Sessions, isolation, roles, intake, conflicting rules and invalid imports OK.")
