#!/usr/bin/env python3
"""What stands where in the frames of each protocol, for the names of the fields on Waveform, Bits and Edit, and for the page
Protocols. Taken from the data of KAT's website, which finds the places by comparing the frames of its recording library
(docs/data/frames.json) and has some by hand (docs/data/frames_hand.json).

    python3 scripts/frames.py /path/to/KAT

writes crates/kat-gui/assets/frames.json: for each protocol the bits of its data word, a note, and its fields, each with what
it is (serial, button, counter, check, code, fixed), its name, its lowest bit and how many it has. Bit 0 is the word's last."""

import json
import re
import sys
from pathlib import Path

NAMES = {"serial": "Remote", "button": "Button", "counter": "Counter"}


def plain(text):
    """Without the marks of Markdown."""
    return re.sub(r"\[([^]]*)\]\([^)]*\)", r"\1", text).replace("`", "")


def main():
    data = Path(sys.argv[1]) / "docs" / "data"
    found = json.loads((data / "frames.json").read_text())["protocols"]
    hand = json.loads((data / "frames_hand.json").read_text())["protocols"]
    out = {}
    for name in sorted(set(found) | set(hand)):
        fields = []
        if name in hand:
            for f in hand[name]["fields"]:
                if f["word"] == "data":
                    title = "Remote" if f["name"] in ("Serial", "ID") else f["name"]
                    fields.append({"kind": f["kind"], "name": title, "offset": f["offset"], "width": f["width"], "note": plain(f.get("note", ""))})
        else:
            long = min(found[name]["bits"], 64)
            for kind, f in found[name]["fields"].items():
                if f["word"] == "data" and f["offset"] < long:
                    # (Zeros in front of a number can be found where the word has ended.)
                    width = min(f["width"], long - f["offset"])
                    fields.append({"kind": kind, "name": NAMES[kind], "offset": f["offset"], "width": width, "reversed": f["how"] == "reversed"})
        if fields:
            fields.sort(key=lambda f: -f["offset"])
            # (A word that is filled up from the left is longer than its frame: Mazda V2.)
            bits = max([min(found[name]["bits"], 64) if name in found else 64] + [f["offset"] + f["width"] for f in fields])
            entry = {"bits": bits, "fields": [{k: v for k, v in f.items() if v} | {"offset": f["offset"]} for f in fields]}
            out[name] = entry | ({"note": plain(hand[name]["note"])} if hand.get(name, {}).get("note") else {})
    target = Path(__file__).parent.parent / "crates" / "kat-gui" / "assets" / "frames.json"
    target.write_text("{\n" + ",\n".join(f"{json.dumps(k, ensure_ascii=False)}: {json.dumps(v, ensure_ascii=False)}" for k, v in out.items()) + "\n}\n")
    print(f"{len(out)} protocols, {sum(len(v['fields']) for v in out.values())} fields, {target.stat().st_size} bytes")


main()
