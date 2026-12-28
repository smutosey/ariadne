"""Compare a disposable check_recovery.py source with a fresh restored target."""
import os
from check_setup import login

port = os.environ["ARIADNE_TEST_PORT"]
source = login("admin", os.environ["ARIADNE_ADMIN_PASSWORD"])
os.environ["ARIADNE_TEST_PORT"] = os.environ["ARIADNE_RESTORE_PORT"]
assert port != os.environ["ARIADNE_TEST_PORT"]
target = login("admin", os.environ["ARIADNE_ADMIN_PASSWORD"])
for project in ("STD", "LAB"):
    path = "projects/" + project
    a, b = source(path), target(path)
    for field in ("revision", "profile", "model", "models", "candidate", "previous"):
        assert a[field] == b[field], field
    for part in ("/stats", "/processing", "/feedback", "/feedback/policy"):
        assert source(path + part) == target(path + part), part
    assert source(path + "/simulator")["issues"] == target(path + "/simulator")["issues"]
    assert source(path + "/index")["snapshot"] == target(path + "/index")["snapshot"]
    assert not target(path + "/index")["polling"]
    settings = target(path + "/routing")
    assert not settings["global_enabled"] and not settings["policy"]["enabled"]
    assert any(e["action"] == "backup.restored" for e in target(path + "/audit")["entries"])
    if project == "STD":
        assert a["model"] == "Char TF-IDF"
        check = {"issue": "STD-101"}
        assert source(path + "/check", check) == target(path + "/check", check)
        assert any(row["automation"] and row["automation"]["commented"]
                   for row in target(path + "/simulator")["issues"])
    print(project, b["revision"], b["model"], target(path + "/stats")["completed"], "records verified")
