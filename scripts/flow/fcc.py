# The post's raster as it turns, on the cubic lattice and on FCC (voxels of the same volume): how many sites it takes,
# where the matter of sites side by side came from, and how rough its skin is.
import numpy as np, math, itertools
from rasters import rot

BOX = np.array([4.0, 40.0, 4.0])                      # the post, in voxels of volume 1
rng = np.random.default_rng(1)

def lattice(kind):
    n = 40
    g = np.stack(np.meshgrid(*[np.arange(-n, n + 1)] * 3, indexing="ij"), -1).reshape(-1, 3)
    if kind == "cubic":
        nb = [d for d in itertools.product((-1, 0, 1), repeat=3) if sum(map(abs, d)) == 1]
        return g.astype(float), 1.0, np.array(nb), 1.0
    g = g[g.sum(1) % 2 == 0]
    s = 0.5 ** (1 / 3)                                # a rhombic dodecahedron of volume 1
    nb = [d for d in itertools.product((-1, 0, 1), repeat=3) if sum(map(abs, d)) == 2]
    return g * s, s, np.array(nb), (0.5 / math.sqrt(0.5)) * s * s

def nearest(kind, p, s):
    q = p / s; r = np.rint(q)
    if kind == "fcc":
        odd = r.sum(1) % 2 != 0; e = q - r; k = np.abs(e).argmax(1)
        step = np.where(e[np.arange(len(e)), k] >= 0, 1.0, -1.0)
        r[np.arange(len(r))[odd], k[odd]] += step[odd]
    return r.astype(int)

def measure(kind, axis, samples=60):
    g, s, nb, face = lattice(kind)
    counts, rough, prov = [], [], {}
    for t in np.linspace(0, math.pi / 2, samples):
        R = rot(axis, t); off = rng.uniform(-0.5, 0.5, 3)
        xi = (g - off) @ R                             # where each site's matter came from: R^T (x - off)
        full = np.all(np.abs(xi) < BOX / 2, -1)
        counts.append(full.sum())
        key = {tuple(k): i for i, k in enumerate(np.rint(g[full] / s).astype(int))}
        rest = nearest(kind, xi[full], s); ids = np.rint(g[full] / s).astype(int)
        open_faces = 0
        for d in nb:
            for i, k in enumerate(map(tuple, ids + d)):
                j = key.get(k)
                if j is None: open_faces += 1; continue
                if j < i: continue
                a = np.abs(rest[i] - rest[j]); kind_of = int((a * a).sum())
                prov[kind_of] = prov.get(kind_of, 0) + 1
        true = 2 * (BOX[0] * BOX[1] + BOX[1] * BOX[2] + BOX[0] * BOX[2])
        rough.append(open_faces * face / true)
    c = np.array(counts); total = sum(prov.values())
    names = {"cubic": {0: "same", 1: "face", 2: "edge", 3: "corner"}, "fcc": {0: "same", 2: "face", 4: "corner"}}[kind]
    p = ", ".join(f"{names.get(k, 'farther')} {100 * v / total:.0f}%" for k, v in sorted(prov.items()))
    return f"sites {c.mean():.0f} ({100 * c.min() / 640 - 100:+.1f}% .. {100 * c.max() / 640 - 100:+.1f}%, sd {100 * c.std() / 640:.1f}%)  skin {min(rough):.2f}..{max(rough):.2f} of true  neighbours' matter was: {p}"

for axis in [(0, 0, 1), (1, 1, 0), (1, 2, 3)]:
    for kind in ("cubic", "fcc"):
        print(f"axis {axis} {kind:5}", measure(kind, axis), flush=True)
