"""Restore a trusted format-1 backup into an unused Compose project."""
import json
import os
from pathlib import Path
import tarfile
import tempfile

from backup_tools import check_models, container, docker, hashes, launch, regular, remote_dump

ROOT = Path(__file__).resolve().parents[1]
# Invalidate queued write permissions before the first workspace process starts.
RESET = """
BEGIN;
UPDATE ariadne.routing_global SET enabled=false, epoch=epoch+1;
UPDATE ariadne.routing_settings SET policy=jsonb_set(policy,'{enabled}','false'), revision=revision+1
 WHERE policy->>'enabled'='true';
UPDATE ariadne.schedules SET due_at=NULL, revision=revision+1 WHERE due_at IS NOT NULL;
UPDATE ariadne.schedule_runs SET status='failed',lease_until=NULL WHERE status IN ('queued','running');
INSERT INTO ariadne.search_settings(project_key,polling,edited_by)
 SELECT project_key,false,'restore' FROM ariadne.projects
 ON CONFLICT(project_key) DO UPDATE SET polling=false,edited_by='restore';
DO $$ BEGIN
 IF EXISTS (SELECT FROM information_schema.columns WHERE table_schema='ariadne'
    AND table_name='search_settings' AND column_name='mode') THEN
    UPDATE ariadne.search_settings SET mode='training';
 END IF;
END $$;
UPDATE ariadne.api_tokens SET expires_at=now() WHERE expires_at>now();
INSERT INTO ariadne.events(project_key,category,action,actor,details)
 SELECT project_key,'settings','backup.restored','restore','{}' FROM ariadne.projects;
COMMIT;
"""


def verify(project, directory):
    if directory.is_symlink() or {p.name for p in directory.iterdir()} != {
            "manifest.json", "models", "simulator", "db.dump"}:
        raise RuntimeError("Unexpected backup layout.")
    path = directory / "manifest.json"
    regular(path)
    manifest = json.loads(path.read_bytes())
    if (not isinstance(manifest, dict) or manifest.get("format") != 1
            or not manifest.get("project") or manifest["project"] == project):
        raise RuntimeError("Expected a supported backup and a different project.")
    if hashes(directory) != manifest.get("files"):
        raise RuntimeError("Backup file set or checksum mismatch.")


def restore(project, directory, port):
    """Restore a trusted backup to a fresh local CPU installation."""
    verify(project, directory)
    if not os.getenv("ARIADNE_DB_PASSWORD") or len(os.getenv("ARIADNE_ADMIN_PASSWORD", "")) < 16:
        raise RuntimeError("Set the restore database and admin credentials through the environment.")
    label = f"label=com.docker.compose.project={project}"
    if (docker("ps", "-aq", "--filter", label) or docker("volume", "ls", "-q", "--filter", label)
            or docker("network", "ls", "-q", "--filter", label)):
        raise RuntimeError("Restore target already exists. Choose a fresh Compose project.")
    if {project + "_" + v for v in ("postgres", "models", "simulator")}.intersection(docker("volume", "ls", "-q")):
        raise RuntimeError("Target volume already exists.")
    os.environ["ARIADNE_RESTORE_PORT"] = str(port)
    # Offline restores default to the CPU images prepared in BACKUP.md.
    os.environ.setdefault("ARIADNE_WORKSPACE_IMAGE", "ariadne:local")
    os.environ.setdefault("ARIADNE_FIXTURE_IMAGE", "ariadne-jira-fixture:local")
    compose = ("compose", "-p", project, "-f", ROOT / "compose.yaml", "-f", ROOT / "deploy/restore.yaml")
    up = (*compose, "up", "-d", "--wait", "--no-build", "--pull", "never")
    docker(*up, "db")
    db = container(project, "db")
    with remote_dump(db) as remote:
        docker("cp", directory / "db.dump", f"{db}:{remote}")
        docker("exec", db, "pg_restore", "--single-transaction", "--exit-on-error",
               "-U", "ariadne", "-d", "ariadne", remote)
    check_models(db, directory)
    docker("exec", db, "psql", "-X", "-v", "ON_ERROR_STOP=1", "-U", "ariadne", "-d", "ariadne", "-c", RESET)
    # Stream only validated files. The container user cannot read a private host bind mount.
    for service, folder, dest in (("workspace", "models", "/app/models"), ("fixture", "simulator", "/state")):
        with tempfile.TemporaryFile() as stream:
            with tarfile.open(fileobj=stream, mode="w") as archive:
                for item in (directory / folder).iterdir():
                    archive.add(item, arcname=item.name, recursive=False)
            stream.seek(0)
            docker(*compose, "run", "--rm", "-T", "--no-deps", "--entrypoint", "tar", service,
                   "--no-same-owner", "-C", dest, "-xf", "-", stream=stream)
    docker(*up, "db", "fixture", "workspace")
    print(f"Restored at http://127.0.0.1:{port}/workspace with routing writes disabled.")


if __name__ == "__main__":
    launch(restore, restore=True)
