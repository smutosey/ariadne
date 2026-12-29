"""Semantic catalog acceptance check. Use a fresh LAB simulator and local Qwen."""
import os

from check_setup import login


def main():
    if not __debug__ or int(os.environ.get("ARIADNE_TEST_PORT", "0")) <= 10000:
        raise SystemExit("Require a disposable high-port deployment with assertions enabled")
    api = login("admin", os.environ["ARIADNE_ADMIN_PASSWORD"])
    p = "projects/LAB"
    initial = api(p)
    assert initial["simulator"] and initial["qwen"] == "ready"
    assert not initial["trained"] and not initial["profile"].get("connection")
    assert not initial["profile"].get("route_metadata") and not api(p + "/routing")["global_enabled"]

    def train(current):
        state = api(p + "/train", dict(revision=current["revision"], include_qwen=True,
                                       hybrid_threshold=1))
        row = next(m for m in state["models"] if m["name"] == state["hybrid_name"])
        assert row["qwen_calls"] > 0 and state["candidate"]
        return state, row

    original = initial["profile"]
    info = {
        "remote": dict(name="Remote access", description="Staff VPN tunnel failures.",
                       keywords=["VPN", "туннель"], exclude=["Lost second factor"]),
        "invoice": dict(name="Billing", description="Questions about an invoice or its address."),
        "signin": dict(description="Employee login and second factor issues.")
    }
    profile = dict(original, route_metadata=info)
    for bad in [{"missing": info["remote"]}, {"remote": {"name": " "}},
                {"invoice": {"keywords": ["оплата"], "exclude": [" Оплата "]}}]:
        api(p, dict(revision=initial["revision"], profile=dict(original, route_metadata=bad)), 400, "PUT")
    base, before = train(initial)
    converted = api("setup/yaml", {"profile": profile})
    assert converted["profile"] == profile
    saved = api(p, dict(revision=base["revision"], yaml=converted["yaml"]), 200, "PUT")
    assert saved["profile"] == profile and not saved["candidate"]
    api(p, dict(revision=base["revision"], profile=original), 409, "PUT")
    audit = api(p + "/audit?category=settings")
    entry = next(r for r in audit["entries"] if r["action"] == "save")
    assert entry["details"]["changed_sections"] == ["route_metadata"]
    assert info["remote"]["description"] not in str(audit)
    candidate, after = train(saved)
    assert before["dataset_id"] == after["dataset_id"]
    assert before["prompt_sha256"] != after["prompt_sha256"]
    active = api(p + "/activate", dict(revision=candidate["revision"], model=candidate["hybrid_name"]))
    assert active["model"] == candidate["hybrid_name"]
    rule = api(p + "/check", {"issue": "LAB-101"})
    assert rule["reason"] == "rule_match" and rule["outputs"] == original["routes"]["remote"]
    assert api(p + "/check", {"issue": "LAB-103"})["decision"] == "review"
    prediction = api(p + "/check", {"issue": "LAB-102"})
    assert prediction["classifier_stage"] == "qwen"
    assert prediction["route"] in original["routes"] or prediction["decision"] == "review"
    if prediction["route"]:
        assert prediction["outputs"] == original["routes"][prediction["route"]]
    cleared = api(p, dict(revision=active["revision"], profile=original), 200, "PUT")
    assert cleared["profile"] == original and not cleared["trained"]
    print("Route catalog round trip, audit, revision, Qwen prompt, hybrid and rule checks passed")


if __name__ == "__main__":
    main()
