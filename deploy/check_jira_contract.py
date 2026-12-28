"""Two synthetic REST v2 contexts. No external URL, Jira credentials or persistent data."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import subprocess
import threading
from urllib.parse import urlsplit, parse_qs

ROOT = Path(__file__).resolve().parents[1]
DATA = ROOT / "examples/jira"
CLI = ROOT / "target/debug" / "ariadne"
KINDS = {"META": ("10001", "Incident"), "CATS": ("10002", "Request")}
SENTINEL = "synthetic_unused_field"


def fields(key):
    if key == "META":
        context = json.loads((DATA / "createmeta.json").read_bytes())["projects"][0]
        return [dict(f, fieldId=k) for k, f in context["issuetypes"][0]["fields"].items()]
    return json.loads((DATA / "createmeta-fields.json").read_bytes())


def issue(key, i):
    open_issue = i == 101
    variant = (0 if key == "META" else 1) if open_issue else i % 2
    title = ["VPN tunnel connection timeout", "Invoice payment charged twice"][variant]
    row = dict(project=dict(key=key), issuetype=dict(name=KINDS[key][1]),
               summary=title, description=["Please investigate", "Unable to proceed", "Help needed", "Recurring problem"][(i // 2) % 4],
               labels=["approved" if i % 4 in (0, 1) else "history"],
               resolution=None if open_issue else {"id": "1"},
               created=f"2026-01-{min(i+1, 28):02}T00:00:00.000+0000", private=SENTINEL)
    if not open_issue:
        if key == "META":
            row["components"] = [{"id": str(711 + variant)}]
        else:
            row["customfield_731"] = {"id": str(811 + variant)}
    return dict(key=f"{key}-{i}", fields=row)


class Fixture(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def send_json(self, status, value):
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.end_headers()
        self.wfile.write(json.dumps(value).encode())

    def do_GET(self):
        try:
            target = urlsplit(self.path)
            prefix = "/jira/rest/api/2/"
            assert target.path.startswith(prefix) and "Authorization" not in self.headers
            resource = target.path[len(prefix):]
            query = {k: v[0] for k, v in parse_qs(target.query).items()}
            self.server.calls.append(resource)
            fault = self.server.fault
            if fault == "forbidden":
                return self.send_json(403, dict(error=SENTINEL))
            if fault == "redirect":
                self.send_response(302)
                self.send_header("Location", "/jira/rest/api/2/unexpected")
                self.end_headers()
                return
            if resource == "mypermissions":
                assert query["projectKey"] in KINDS and query["permissions"] == "BROWSE_PROJECTS"
                return self.send_json(200, dict(permissions=dict(BROWSE_PROJECTS=dict(havePermission=fault != "denied"))))
            if resource == "issue/createmeta":
                key = query["projectKeys"]
                type_id, name = KINDS[key]
                assert query["issuetypeNames"] == name and query["expand"] == "projects.issuetypes.fields"
                values = {row.pop("fieldId"): row for row in fields(key)}
                return self.send_json(200, dict(projects=[dict(key=key, name=key,
                    issuetypes=[dict(id=type_id, name=name, fields=values)])]))
            if resource.startswith("issue/createmeta/"):
                key, types, *tail = resource.split("/")[2:]
                type_id, name = KINDS[key]
                assert types == "issuetypes" and tail in ([], [type_id])
                rows = fields(key) if tail else [dict(id="9", name="Other"), dict(id=type_id, name=name)]
                if tail and fault == "unknown-field":
                    rows = [row for row in rows if row["fieldId"] != "components"]
                if tail and fault == "disabled":
                    rows[-1]["allowedValues"][0]["disabled"] = True
                start = int(query["startAt"])
                return self.send_json(200, dict(startAt=start, maxResults=1, total=len(rows),
                    isLast=start+1 == len(rows), values=[] if fault=="gap" else rows[start:start+1]))
            if resource.startswith("issue/"):
                key, number = resource[6:].split("-")
                assert number == "101"
                if fault == "missing":
                    return self.send_json(404, dict(error=SENTINEL))
                return self.send_json(200, issue(key, 1 if fault == "stale" else 101))
            assert resource == "search"
            jql = query["jql"]
            key = jql.split('"')[1]
            scope = f'project = "{key}" AND issuetype = "{KINDS[key][1]}" AND resolution IS '
            assert jql.startswith(scope)
            assert "private" not in query["fields"].split(",")
            if jql == scope + "EMPTY ORDER BY created DESC, key DESC":
                rows = [issue(key, 101)]
            else:
                rows = [issue(key, i) for i in range(1, 17)]
                if jql == scope + "NOT EMPTY AND (labels = approved) ORDER BY created ASC, key ASC":
                    rows = [r for r in rows if "approved" in r["fields"]["labels"]]
                else:
                    assert jql == scope + "NOT EMPTY AND (labels = history OR labels = approved) ORDER BY created ASC, key ASC"
            start = int(query["startAt"])
            page = rows[start:start+3]
            if fault == "foreign":
                page[0] = issue("CATS", 1)
            if fault == "wrong-filter":
                page[0]["fields"]["labels"] = ["ignored"]
            if fault == "duplicate" and start:
                page[0] = rows[0]
            total = len(rows) + int(bool(start) and fault == "drift")
            return self.send_json(200, dict(issues=page, startAt=start, total=total))
        except Exception:
            self.server.invalid = True
            return self.send_json(400, {})


def main():
    if not __debug__:
        raise SystemExit("Enable assertions")
    with ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as server:
        server.invalid = False
        threading.Thread(target=server.serve_forever, daemon=True).start()
        env = {k:v for k,v in os.environ.items() if not k.startswith("ARIADNE_")}
        env["ARIADNE_JIRA_URL"] = f"http://127.0.0.1:{server.server_port}/jira"
        def check(style, fault=""):
            server.fault = fault
            server.calls = []
            result = subprocess.run([CLI, "jira-check", style, DATA / "check.yaml"],
                                    env=env, capture_output=True, timeout=40)
            assert not server.invalid and server.calls and "unexpected" not in server.calls
            assert SENTINEL.encode() not in result.stdout + result.stderr
            if fault:
                assert result.returncode == 1 and not result.stdout, fault
                if fault in ("denied", "forbidden", "redirect"):
                    assert server.calls == ["mypermissions"]
                return
            if result.returncode:
                raise AssertionError("Synthetic contract failed: " + result.stderr.decode()[:150])
            data = json.loads(result.stdout)
            assert data["metadata"] == style
            reports = data["profiles"]
            assert [(r["project"], r["route"]) for r in reports] == [("META", "connectivity"), ("CATS", "finance")]
            assert [r["required_route_fields"] for r in reports] == [0, 1]
            assert all(r["mapped_history"] == 16 and r["indexed"] == 8 and
                       r["decision"] == "suggest" and 1 <= r["similar_count"] <= 3 for r in reports)
            return reports
        try:
            assert check("legacy") == check("split")
            cases = ["unknown-field", "gap", "disabled", "denied", "forbidden", "redirect", "missing", "stale",
                     "foreign", "wrong-filter", "duplicate", "drift"]
            for case in cases:
                check("split", case)
            print("Two metadata styles, two profiles, scoped JQL, prediction, retrieval and", len(cases), "failure cases OK")
        finally:
            server.shutdown()


if __name__ == "__main__":
    main()
