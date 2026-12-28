"""Boundary checks run against temporary synthetic files."""
from pathlib import Path
import struct
import tempfile
import unittest
from unittest.mock import patch
import zlib

from check_release import LIST, source_files


def png_chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))


def screenshot(extra=b"", pixels=b"\0\x10\x20\x30"):
    header = struct.pack(">IIBBBBB", 1, 1, 8, 2, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + png_chunk(b"IHDR", header) + extra
            + png_chunk(b"IDAT", zlib.compress(pixels)) + png_chunk(b"IEND", b""))


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        (self.root / "deploy").mkdir()
        (self.root / "docs" / "images").mkdir(parents=True)

    def check(self, files, extra=""):
        for name, data in files.items():
            (self.root / name).write_bytes(data)
        names = sorted([LIST, *files])
        (self.root / LIST).write_text("\n".join(names), encoding="utf-8")
        git = ("\0".join(names) + "\0" + extra).encode()
        with patch("check_release.subprocess.check_output", return_value=git):
            return dict(source_files(self.root))

    def test_exact_set(self):
        self.assertEqual(self.check({"main.rs": b"fn main() {}"})["main.rs"], b"fn main() {}")
        with self.assertRaises(ValueError):
            self.check({}, "extra.txt\0")

    def test_reject_binary_private_and_local(self):
        for name, data in [("archive.zip", b"sample"), ("binary", b"\x00"), (".env", b"test"),
                           ("doc", b"-----BEGIN " + b"PRIVATE KEY-----"),
                           ("path", b"/home" + b"/example/file")]:
            with self.subTest(name=name), self.assertRaises(ValueError):
                self.check({name: data})

    def test_reviewed_screenshots(self):
        for theme in ("light", "dark"):
            name = f"docs/images/duty-{theme}.png"
            with self.subTest(theme=theme):
                self.assertEqual(self.check({name: screenshot()})[name], screenshot())

    def test_reject_unreviewed_images(self):
        name = "docs/images/duty-light.png"
        for path, data in [
            (name, b"not an image"),
            (name, screenshot()[:-1]),
            (name, screenshot() + b"extra"),
            (name, screenshot().replace(b"IDAT", b"iDAT")),
            (name, screenshot(png_chunk(b"tEXt", b"Author\0Example"))),
            (name, screenshot(pixels=b"\0" * 100)),
            (name, screenshot(pixels=b"\5abc")),
            ("docs/images/other.png", screenshot()),
            ("docs/images/duty-light.PNG", screenshot()),
            ("duty-dark.png", screenshot()),
        ]:
            with self.subTest(path=path, size=len(data)), self.assertRaisesRegex(ValueError, "Unreviewed screenshot"):
                self.check({path: data})

    def test_missing_migration(self):
        with self.assertRaisesRegex(ValueError, "Missing embedded SQL"):
            self.check({"main.rs": b'include_str!("missing.sql")'})
