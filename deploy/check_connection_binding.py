"""Acceptance checks for a disposable workspace with a fresh simulator and database."""
import json
import os
import secrets

from check_setup import login


def main():
    admin = login("admin", os.environ["ARIADNE_ADMIN_PASSWORD"])
    assert "DESK" not in admin("session")["projects"], "Use a fresh disposable workspace"
    fixture = next(t for t in admin("connections")["targets"] if t["credential"] == "fixture")
    config = dict(name="Synthetic Jira", url=fixture["url"], credential="fixture", kind="dc",
                  auth="none", timeout=10, retries=1, mode="read", custom_ca=False)
    connection = admin("connections", dict(config=config, rev=0))["id"]
    other = admin("connections", dict(config=dict(config, name="Second site"), rev=0))["id"]
    source = dict(connection=connection, connection_revision=1)
    catalog = {p["key"]: p for p in admin("setup/catalog", source)}
    assert catalog["DESK"]["fields"][0]["id"] == "components"

    selection = dict(project="DESK", issue_type="Incident", features=["summary", "description"],
                     class_fields=["components"], training_jql="labels = priority")
    profile = dict(selection, connection=connection, routes={"network": {"components": ["net"]},
                   "billing": {"components": ["accounts"]}}, aliases=[], rules=[], write_enabled=False)
    preview = admin("setup/preview", {**selection, **source})
    assert (preview["total"], preview["matched"]) == (16, 8)
    assert preview["sample"] and all(k.startswith("DESK-") for k in preview["sample"])
    admin("projects", dict(profile=profile), 400)
    admin("projects", dict(profile=profile, connection_revision=2), 400)
    assert admin("projects", dict(profile=profile, connection_revision=1))["project"] == "DESK"
    print("Selected catalog, history and revision-bound project creation OK")

    path = "projects/DESK"
    project = admin(path)
    assert project["connection_name"] == config["name"]
    assert project["profile"]["connection"] == connection
    assert admin("setup/yaml", dict(yaml=project["yaml"]))["profile"]["connection"] == connection
    project = admin(path, dict(yaml=project["yaml"], revision=project["revision"]), method="PUT")
    assert project["profile"]["connection"] == connection
    admin(path, dict(profile=dict(project["profile"], connection=other),
                     revision=project["revision"]), 400, "PUT")
    admin(path, dict(yaml=project["yaml"].replace(connection, other),
                     revision=project["revision"]), 400, "PUT")
    assert admin(path)["revision"] == project["revision"]

    admin("connections/" + connection + "/remove", dict(rev=1), 400)
    admin("connections", dict(id=connection, rev=1, config=dict(config, kind="cloud")), 400)
    admin("connections", dict(id=connection, rev=1, config=dict(config, credential="",
          url="https://jira.example.invalid")), 400)
    admin("connections", dict(id=connection, rev=1, config=dict(config, timeout=20)))
    admin("connections", dict(id=connection, rev=1, config=config), 409)
    admin("setup/catalog", source, 400)
    admin("setup/preview", {**selection, **source}, 400)
    assert admin("setup/preview", dict(selection, connection=connection, connection_revision=2)) == preview
    admin("connections/" + other + "/remove", dict(rev=1))
    print("Profile and YAML round-trip, binding protection and stale revision guards OK")

    endpoint = "connections/yaml"
    portable = dict(config, credential="")
    document = admin(endpoint, dict(config=portable))["yaml"]
    assert admin(endpoint, dict(yaml=document))["config"] == portable
    marker = secrets.token_hex(24)
    for blocked in [dict(config=configuration) for configuration in
                    (dict(portable, credential=marker), dict(portable, custom_ca=True))] + [
            dict(yaml=document + f"\n{key}: {marker}\n") for key in
            ("credentials", "username", "password", "secret", "token", "ca")]:
        result = admin(endpoint, blocked, 400)
        assert marker not in json.dumps(result) and "yaml" not in result
    print("Portable settings round-trip and secret rejection OK")


if __name__ == "__main__":
    main()
