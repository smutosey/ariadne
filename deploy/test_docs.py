"""Regression checks for the offline release documentation gate."""
from pathlib import Path
import tempfile
import unittest

from check_docs import check


class DocsTests(unittest.TestCase):
    def run_check(self, text):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "docs").mkdir()
            files = {
                "README.md": text,
                "docs/Test.md": "# Пример\n# Prêt!\n# Prêt!\n<a id='demo'></a>",
                "docs/logo.svg": "<svg/>",
                "compose.yaml": "ports: !reset []",
            }
            for path, content in files.items():
                (root / path).write_text(content, encoding="utf-8")
            return check(root, list(files))

    def test_links(self):
        counts = self.run_check("""
[Local][1] [Duplicate](docs/Test.md#prêt-1) [Custom](docs/Test.md#demo)
![Logo](docs/logo.svg) [Online](https://example.org)
`[Example](missing)`

[1]: docs/Test.md#пример
""")
        self.assertEqual(counts["local links"], 4)

    def test_broken_targets(self):
        for link in ("[x](../outside)", "[x](docs/test.md)", "[x](docs/Test.md#absent)",
                     "<img src='docs/missing.svg'>", "![x](docs/absent.png)"):
            with self.subTest(link=link), self.assertRaises(ValueError):
                self.run_check(link)

    def test_examples(self):
        counts = self.run_check("```json\n{}\n```\n```yaml\nx: 1\n```")
        self.assertEqual(counts["examples"], 2)
        for kind in ("json", "yaml"):
            with self.subTest(kind=kind), self.assertRaises(ValueError):
                self.run_check(f"```{kind}\n[\n```")
