"""Fault injection only for fresh disposable ariadne-recovery* Compose projects."""
import os
import subprocess
import time
import re
from check_setup import login
import check_routing as routing

STD = routing.STD
sim = STD + "/simulator"
project = os.environ["COMPOSE_PROJECT_NAME"]
if not re.fullmatch("ariadne-recovery[a-z0-9-]+", project):
    raise SystemExit("Use a new ariadne-recovery* installation")


def compose(*args):
    return subprocess.check_output(["docker", "compose", "-p", project, *args],
                                   timeout=120, text=True).strip()


def sql(statement):
    return compose("exec", "-T", "db", "psql", "-XAtq", "-v", "ON_ERROR_STOP=1",
                   "-U", "ariadne", "-d", "ariadne", "-c", statement)


def connect():
    return login("admin", os.environ["ARIADNE_ADMIN_PASSWORD"])


def barrier(condition):
    # Stop inside a transaction, before the outcome becomes durable.
    sql(f"""CREATE FUNCTION ariadne.pause_commit() RETURNS trigger LANGUAGE plpgsql AS $$
    BEGIN
      PERFORM pg_sleep(12);
      RAISE EXCEPTION 'synthetic commit interrupted';
    END $$;
    CREATE TRIGGER pause_commit BEFORE UPDATE ON ariadne.imports
    FOR EACH ROW WHEN (NEW.project_key='STD' AND ({condition}))
    EXECUTE FUNCTION ariadne.pause_commit();""")


def interrupt():
    routing.wait_for(lambda: sql("SELECT count(*) FROM pg_stat_activity WHERE datname=current_database() AND wait_event='PgSleep'") == "1", "commit barrier")
    compose("kill", "-s", "SIGKILL", "workspace")
    sql("DROP TRIGGER pause_commit ON ariadne.imports; DROP FUNCTION ariadne.pause_commit();")


def restart():
    compose("up", "-d", "--wait", "--no-build", "--pull", "never", "workspace")
    routing.admin = connect()
    return routing.admin


if compose("port", "workspace", "8787") != "127.0.0.1:" + os.environ["ARIADNE_TEST_PORT"]:
    raise SystemExit("Compose and API ports differ")
admin = routing.admin = connect()
assert admin(sim)["webhook"] and not admin(sim)["issues"]
assert not admin(STD)["trained"] and not admin(STD + "/routing")["global_enabled"]
routing.wait_for(lambda: admin(STD + "/stats")["completed"] == 5, "intake")
# Hold the first prediction before its transaction commits.
barrier("OLD.result IS NULL AND NEW.result IS NOT NULL")
ticket = admin(sim, dict(action="create", summary=routing.SUMMARY, labels=["vpn"]))["key"]
assert re.fullmatch(r"STD-[0-9]+", ticket)
interrupt()
assert sql(f"SELECT attempt FROM ariadne.imports WHERE issue_id='{ticket}' AND result IS NULL AND lease_until IS NOT NULL") == "1"
# Advance only this test lease.
sql(f"UPDATE ariadne.imports SET lease_until=now(),retry_at=NULL WHERE issue_id='{ticket}'")
admin = restart()
item = routing.completed(STD, ticket)
assert item["attempt"] == 2 and item["attempt_log"][0]["reason"] == "lease_expired"
print("Interrupted prediction reclaimed after controlled lease expiry", flush=True)

# A future retry can be reprioritized, but cannot be claimed yet.
queued = admin(sim, dict(action="create", summary=routing.SUMMARY, labels=["vpn"], notify=False))["key"]
assert re.fullmatch(r"STD-[0-9]+", queued)
sql(f"INSERT INTO ariadne.imports(project_key,issue_id,retry_at) VALUES('STD','{queued}',now()+interval '10 minutes')")
path = STD + "/processing/priority"
body = dict(issue=queued, attempt=0, priority_revision=0, priority=2)
admin(path, dict(body, priority=3), 400, "PUT")
admin(path, body, method="PUT")
admin(path, body, 409, "PUT")
row = next(row for row in admin(STD + "/processing")["items"] if row["issue"] == queued)
assert row["priority"] == 2 and row["priority_revision"] == 1 and row["state"] == "retrying"
sql(f"UPDATE ariadne.imports SET retry_at=now() WHERE issue_id='{queued}'")
routing.completed(STD, queued)
print("Priority update, stale write and retry delay OK", flush=True)

# The simulator commits fields and comment while the DB acknowledgement is held.
trained = admin(STD + "/train", dict(revision=admin(STD)["revision"], include_qwen=False))
admin(STD + "/activate", dict(revision=trained["revision"], model="Char TF-IDF"))
admin(STD + "/index", dict(polling=False), method="PUT")
net = {"components": ["net"]}
related = admin(sim, dict(action="create", summary=routing.SUMMARY, labels=["vpn"],
                          outputs=net, resolved=True, notify=False))["key"]
admin(STD + "/schedules/index/run", {})
routing.wait_for(lambda: (admin(STD + "/index")["snapshot"] or {}).get("total") == 17, "index")
routing.save(STD, dict(routing.SEMI, fields=["components"], publish=True))
barrier("OLD.routing_intent IS NOT NULL AND NEW.routing_intent IS NULL")
admin("routing/global", {"enabled": True}, method="PUT")
ticket = admin(sim, dict(action="create", summary=routing.SUMMARY, labels=["vpn"]))["key"]
assert re.fullmatch(r"STD-[0-9]+", ticket)
interrupt()
assert sql(f"SELECT count(*) FROM ariadne.imports WHERE issue_id='{ticket}' AND routing_intent IS NOT NULL") == "1"
admin = restart()
try:
    receipt = routing.applied(STD, ticket, net)
    assert related in receipt["comment"]
    admin(sim, dict(action="replay", key=ticket))
    assert routing.applied(STD, ticket, net) == receipt
    assert sql(f"SELECT count(*) FROM ariadne.events WHERE action='routing.result' AND details->>'issue'='{ticket}'") == "1"
finally:
    admin("routing/global", {"enabled": False}, method="PUT")
print("Post-commit crash reconciled. One receipt, one comment, one audit event.", flush=True)
