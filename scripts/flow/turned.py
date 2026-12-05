# A beam out of a wall, turned against the lattice: does matter drawn on the world's sites bend alike however it is turned?
# The matter's place at rest (xi) is a turned map. A site holds matter by the rule `raster`: "middle", all of a site
# where its middle is in the matter, else none; "fill", the share of the site that is, a face holding on across the
# share of it that is. Across each face of the world's lattice its two sites are joined by a beam as mechanics/ has
# it (a cell long, acting half way between them), `shear` times as stiff against sliding as along.
# All is turned alike, gravity too, so the answer should not change with the turn. Statics, small strains: one solve.
# `python3 scripts/flow/turned.py` (numpy).
import numpy as np, math, itertools

H, E, RHO, G0 = 0.125, 10e9, 600.0, 9.81          # a cell, m; wood
WALL, PAD, SUB = 4, 3, 8                          # the wall's depth and reach past the beam, cells; samples a side


def kind(xi, L, T):
    """What the world at rest has at xi: 0 nothing, 1 the beam, 2 the wall."""
    x, y = xi[..., 0], xi[..., 1]
    beam = (x >= 0) & (x < L) & (y >= 0) & (y < T)
    wall = (x >= -WALL) & (x < 0) & (y >= -PAD) & (y < T + PAD)
    return np.where(wall, 2, np.where(beam, 1, 0))


def sag(alpha, offset, L, T, raster, shear):
    c, s = math.cos(alpha), math.sin(alpha)
    R = np.array([[c, -s], [s, c]])
    # Sites: the box about the turned matter.
    corners = np.array([[x, y] for x in (-WALL, L) for y in (-PAD, T + PAD)], float) @ R.T + offset
    lo, hi = np.floor(corners.min(0)).astype(int) - 2, np.ceil(corners.max(0)).astype(int) + 2
    W, Hh = hi - lo
    to_rest = lambda x: (x - offset) @ R          # x = offset + R xi
    ij = np.stack(np.meshgrid(np.arange(W), np.arange(Hh), indexing="ij"), -1) + lo
    mid = ij + 0.5
    sub = (np.arange(SUB) + 0.5) / SUB
    pts = ij[:, :, None, None, :] + np.stack(np.meshgrid(sub, sub, indexing="ij"), -1)
    kinds = kind(to_rest(pts), L, T)
    fill = (kinds > 0).mean((2, 3))
    if raster == "middle":
        node = kind(to_rest(mid), L, T) > 0
        fixed = kind(to_rest(mid), L, T) == 2
        mass = node.astype(float)
    else:
        node = fill > 0
        fixed = (kinds == 2).mean((2, 3)) >= (kinds == 1).mean((2, 3))
        mass = fill
    index = -np.ones((W, Hh), int)
    index[node] = np.arange(node.sum())
    n = int(node.sum())
    K = np.zeros((3 * n, 3 * n))
    F = np.zeros(3 * n)
    down = R @ np.array([0.0, -1.0])
    members = np.zeros(n, int)
    pairs = []
    for a in range(2):
        e = np.eye(2)[a]
        p = np.array([-e[1], e[0]])               # across the beam, in the plane
        for i, j in itertools.product(range(W - (a == 0)), range(Hh - (a == 1))):
            k, l = index[i, j], index[i + (a == 0), j + (a == 1)]
            if k < 0 or l < 0:
                continue
            face = ij[i, j] + e + np.outer(sub, p) if a == 0 else ij[i, j] + e + np.outer(sub, -p)
            if raster == "middle":
                share, at = 1.0, (ij[i, j] + e + 0.5 * np.abs(p))
            else:
                inside = kind(to_rest(face), L, T) > 0
                share = inside.mean()
                if share < 1e-9:
                    continue
                at = face[inside].mean(0)
            members[k] += 1; members[l] += 1
            pairs.append((k, l))
            area, second = share * H * H, H * (share * H) ** 3 / 12
            ka, ks, kb = E * area / H, shear * E * area / H, E * second / H
            # gap = (u_l + phi_l z x r_l) - (u_k + phi_k z x r_k), r the arm from a site's middle to where the beam acts.
            rk, rl = (at - mid[i, j]) * H, (at - mid[i + (a == 0), j + (a == 1)]) * H
            cross = lambda r: np.array([-r[1], r[0]])
            rows = []
            for d, k_ in ((e, ka), (p, ks)):
                row = np.zeros(6)
                row[0:2], row[2] = -d, -d @ cross(rk)
                row[3:5], row[5] = d, d @ cross(rl)
                rows.append((row, k_))
            rows.append((np.array([0, 0, -1.0, 0, 0, 1.0]), kb))
            dof = [3 * k, 3 * k + 1, 3 * k + 2, 3 * l, 3 * l + 1, 3 * l + 2]
            for row, k_ in rows:
                K[np.ix_(dof, dof)] += k_ * np.outer(row, row)
    weight = RHO * G0 * H ** 3
    held = np.zeros(n, bool)
    held[index[node & fixed]] = True
    grew = True
    while grew:
        grew = False
        for k, l in pairs:
            if held[k] != held[l]:
                held[k] = held[l] = grew = True
    free = np.zeros(3 * n, bool)
    lost = 0.0
    for i, j in zip(*np.nonzero(node)):
        k = index[i, j]
        if fixed[i, j]:
            continue
        if not held[k]:
            lost += mass[i, j]
            continue
        free[3 * k:3 * k + 3] = True
        F[3 * k:3 * k + 2] = weight * mass[i, j] * down
    whole = mass[node & ~fixed].sum()
    u = np.zeros(3 * n)
    if not free.any():
        return math.nan, lost, whole
    u[free] = np.linalg.solve(K[np.ix_(free, free)], F[free])
    # The tip: the matter at rest about the middle of the beam's end, as the sites near it have it.
    tip = offset + R @ np.array([L - 0.5, T / 2])
    near = [(np.linalg.norm(mid[i, j] - tip), index[i, j], mid[i, j]) for i, j in zip(*np.nonzero(node)) if free[3 * index[i, j]]]
    near.sort(key=lambda t: t[0])
    moved = []
    for _, k, m in near[:max(1, T)]:
        r = (tip - m) * H
        moved.append(u[3 * k:3 * k + 2] + u[3 * k + 2] * np.array([-r[1], r[0]]))
    if not near or near[0][0] > 2:
        return math.nan, lost, whole
    return float(np.mean(moved, 0) @ down), lost, whole


def theory(L, T, shear):
    """Beam theory's sag at the tip, with shear."""
    q, I, A = RHO * G0 * T * H * H, H * (T * H) ** 3 / 12, T * H * H
    return q * (L * H) ** 4 / (8 * E * I) + q * (L * H) ** 2 / (2 * (5 / 6) * E * shear / 2 * A)


if __name__ == "__main__":
    L = 32
    rng = np.random.default_rng(1)
    offsets = [rng.random(2) for _ in range(6)]
    for raster, shear in (("middle", 1 / 2.6), ("fill", 1 / 2.6), ("middle", 1.0), ("fill", 1.0)):
        print(f"\n{raster}, sliding {shear:.2f} as stiff as along: sag at the tip over beam theory's (least..most over where it lies), mass over its own")
        for T in (1, 2, 4, 8):
            line = f"  {T} thick:"
            for deg in (0, 5, 15, 30, 45):
                got = [sag(math.radians(deg), o, L, T, raster, shear) for o in offsets]
                sags = np.array([x[0] for x in got]) / theory(L, T, shear)
                masses = np.array([x[2] for x in got]) / (L * T)
                falls = sum(x[1] > 0 for x in got)
                ok = sags[~np.isnan(sags)]
                line += f"  {deg:2d}° " + (f"{ok.min():5.2f}..{ok.max():5.2f}" if len(ok) else "    -       ") + f" m{masses.min():.2f}-{masses.max():.2f}" + (f" falls{falls}" if falls else "       ")
            print(line, flush=True)
