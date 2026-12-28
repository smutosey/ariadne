"""Mutating acceptance test. Use a disposable simulator with OPS and DESK unconfigured."""
import http.cookiejar
import json
import os
import secrets
import urllib.error
import urllib.request


def login(user, password):
    root = f"http://127.0.0.1:{int(os.getenv('ARIADNE_TEST_PORT', '8787'))}/api/"
    opener = urllib.request.build_opener(
        urllib.request.ProxyHandler({}),
        urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))

    def call(path, body=None, code=200, method=None):
        req = urllib.request.Request(
            root + path, None if body is None else json.dumps(body).encode(),
            {"Content-Type": "application/json", "X-Ariadne": "1"}, method=method)
        try:
            response = opener.open(req, timeout=30)
        except urllib.error.HTTPError as error:
            response = error
        with response:
            assert response.code == code, (path, response.code, code)
            return json.load(response)

    call("login", {"user": user, "password": password})
    return call


def main():
    admin = login("admin", os.environ["ARIADNE_ADMIN_PASSWORD"])
    assert not {"OPS", "DESK"}.intersection(admin("session")["projects"])
    catalog = {p["key"]: p for p in admin("setup/catalog")}
    assert len(catalog["OPS"]["fields"]) == 3
    assert catalog["DESK"]["fields"][0]["multiple"]

    setup = dict(project="DESK", issue_type="Incident", features=["summary", "description"],
                 class_fields=["components"], training_jql="labels = priority")
    profile = dict(setup, routes={"network": {"components": ["net"]},
                                  "billing": {"components": ["accounts"]}},
                   aliases=[{"outputs": {"components": ["support"]}, "route": "network"}],
                   rules=[], write_enabled=False)
    name = "setup_" + secrets.token_hex(5)
    password = secrets.token_hex(24)
    account = dict(user=name, roles={"STD": "operator"}, enabled=True)
    admin("access/users", dict(account, password=password))
    try:
        operator = login(name, password)
        operator("setup/catalog", code=403)
        operator("setup/preview", setup, 403)
        operator("projects", {"profile": profile}, 403)
    finally:
        admin("access/users", dict(account, enabled=False))

    preview = admin("setup/preview", setup)
    assert (preview["total"], preview["matched"]) == (16, 8)
    assert preview["sample"] and all(k.startswith("DESK-") for k in preview["sample"])
    assert {row["outputs"]["components"][0]: row["count"] for row in preview["classes"]} == {
        "net": 4, "accounts": 4}
    scoped = "project = DESK AND issuetype = Incident AND resolution IS NOT EMPTY"
    assert admin("setup/preview", dict(setup, training_jql=scoped + " AND labels = priority")) == preview
    assert admin("setup/preview", dict(setup, training_jql="created >= 2025-01-05"))["matched"] == 8
    grouped = scoped + " AND (labels = priority OR labels = never_present)"
    assert admin("setup/preview", dict(setup, training_jql=grouped)) == preview
    foreign = "labels = priority OR (labels = never_present AND project = OPS)"
    for invalid_query in ("labels = priority OR project = OPS", foreign, "(labels = priority OR)"):
        admin("setup/preview", dict(setup, training_jql=invalid_query), 400)
    admin("projects", {"profile": dict(profile, training_jql=foreign)}, 400)
    admin("projects", {"profile": dict(profile, search=dict(jql=foreign, limit=5,
                          comment_template="{issues}"))}, 400)
    admin("setup/preview", dict(setup, class_fields=["customfield_201"]), 400)

    # Each option exists on its own. Billing cannot be assigned to the access area.
    fields = [f["id"] for f in catalog["OPS"]["fields"]]
    invalid = dict(zip(fields, ["access", "billing", "invoice"], strict=True))
    valid = dict(zip(fields, ["access", "account", "identity"], strict=True))
    ops = dict(setup, project="OPS", class_fields=fields, write_enabled=False, rules=[],
               routes={"bad": invalid, "signin": valid})
    admin("projects", {"profile": ops}, 400)
    for alias in [{"outputs": {"components": ["net"]}, "route": "billing"},
                  {"outputs": {"components": ["support"]}, "route": "missing"},
                  {"outputs": {"components": ["unknown"]}, "route": "billing"}]:
        admin("projects", {"profile": dict(profile, aliases=[alias])}, 400)

    assert admin("projects", {"profile": profile})["project"] == "DESK"
    admin("projects", {"profile": profile}, 409)
    admin = login("admin", os.environ["ARIADNE_ADMIN_PASSWORD"])
    projects = admin("session")["projects"]
    assert "DESK" in projects and "OPS" not in projects
    path = "projects/DESK"
    before = admin(path)
    assert before["profile"]["aliases"] == profile["aliases"]
    assert before["profile"]["training_jql"] == setup["training_jql"]
    update = dict(yaml=before["yaml"], revision=before["revision"])
    after = admin(path, update, method="PUT")
    assert before["profile"] == after["profile"]
    admin(path, update, 409, "PUT")
    admin(path, dict(yaml="invalid: [", revision=after["revision"]), 400, "PUT")
    assert admin(path)["revision"] == after["revision"]

    trained = admin(path + "/train", dict(revision=after["revision"], include_qwen=False))
    active = admin(path + "/activate", dict(revision=trained["revision"], model="Char TF-IDF"))
    assert active["model"] == "Char TF-IDF"
    decision = admin(path + "/check", {"issue": "DESK-102"})
    assert decision["reason"] == "model_match" and decision["route"] == "billing"
    print("Setup metadata, permissions, filters, dependency checks, aliases, YAML and CPU model OK")


if __name__ == "__main__":
    main()
