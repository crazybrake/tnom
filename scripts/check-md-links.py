#!/usr/bin/env python3
"""Check the relative links of each tracked markdown file.

A link to a file must point to a file or a directory that exists. A link
with a fragment (`doc.md#part`) must name a heading of that document, as
GitHub makes the anchor of a heading. External links (`https:`,
`mailto:`) are not checked: their state depends on other sites.

Usage: scripts/check-md-links.py [ROOT]. The exit code is 1 when a link
is broken.
"""

import os
import re
import subprocess
import sys

FENCE = re.compile(r"^(```|~~~).*?^\1", re.M | re.S)
CODE_SPAN = re.compile(r"(`+)(?!`).+?(?<!`)\1(?!`)", re.S)
INLINE_LINK = re.compile(r"\]\(([^)\s]+)(?:\s+\"[^\"]*\")?\)")
REF_LINK = re.compile(r"^\s*\[[^\]]+\]:\s*(\S+)", re.M)
EXTERNAL = re.compile(r"^[a-zA-Z][a-zA-Z0-9+.-]*:")


def strip_code(text):
    """Remove fenced blocks and code spans: their links are examples."""
    return CODE_SPAN.sub("", FENCE.sub("", text))


def slug(heading):
    """The anchor that GitHub gives to a heading."""
    text = heading.strip().lower().replace("`", "")
    text = re.sub(r"[^\w\- ]", "", text)
    return text.replace(" ", "-")


def anchors_of(path, cache):
    if path not in cache:
        with open(path, encoding="utf-8") as file:
            text = FENCE.sub("", file.read())
        seen = {}
        names = set()
        for line in text.splitlines():
            if not re.match(r"^#{1,6} ", line):
                continue
            base = slug(line.lstrip("#"))
            count = seen.get(base, 0)
            seen[base] = count + 1
            names.add(base if count == 0 else f"{base}-{count}")
        cache[path] = names
    return cache[path]


def main():
    root = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else ".")
    listed = subprocess.run(
        ["git", "-C", root, "ls-files", "-z", "*.md"],
        capture_output=True,
        text=True,
        check=True,
    ).stdout
    cache = {}
    broken = 0
    for name in filter(None, listed.split("\0")):
        source = os.path.join(root, name)
        with open(source, encoding="utf-8") as file:
            text = strip_code(file.read())
        targets = INLINE_LINK.findall(text) + REF_LINK.findall(text)
        for target in targets:
            target = target.strip("<>")
            if EXTERNAL.match(target):
                continue
            path, _, fragment = target.partition("#")
            if path:
                full = os.path.normpath(
                    os.path.join(os.path.dirname(source), path)
                )
            else:
                full = source
            if not os.path.exists(full):
                print(f"{name}: no file {target}")
                broken += 1
            elif (
                fragment
                and full.endswith(".md")
                and fragment not in anchors_of(full, cache)
            ):
                print(f"{name}: no heading {target}")
                broken += 1
    if broken:
        print(f"{broken} broken links")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
