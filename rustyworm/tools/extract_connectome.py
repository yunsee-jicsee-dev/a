#!/usr/bin/env python3
"""Extract the C. elegans connectome from GoPiGo's connectome.py into a TSV.

Usage: python3 tools/extract_connectome.py path/to/GoPiGo/connectome.py > data/connectome.tsv

The source is https://github.com/Connectome/GoPiGo (GPL-2.0), written by
Timothy Busbice, Gabriel Garrett and Geoffrey Churchill. There every cell is a
Python function whose body adds a fixed weight to each postsynaptic cell:

    def ADAL():
            postSynaptic['ADAR'][nextState] += 2

and createpostSynaptic() lists every cell. The output keeps both, in source
order: "cell<TAB>NAME" lines first, then "syn<TAB>PRE<TAB>POST<TAB>WEIGHT".
"""
import re
import sys

DEF = re.compile(r"^def ([A-Za-z0-9]+)\(\):")
SYN = re.compile(r"^\s+postSynaptic\['([A-Za-z0-9]+)'\]\[nextState\] \+= (-?\d+)\s*$")
CELL = re.compile(r"^\s+postSynaptic\['([A-Za-z0-9]+)'\] = \[0,0\]\s*$")

NOT_CELLS = {"motorcontrol", "dendriteAccumulate", "fireNeuron", "runconnectome",
             "createpostSynaptic", "main", "keyboard_interrupt_handler"}


def main(path):
    cells, syns, current = [], [], None
    with open(path, encoding="utf-8") as f:
        for line in f:
            m = DEF.match(line)
            if m:
                current = m.group(1)
                continue
            m = SYN.match(line)
            if m and current and current not in NOT_CELLS:
                syns.append((current, m.group(1), int(m.group(2))))
                continue
            m = CELL.match(line)
            if m and current == "createpostSynaptic":
                cells.append(m.group(1))
    known = set(cells)
    missing = sorted({p for s in syns for p in s[:2]} - known)
    if missing:
        sys.exit("cells used but never created: " + " ".join(missing))
    out = sys.stdout
    out.write("# C. elegans connectome, extracted from Connectome/GoPiGo connectome.py (GPL-2.0)\n")
    out.write("# by tools/extract_connectome.py: %d cells, %d synapse entries\n" % (len(cells), len(syns)))
    for c in cells:
        out.write("cell\t%s\n" % c)
    for pre, post, w in syns:
        out.write("syn\t%s\t%s\t%d\n" % (pre, post, w))


if __name__ == "__main__":
    main(sys.argv[1])
