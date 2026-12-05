#!/usr/bin/env python3
"""Second, independent implementation of the GoPiGo connectome algorithm,
written straight from the original's runconnectome()/fireNeuron()/
motorcontrol(), with Python dicts like the original. It reads only
data/connectome.tsv.

Usage: python3 tools/reference_check.py [ticks] > ref.txt
       rustyworm --brain-trace TICKS > rust.txt; diff ref.txt rust.txt

Stimulus pattern (same as --brain-trace): nose touch on ticks 3 and 4 of
every 7, food otherwise. Output lines: "tick left right fired".
"""
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ticks = int(sys.argv[1]) if len(sys.argv) > 1 else 200

cells, syn = [], {}
with open(os.path.join(HERE, "..", "data", "connectome.tsv")) as f:
    for line in f:
        if line.startswith("#"):
            continue
        p = line.rstrip("\n").split("\t")
        if p[0] == "cell":
            cells.append(p[1])
            syn.setdefault(p[1], [])
        else:
            syn[p[1]].append((p[2], int(p[3])))

postSynaptic = {c: [0, 0] for c in cells}
thisState, nextState = 0, 1
threshold = 30
muscles = ["MVU", "MVL", "MDL", "MVR", "MDR"]
mLeft = ["MDL%02d" % k for k in range(7, 24)] + ["MVL%02d" % k for k in range(7, 24)]
mRight = ["MDR%02d" % k for k in range(7, 24)] + ["MVR%02d" % k for k in range(7, 24)]
muscleList = mLeft + mRight


def dendriteAccumulate(n):
    for post, w in syn[n]:
        postSynaptic[post][nextState] += w


def fireNeuron(n):
    if n != "MVULVA":
        dendriteAccumulate(n)
        postSynaptic[n][nextState] = 0


def motorcontrol():
    left = right = 0
    for m in muscleList:
        if m in mLeft:
            left += postSynaptic[m][nextState]
            postSynaptic[m][nextState] = 0
        elif m in mRight:
            right += postSynaptic[m][nextState]
            postSynaptic[m][nextState] = 0
    return left, right


def runconnectome():
    global thisState, nextState
    fired = 0
    for ps in postSynaptic:
        if ps[:3] not in muscles and abs(postSynaptic[ps][thisState]) > threshold:
            fireNeuron(ps)
            fired += 1
    lr = motorcontrol()
    for ps in postSynaptic:
        postSynaptic[ps][thisState] = postSynaptic[ps][nextState]
    thisState, nextState = nextState, thisState
    return lr, fired


NOSE = ["FLPR", "FLPL", "ASHL", "ASHR", "IL1VL", "IL1VR", "OLQDL", "OLQDR", "OLQVR", "OLQVL"]
FOOD = ["ADFL", "ADFR", "ASGR", "ASGL", "ASIL", "ASIR", "ASJR", "ASJL"]
for t in range(ticks):
    for n in (NOSE if t % 7 in (3, 4) else FOOD):
        dendriteAccumulate(n)
    (l, r), fired = runconnectome()
    print(t, l, r, fired)
