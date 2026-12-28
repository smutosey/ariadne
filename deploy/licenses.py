"""Record declared licenses from locked project metadata. Never fetch model weights."""
import argparse
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "docs/dependencies.tsv"


def inventory():
    data = subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version", "1"], cwd=ROOT)
    metadata = json.loads(data)
    for item in metadata["packages"]:
        if item["id"] not in metadata["workspace_members"]:
            yield ("cargo", item["name"], item["version"], item["license"] or "REVIEW")
    for folder in ("frontend", "examples/frontend-study"):
        lock = json.loads((ROOT / folder / "package-lock.json").read_text(encoding="utf-8"))
        for path, item in lock["packages"].items():
            if path:
                yield (folder, path.rsplit("node_modules/", 1)[-1],
                       item["version"], item.get("license") or "REVIEW")
    recorded = {}
    for entry in (ROOT / "ml/package-licenses.tsv").read_text(encoding="utf-8").splitlines():
        name, version, license_name = entry.split("\t")
        recorded[name, version] = license_name
    for req in ("ml/requirements.txt", "ml/lora-requirements.txt"):
        for line in (ROOT / req).read_text(encoding="utf-8").splitlines():
            if line and not line.startswith("#"):
                name, version = line.split("==")
                yield (req, name, version, recorded.get((name, version), "REVIEW"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    rows = sorted(set(inventory()))
    report = "source\tpackage\tversion\tdeclared_license\n"
    report += "".join("\t".join(row) + "\n" for row in rows)
    if args.check:
        if OUT.read_text(encoding="utf-8") != report:
            raise SystemExit("Review dependency changes and regenerate docs/dependencies.tsv")
    else:
        OUT.write_text(report, encoding="utf-8", newline="\n")
    print(f"{len(rows)} package entries, {sum(r[-1] == 'REVIEW' for r in rows)} missing license declarations")
