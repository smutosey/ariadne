"""Hybrid acceptance test for a disposable LAB simulator with local Qwen."""
import os
import time

from check_setup import login


def main():
    if not __debug__ or int(os.environ.get("ARIADNE_TEST_PORT", "0")) <= 10000:
        raise SystemExit("Use an isolated high port with assertions enabled")
    admin = login("admin", os.environ["ARIADNE_ADMIN_PASSWORD"])
    p = "projects/LAB"
    initial = admin(p)
    assert initial["qwen"] == "ready" and not initial["model"] and not initial["candidate"]
    assert admin(p + "/simulator")["webhook"] and not admin(p + "/routing")["global_enabled"]
    name = initial["hybrid_name"]

    def train(project, threshold, status=200, **extra):
        body = dict(revision=project["revision"], include_qwen=True, hybrid_threshold=threshold)
        return admin(p + "/train", {**body, **extra}, status)

    def verify(project, threshold):
        assert project["candidate"]
        rows = {row["name"]: row for row in project["models"]}
        assert "Word TF-IDF" in rows and "Char TF-IDF" in rows and project["qwen_name"] not in rows
        row = rows[name]
        assert row["hybrid_threshold"] == threshold and row["qwen_neighbors"] == 2
        assert 0 <= row["qwen_calls"] <= row["n"] == rows["Word TF-IDF"]["n"]
        return row["qwen_calls"]

    def activate(project, model):
        return admin(p + "/activate", dict(revision=project["revision"], model=model))

    def predict(issue):
        return admin(p + "/check", {"issue": issue})

    for invalid in [0, -0.01, 1.01]:
        train(initial, invalid, 400)
    train(initial, 0.8, 400, include_qwen=False)
    train(initial, 0.8, 400, include_lora=True)
    assert admin(p)["revision"] == initial["revision"]
    baseline = activate(train(initial, None, include_qwen=False), "Word TF-IDF")
    pending = train(baseline, 1, qwen_neighbors=2)
    assert pending["model"] == "Word TF-IDF" and verify(pending, 1) > 0
    active = activate(pending, name)
    assert active["model"] == name
    assert predict("LAB-101")["reason"] == "rule_match"
    conflict = predict("LAB-103")
    assert conflict["decision"] == "review" and "classifier_stage" not in conflict
    decision = predict("LAB-102")
    assert decision["classifier_stage"] == "qwen" and decision["confidence"] is None
    assert decision["model"] == name and decision["artifact"]
    admin(p + "/schedules/train/run", {})
    for _ in range(240):
        runs = admin(p + "/schedules/train")["runs"]
        if runs and runs[0]["status"] == "succeeded":
            break
        time.sleep(0.25)
    else:
        raise AssertionError("Scheduled hybrid run did not succeed")
    scheduled = admin(p)
    assert verify(scheduled, 1) == verify(pending, 1)
    assert scheduled["model"] == name and scheduled["revision"] == active["revision"] + 1
    assert predict("LAB-102")["artifact"] == decision["artifact"]
    next_run = train(scheduled, 0.2, qwen_neighbors=2)
    assert verify(next_run, 0.2) <= verify(scheduled, 1)
    changed = activate(next_run, name)
    assert predict("LAB-102")["artifact"] != decision["artifact"]
    restored = admin(p + "/rollback", {"revision": changed["revision"]})
    assert restored["model"] == name and predict("LAB-102")["artifact"] == decision["artifact"]
    print("Hybrid validation, rules, schedule, threshold change and rollback OK")


if __name__ == "__main__":
    main()
