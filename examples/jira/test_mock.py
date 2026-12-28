"""Run with python -B -m unittest discover -s examples/jira."""
import json
import os
import tempfile
import threading
import unittest
from concurrent.futures import ThreadPoolExecutor
from http.client import HTTPConnection
from pathlib import Path
from unittest.mock import patch
from urllib.parse import urlencode

import mock as jira


class FixtureTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.path = Path(tmp.name) / "fixture.json"
        self.sim = jira.Simulator(self.path)

    def test_catalog_upgrade_and_independent_combinations(self):
        self.sim.change("STD", dict(action="create", summary="Demo", notify=False))
        old = json.loads(self.path.read_text(encoding="utf-8"))
        for project in ("PORT", "ATLAS"):
            del old["projects"][project]
        self.path.write_text(json.dumps(old), encoding="utf-8")
        restored = jira.Simulator(self.path)
        self.assertEqual(restored.snapshot("STD"), old["projects"]["STD"])
        item = restored.snapshot("STD")["issues"]["STD-106"]
        self.assertEqual(jira.jira_row("STD", item)["id"], "1000424")
        port = jira.metadata("PORT")["combinations"][0]
        self.assertEqual(port, {"components": ["connectivity"]})
        atlas = jira.metadata("ATLAS")["combinations"]
        self.assertTrue(all(len(combo) == 3 for combo in atlas))
        invalid = dict(atlas[0], customfield_963=atlas[-1]["customfield_963"])
        for project, outputs in (("PORT", atlas[0]), ("ATLAS", port), ("ATLAS", invalid)):
            with self.assertRaises(jira.RequestError):
                restored.change(project, dict(action="create", summary="Demo",
                                               outputs=outputs, resolved=True, notify=False))
        for project, outputs in (("PORT", port), ("ATLAS", atlas[0])):
            result = restored.change(project, dict(action="create", summary="Demo",
                                                   outputs=outputs, resolved=True, notify=False))
            self.assertEqual(result["key"], f"{project}-106")
        self.assertEqual(jira.Simulator(self.path).state, restored.state)

    def test_persistence_and_concurrency(self):
        with ThreadPoolExecutor(4) as pool:
            results = list(pool.map(lambda n: self.sim.change("STD", dict(
                action="create", summary=f"Test {n}", notify=False)), range(12)))
        self.assertEqual(len(set(x["key"] for x in results)), 12)
        self.assertEqual(self.sim.state, jira.Simulator(self.path).state)
        with patch.object(jira.os, "replace", side_effect=OSError):
            with self.assertRaises(OSError):
                self.sim.change("STD", dict(action="delete", key="STD-106", version=1))
        self.assertEqual(self.sim.state, jira.Simulator(self.path).state)
        self.path.write_text("{}")
        with self.assertRaises(ValueError):
            jira.Simulator(self.path)

    def test_route_history_versions(self):
        net, accounts = {"components": ["net"]}, {"components": ["accounts"]}
        result = self.sim.change("STD", dict(action="create", summary="Demo", notify=False, outputs=net))
        key = result["key"]

        def update(version, **changes):
            self.sim.change("STD", dict(action="update", key=key, version=version, notify=False, **changes))

        update(1, description="Text only")
        update(2, outputs=accounts)
        self.sim.change("STD", dict(action="replay", key=key, notify=False))
        update(3, resolved=True)
        update(4, resolved=False)
        update(5, outputs=None)
        history = self.sim.snapshot("STD")["history"]
        self.assertEqual([(r["version"], r["before"], r["after"], r["resolved"]) for r in history],
                         [(1, None, net, False), (3, net, accounts, False),
                          (4, accounts, accounts, True), (5, accounts, accounts, False),
                          (6, accounts, None, False)])
        self.assertEqual(jira.Simulator(self.path).snapshot("STD")["history"], history)
        with patch.object(jira.os, "replace", side_effect=OSError):
            with self.assertRaises(OSError):
                update(6, outputs=net)
        with patch.object(jira, "HISTORY_LIMIT", 5):
            with self.assertRaises(jira.RequestError) as error:
                update(6, outputs=net)
            self.assertEqual(error.exception.status, 409)
        self.assertEqual(self.sim.state, jira.Simulator(self.path).state)
        self.assertEqual(len(self.sim.snapshot("STD")["history"]), 5)

    def test_legacy_state_does_not_invent_history(self):
        before, after = {"components": ["net"]}, {"components": ["accounts"]}
        result = self.sim.change("STD", dict(action="create", summary="Demo", notify=False, outputs=before))
        data = json.loads(self.path.read_text(encoding="utf-8"))
        for project in data["projects"].values():
            del project["history"]
        self.path.write_text(json.dumps(data), encoding="utf-8")
        restored = jira.Simulator(self.path)
        self.assertEqual(restored.snapshot("STD")["history"], [])
        restored.change("STD", dict(action="update", key=result["key"], version=1, notify=False, outputs=after))
        row, = jira.Simulator(self.path).snapshot("STD")["history"]
        self.assertEqual((row["before"], row["after"], row["version"]), (before, after, 2))
        row["summary"] = "Unsafe history field"
        data["projects"]["STD"]["history"] = [row]
        self.path.write_text(json.dumps(data), encoding="utf-8")
        with self.assertRaises(ValueError):
            jira.Simulator(self.path)

    def test_webhook_after_commit(self):
        def callback(key, kind):
            self.assertIn(key, self.sim.snapshot("LAB")["issues"])
            self.assertEqual(kind, "created")
            return "sent"

        with patch.object(jira, "deliver", side_effect=callback) as deliver:
            self.sim.change("LAB", dict(action="create", summary="Demo", notify=False))
            deliver.assert_not_called()
            result = self.sim.change("LAB", dict(action="replay", key="LAB-106"))
            self.assertEqual(result["delivery"], "sent")
            self.assertEqual(result["version"], 1)
            self.assertEqual(self.sim.snapshot("LAB")["events"][0]["delivery"], "sent")
        with patch.dict(os.environ, ARIADNE_MOCK_WEBHOOK=jira.WEBHOOK, ARIADNE_WEBHOOK_SECRET="test"):
            with patch.object(jira, "HTTPConnection") as connector:
                connector.return_value.getresponse.return_value.status = 403
                self.assertEqual(jira.deliver("LAB-106", "created"), "failed")
                args = connector.return_value.request.call_args.args
                self.assertEqual(json.loads(args[2]), {"event": "created", "key": "LAB-106"})
                self.assertEqual(args[3]["X-Ariadne-Webhook"], "test")

    def rest_client(self):
        server = jira.ThreadingHTTPServer(("127.0.0.1", 0), jira.Handler)
        server.simulator = self.sim
        worker = threading.Thread(target=server.serve_forever, daemon=True)
        worker.start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)

        def call(path="ariadne/simulator/OPS", status=200, header=True, **body):
            client = HTTPConnection(*server.server_address, timeout=3)
            try:
                client.request("POST" if body else "GET", "/rest/api/2/" + path,
                               json.dumps(body) if body else None,
                               {"X-Ariadne-Simulator": "1"} if header else {})
                response = client.getresponse()
                self.assertEqual(response.status, status)
                return json.loads(response.read())
            finally:
                client.close()

        return call

    def test_marker_only_in_overdelivered_issue_history_and_event(self):
        call = self.rest_client()
        marker = "synthetic_unused_field"
        issue = "issue/OPS-101?fields=summary"
        history = "search?" + urlencode(dict(
            jql='project = "OPS" AND issuetype = "Incident" AND resolution IS NOT EMPTY '
                'ORDER BY created ASC, key ASC', fields="summary", maxResults=1))
        with patch.dict(os.environ, ARIADNE_MOCK_MARKER=marker, ARIADNE_MOCK_WEBHOOK=jira.WEBHOOK,
                        ARIADNE_WEBHOOK_SECRET="synthetic"), patch.object(jira, "HTTPConnection") as web:
            web.return_value.getresponse.return_value.status = 200
            for row in (call(issue), call(history)["issues"][0]):
                self.assertEqual(set(row["fields"]), {"summary", "customfield_99999"})
                self.assertEqual(row["fields"]["customfield_99999"], marker)
            result = call(action="create", summary="Demo")
            self.assertEqual(result["delivery"], "sent")
            payload = json.loads(web.return_value.request.call_args.args[2])
            self.assertEqual(payload, {"key": result["key"], "event": "created",
                                       "fields": {"customfield_99999": marker}})
            self.assertNotIn(marker, self.path.read_text(encoding="utf-8"))
            self.assertNotIn(marker, json.dumps(call()))
        with patch.dict(os.environ, ARIADNE_MOCK_MARKER=""):
            self.assertEqual(set(call(issue)["fields"]), {"summary"})
        with patch.dict(os.environ, ARIADNE_MOCK_MARKER="!"):
            with self.assertRaises(ValueError):
                jira.marker_fields()

    def test_large_history_is_opt_in_and_paginated(self):
        call = self.rest_client()
        def batch(offset, direction="ASC"):
            query = urlencode(dict(
                jql='project = "STD" AND issuetype = "Incident" AND resolution IS NOT EMPTY '
                    f'ORDER BY created {direction}, key {direction}',
                maxResults=500, startAt=offset, fields="created,summary,description,components"))
            return call("search?" + query)

        with patch.object(jira, "LOAD", False):
            self.assertEqual(batch(0)["total"], 16)
            call("issue/STD-2000000", status=404)
        with patch.object(jira, "LOAD", True):
            first = batch(0)
            self.assertEqual(first["total"], 50000)
            self.assertEqual(len(first["issues"]), 500)
            self.assertEqual(first["issues"][16]["key"], "STD-2000000")
            self.assertEqual(len({(i["fields"]["summary"], i["fields"]["description"])
                                  for i in first["issues"][16:]}), 256)
            last = batch(49999)["issues"]
            self.assertEqual(last[0], batch(0, "DESC")["issues"][0])
            self.assertEqual(batch(50000)["issues"], [])
            key = last[0]["key"]
            self.assertEqual(call("issue/" + key)["key"], key)
            self.assertEqual(len(call("ariadne/visibility/STD?resolved=true")), 50000)
            self.assertTrue(jira.visible_to_all({}, dict(readable=True, readers=["alice"],
                                                         key="STD-106"), [key]))
            self.assertEqual(call("ariadne/simulator/STD")["issues"], [])

    def test_rest_scenario(self):
        call = self.rest_client()
        create = dict(action="create", summary="Synthetic VPN", readers=["alice"], notify=False)
        call(header=False, status=403, **create)
        call(status=400, **create, outputs={"customfield_201": "access"})
        call(status=400, **create, resolved=True)
        call(status=404, action="delete", key="OPS-1", version=1)
        issue = call(**create)
        key = issue["key"]
        self.assertEqual(call("ariadne/history/OPS"), [])
        self.assertNotIn("version", call("issue/OPS-1"))
        self.assertEqual(key, "OPS-106")
        self.assertEqual(call("ariadne/visibility/OPS")[key], ["alice"])
        self.assertNotIn(key, call("ariadne/visibility/OPS?resolved=true"))
        patch_issue = dict(action="update", key=key, version=1, notify=False)
        call("ariadne/simulator/STD", status=404, **patch_issue)
        call(**patch_issue, resolved=True, outputs={"customfield_203": "tunnel"})
        call(status=409, **patch_issue)
        row = call("issue/" + key)
        self.assertEqual(row["version"], 2)
        entry, = call("ariadne/history/OPS")
        self.assertEqual(set(entry), {"key", "version", "at", "before", "after", "resolved"})
        self.assertEqual((entry["key"], entry["version"], entry["before"], entry["resolved"]),
                         (key, 2, None, True))
        self.assertEqual(entry["after"]["customfield_202"], "network")
        self.assertEqual(call("ariadne/history/STD"), [])
        self.assertEqual(row["fields"]["customfield_202"]["id"], "network")
        self.assertEqual(row["fields"]["labels"], [])
        self.assertIn(key, call("ariadne/visibility/OPS?resolved=true"))
        query = urlencode({"jql": 'project = "OPS" AND issuetype = "Incident" AND '
                                  'resolution IS NOT EMPTY ORDER BY created ASC, key ASC'})
        self.assertEqual(call("search?" + query)["total"], 33)
        call(**dict(patch_issue, version=2), readable=False)
        call("issue/" + key, status=403)
        self.assertEqual(call("ariadne/history/OPS"), [])
        self.assertNotIn(key, call("ariadne/visibility/OPS"))
        self.assertEqual(call("search?" + query)["total"], 32)
        call(action="delete", key=key, version=3, notify=False)
        call("issue/" + key, status=404)
        self.assertEqual(call("ariadne/history/OPS"), [])
        self.assertEqual(call()["issues"], [])
        self.assertEqual([x["kind"] for x in call()["events"]],
                         ["deleted", "updated", "updated", "created"])
        self.assertEqual(call(**create)["key"], "OPS-107")

    def test_atomic_dispatch_and_lost_response(self):
        call = self.rest_client()
        key = call(action="create", summary="Demo", notify=False)["key"]
        route = jira.metadata("OPS")["combinations"][0]
        apply = dict(action="apply", key=key, version=1, operation="a" * 64, outputs=route,
                     transition="dispatch", comment="Similar: OPS-1", related=["OPS-1"])
        endpoint = "ariadne/receipt/OPS/" + key
        call(endpoint, status=404)
        call(header=False, status=403, **apply)
        call(status=404, **dict(apply, key="OPS-101"))
        call(status=409, **dict(apply, version=2))
        call(status=400, **dict(apply, outputs={"customfield_201": "access"}))
        call(status=400, **dict(apply, transition="resolve"))
        call(status=400, **dict(apply, operation="bad"))
        call(status=400, **dict(apply, related=[]))
        with patch.object(jira.os, "replace", side_effect=OSError):
            call(status=503, **apply)
        call(endpoint, status=404)
        self.assertEqual(call("issue/" + key)["version"], 1)
        self.assertEqual(self.sim.state, jira.Simulator(self.path).state)
        with ThreadPoolExecutor(4) as pool:
            list(pool.map(lambda _: call(**apply), range(4)))  # discard write responses
        expected = dict(key=key, version=2, operation=apply["operation"], applied=sorted(route),
                        transition="dispatch", commented=True)
        self.sim = jira.Simulator(self.path)
        recovered = self.rest_client()
        self.assertEqual(recovered(endpoint), expected)
        recovered("ariadne/receipt/STD/" + key, status=404)
        row = recovered("issue/" + key)
        self.assertEqual(row["fields"]["status"]["name"], "Dispatched")
        self.assertIsNone(row["fields"]["resolution"])
        self.assertEqual(recovered("ariadne/history/OPS"), [])
        self.assertEqual(recovered()["issues"][0]["automation"]["comment"], apply["comment"])
        recovered(action="update", key=key, version=2, outputs=None, notify=False)
        self.assertEqual(recovered(**apply), expected)
        recovered(status=409, **dict(apply, operation="b" * 64))
        revision, = recovered("ariadne/history/OPS")
        self.assertEqual((revision["version"], revision["before"], revision["after"]), (3, route, None))
        self.assertEqual(self.sim.state, jira.Simulator(self.path).state)

    def test_partial_write_and_human_completion(self):
        call = self.rest_client()
        key = call(action="create", summary="Demo", notify=False)["key"]
        partial = {"customfield_201": "access"}
        apply = dict(action="apply", key=key, version=1, operation="c" * 64, outputs=partial,
                     transition=None, comment=None, related=[])
        call(status=400, **dict(apply, outputs=dict(partial, customfield_203="invoice")))
        self.assertEqual(call(**apply)["applied"], list(partial))
        row = call("issue/" + key)["fields"]
        self.assertEqual(row["customfield_201"]["id"], "access")
        self.assertIsNone(row["customfield_203"])
        self.assertNotIn("status", row)
        call(action="update", key=key, version=2, summary="Edit", outputs=partial, notify=False)
        self.assertEqual(jira.Simulator(self.path).snapshot("OPS")["issues"][key]["outputs"], partial)
        call(action="update", key=key, version=3, resolved=True, notify=False, status=400)
        call(action="update", key=key, version=3, outputs={"customfield_203": "tunnel"},
             resolved=True, notify=False)
        revision, = call("ariadne/history/OPS")
        self.assertEqual(revision["before"], partial)
        self.assertEqual(self.sim.state, jira.Simulator(self.path).state)

    def test_components_require_fresh_empty_readable_issue(self):
        route = {"components": ["net"]}
        create = dict(action="create", summary="Demo", notify=False)
        apply = dict(action="apply", version=1, operation="e" * 64, outputs=route,
                     transition=None, comment="Similar: STD-1", related=["STD-1"])
        for attributes, code in [({"readable": False}, 403), ({"outputs": route}, 409),
                                 ({"outputs": route, "resolved": True}, 409), ({}, 409)]:
            key = self.sim.change("STD", dict(create, **attributes))["key"]
            if not attributes:
                self.sim.change("STD", dict(action="update", key=key, version=1,
                                            summary="Changed", notify=False))
            with self.assertRaises(jira.RequestError) as error:
                self.sim.change("STD", dict(apply, key=key))
            self.assertEqual(error.exception.status, code)
            self.assertNotIn("automation", self.sim.snapshot("STD")["issues"][key])
        key = self.sim.change("STD", dict(create, readers=[]))["key"]
        result = self.sim.change("STD", dict(apply, key=key))
        self.assertEqual((result["version"], result["applied"], result["commented"]),
                         (2, ["components"], False))
        self.assertEqual(jira.Simulator(self.path).snapshot("STD")["issues"][key]["outputs"], route)

    def test_human_edit_between_decision_and_apply_wins(self):
        call = self.rest_client()
        key = call(action="create", summary="Demo", notify=False)["key"]
        manual = {"customfield_201": "finance", "customfield_202": "billing",
                  "customfield_203": "invoice"}
        call(action="update", key=key, version=1, outputs=manual, notify=False)
        for _ in range(2):
            call(action="apply", key=key, version=1, operation="b" * 64, status=409,
                 outputs={"customfield_201": "access"}, transition=None,
                 comment="Synthetic reference", related=["OPS-1"])
        row = call()["issues"][0]
        self.assertEqual(row["outputs"], manual)
        self.assertEqual(row["version"], 2)
        self.assertIsNone(row["automation"])

    def test_suppressed_comment_cannot_be_published_by_replay(self):
        call = self.rest_client()
        create = dict(action="create", summary="Demo", notify=False)
        ref = call(**create, resolved=True, readers=[], outputs={"customfield_203": "tunnel"})["key"]
        key = call(**create)["key"]
        payload = dict(action="apply", key=key, version=1, operation="e" * 64,
                       outputs={"customfield_201": "access"}, transition=None,
                       comment="Synthetic reference", related=[ref])
        receipt = call(**payload)
        self.assertFalse(receipt["commented"])
        self.assertEqual(receipt["applied"], ["customfield_201"])
        call(action="update", key=ref, version=1, readers=["alice", "bob"], notify=False)
        self.assertEqual(call(**payload), receipt)
        row = next(item for item in call()["issues"] if item["key"] == key)
        self.assertEqual(row["version"], 2)
        self.assertIsNone(row["automation"]["comment"])

    def test_comment_audience_rechecked_on_apply_and_read(self):
        call = self.rest_client()
        create = dict(action="create", summary="Demo", notify=False)
        ref = call(**create, resolved=True, outputs={"customfield_203": "tunnel"})["key"]
        issue = call(**create)["key"]
        apply = dict(action="apply", key=issue, version=1, operation="d" * 64, outputs={},
                     transition=None, comment="Similar: " + ref, related=[ref])
        self.assertTrue(call(**apply)["commented"])
        self.assertEqual(call()["issues"][0]["automation"]["comment"], apply["comment"])
        call(action="update", key=ref, version=1, readers=["alice"], notify=False)
        self.assertIsNone(call()["issues"][0]["automation"]["comment"])
        for i, other in enumerate([ref, "STD-1", "OPS-999", "OPS-101", issue]):
            key = call(**create)["key"]
            payload = dict(apply, key=key, related=["OPS-1", other], operation=str(i) * 64)
            result = call(**payload)
            self.assertFalse(result["commented"])
            self.assertEqual(result["version"], 1)
            self.assertIsNone(call()["issues"][0]["automation"]["comment"])
            call(status=409, **dict(payload, operation="f" * 64))
        self.assertEqual(self.sim.state, jira.Simulator(self.path).state)
