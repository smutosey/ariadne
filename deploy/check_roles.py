"""Exercise project permissions on an isolated fresh CPU Compose installation."""
import os
import secrets
import time
import urllib.error
import urllib.request

from check_setup import login

port = int(os.environ["ARIADNE_TEST_PORT"])
if not __debug__ or port <= 10000:
    raise SystemExit("Use an isolated test port above 10000 and enable assertions")

admin = login("admin", os.environ["ARIADNE_ADMIN_PASSWORD"])
std, lab = "projects/STD", "projects/LAB"
assert not admin(std)["model"] and not admin(std)["candidate"]
for _ in range(90):
    if admin(std + "/stats")["completed"] >= 5:
        break
    time.sleep(0.5)
else:
    raise AssertionError("Expected initial synthetic decisions")


def permission(allowed):
    return 200 if allowed else 403


def schedule_checks(call):
    for kind in ("index", "train"):
        path = std + "/schedules/" + kind
        before = admin(path)
        rule = dict(cron="0 3 * * *", timezone="UTC")
        call(path, code=403)
        call(path + "/preview", rule, 403)
        call(path, dict(rule, revision=before["revision"], enabled=True), 403, "PUT")
        call(path + "/run", {}, 403)
        assert before == admin(path)


def project_checks(role):
    account = dict(user="matrix_" + secrets.token_hex(5), roles={"STD": role}, enabled=True)
    password = secrets.token_hex(24)
    admin("access/users", dict(account, password=password))
    try:
        call = login(account["user"], password)
        initial = call(std)
        call(lab, code=403)
        call(lab + "/stats", code=403)
        call(std + "/stats")
        call(std + "/results/STD-101")
        call(std + "/analytics")
        call("access", code=403)
        call("setup/catalog", code=403)
        call(std + "/audit", code=403)
        call(std + "/simulator", code=403)
        call(std + "/labels", code=403)
        schedule_checks(call)

        operator = permission(role == "operator")
        for endpoint in ("/inbox", "/feedback", "/feedback/policy", "/processing"):
            call(std + endpoint, code=operator)
        call(std + "/check", {"issue": "STD-101"}, operator)
        for endpoint in ("/search", "/classify"):
            call(std + endpoint, {"summary": "vpn access"}, operator)

        revision = initial["revision"]
        call(std, dict(profile=initial["profile"], revision=revision),
             permission(role == "project_admin"), "PUT")
        engineer = permission(role == "ml_engineer")
        call(std + "/index", code=engineer)
        call(std + "/index", {"mode": "hybrid"}, engineer, "PUT")
        candidate = call(std + "/train", dict(revision=revision, include_qwen=False), engineer)
        if engineer == 200:
            revision = candidate["revision"]
        active = call(std + "/activate", dict(model="Char TF-IDF", revision=revision), engineer)
        if engineer == 200:
            assert active["model"] == "Char TF-IDF"
            alternate = call(std + "/activate", dict(model="Word TF-IDF", revision=active["revision"]))
            revision = alternate["revision"]
        restored = call(std + "/rollback", dict(revision=revision), engineer)
        if engineer == 200:
            assert restored["model"] == "Char TF-IDF"
        if role in ("operator", "viewer"):
            assert admin(std)["revision"] == revision
    finally:
        admin("access/users", dict(account, enabled=False))
    call(std, code=401)
    print(role, "permissions, project isolation and session revocation OK")


for role in ("project_admin", "ml_engineer", "operator", "viewer"):
    project_checks(role)

# A bearer token carries explicit scopes only, without cookies or a local account.
opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
grant = dict(name="matrix_" + secrets.token_hex(5), projects=["STD"], days=1)
for forbidden in ("system", "schedule"):
    admin("access/tokens", dict(grant, scopes=["stats", forbidden]), 400)
token = admin("access/tokens", dict(grant, scopes=["stats", "manage"]))["token"]
token_id = next(t["id"] for t in admin("access")["tokens"] if t["name"] == grant["name"])


def read(path, code):
    req = urllib.request.Request(f"http://127.0.0.1:{port}/api/" + path,
                                 headers={"Authorization": "Bearer " + token})
    try:
        response = opener.open(req, timeout=15)
    except urllib.error.HTTPError as error:
        response = error
    with response:
        assert response.code == code, (path, response.code, code)


try:
    read(std + "/stats", 200)
    read(std + "/index", 200)
    read(lab + "/stats", 403)
    read(std, 403)
    read(std + "/schedules/index", 403)
    read(std + "/schedules/train", 403)
finally:
    admin("access/tokens/" + token_id + "/revoke", {})
read(std + "/stats", 401)
read(std + "/index", 401)
print("Project and scope boundaries, denied scheduler grants and immediate token revocation OK")
