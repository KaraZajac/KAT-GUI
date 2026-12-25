#!/usr/bin/env python3
"""KAT's pages on its protocols, to be read in the program (Protocols, "In full"). Taken from the pages of KAT's website.

    python3 scripts/pages.py /path/to/KAT

writes crates/kat-gui/assets/pages.json.gz: the Markdown of every page a protocol has (docs/data/protocols.json says which), and of
the general pages those lead to, by the name of its file."""

import gzip
import json
import re
import sys
from pathlib import Path

# Pages that explain things. The others that a protocol's page leads to are opened on the website.
GENERAL = ["glossary", "recording", "analyze", "compare", "timing_analysis", "transmit", "keeloq", "add_manually", "unidentified_captures"]


def main():
    docs = Path(sys.argv[1]) / "docs"
    protocols = json.loads((docs / "data" / "protocols.json").read_text())["protocols"]
    names = sorted({p["page"] for p in protocols if p.get("page")} | set(GENERAL))
    # Without what only the website's builder reads.
    pages = {n: re.sub(r"\A---\n.*?\n---\n+", "", (docs / f"{n}.md").read_text(), flags=re.S) for n in names if (docs / f"{n}.md").exists()}
    target = Path(__file__).parent.parent / "crates" / "kat-gui" / "assets" / "pages.json.gz"
    # (No time in it: the same pages make the same file.)
    target.write_bytes(gzip.compress(json.dumps(pages, ensure_ascii=False).encode(), 9, mtime=0))
    print(f"{len(pages)} pages, {sum(map(len, pages.values())) // 1024} KB, packed {target.stat().st_size // 1024} KB")


main()
