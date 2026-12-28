"""Disposable local CPU drill. Requires built images, Docker Compose and Python 3.11+."""
import json
import os
from pathlib import Path
import secrets
import socket
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request

from check_setup import login

ROOT = Path(__file__).resolve().parents[1]
STD = "projects/STD"


def local_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    if port <= 10000:
        raise RuntimeError("Expected a high loopback port")
    return str(port)


def events(admin):
    rows = []
    cursor = ""
    while True:
        page = admin(STD + "/audit" + cursor)
        rows.extend(page["entries"])
        if not page["before"]:
            return rows
        cursor = "?before=" + page["before"]


def verify_token(port, token, expected):
    request = urllib.request.Request(f"http://127.0.0.1:{port}/api/{STD}/stats",
                                     headers={"Authorization": "Bearer " + token})
    try:
        response = urllib.request.build_opener(urllib.request.ProxyHandler({})).open(request, timeout=15)
    except urllib.error.HTTPError as error:
        response = error
    with response:
        assert response.status == expected


def drill(root):
    source = "ariadne-drill-" + secrets.token_hex(7)
    target = source + "-restore"
    marker = "unused_" + secrets.token_hex(16)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("COMPOSE_", "ARIADNE_"))}
    for key in ("ADMIN_PASSWORD", "DB_PASSWORD", "WEBHOOK_SECRET"):
        env["ARIADNE_" + key] = secrets.token_hex(24)
    env["ARIADNE_TEST_PORT"] = env["ARIADNE_RESTORE_PORT"] = local_port()
    env["ARIADNE_MOCK_MARKER"] = marker
    env["ARIADNE_WORKSPACE_IMAGE"] = "ariadne:local"
    env["ARIADNE_FIXTURE_IMAGE"] = "ariadne-jira-fixture:local"
    overlay = root / "probe.yaml"
    overlay.write_text("services:\n  fixture:\n    environment:\n      ARIADNE_MOCK_MARKER:\n", encoding="utf-8")

    def run(*cmd):
        return subprocess.run(cmd, check=True, env=env, cwd=ROOT, stdout=subprocess.PIPE).stdout

    def compose(project, *args):
        extra = ["-f", str(overlay)] if project == source else []
        return run("docker", "compose", "-p", project, "-f", "compose.yaml",
                   "-f", "deploy/restore.yaml", *extra, *args)

    def verify(data, where):
        if marker.encode() in data or b"customfield_99999" in data:
            raise AssertionError("Unexpected field retained in " + where)

    def connect():
        os.environ["ARIADNE_TEST_PORT"] = env["ARIADNE_TEST_PORT"]
        return login("admin", env["ARIADNE_ADMIN_PASSWORD"])

    def scan(project, admin):
        # Plain logical dump avoids false negatives from compressed backup blocks.
        verify(compose(project, "exec", "-T", "db", "pg_dump", "-U", "ariadne", "-Fp", "ariadne"), "database")
        verify(compose(project, "logs", "--no-color", "workspace"), "workspace log")
        dest = root / project
        dest.mkdir()
        compose(project, "cp", "workspace:/app/models/.", str(dest))
        models = sorted(dest.glob("*.json"))
        assert models
        for model in models:
            verify(model.read_bytes(), "model")
        history = events(admin)
        profile = admin(STD)
        assert profile["model"] == "Char TF-IDF"
        verify(profile["yaml"].encode(), "YAML export")
        verify(json.dumps(history).encode(), "audit export")
        for endpoint in ("/check", "/analytics", "/inbox", "/results/" + issue, "/feedback"):
            data = admin(STD + endpoint, {"issue": issue} if endpoint == "/check" else None)
            verify(json.dumps(data).encode(), endpoint)
        saves = [r for r in history if r["action"] == "save"]
        assert any(r["details"].get("changed_sections") == ["training_jql", "search"] for r in saves)
        return saves, [m.name for m in models], admin(STD + "/feedback"), admin(STD + "/results/" + issue)

    try:
        compose(source, "up", "-d", "--wait", "--pull", "never", "--no-build", "workspace")
        # Require positive controls in the fixture. Do not send the marker to the application environment.
        compose(source, "exec", "-T", "fixture", "python", "-B", "-c", """
import json, os, urllib.request, urllib.parse
def read(path):
    with urllib.request.urlopen('http://127.0.0.1:8790/rest/api/2/'+path, timeout=10) as response:
        return json.load(response)
query = urllib.parse.urlencode(dict(jql='project = "STD" AND issuetype = "Incident" AND resolution IS NOT EMPTY ORDER BY created ASC, key ASC', fields='summary', maxResults=1))
for row in [read('issue/STD-101?fields=summary'), read('search?'+query)['issues'][0]]:
    assert row['fields']['customfield_99999'] == os.environ['ARIADNE_MOCK_MARKER']
""")
        print("Extra field present on issue and history responses OK", flush=True)
        for test in ("audit", "roles"):
            subprocess.run([sys.executable, "-B", f"deploy/check_{test}.py"], cwd=ROOT, env=env, check=True)
        subprocess.run(["node", "frontend/tests/roles.mjs"], cwd=ROOT, env=env, check=True)
        admin = connect()
        sent = admin(STD + "/simulator", dict(action="create", summary="Synthetic VPN support",
                     labels=["vpn"], notify=True))
        assert sent["delivery"] == "sent"
        issue = sent["key"]
        deadline = time.monotonic() + 40
        while not any(r["issue"] == issue and r["decision"] for r in admin(STD + "/inbox")["items"]):
            if time.monotonic() > deadline:
                raise AssertionError("Webhook processing timed out")
            time.sleep(0.5)
        revision = admin(STD)["revision"]
        feedback = admin(STD + "/feedback", dict(issue=issue, route="billing", revision=revision))
        admin(STD + "/feedback/" + str(feedback["id"]), dict(accept=False))
        token = admin("access/tokens", dict(name="restore_test", projects=["STD"], scopes=["stats"], days=1))["token"]
        verify_token(env["ARIADNE_TEST_PORT"], token, 200)
        schedule = STD + "/schedules/index"
        admin(schedule, dict(cron="0 0 1 1 *", timezone="UTC", enabled=True,
                             revision=admin(schedule)["revision"]), method="PUT")
        before = scan(source, admin)
        assert before[2]["items"][0]["status"] == "rejected"
        print("Source database, models, responses, audit, YAML and logs OK", flush=True)
        backup = root / "backup"
        run(sys.executable, "-B", "deploy/backup.py", "--project", source, "--directory", str(backup))
        for file in backup.rglob("*"):
            if file.is_file() and file.name != "db.dump":
                verify(file.read_bytes(), "backup files")
        env["ARIADNE_TEST_PORT"] = env["ARIADNE_RESTORE_PORT"] = local_port()
        run(sys.executable, "-B", "deploy/restore.py", "--project", target,
            "--directory", str(backup), "--port", env["ARIADNE_TEST_PORT"])
        restored = connect()
        verify_token(env["ARIADNE_TEST_PORT"], token, 401)
        assert not restored(schedule)["enabled"]
        assert restored(STD + "/index")["mode"] == "training"
        routing = restored(STD + "/routing")
        assert not routing["global_enabled"] and not routing["policy"]["enabled"]
        assert scan(target, restored) == before
        subprocess.run(["node", "frontend/tests/roles.mjs", "--audit-only"], cwd=ROOT, env=env, check=True)
        assert any(e["action"] == "backup.restored" for e in events(restored))
        print("Restored history, model references, minimization, token invalidation and write guards OK")
    finally:
        for project in (target, source):
            compose(project, "down", "--volumes", "--remove-orphans")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Enable assertions for the drill")
    with tempfile.TemporaryDirectory(prefix="ariadne-check-") as directory:
        drill(Path(directory))
