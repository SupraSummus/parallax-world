# The same turns, sites assigned three ways, each step from the last:
#  hop:     local/'s rule (one axis at a time, off by more than 0.6, the site free);
#  round:   each cell to its nearest site, sharing allowed (no one-a-site): the ideal, for comparison;
#  nearest: one a site, nearest first: every cell bids for the sites about it, nearest bids win (a greedy matching).
import math, itertools
from collections import Counter
from rasters import rot

def assign_hop(x, site, at, rest, hop=0.6):
    hopped = True
    while hopped:
        hopped = False
        for p in rest:
            for a in range(3):
                s = site[p]; off = x[p][a] - s[a]
                if abs(off) <= hop: continue
                t = list(s); t[a] += 1 if off > 0 else -1; t = tuple(t)
                if t in at: continue
                del at[s]; at[t] = p; site[p] = t; hopped = True

def assign_round(x, site, at, rest):
    for p in rest: site[p] = tuple(round(v) for v in x[p])

def assign_nearest(x, site, at, rest):
    bids = []
    for p in rest:
        r = [round(v) for v in x[p]]
        for d in itertools.product((-1, 0, 1), repeat=3):
            t = tuple(r[i] + d[i] for i in range(3))
            bids.append((sum((x[p][i] - t[i]) ** 2 for i in range(3)), p, t))
    bids.sort()
    at.clear(); done = set()
    for _, p, t in bids:
        if p in done or t in at: continue
        at[t] = p; site[p] = t; done.add(p)
    for p in rest:
        if p in done: continue
        r = [round(v) for v in x[p]]
        free = min((sum((x[p][i] - r[i] - d[i]) ** 2 for i in range(3)), tuple(r[i] + d[i] for i in range(3)))
                   for d in itertools.product(range(-3, 4), repeat=3) if tuple(r[i] + d[i] for i in range(3)) not in at)
        at[free[1]] = p; site[p] = free[1]

def run(size, axis, turn, assign, steps_per_rad=400):
    rest = list(itertools.product(*[range(n) for n in size]))
    centre = [(n - 1) / 2 for n in size]
    site = {p: p for p in rest}; at = {p: p for p in rest}
    pairs = [(p, q) for p in rest for a in range(3) for q in [tuple(p[i] + (i == a) for i in range(3))] if q in site]
    hist, worst = Counter(), 0.0
    steps = int(turn * steps_per_rad)
    for k in range(1, steps + 1):
        R = rot(axis, turn * k / steps)
        x = {p: [centre[i] + sum(R[i][j] * (p[j] - centre[j]) for j in range(3)) for i in range(3)] for p in rest}
        assign(x, site, at, rest)
        for p, q in pairs: hist[max(abs(site[p][i] - site[q][i]) for i in range(3))] += 1
        worst = max(worst, max(abs(x[p][i] - site[p][i]) for p in rest for i in range(3)))
    total = sum(hist.values())
    return " ".join(f"{d}:{100*c/total:.2f}%" for d, c in sorted(hist.items())), f"off≤{worst:.2f}"

for size, axis in [((8, 8, 8), (0, 0, 1)), ((8, 8, 8), (1, 1, 1)), ((8, 8, 8), (1, 2, 3)), ((4, 40, 4), (1, 0, 1))]:
    for name, f in [("hop", assign_hop), ("round", assign_round), ("nearest", assign_nearest)]:
        print(size, axis, name, *run(size, axis, math.pi / 2, f), flush=True)
