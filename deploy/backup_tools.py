"""Shared guards for local Compose backups."""
import argparse
from contextlib import contextmanager
import hashlib
import os
from pathlib import Path
import re
import secrets
import subprocess


def launch(action, restore=False):
    parser = argparse.ArgumentParser(description=action.__doc__)
    parser.add_argument("--project", required=True)
    parser.add_argument("--directory", type=Path, required=True)
    if restore:
        parser.add_argument("--port", type=int, required=True)
    args = parser.parse_args()
    if not re.fullmatch("[a-z0-9][a-z0-9_-]*", args.project):
        parser.error("Use a lowercase Compose project name.")
    if restore and not 1024 <= args.port <= 65535:
        parser.error("Choose a port between 1024 and 65535.")
    os.umask(0o077)
    args.directory = args.directory.absolute()
    try:
        action(**vars(args))
    except RuntimeError as error:
        raise SystemExit(str(error)) from None
    except (OSError, ValueError):
        raise SystemExit("Check Docker, file permissions and backup layout.") from None


def docker(*args, stream=None):
    # Keep PostgreSQL output and command arguments out of diagnostics.
    result = subprocess.run(["docker", *args], stdin=stream or subprocess.DEVNULL,
                            stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    if result.returncode:
        raise RuntimeError(f"Docker operation failed ({args[0]}, exit {result.returncode}).")
    return result.stdout.decode().splitlines()


def container(project, service):
    ids = docker("ps", "-q", "--filter", f"label=com.docker.compose.project={project}",
                 "--filter", f"label=com.docker.compose.service={service}")
    if len(ids) != 1:
        raise RuntimeError(f"Expected exactly one running {service} container.")
    return ids[0]


@contextmanager
def remote_dump(db):
    name = "/tmp/ariadne-" + secrets.token_hex(16) + ".dump"
    try:
        yield name
    finally:
        docker("exec", db, "rm", "-f", "--", name)


def regular(path):
    if path.is_symlink() or not path.is_file() or path.stat().st_nlink != 1:
        raise RuntimeError("Expected a regular backup file.")


def hashes(root):
    files = [root / "db.dump"]
    for folder, pattern in (("models", r"[a-f0-9]{64}\.json"), ("simulator", r"fixture\.json")):
        path = root / folder
        if path.is_symlink() or not path.is_dir():
            raise RuntimeError("Unexpected backup layout.")
        for item in sorted(path.iterdir()):
            if not re.fullmatch(pattern, item.name):
                raise RuntimeError("Unexpected backup filename.")
            files.append(item)
    result = {}
    for item in files:
        regular(item)
        with item.open("rb") as stream:
            result[item.relative_to(root).as_posix()] = hashlib.file_digest(stream, "sha256").hexdigest().upper()
    return result


def check_models(db, root):
    query = "SELECT DISTINCT unnest(ARRAY[artifact,candidate,previous]) FROM ariadne.projects"
    for model in docker("exec", db, "psql", "-XAt", "-U", "ariadne", "-d", "ariadne", "-c", query):
        if model and (not re.fullmatch("[a-f0-9]{64}", model) or not (root / "models" / (model + ".json")).is_file()):
            raise RuntimeError("Model files do not cover all database references.")
