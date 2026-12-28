"""Capture one running Compose project to a new private directory."""
from datetime import datetime, timezone
import json

from backup_tools import check_models, container, docker, hashes, launch, remote_dump


def backup(project, directory):
    """Stop writers temporarily and capture a logical database and local artifacts."""
    db, fixture, workspace = (container(project, name) for name in ("db", "fixture", "workspace"))
    directory.mkdir(mode=0o700, parents=True)
    for folder in ("models", "simulator"):
        (directory / folder).mkdir()
    stopped = []
    try:
        for service in (workspace, fixture):
            docker("stop", "--time", "30", service)
            stopped.append(service)
        with remote_dump(db) as remote:
            docker("exec", "-u", "postgres", db, "pg_dump", "-Fc", "-U", "ariadne", "-f", remote, "ariadne")
            docker("exec", "-u", "postgres", db, "pg_restore", "--list", remote)
            docker("cp", f"{db}:{remote}", directory / "db.dump")
        docker("cp", f"{workspace}:/app/models/.", directory / "models")
        docker("cp", f"{fixture}:/state/.", directory / "simulator")
        check_models(db, directory)
    finally:
        failed = False
        for service in reversed(stopped):
            try:
                docker("start", service)
            except (OSError, RuntimeError):
                failed = True
        if failed:
            raise RuntimeError("Could not restart all source containers. Check the source deployment.")
    manifest = dict(format=1, project=project, created=datetime.now(timezone.utc).isoformat(),
                    files=hashes(directory))
    pending = directory / ".manifest.tmp"
    pending.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    pending.rename(directory / "manifest.json")
    print("Backup complete. Source containers restarted. Verify health before use.")


if __name__ == "__main__":
    launch(backup)
