"""Check local Markdown links and parse examples from the release inventory offline."""
from collections import Counter
from html.parser import HTMLParser
import json
from pathlib import Path
import posixpath
import re
from urllib.parse import unquote, urlsplit

from markdown_it import MarkdownIt
import yaml

ROOT = Path(__file__).resolve().parents[1]
MD = MarkdownIt().enable("table")


def parse_data(kind, content):
    if kind == "json":
        json.loads(content)
    elif kind in ("yaml", "yml"):
        # Compose overrides use custom tags. Parse the nodes without constructing objects.
        list(yaml.compose_all(content, Loader=yaml.SafeLoader))
    else:
        return False
    return True


class Document(HTMLParser):
    def __init__(self, content):
        super().__init__()
        self.anchors = set()
        self.links = []
        self.examples = 0
        heading = False
        for token in MD.parse(content):
            if token.type == "heading_open":
                heading = True
            elif token.type == "heading_close":
                heading = False
            elif token.type == "html_block":
                self.feed(token.content)
            elif token.type == "fence":
                language = token.info.strip().partition(" ")[0].lower()
                self.examples += parse_data(language, token.content)
            elif token.type == "inline":
                title = ""
                for child in token.children:
                    if child.type in ("text", "code_inline"):
                        title += child.content
                    elif child.type == "html_inline":
                        self.feed(child.content)
                    elif child.type == "link_open":
                        self.links.append(child.attrGet("href"))
                    elif child.type == "image":
                        self.links.append(child.attrGet("src"))
                if heading:
                    slug = re.sub(r"[^\w -]", "", title.lower()).replace(" ", "-")
                    unique = slug
                    i = 0
                    while unique in self.anchors:
                        i += 1
                        unique = f"{slug}-{i}"
                    self.anchors.add(unique)
        self.close()

    def handle_starttag(self, tag, attrs):
        for name, value in attrs:
            if value and name in ("href", "src"):
                self.links.append(value)
            if value and (name == "id" or (name == "name" and tag == "a")):
                self.anchors.add(value)


def check(root, paths):
    counts = Counter()
    documents = {}
    targets = set(paths)
    for path in paths:
        targets.update(p.as_posix() for p in Path(path).parents)
        kind = Path(path).suffix[1:].lower()
        if kind not in ("md", "json", "yaml", "yml"):
            continue
        content = (root / path).read_text(encoding="utf-8")
        try:
            if kind == "md":
                documents[path] = Document(content)
                counts["examples"] += documents[path].examples
            else:
                parse_data(kind, content)
        except (ValueError, yaml.YAMLError) as exc:
            raise ValueError(f"{path}: invalid data ({type(exc).__name__})") from None
        counts[kind] += 1
    for path, document in documents.items():
        for link in document.links:
            url = urlsplit(link)
            if url.scheme or url.netloc:
                continue
            part = unquote(url.path)
            if part.startswith("/"):
                raise ValueError(f"{path}: use a relative link for {part}")
            target = posixpath.normpath(posixpath.join(posixpath.dirname(path), part)) if part else path
            anchor = unquote(url.fragment)
            if target not in targets:
                raise ValueError(f"{path}: missing release path {target}")
            if anchor and target in documents and anchor not in documents[target].anchors:
                raise ValueError(f"{path}: missing heading {target}#{anchor}")
            counts["local links"] += 1
    return counts


if __name__ == "__main__":
    files = (ROOT / "deploy/source-files.txt").read_text(encoding="utf-8").splitlines()
    print("Checked", dict(check(ROOT, files)))
