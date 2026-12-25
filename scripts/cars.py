#!/usr/bin/env python3
"""What the keys of cars send on, for the page Cars. Taken from the data of KAT's website: the approvals of the FCC with the cars
each key is listed for (docs/data/fcc.json), KAT's recordings (captures.json), its decoders (protocols.json) and the makes that
belong together (taxonomy.json).

    python3 scripts/cars.py /path/to/KAT

writes crates/kat-gui/assets/cars.json: `keys`, each with its FCC ID, its frequencies (Hz), how it is keyed, whether KAT reads it
and with which decoders, its years and its cars; `elsewhere`, for each make the frequencies outside North America; and `groups`, the makes
that have the same remotes, as decoders and catalogues write them."""

import json
import re
import sys
from collections import Counter, defaultdict
from pathlib import Path

# What the filings round.
ROUND = {433.0: 433.92, 434.0: 433.92, 433.9: 433.92, 433.89: 433.92}
READS = {"read": "yes", "likely": "likely"}
# The parts catalogues' slips: what is no model, and how the others are written. (Lower case; with the make where it matters.)
NO_MODEL = {"series", "4dr", "car", "4-door", "2dr", "hatchback", "regular", "xl8", "convertible", "jr", "hyn14r", "slot", "st", "electric", "rf",
            "cobra", "hyundai xl", "acura civic", "dodge promaster", "dodge promaster city", "jeep durango"}
WRITTEN = {"bolt": "Bolt", "trax": "Trax", "edge": "Edge", "flex": "Flex", "fit": "Fit", "niro": "Niro", "rio": "Rio", "soul": "Soul",
           "forte5": "Forte5", "4runner": "4Runner", "runner": "4Runner", "landcruiser": "Land Cruiser", "bz4x": "bZ4X", "sorrento": "Sorento",
           "nx200t": "NX200t", "nx300-nx300h": "NX300h", "nx300h": "NX300h", "rx450h": "RX450h", "rx450hl": "RX450hL", "rcf": "RC F", "cx3": "CX-3",
           "cx5": "CX-5", "mx 5": "MX-5 Miata", "miata": "MX-5 Miata", "mx-5": "MX-5 Miata", "lacrosse": "LaCrosse", "im": "iM", "promaster": "ProMaster",
           "promaster city": "ProMaster City", "spider": "124 Spider", "mach-e": "Mustang Mach-E", "cross": "Eclipse Cross", "gmc xl": "Yukon XL"}
# A decoder's make, as the catalogues write it.
MAKES = {"VW": "Volkswagen", "Mercedes": "Mercedes-Benz", "Citroën": "Citroen"}


def frequencies(text):
    out = []
    for f in re.findall(r"\d+(?:\.\d+)?", text):
        hz = round(ROUND.get(float(f), float(f)) * 1e6)
        if hz not in out:
            out.append(hz)
    return out


def keying(signal):
    fm, am = "FSK" in signal, re.search(r"ASK|OOK|on-off", signal) is not None
    return "" if fm == am else "FM" if fm else "AM"


def main():
    data = Path(sys.argv[1]) / "docs" / "data"
    read = lambda name: json.loads((data / f"{name}.json").read_text())
    fcc, tax = read("fcc"), read("taxonomy")
    families = {f["key"]: f for f in fcc["families"]}
    keys, makes = [], set()
    for k in fcc["ids"]:
        years = [int(y) for y in re.findall(r"\d{4}", k["years"])]
        cars = defaultdict(list)
        for name in filter(None, (m.strip() for m in k["models"].split(","))):
            make = next((m for m in sorted(k["makes"], key=len, reverse=True) if name.startswith(m + " ")), None)
            if make:
                model = name[len(make) + 1:]
                low, whole = model.lower(), name.lower()
                cars[make] += [] if low in NO_MODEL or whole in NO_MODEL else [WRITTEN.get(whole) or WRITTEN.get(low) or model]
        if not (cars and years and k["frequency"]):
            continue
        makes |= set(cars)
        reads = READS.get(k["status"], "no")
        entry = {"id": k["id"], "hz": frequencies(k["frequency"]), "keying": keying(families.get(k.get("family"), {}).get("signal", "")), "reads": reads,
                 "protocols": k["protocols"] if reads != "no" else [], "from": min(years), "to": max(years), "cars": {m: sorted(set(c)) for m, c in sorted(cars.items())}}
        keys.append(entry)
    # Outside North America: what the recordings of a group of makes, and its decoders, are on.
    elsewhere, groups = {}, []
    heard = defaultdict(Counter)
    for c in read("captures")["captures"]:
        heard[c["folder"]][c.get("frequency") or 0] += 1
    for g in tax["groups"]:
        of = {MAKES.get(m, m) for m in g["catalogue"]}
        if not of:
            continue
        groups.append(sorted(of | set(g["tokens"])))
        count = Counter()
        for folder in g["folders"]:
            for hz, n in heard[folder].items():
                count[868_350_000 if 868e6 <= hz < 870e6 else 434_420_000 if 434.3e6 <= hz < 434.6e6 else 0] += n
        decoders = {f for p in read("protocols")["protocols"] for f in p["frequencies"] or [] if set(re.split(r"\s*/\s*", p["make"])) & set(g["tokens"])}
        out = [433_920_000]
        # (A few of another car on 434.25 do not make a make.)
        if count[434_420_000] >= 10:
            out.append(434_420_000)
        if count[868_350_000] or 868_350_000 in decoders:
            out.append(868_350_000)
        for make in of:
            elsewhere[make] = out
    keys.sort(key=lambda k: (k["from"], k["to"], k["id"]))
    target = Path(__file__).parent.parent / "crates" / "kat-gui" / "assets" / "cars.json"
    line = lambda v: json.dumps(v, ensure_ascii=False)
    others = {m: elsewhere.get(m, [433_920_000]) for m in sorted(makes | set(elsewhere))}
    target.write_text('{"keys": [\n' + ",\n".join(map(line, keys)) + '\n],\n"elsewhere": {\n' + ",\n".join(f"{line(m)}: {line(f)}" for m, f in others.items()) + '\n},\n"groups": [\n' + ",\n".join(map(line, groups)) + "\n]}\n")
    models = {(m, c) for k in keys for m, all in k["cars"].items() for c in all}
    print(f"{len(keys)} keys, {len(others)} makes, {len(models)} models, {target.stat().st_size} bytes")


main()
