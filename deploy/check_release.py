"""Verify the reviewed source list and optionally run a disposable CPU installation."""
import argparse
import os
from pathlib import Path
import re
import secrets
import struct
import subprocess
import sys
import tempfile
import zlib

ROOT = Path(__file__).resolve().parents[1]
LIST = "deploy/source-files.txt"
# Accept only 8-bit RGB/RGBA screenshots without text, embedded profiles or trailing data.
SCREENSHOTS = {"docs/images/duty-light.png", "docs/images/duty-dark.png"}
FORBIDDEN = re.compile(
    r"(?i)-----BEGIN (?:\w+ )?PRIVATE KEY-----|gh[pousr]_[a-z0-9]{30,}"
    r"|github_pat_[a-z0-9_]{40,}|[a-z]:[\\/]users[\\/]|/(?:home|Users)/[^/\s]+/")
SQL = re.compile(r'include_str!\("([^"]+\.sql)"\)')


def valid_screenshot(data):
    if not data.startswith(b"\x89PNG\r\n\x1a\n"):
        return False
    offset = 8
    compressed = bytearray()
    while offset + 12 <= len(data):
        size, kind = struct.unpack_from(">I4s", data, offset)
        end = offset + 8 + size
        if end + 4 > len(data) or zlib.crc32(data[offset + 4:end]) != struct.unpack_from(">I", data, end)[0]:
            return False
        chunk = data[offset + 8:end]
        if offset == 8:
            if kind != b"IHDR" or size != 13:
                return False
            width, height, depth, color, compression, filtering, interlace = struct.unpack(">IIBBBBB", chunk)
            # Bound the decoded pixel buffer to 64 MiB plus filter bytes.
            if not (width and height and width * height <= 16_777_216):
                return False
            if depth != 8 or color not in (2, 6) or compression or filtering or interlace:
                return False
            stride = 1 + width * (3 if color == 2 else 4)
        elif kind == b"IDAT":
            compressed.extend(chunk)
        elif kind == b"IEND":
            if size or end + 4 != len(data):
                return False
            decoder = zlib.decompressobj()
            try:
                rows = decoder.decompress(compressed, stride * height + 1)
            except zlib.error:
                return False
            return (decoder.eof and not decoder.unused_data and len(rows) == stride * height
                    and all(f <= 4 for f in rows[::stride]))
        else:  # Screenshots must be exported without ancillary metadata.
            return False
        offset = end + 4
    return False


def source_files(root):
    paths = (root / LIST).read_text(encoding="utf-8").splitlines()
    if paths != sorted(set(paths)) or LIST not in paths:
        raise ValueError("Source list must be sorted, unique and include itself")
    git = subprocess.check_output(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
        cwd=root).decode().split("\0")
    if set(git[:-1]) != set(paths):
        raise ValueError(f"Unreviewed or missing paths: {len(set(git[:-1]) ^ set(paths))}. "
                         "Compare git ls-files -co --exclude-standard with the source list")
    for name in paths:
        if name.lower().endswith((".zip", ".7z", ".tar", ".gz", ".dump", ".pem", ".key",
                                  ".pfx", ".gguf", ".onnx", ".bin", ".safetensors", ".pt")):
            raise ValueError("Forbidden release artifact")
        if not re.fullmatch(r"[\w./-]+", name) or any(
                p in ("", ".", "..", ".git", ".local", "node_modules", "target", "models", "data", "runs", "dist")
                or p.startswith(".env") for p in name.split("/")):
            raise ValueError("Unsafe source path")
        path = root / name
        if not path.is_file() or path.resolve() != path or path.is_symlink():
            raise ValueError(f"Missing file or link: {name}")
        data = path.read_bytes()
        if name.lower().endswith(".png"):
            if name not in SCREENSHOTS or not valid_screenshot(data) or FORBIDDEN.search(data.decode("latin-1")):
                raise ValueError(f"Unreviewed screenshot: {name}")
            yield name, data
            continue
        text = data.decode("utf-8")
        if b"\0" in data or FORBIDDEN.search(text):
            raise ValueError(f"Review sensitive or binary content in {name}")
        if name.endswith(".rs"):
            for migration in SQL.findall(text):
                if path.with_name(migration).relative_to(root).as_posix() not in paths:
                    raise ValueError(f"Missing embedded SQL in {name}")
        yield name, data


def smoke(root, journey=False):
    project = "ariadne-check-" + secrets.token_hex(8)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("COMPOSE_", "ARIADNE_"))}
    for key in ("ADMIN_PASSWORD", "DB_PASSWORD", "WEBHOOK_SECRET"):
        env["ARIADNE_" + key] = secrets.token_hex(24)
    (root / "check.yaml").write_text(f"""services:
  workspace:
    image: {project}-workspace:local
    ports: !override ["127.0.0.1::8787"]
  fixture:
    image: {project}-fixture:local
""", encoding="utf-8")

    def compose(*args, capture=False):
        return subprocess.run(
            ["docker", "compose", "-p", project, "-f", "compose.yaml", "-f", "check.yaml", *args],
            env=env, cwd=root, check=True, text=True, stdout=subprocess.PIPE if capture else None).stdout

    try:
        # The deployment forbids implicit pulls. Bootstrap a fresh test host once.
        subprocess.run(["docker", "compose", "-p", project, "-f", "compose.yaml",
                        "pull", "--policy", "missing", "db"], env=env, cwd=root, check=True)
        compose("up", "--build", "-d", "--wait", "--wait-timeout", "180")
        binding = compose("port", "workspace", "8787", capture=True).strip()
        if not re.fullmatch(r"127\.0\.0\.1:\d+", binding):
            raise ValueError("Expected a loopback port")
        env["ARIADNE_TEST_PORT"] = binding.split(":")[1]
        if journey:
            env["ARIADNE_TEST_PROJECT"] = project
            # Browser dependencies live in the checkout, outside the build context.
            subprocess.run(["node", "frontend/tests/journey.mjs"], cwd=ROOT, env=env, check=True)
        for check in (("review", "analytics") if journey else ("setup", "simulator")):
            subprocess.run([sys.executable, "-B", f"deploy/check_{check}.py"],
                           cwd=root, env=env, check=True)
    finally:
        compose("down", "--volumes", "--remove-orphans")
        subprocess.run(["docker", "image", "rm", project + "-workspace:local",
                        project + "-fixture:local"], env=env, cwd=root, check=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--smoke", action="store_true")
    mode.add_argument("--journey", action="store_true",
                      help="Run the administrator and operator journey in local Chrome on a disposable CPU installation")
    args = parser.parse_args()
    if not __debug__ or os.getenv("PYTHONOPTIMIZE"):
        raise SystemExit("Enable assertions for acceptance checks")
    with tempfile.TemporaryDirectory(prefix="ariadne-check-") as directory:
        root = Path(directory)
        count = 0
        for name, data in source_files(ROOT):
            dest = root / name
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(data)
            count += 1
        print(f"Checked {count} source files", flush=True)
        if args.smoke or args.journey:
            smoke(root, args.journey)


if __name__ == "__main__":
    main()
