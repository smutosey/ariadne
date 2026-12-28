"""Verify release references without pulling images or contacting a cluster."""
import json
import os
from pathlib import Path
import subprocess
import tomllib

import yaml


def check():
    root = Path(__file__).resolve().parents[1]
    version = tomllib.loads((root / "backend/Cargo.toml").read_text())["package"]["version"]
    image = "ghcr.io/smutosey/ariadne"
    expected = {"workspace": f"{image}:{version}", "fixture": f"{image}-jira-fixture:{version}"}
    env = {k: v for k, v in os.environ.items() if not k.startswith(("ARIADNE_", "COMPOSE_"))}
    env.update(ARIADNE_ADMIN_PASSWORD="placeholder-only", ARIADNE_DB_PASSWORD="placeholder-only")

    def run(*args):
        return subprocess.check_output(args, cwd=root, env=env, text=True)

    def verify(actual, wanted):
        if actual != wanted:
            raise SystemExit(f"Unexpected release settings: {actual!r}, expected {wanted!r}")

    workflow = yaml.safe_load((root / ".github/workflows/release.yml").read_text())
    release = workflow["jobs"]["release"]["env"]
    verify((release["IMAGE"], release["VERSION"]), (image, version))
    chart = yaml.safe_load((root / "charts/ariadne/Chart.yaml").read_text())
    verify(chart["appVersion"], version)
    docs = yaml.safe_load_all(run("helm", "template", "pilot", "charts/ariadne"))
    pod = next(d for d in docs if d and d["kind"] == "StatefulSet")["spec"]["template"]["spec"]
    verify({c["name"]: c["image"] for c in pod["containers"]}, expected)

    for overlays in ([], ["registry"], ["e5", "isolated", "registry"]):
        args = ["docker", "compose", "--env-file", "/dev/null", "-f", "compose.yaml"]
        for name in overlays:
            args.extend(["-f", f"deploy/{name}.yaml"])
        services = json.loads(run(*args, "--profile", "demo", "config", "--format", "json"))["services"]
        wanted = dict(expected, lab=expected["workspace"])
        if "e5" in overlays:
            wanted["workspace"] += "-e5"
            for relay in ("entrance", "lab-entrance"):
                wanted[relay] = expected["fixture"]
        verify({name: services[name]["image"] for name in wanted}, wanted)
        if "registry" in overlays and any("build" in s for s in services.values()):
            raise SystemExit("Registry mode must not build local images")
    print(f"Compose, Helm and release workflow agree on Ariadne {version}")


if __name__ == "__main__":
    check()
