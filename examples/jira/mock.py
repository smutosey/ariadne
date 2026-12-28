"""Synthetic Jira REST v2 subset with local scenario controls."""
import json
import os
import re
import tempfile
import threading
from datetime import datetime, timedelta, timezone
from http.client import HTTPConnection, HTTPException
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlsplit


CASES = {
    "vpn": [
        "VPN connection times out", "Remote access tunnel drops every minute",
        "Не работает VPN из дома", "Обрывается туннель до офиса",
        "VPN gateway unreachable", "Can't reach internal sites over the VPN",
        "Ошибка VPN handshake failed", "Удалённый доступ не подключается",
    ],
    "login": [
        "Login code expired", "Lost my second factor device",
        "Не приходит код подтверждения", "После смены телефона не могу войти",
        "Locked out at sign-in", "Authenticator rejects my login code",
        "Сбой входа Invalid OTP", "Не могу сбросить пароль",
    ],
    "payment": [
        "Incorrect invoice address", "Payment missing on invoice",
        "Счёт на оплату не пришёл", "Неверная сумма в счёте",
        "Invoice PDF is blank", "Subscription invoice not available",
        "Пустой счёт PDF", "Нужны реквизиты для оплаты",
    ],
    "firewall": [
        "Firewall blocking outgoing requests", "Open a port to the test network",
        "Сетевой экран отклоняет соединения", "Заблокирован порт сервера",
        "Allow a new address through the firewall", "Update the firewall allowlist",
        "Проверить правила межсетевого экрана", "Добавить адрес в разрешённые",
    ],
}
ROUTES = {
    "STD": {"vpn": ("net",), "payment": ("accounts",)},
    "LAB": {"vpn": ("access", "tunnel"), "login": ("access", "identity"),
            "payment": ("finance", "invoice")},
    "OPS": {"vpn": ("access", "network", "tunnel"),
            "firewall": ("access", "network", "firewall"),
            "login": ("access", "account", "identity"),
            "payment": ("finance", "billing", "invoice")},
    "DESK": {"vpn": ("net",), "payment": ("accounts",)},
    "PORT": {"vpn": ("connectivity",), "payment": ("receivables",)},
    "ATLAS": {"vpn": ("infrastructure", "perimeter", "gateway"),
              "firewall": ("infrastructure", "perimeter", "filtering"),
              "login": ("infrastructure", "credentials", "authentication"),
              "payment": ("commercial", "invoicing", "settlement")},
}
PROJECT_NAMES = {"STD": "Standard support", "LAB": "Service lab",
                 "OPS": "Operations", "DESK": "Help desk",
                 "PORT": "Port support", "ATLAS": "Atlas operations"}
COMPONENTS = {"components": "Components"}
FIELDS = {
    "STD": COMPONENTS, "DESK": COMPONENTS, "PORT": COMPONENTS,
    "ATLAS": {"customfield_731": "Division", "customfield_842": "Capability",
              "customfield_963": "Queue"},
    "LAB": {"customfield_101": "Area", "customfield_102": "Service"},
    "OPS": {"customfield_201": "Area", "customfield_202": "Service",
            "customfield_203": "Team"},
}
# Valid choices that have never occurred in resolved issues.
EXTRA = {"OPS": [("finance", "billing", "refunds")], "DESK": [("support",)]}


def metadata(project):
    routes = list(ROUTES[project].values()) + EXTRA.get(project, [])
    fields = FIELDS[project]
    return {
        "key": project, "name": PROJECT_NAMES[project], "issue_types": ["Incident"],
        "features": ["summary", "description", "labels"],
        "fields": [{"id": key, "name": name, "multiple": key == "components",
                    "options": sorted({r[i] for r in routes})}
                   for i, (key, name) in enumerate(fields.items())],
        "combinations": [{k: [v] if k == "components" else v
                          for k, v in zip(fields, route, strict=True)} for route in routes],
    }


INCOMING = [
    ("VPN unavailable", "The tunnel disconnects after sign-in.", ["vpn"]),
    ("Invoice address is incorrect", "Please update the invoice PDF.", []),
    ("Нужна помощь", "В заявке указаны противоречивые метки.", ["vpn", "payment"]),
    ("Payment details", "Please send the corrected invoice.", ["payment"]),
    ("Не работает VPN", "Удалённый доступ из дома не подключается.", []),
]


def ticket(project, number, summary, description, labels, route=None):
    created = datetime(2025, 1, 1, tzinfo=timezone.utc) + timedelta(hours=number)
    if project not in ("STD", "LAB"):
        day, hour = divmod(number - 1, len(ROUTES[project])) if route else (8, number - 101)
        created = datetime(2025, 1, 1, tzinfo=timezone.utc) + timedelta(days=day, hours=hour)
        if route and day % 2 == 0:
            labels = [*labels, "priority"]
    fields = {
        "project": {"key": project}, "issuetype": {"name": "Incident"},
        "created": created.strftime("%Y-%m-%dT%H:%M:%S.000%z"),
        "resolution": {"id": "1", "name": "Done"} if route else None,
        "summary": summary, "description": description, "labels": labels,
        "reporter": {"id": f"demo-user-{number % 8 + 1}"},
    }
    if "components" in FIELDS[project]:
        fields["components"] = [{"id": route[0], "name": route[0].title()}] if route else []
    else:
        for i, key in enumerate(FIELDS[project]):
            fields[key] = (
                {"id": route[i], "value": route[i].title()} if route and route[i] else None
            )
    return {"id": str(number + 1000 * list(ROUTES).index(project)),
            "key": f"{project}-{number}", "fields": fields}


def fixtures():
    for project, routes in ROUTES.items():
        number = 0
        for i in range(8):
            for label, route in routes.items():
                number += 1
                title = CASES[label][i]
                yield ticket(project, number, title, "", [label], route)
        for offset, args in enumerate(INCOMING, 101):
            yield ticket(project, offset, *args)


READERS = ["alice", "bob"]
WEBHOOK = "http://workspace:8787/api/webhooks/jira"
ROOT = "/rest/api/2/ariadne/"
SEEDS = {row["key"]: row for row in fixtures()}

# Disposable D4 overlay only. Generate a page on demand, never duplicate the
# immutable history in the JSON file written on every synthetic edit.
LOAD = os.environ.get("ARIADNE_MOCK_LOAD") == "1"
LOAD_FIRST = 2000000
LOAD_SIZE = 50000 - sum(bool(v["fields"]["resolution"]) for k, v in SEEDS.items()
                        if k.startswith("STD-"))


def load_index(key):
    if LOAD and re.fullmatch(r"STD-2[0-9]{6}", key):
        index = int(key[4:]) - LOAD_FIRST
        if 0 <= index < LOAD_SIZE:
            return index
    return None


def load_ticket(index):
    label = ("vpn", "payment")[index % 2]
    title = CASES[label][index // 2 % 8]
    where = ("office", "home", "branch", "site")[index // 16 % 4]
    when = ("today", "yesterday", "Monday", "Friday")[index // 64 % 4]
    row = ticket("STD", 1, title, f"{where} {when}", [label], ROUTES["STD"][label])
    row["id"] = str(LOAD_FIRST + index)
    row["key"] = f"STD-{row['id']}"
    at = datetime(2025, 1, 2, tzinfo=timezone.utc) + timedelta(minutes=5 * index)
    row["fields"]["created"] = at.strftime("%Y-%m-%dT%H:%M:%S.000%z")
    return row


class RequestError(Exception):
    def __init__(self, status=400):
        self.status = status


def matches_route(outputs, combinations):
    return isinstance(outputs, dict) and any(outputs.items() <= combo.items()
                                             for combo in combinations)


def validate(item, project, *, expand=False):
    for name, limit in (("summary", 512), ("description", 16000)):
        if not isinstance(item[name], str) or len(item[name]) > limit or "\x00" in item[name]:
            raise RequestError()
    if not item["summary"].strip():
        raise RequestError()
    for name in ("resolved", "readable"):
        if not isinstance(item[name], bool):
            raise RequestError()
    for name in ("labels", "readers"):
        values = item[name]
        if (not isinstance(values, list) or len(values) > 64
                or not all(isinstance(v, str) and v.strip() and len(v) <= 128 and "\x00" not in v
                           for v in values)
                or len(set(values)) != len(values)):
            raise RequestError()
    if not set(item["readers"]).issubset(READERS):
        raise RequestError()
    outputs = item["outputs"]
    if outputs is None and not item["resolved"]:
        return
    if not isinstance(outputs, dict) or not outputs:
        raise RequestError()
    if not expand:
        combinations = metadata(project)["combinations"]
        if outputs in combinations or (not item["resolved"] and item.get("automation")
                                       and matches_route(outputs, combinations)):
            return
        raise RequestError()
    matches = [combo for combo in metadata(project)["combinations"]
               if all(k in combo and combo[k] == v for k, v in outputs.items())]
    if len(matches) != 1:
        raise RequestError()
    item["outputs"] = matches[0]


def jira_row(project, item):
    number = int(item["key"].split("-")[1])
    outputs = item["outputs"]
    route = None
    if outputs:
        route = [outputs["components"][0]] if "components" in outputs else [
            outputs.get(k) for k in FIELDS[project]]
    row = ticket(project, 1, item["summary"], item["description"], item["labels"], route)
    row["key"] = item["key"]
    row["version"] = item["version"]
    # Keep the original four projects' synthetic IDs stable across upgrades.
    slot = list(ROUTES).index(project)
    row["id"] = str(1000000 + number * 4 + slot if slot < 4 else 3000000 + number * 4 + slot - 4)
    row["fields"]["created"] = item["created"]
    row["fields"]["labels"] = item["labels"]
    if not item["resolved"]:
        row["fields"]["resolution"] = None
    if item.get("automation", {}).get("transition") == "dispatch" and not item["resolved"]:
        row["fields"]["status"] = {"name": "Dispatched"}
    return row


def marker_fields():
    # Opt-in overdelivery for the data minimization test. Only touch wire copies.
    marker = os.environ.get("ARIADNE_MOCK_MARKER", "")
    if marker and not re.fullmatch(r"[a-zA-Z0-9_-]{1,128}", marker):
        raise ValueError("Invalid synthetic marker")
    return {"customfield_99999": marker} if marker else {}


def deliver(key, kind):
    secret = os.environ.get("ARIADNE_WEBHOOK_SECRET")
    if not secret or os.environ.get("ARIADNE_MOCK_WEBHOOK") != WEBHOOK:
        return "skipped"
    conn = HTTPConnection("workspace", 8787, timeout=5)
    try:
        payload = {"event": kind, "key": key}
        if fields := marker_fields():
            payload["fields"] = fields
        conn.request("POST", "/api/webhooks/jira", json.dumps(payload),
                     {"X-Ariadne-Webhook": secret, "Content-Type": "application/json"})
        return "sent" if 200 <= conn.getresponse().status < 300 else "failed"
    except (OSError, HTTPException, ValueError):
        return "failed"
    finally:
        conn.close()


def persist(path, state):
    """Commit a complete scenario before publishing the new in-memory snapshot."""
    if path is None:
        return
    fd, filename = tempfile.mkstemp(dir=path.parent)
    staging = Path(filename)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as file:
            json.dump(state, file, ensure_ascii=False)
            file.flush()
            os.fsync(file.fileno())
        os.replace(staging, path)
    finally:
        staging.unlink(missing_ok=True)


HISTORY_LIMIT = 10_000


def validate_history(project, data):
    # Older state had no route history. Delivery events cannot reconstruct past routes.
    history = data.setdefault("history", [])
    if not isinstance(history, list) or len(history) > HISTORY_LIMIT:
        raise ValueError("Invalid simulator history")
    combinations = metadata(project)["combinations"]
    latest = {}
    for row in history:
        if not isinstance(row, dict) or set(row) != {"key", "version", "at", "before", "after", "resolved"}:
            raise ValueError("Invalid simulator history row")
        key = row["key"]
        previous = latest.get(key)
        if (key not in data["issues"] or type(row["version"]) is not int
                or not 1 <= row["version"] <= data["issues"][key]["version"]
                or datetime.fromisoformat(row["at"]).utcoffset() != timedelta(0)
                or type(row["resolved"]) is not bool
                or (row["resolved"] and row["after"] is None)
                or (row["before"] is not None and row["before"] not in combinations
                    and not (data["issues"][key].get("automation") and not previous
                             and row["before"] and matches_route(row["before"], combinations)))
                or (row["after"] is not None and row["after"] not in combinations)
                or (previous and (previous["version"] >= row["version"]
                                  or previous["after"] != row["before"]))):
            raise ValueError("Invalid simulator history entry")
        latest[key] = row
    for key, row in latest.items():
        issue = data["issues"][key]
        if row["after"] != issue["outputs"] or row["resolved"] != issue["resolved"]:
            raise ValueError("Simulator history does not match issue")


def visible_to_all(issues, item, related):
    if not item["readable"] or not item["readers"] or not related:
        return False
    for key in related:
        if key == item["key"] or key.partition("-")[0] != item["key"].partition("-")[0]:
            return False
        if load_index(key) is not None or key in SEEDS and SEEDS[key]["fields"]["resolution"]:
            continue
        match = issues.get(key)
        if (not match or not match["readable"] or not match["resolved"]
                or not set(item["readers"]).issubset(match["readers"])):
            return False
    return True


def receipt(item):
    record = item["automation"]
    return dict(key=item["key"], version=2 if record["applied"] or record["comment"] else 1,
                operation=record["operation"], applied=record["applied"],
                transition=record["transition"], commented=record["comment"] is not None)


def public_issue(issues, item):
    result = {k: v for k, v in item.items() if k != "created"}
    record = item.get("automation")
    result["automation"] = None
    if record:
        info = receipt(item)
        del info["version"], info["key"]
        info["comment"] = record["comment"] if visible_to_all(issues, item, record["related"]) else None
        result["automation"] = info
    return result


def valid_comment(comment, related):
    return (comment is None and related == []) or (
        isinstance(comment, str) and 0 < len(comment) <= 32767 and comment.strip()
        and "\x00" not in comment and isinstance(related, list) and 0 < len(related) <= 100
        and all(isinstance(k, str) for k in related) and len(related) == len(set(related)))


def valid_operation(value):
    return isinstance(value, str) and re.fullmatch("[0-9a-f]{64}", value)


class Simulator:
    """One writer at a time. Readers use read-only snapshots, including during callbacks."""
    def __init__(self, path=None):
        self.lock = threading.Lock()
        self.path = path
        if path and path.exists():
            self.state = json.loads(path.read_text(encoding="utf-8"))
            if self.state.get("schema") == 1 and self.state["projects"].keys() == {"STD", "LAB", "OPS", "DESK"}:
                for key in ("PORT", "ATLAS"):
                    self.state["projects"][key] = {"next": 106, "issues": {}, "events": [], "history": []}
            if self.state.get("schema") != 1 or self.state["projects"].keys() != ROUTES.keys():
                raise ValueError("Unsupported simulator state")
            for project, data in self.state["projects"].items():
                if not isinstance(data["events"], list) or type(data["next"]) is not int or data["next"] < 106:
                    raise ValueError("Invalid simulator state")
                for key, issue in data["issues"].items():
                    if (issue["key"] != key or not re.fullmatch(project + "-[0-9]+", key)
                            or not 106 <= int(key.split("-")[1]) < data["next"]
                            or type(issue["version"]) is not int or issue["version"] < 1):
                        raise ValueError("Invalid simulator issue")
                    datetime.fromisoformat(issue["created"])
                    if "automation" in issue:
                        record = issue["automation"]
                        if (not isinstance(record, dict)
                                or set(record) != {"operation", "applied", "transition", "comment", "related"}
                                or not valid_operation(record["operation"])
                                or not valid_comment(record["comment"], record["related"])
                                or not isinstance(record["applied"], list)
                                or any(not isinstance(k, str) or k not in FIELDS[project]
                                       for k in record["applied"])
                                or record["applied"] != sorted(set(record["applied"]))
                                or record["transition"] not in (None, "dispatch")
                                or (record["transition"] and record["applied"] != sorted(FIELDS[project]))
                                or receipt(issue)["version"] > issue["version"]):
                            raise ValueError("Invalid simulator action")
                    validate(issue, project)
                validate_history(project, data)
        else:
            self.state = {"schema": 1, "projects": {
                key: {"next": 106, "issues": {}, "events": [], "history": []} for key in ROUTES}}

    def snapshot(self, project):
        with self.lock:
            return self.state["projects"][project]

    def commit(self, project, data):
        state = {"schema": 1, "projects": {**self.state["projects"], project: data}}
        persist(self.path, state)
        self.state = state

    def apply(self, project, body):
        if (set(body) != {"key", "version", "operation", "outputs", "transition", "comment", "related"}
                or not isinstance(body["key"], str) or type(body["version"]) is not int
                or not valid_operation(body["operation"])
                or not valid_comment(body["comment"], body["related"])
                or body["transition"] not in (None, "dispatch")):
            raise RequestError()
        key, outputs = body["key"], body["outputs"]
        combinations = metadata(project)["combinations"]
        if (not matches_route(outputs, combinations)
                or (body["transition"] and outputs not in combinations)):
            raise RequestError()
        with self.lock:
            data = self.state["projects"][project]
            issues = data["issues"]
            if key not in issues:
                raise RequestError(404)
            item = issues[key]
            if item.get("automation", {}).get("operation") == body["operation"]:
                return receipt(item)
            if not item["readable"]:
                raise RequestError(403)
            if ("automation" in item or item["resolved"] or item["outputs"]
                    or item["version"] != 1 or body["version"] != 1):
                raise RequestError(409)
            allowed = visible_to_all(issues, item, body["related"])
            record = dict(operation=body["operation"], applied=sorted(outputs),
                          transition=body["transition"], comment=body["comment"] if allowed else None,
                          related=body["related"] if allowed else [])
            updated = dict(item, outputs=outputs or None, automation=record)
            result = receipt(updated)
            updated["version"] = result["version"]
            # A machine write is neither human feedback nor a fresh intake event.
            self.commit(project, {**data, "issues": {**issues, key: updated}})
            return result

    def change(self, project, body):
        if not isinstance(body, dict):
            raise RequestError()
        body = body.copy()
        action = body.pop("action", None)
        if action == "apply":
            return self.apply(project, body)
        notify = body.pop("notify", True)
        if action not in ("create", "update", "delete", "replay") or not isinstance(notify, bool):
            raise RequestError()
        with self.lock:
            current = self.state["projects"][project]
            data = {**current, "issues": current["issues"].copy()}
            if action == "create":
                if len(data["issues"]) >= 1000:
                    raise RequestError(409)
                key = f"{project}-{data['next']}"
                data["next"] += 1
                item = dict(key=key, version=1, summary="", description="", labels=[], outputs=None,
                            resolved=False, readers=READERS, readable=True,
                            created=datetime.now(timezone.utc).isoformat())
            else:
                key = body.pop("key", None)
                if not isinstance(key, str) or key not in data["issues"]:
                    raise RequestError(404)
                item = data["issues"][key].copy()
                if action != "replay" or "version" in body:
                    version = body.pop("version", None)
                    if type(version) is not int:
                        raise RequestError()
                    if version != item["version"]:
                        raise RequestError(409)
                if action != "replay":
                    item["version"] += 1
            if action in ("replay", "delete") and body:
                raise RequestError()
            if set(body) - {"summary", "description", "labels", "readers", "outputs",
                            "readable", "resolved"}:
                raise RequestError()
            if action == "delete":
                del data["issues"][key]
                data["history"] = [r for r in current["history"] if r["key"] != key]
            else:
                before, resolved = item["outputs"], item["resolved"]
                item.update(body)
                validate(item, project, expand=before != item["outputs"])
                data["issues"][key] = item
                if before != item["outputs"] or resolved != item["resolved"]:
                    if len(current["history"]) >= HISTORY_LIMIT:
                        raise RequestError(409)
                    revision = dict(key=key, version=item["version"], at=datetime.now(timezone.utc).isoformat(),
                                    before=before, after=item["outputs"], resolved=item["resolved"])
                    data["history"] = [*current["history"], revision]
            kind = {"create": "created", "update": "updated", "delete": "deleted",
                    "replay": "created"}[action]
            result = dict(key=key, version=item["version"], delivery="skipped")
            event = dict(result, kind=kind)
            data["events"] = [event, *current["events"][:199]]
            self.commit(project, data)
        # A concurrent workspace callback may read this issue before responding.
        if notify:
            result["delivery"] = deliver(key, kind)
            if result["delivery"] != "skipped":
                with self.lock:
                    current = self.state["projects"][project]
                    events = [dict(result, kind=kind) if e is event else e for e in current["events"]]
                    self.commit(project, {**current, "events": events})
        return result


SEARCH = re.compile(
    r'project = "([A-Z]+)" AND issuetype = "([^"]+)" AND resolution IS '
    r'(NOT EMPTY|EMPTY) ORDER BY created (ASC|DESC), key \4'
)


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, body, status=200):
        raw = json.dumps(body, ensure_ascii=False).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(raw)))
        self.end_headers()
        self.wfile.write(raw)

    def do_POST(self):
        path = urlsplit(self.path).path
        project = path.removeprefix(ROOT + "simulator/")
        if path == project or project not in ROUTES:
            return self.reply({}, 404)
        if self.headers.get("X-Ariadne-Simulator") != "1":
            return self.reply({}, 403)
        try:
            size = int(self.headers.get("Content-Length", "0"))
            if not 0 < size <= 131072:
                return self.reply({}, 400)
            body = json.loads(self.rfile.read(size))
            json.dumps(body, ensure_ascii=False).encode()
            result = self.server.simulator.change(project, body)
        except RequestError as error:
            return self.reply({}, error.status)
        except (ValueError, RecursionError):
            return self.reply({}, 400)
        except OSError:
            return self.reply({}, 503)
        self.reply(result)

    def do_GET(self):
        url = urlsplit(self.path)
        params = parse_qs(url.query)
        fields = params.get("fields", [""])[0].split(",")

        overdelivery = marker_fields()

        def select(row):
            selected = {k: v for k, v in row["fields"].items() if fields == [""] or k in fields}
            return {**row, "fields": selected | overdelivery}

        if url.path in ("/rest/api/2/project", "/rest/api/3/project/search"):
            items = [{"key": k, "name": metadata(k)["name"]} for k in ROUTES]
            return self.reply(items if url.path.endswith("/project") else {"values": items, "isLast": True})
        if url.path in ("/rest/api/2/mypermissions", "/rest/api/3/mypermissions"):
            if params.get("projectKey", [""])[0] not in ROUTES:
                return self.reply({}, 404)
            return self.reply({"permissions": {k: {"havePermission": k in ("BROWSE_PROJECTS", "EDIT_ISSUES")}
                                               for k in params.get("permissions", [""])[0].split(",")}})
        if url.path.endswith("/editmeta") and url.path.startswith(("/rest/api/2/issue/", "/rest/api/3/issue/")):
            key = url.path.split("/")[-2]
            project = key.partition("-")[0]
            if project not in ROUTES or (key not in SEEDS and not self.server.simulator.snapshot(project)["issues"].get(key, {}).get("readable")):
                return self.reply({}, 404)
            return self.reply({"fields": {k: {"operations": ["set"]} for k in FIELDS[project]}})
        if url.path == "/rest/api/2/ariadne/metadata":
            return self.reply([metadata(project) for project in ROUTES])
        if url.path.startswith(ROOT + "receipt/"):
            project, _, key = url.path.removeprefix(ROOT + "receipt/").partition("/")
            if project in ROUTES:
                item = self.server.simulator.snapshot(project)["issues"].get(key)
                if item and "automation" in item:
                    return self.reply(receipt(item))
            return self.reply({}, 404)
        if url.path.startswith((ROOT + "simulator/", ROOT + "visibility/", ROOT + "history/")):
            project = url.path.rsplit("/", 1)[-1]
            if project not in ROUTES:
                return self.reply({}, 404)
            data = self.server.simulator.snapshot(project)
            issues = data["issues"]
            if url.path == ROOT + "history/" + project:
                return self.reply([r for r in data["history"] if issues[r["key"]]["readable"]])
            if url.path == ROOT + "simulator/" + project:
                return self.reply({"issues": [public_issue(issues, item)
                                              for item in reversed(issues.values())],
                                   "events": data["events"]})
            if url.path == ROOT + "visibility/" + project:
                resolved = params.get("resolved", ["false"])
                if resolved not in (["true"], ["false"]):
                    return self.reply({}, 400)
                only_resolved = resolved == ["true"]
                visibility = {k: READERS for k, v in SEEDS.items() if k.startswith(project + "-")
                              and (not only_resolved or v["fields"]["resolution"])}
                visibility.update({k: v["readers"] for k, v in issues.items()
                                   if v["readable"] and (not only_resolved or v["resolved"])})
                if LOAD and project == "STD" and only_resolved:
                    visibility.update((f"STD-{LOAD_FIRST + n}", READERS) for n in range(LOAD_SIZE))
                return self.reply(visibility)
            return self.reply({}, 404)
        if url.path.startswith("/rest/api/2/issue/"):
            key = url.path.removeprefix("/rest/api/2/issue/")
            row = SEEDS.get(key)
            index = load_index(key)
            if index is not None:
                row = load_ticket(index)
            project = key.split("-", 1)[0]
            if row is None and project in ROUTES:
                item = self.server.simulator.snapshot(project)["issues"].get(key)
                if item:
                    if not item["readable"]:
                        return self.reply({}, 403)
                    row = jira_row(project, item)
            return self.reply(select(row) if row else {}, 200 if row else 404)
        if url.path != "/rest/api/2/search":
            return self.reply({}, 404)
        match = SEARCH.fullmatch(params.get("jql", [""])[0])
        try:
            start = int(params.get("startAt", ["0"])[0])
            # Force pagination even when the caller requests a larger page.
            maximum = min(500 if LOAD else 7, int(params.get("maxResults", ["50"])[0]))
        except ValueError:
            return self.reply({}, 400)
        if not match or match[1] not in ROUTES or start < 0 or maximum < 1:
            return self.reply({}, 400)
        project, kind, resolution, direction = match.groups()
        snapshot = self.server.simulator.snapshot(project)
        if LOAD and (project, kind, resolution) == ("STD", "Incident", "NOT EMPTY"):
            seeds = [r for key, r in SEEDS.items() if key.startswith("STD-") and r["fields"]["resolution"]]
            extra = [v for v in snapshot["issues"].values() if v["readable"] and v["resolved"]]
            size = len(seeds) + LOAD_SIZE
            total = size + len(extra)

            def at(i):
                if i < len(seeds):
                    return seeds[i]
                if i < size:
                    return load_ticket(i - len(seeds))
                return jira_row(project, extra[i - size])

            page = [select(at(i if direction == "ASC" else total - i - 1))
                    for i in range(start, min(start + maximum, total))]
            return self.reply({"startAt": start, "maxResults": maximum, "total": total, "issues": page})
        mutable = [jira_row(project, issue) for issue in snapshot["issues"].values()
                   if issue["readable"]]
        rows = [r for r in [*SEEDS.values(), *mutable]
                if r["fields"]["project"]["key"] == project
                and r["fields"]["issuetype"]["name"] == kind
                and bool(r["fields"]["resolution"]) == (resolution == "NOT EMPTY")]
        if direction == "DESC":
            rows.reverse()
        self.reply({"startAt": start, "maxResults": maximum, "total": len(rows),
                    "issues": [select(r) for r in rows[start:start + maximum]]})


if __name__ == "__main__":
    marker_fields()  # Validate the optional setting before serving requests.
    host = os.environ.get("ARIADNE_MOCK_BIND", "127.0.0.1")
    state = os.environ.get("ARIADNE_MOCK_STATE")
    server = ThreadingHTTPServer((host, 8790), Handler)
    server.simulator = Simulator(Path(state) if state else None)
    server.serve_forever()
