# Matter that flows through the sites (2D, squares), at wood's stiffness, by implicit steps.
# The world at rest says where matter is (`solid`), which of it never moves (`still`), and across which faces it
# holds on (`held`): what the engine's sites keep, six bits each.
# A site that holds matter keeps which voxel at rest it is matter of (own), where the matter at its middle came from
# (xi), how it is turned (th), and how it moves (v, om): no more. Its matter is what at rest holds on to `own`, near
# it (`reach`). All else is read from those and the world at rest, each step:
#   how much matter a site has       the share of space that is its matter and nearer it than any other site of that matter;
#   across a face of the lattice     its two sites' matter, where at rest it holds on, is joined by a beam, as much of
#                                    the face as lies in it its section: strained as the two disagree where its middle
#                                    came from; past its strength, the faces at rest it lies across hold no more.
#                                    A voxel at rest never breaks, though several sites have its matter;
#   where matter meets other matter  a corner of one's voxels at rest may not lie in the other's: there the two push
#                                    apart, never pull, and drag as friction can. Either side of a crack is other matter.
# A step is implicit: the speeds at its end are those the beams and contacts, as they would be then, leave balanced.
# Then matter moves, what is joined turned as one, and each site reads what is now at its middle from the sites it
# came from, each as rigid about itself: so what has turned as a whole is carried with no error.
# Not local here: the step is solved over all sites at once (rounds.py: it need not be), and what is joined is carried as one body.
# `python3 scripts/flow/flow.py spin|topple|drop|snap|strike [thick...]` (numpy); all but spin write a picture, PNG.
import numpy as np, math, sys, time, zlib, struct

H, E, RHO, G0, MU, DAMPING, MOST_SPEED = 0.125, 10e9, 600.0, 9.81, 0.6, 0.3, 15.0
TENSION, COMPRESSION, SHEAR = 40e6, 30e6, 6e6     # wood's strengths, as mechanics/ has them
S = 8                                              # samples a side of a site, where shares are measured
NEAR = 2                                           # voxels at rest about a site's own that may be its matter
DT = H / MOST_SPEED
OFFSETS = [(dx, dy) for dx in (-1, 0, 1) for dy in (-1, 0, 1)]


def rot(th, v, back=False):
    c, s = np.cos(th), np.sin(th) * (-1 if back else 1)
    return np.stack([c * v[..., 0] - s * v[..., 1], s * v[..., 0] + c * v[..., 1]], -1)


def nb(a, d):
    """`a` as the site d away has it."""
    return np.roll(a, (-d[0], -d[1]), (0, 1))


class World:
    def __init__(self, shape, boxes, welds=(), gravity=True, strength=1.0):
        """`boxes`: (lo, hi, still): matter at rest, each box holding on within; `welds`: pairs of boxes that hold on to each other."""
        self.shape = W, Hh = shape
        label = -np.ones(shape, int)
        self.still = np.zeros(shape, bool)
        for i, (lo, hi, still) in enumerate(boxes):
            label[lo[0]:hi[0], lo[1]:hi[1]] = i
            self.still[lo[0]:hi[0], lo[1]:hi[1]] = still
        self.solid = label >= 0
        pairs = [i * len(boxes) + j for i, j in list(welds) + [w[::-1] for w in welds]]
        self.held = []                                                               # held[a][r]: across the face between r and r + e_a
        for a in range(2):
            other = np.roll(label, -1, a)
            held = self.solid & (other >= 0) & ((label == other) | np.isin(label * len(boxes) + other, pairs))
            edge = [slice(None)] * 2; edge[a] = slice(-1, None); held[tuple(edge)] = False
            self.held.append(held)
        self.reached()
        self.has = self.solid.copy()
        self.fixed = self.still.copy()
        self.mid = np.stack(np.meshgrid(np.arange(W), np.arange(Hh), indexing="ij"), -1) + 0.5
        self.own = np.floor(self.mid).astype(int)
        self.xi = self.mid.copy()
        self.th = np.zeros(shape)
        self.v = np.zeros(shape + (2,))
        self.om = np.zeros(shape)
        self.gravity, self.strength = gravity, strength
        self.t, self.used, self.touching, self.broke = 0.0, 0.0, 0, 0
        sub = (np.arange(S) + 0.5) / S - 0.5
        self.sub = sub
        self.samples = np.stack(np.meshgrid(sub, sub, indexing="ij"), -1)            # from a site's middle

    # The world at rest.

    def reached(self):
        """reach[r][d]: does r's matter hold on to r + d's directly: by faces held, each a step nearer, within NEAR of r?
        Not round the end of a crack: what lies across one is other matter, though it be one piece."""
        n = 2 * NEAR + 1
        reach = np.zeros(self.shape + (n, n), bool)
        reach[:, :, NEAR, NEAR] = self.solid
        for far in range(1, 2 * NEAR + 1):
            for dx in range(-NEAR, NEAR + 1):
                for dy in range(-NEAR, NEAR + 1):
                    if abs(dx) + abs(dy) != far: continue
                    for a, step in ((0, dx), (1, dy)):
                        if step == 0: continue
                        sign = 1 if step > 0 else -1
                        px, py = (dx - sign, dy) if a == 0 else (dx, dy - sign)
                        at = (px, py) if sign > 0 else (dx, dy)                    # the face is between r + p and r + d
                        reach[:, :, dx + NEAR, dy + NEAR] |= reach[:, :, px + NEAR, py + NEAR] & nb(self.held[a], at)
        self.reach = reach

    def mine(self, own, p, moves=False):
        """Is the matter at rest at p `own`'s: holding on to it, near it? `moves`: and not matter that never moves."""
        q = np.floor(p).astype(int)
        d = q - own
        ok = (np.abs(d[..., 0]) <= NEAR) & (np.abs(d[..., 1]) <= NEAR)
        ok &= (q[..., 0] >= 0) & (q[..., 0] < self.shape[0]) & (q[..., 1] >= 0) & (q[..., 1] < self.shape[1])
        d = np.clip(d + NEAR, 0, 2 * NEAR)
        own = np.broadcast_to(own, q.shape)
        ok &= (own >= 0).all(-1) & (own < self.shape).all(-1)
        own = np.clip(own, 0, np.array(self.shape) - 1)
        ok = ok & self.reach[own[..., 0], own[..., 1], d[..., 0], d[..., 1]]
        if moves:
            ok = ok & ~self.still[np.clip(q[..., 0], 0, self.shape[0] - 1), np.clip(q[..., 1], 0, self.shape[1] - 1)]
        return ok

    def came(self, xi, th, rel):
        """Where the matter `rel` from a site's middle came from, the site's matter rigid about it."""
        return xi + rot(th, rel, back=True)

    def place(self, lo, hi, turn, shift):
        """The box of matter at lo..hi, as generated, is turned about its middle and moved: a site holds it where any of the site is its matter."""
        was = np.zeros(self.shape, bool); was[lo[0]:hi[0], lo[1]:hi[1]] = True
        middle = self.mid[was].mean(0)
        self.has &= ~was
        xi = middle + rot(turn, self.mid - middle - np.array(shift), back=True)
        own = np.clip(np.floor(xi).astype(int), np.array(lo), np.array(hi) - 1)
        fill = self.mine(own[:, :, None, None], xi[:, :, None, None] + rot(turn, self.samples, back=True)).mean((2, 3))
        here = (fill > 0) & ~self.has
        self.has |= here; self.own[here] = own[here]; self.xi[here] = xi[here]; self.th[here] = turn

    # What sites have, read from the field.

    def same(self, d):
        """Is the matter of the site d away this site's: does it hold on to it at rest, and say this site's middle came from where this site says?"""
        p = self.came(nb(self.xi, d), nb(self.th, d), -np.array(d, float))
        return self.has & nb(self.has, d) & (np.abs(p - self.xi).max(-1) < 0.5) & self.mine(self.own, nb(self.own, d) + 0.5)

    def faces(self):
        """The beams: across each face, (s, t, arm from s, arm from t, share of the face, which axis)."""
        out = []
        inside = 1 - 1e-6                                                           # a face may lie between two voxels at rest: asked just inside each site
        for a in range(2):
            e = (1, 0) if a == 0 else (0, 1)
            pts = np.zeros((S, 2)); pts[:, a] = 0.5; pts[:, 1 - a] = self.sub      # from s's middle
            ps = self.came(self.xi[:, :, None], self.th[:, :, None], pts * inside)
            pt = self.came(nb(self.xi, e)[:, :, None], nb(self.th, e)[:, :, None], (pts - np.array(e)) * inside)
            ok = (self.has & nb(self.has, e) & ~(self.fixed & nb(self.fixed, e)))[:, :, None]
            ok = ok & self.mine(self.own[:, :, None], ps) & self.mine(nb(self.own, e)[:, :, None], pt) & (np.abs(ps - pt).max(-1) < 0.5)
            ok = ok & self.mine(np.floor(ps).astype(int), pt) & self.mine(self.own, nb(self.own, e) + 0.5)[:, :, None]   # and the two hold on to each other
            share = ok.mean(-1)
            along = (ok * self.sub).sum(-1) / np.maximum(ok.sum(-1), 1)
            for i, j in zip(*np.nonzero(share > 0)):
                r = np.zeros(2); r[a] = 0.5; r[1 - a] = along[i, j]
                out.append(((i, j), (i + e[0], j + e[1]), r, r - np.array(e), share[i, j], a))
        return out

    def crack(self, s, t, a, rs):
        """The beam between s and t breaks: between the voxels at rest the two are matter of, across the beam, the faces hold no more."""
        own = np.array([self.own[s], self.own[t]])
        if (own[0] == own[1]).all(): return
        way = int(np.argmax(np.abs(rot((self.th[s] + self.th[t]) / 2, np.eye(2)[a], back=True))))   # the axis at rest the beam lies along
        if own[0][way] == own[1][way]: way = 1 - way
        lo, hi = sorted(own[:, way])
        plane = int(np.clip(np.rint(self.came(self.xi[s], self.th[s], rs)[way]), lo + 1, hi))        # the faces between plane - 1 and plane
        for c in range(own[:, 1 - way].min(), own[:, 1 - way].max() + 1):
            r = [0, 0]; r[way] = plane - 1; r[1 - way] = c
            if self.held[way][r[0], r[1]]:
                self.held[way][r[0], r[1]] = False
                self.broke += 1

    def shares(self):
        """How much matter each site has: of each sample about it that is its matter, it has those no nearer site of that matter has."""
        free = self.has & ~self.fixed
        mass = self.fixed.astype(float)
        if not free.any(): return mass
        (i0, j0), (i1, j1) = [np.maximum(np.array(np.nonzero(free)).min(1) - 3, 0), np.minimum(np.array(np.nonzero(free)).max(1) + 4, self.shape)]
        cut = (slice(i0, i1), slice(j0, j1))
        has, xi, th, own = self.has[cut], self.xi[cut], self.th[cut], self.own[cut]
        claims = []
        for k, d in enumerate(OFFSETS):
            rel = self.samples - np.array(d)                                         # from the neighbour's middle
            p = self.came(nb(xi, d)[:, :, None, None], nb(th, d)[:, :, None, None], rel)
            ok = nb(has, d)[:, :, None, None] & self.mine(nb(own, d)[:, :, None, None], p)
            claims.append((p, np.floor(p).astype(int), ok, (rel ** 2).sum(-1) + 1e-9 * k))
        part = np.zeros(has.shape)
        for k, d in enumerate(OFFSETS):
            p, q, mine, far = claims[k]
            if not mine.any(): continue
            mine = mine.copy()
            for k2 in range(len(OFFSETS)):
                if k2 == k: continue
                p2, q2, ok2, far2 = claims[k2]
                # A nearer site's, if it is the same matter: from the same place at rest, and holding on to it.
                nearer = mine & (far2 < far) & ok2 & (np.abs(p2[..., 0] - p[..., 0]) < 0.5) & (np.abs(p2[..., 1] - p[..., 1]) < 0.5)
                if not nearer.any(): continue
                other = nearer & (q != q2).any(-1)
                if other.any(): nearer &= ~other | self.mine(q, p2)
                mine &= ~nearer
            part += np.roll(mine.mean((2, 3)), d, (0, 1))
        mass[cut] = np.where(self.fixed[cut], 1.0, part)
        return mass

    def settle_sites(self):
        """A site whose matter reaches no face it is joined across is no site of its own, if a neighbour has that matter: that one has its share."""
        while True:
            faces = self.faces()
            joined = np.zeros(self.shape, bool)
            for s, t, *_ in faces:
                joined[s] = joined[t] = True
            lone = self.has & ~self.fixed & ~joined
            drop = np.zeros(self.shape, bool)
            # Matter joined across no face at all, a voxel by itself, stays the site's that is fullest of it.
            full = self.fill() + 1e-9 * np.arange(lone.size).reshape(self.shape)
            for d in OFFSETS:
                if d != (0, 0): drop |= lone & self.same(d) & (nb(joined, d) | (nb(full, d) > full))
            if not drop.any():
                return faces
            self.has &= ~drop

    def corners(self):
        """Where matter meets other matter: (s, t, arm from s, arm from t, normal out of t's matter, gap), a corner of s's voxels at rest by a face of t's."""
        out = {}
        foreign = np.zeros(self.shape, bool)
        for d in OFFSETS:
            if d != (0, 0): foreign |= self.has & nb(self.has, d) & ~self.same(d) & ~(self.fixed & nb(self.fixed, d))
        for i, j in zip(*np.nonzero(foreign)):
            xi, th, own = self.xi[i, j], self.th[i, j], self.own[i, j]
            base = np.rint(xi)
            for cx in (-1, 0, 1):
                for cy in (-1, 0, 1):
                    c = base + (cx, cy)
                    about = [c + (a - 0.5, b - 0.5) for a in (0, 1) for b in (0, 1)]
                    its = [bool(self.mine(own, p)) for p in about]
                    if all(its) or not any(its): continue
                    side = min(tuple(np.floor(p).astype(int)) for p, ok in zip(about, its) if ok)
                    key, off = (int(c[0]), int(c[1]), side), np.abs(c - xi).max()
                    if key in out and out[key][0] <= off: continue
                    out[key] = (off, (i, j), self.mid[i, j] + rot(th, c - xi), c, (np.array(side) + 0.5 - c) * 2e-3)
        found = []
        for _, s, p, c, inward in out.values():
            pi, pj = int(math.floor(p[0])), int(math.floor(p[1]))
            best = None
            for d in OFFSETS:
                t = (pi + d[0], pj + d[1])
                if not (0 <= t[0] < self.shape[0] and 0 <= t[1] < self.shape[1]) or not self.has[t] or t == s: continue
                if self.fixed[s] and self.fixed[t]: continue
                # Other matter: it does not hold on to s's at rest, or says s's middle came from elsewhere.
                q = self.came(self.xi[t], self.th[t], self.mid[s] - self.mid[t])
                if np.abs(q - self.xi[s]).max() < 0.5 and self.mine(self.own[s], self.own[t] + 0.5): continue
                far = ((p - self.mid[t]) ** 2).sum()
                if best is None or far < best[0]: best = (far, t)
            if best is None: continue
            t = best[1]
            q = self.came(self.xi[t], self.th[t], p - self.mid[t])
            # A corner may lie on the other's lattice, as either side of a crack does: which voxel it is in is asked just inside its own.
            vox = np.floor(q + rot(self.th[s] - self.th[t], inward)).astype(int)
            # Across a crack the two agree where the corner came from: there t's matter is other matter only where s does not hold on to it.
            agree = np.abs(q - c).max() < 0.5
            solid = lambda w: bool(self.mine(self.own[t], w + 0.5)) and not (agree and bool(self.mine(self.own[s], w + 0.5)))
            ways = [np.array(w) for w in ((1, 0), (-1, 0), (0, 1), (0, -1))]
            meets = []
            if solid(vox):
                deep = []
                for w in ways:
                    k = 1
                    while k <= 2 and solid(vox + k * w): k += 1
                    if k > 2: continue
                    a = 0 if w[0] else 1
                    deep.append(((vox[a] + (k if w[a] > 0 else 1 - k) - q[a]) * w[a], w))
                if deep:
                    depth, w = min(deep, key=lambda x: x[0])
                    meets.append((-depth, w))
            else:
                for w in ways:
                    if solid(vox - w):
                        a = 0 if w[0] else 1
                        meets.append(((q[a] - (vox[a] + (0 if w[a] > 0 else 1))) * w[a], w))
            for gap, w in meets:
                found.append((s, t, p - self.mid[s], p - self.mid[t], rot(self.th[t], w.astype(float)), gap))
        return found

    # A step.

    def step(self):
        faces = self.settle_sites()
        mass = self.shares()
        nodes = self.has & ~self.fixed
        index = -np.ones(self.shape, int); index[nodes] = np.arange(nodes.sum())
        n = int(nodes.sum())
        if n == 0: return
        speed = np.sqrt((self.v[nodes] ** 2).sum(-1)).max()
        slowed = 1 / math.hypot(speed / MOST_SPEED, 1)                               # the most speed: momentum carries matter for less of the step
        m = RHO * H ** 3 * np.maximum(mass[nodes], 1e-6)
        Md = np.zeros(3 * n); Md[0::3] = m; Md[1::3] = m; Md[2::3] = m * H * H / 6
        V0 = np.zeros(3 * n); V0[0::3] = self.v[nodes][:, 0]; V0[1::3] = self.v[nodes][:, 1]; V0[2::3] = self.om[nodes]
        A = np.diag(Md / DT)
        b = Md * V0 / DT
        if self.gravity: b[1::3] -= m * G0
        cross = lambda r: np.array([-r[1], r[0]]) * H

        def rows(s, t, rs, rt, ways):
            """How fast the gap between s's and t's matter where they meet grows along each of `ways`, by their speeds; and their turn."""
            out = np.zeros((len(ways) + 1, 3 * n))
            for site, r, sign in ((s, rs, -1), (t, rt, 1)):
                k = index[site]
                if k < 0: continue
                for w, way in enumerate(ways):
                    out[w, 3 * k:3 * k + 2] = sign * way
                    out[w, 3 * k + 2] = sign * way @ cross(r)
                out[-1, 3 * k + 2] = sign
            return out

        beams = []
        for s, t, rs, rt, share, a in faces:
            mean = (self.th[s] + self.th[t]) / 2
            apart = self.came(self.xi[t], self.th[t], rt) - self.came(self.xi[s], self.th[s], rs)
            gap = -rot(mean, apart) * H
            bend = self.th[t] - self.th[s]
            e = np.eye(2)[a]
            B = rows(s, t, rs, rt, [e, np.array([-e[1], e[0]])])                     # along the beam, and across it
            k = np.array([E * share * H, E * share * H, E * (share * H) ** 3 * H / 12 / H])
            g = np.array([gap @ e, gap @ np.array([-e[1], e[0]]), bend])
            A += (DT + DAMPING) * slowed * (B.T * k) @ B
            b -= B.T @ (k * g)
            beams.append((B, k, g, share, s, t, a, rs))
        meets = []
        for s, t, rs, rt, normal, gap in self.corners():
            B = rows(s, t, rs, rt, [-normal, -np.array([-normal[1], normal[0]])])    # of s's corner out of t's matter, and along it
            meets.append((B[0], B[1], gap * H))
        self.balance = A, b, V0                                                      # what the beams alone leave to balance: rounds.py reads it
        # A contact only pushes, and holds against sliding as far as friction lets it: what each does is found one at a time,
        # the others as they stand, round and round, so at no time does one pull.
        kc, dt = E * H / 2, DT * slowed
        solved = np.linalg.solve(A, np.column_stack([b] + [row for N, T, _ in meets for row in (N, T)]))
        V, does = solved[:, 0], np.zeros(2 * len(meets))
        if meets:
            J = np.array([row for N, T, _ in meets for row in (N, T)])
            moves = solved[:, 1:]                                                     # how each contact's push moves the sites
            W = J @ moves
            near = J @ V                                                              # how fast each closes, and slides
            for _ in range(100):
                most = 0.0
                for c, (N, T, g) in enumerate(meets):
                    k, l = 2 * c, 2 * c + 1
                    push = max(0.0, -kc * (g + dt * (near[k] - W[k, k] * does[k])) / (1 + kc * dt * W[k, k]))
                    near += W[:, k] * (push - does[k])
                    most, does[k] = max(most, abs(push - does[k])), push
                    hold = -kc * dt * (near[l] - W[l, l] * does[l]) / (1 + kc * dt * W[l, l])
                    hold = min(max(hold, -MU * push), MU * push)
                    near += W[:, l] * (hold - does[l])
                    most, does[l] = max(most, abs(hold - does[l])), hold
                if most <= 1e-3 * does.max(): break
            V = V + moves @ does
        active = does[0::2] > 0
        # What each beam bears of its strength, as mechanics/ has it: pulled and bent, pushed and bent, slid. Past it, it breaks.
        # Only a beam across a face at rest: a voxel's own matter, though several sites have it, never breaks.
        used, broken = 0.0, []
        for B, k, g, share, s, t, a, rs in beams:
            if (self.own[s] == self.own[t]).all(): continue
            g1 = g + dt * (B @ V)
            pull, bent, slid = E * g1[0] / H, E * abs(g1[2]) * share / 2, E / 2 * 1.5 * abs(g1[1]) / H
            u = max((pull + bent) / TENSION, (bent - pull) / COMPRESSION, slid / SHEAR) / self.strength
            used = max(used, u)
            if u > 1: broken.append((s, t, a, rs))
        for s, t, a, rs in broken: self.crack(s, t, a, rs)
        if broken: self.reached()
        self.used = used
        self.touching = int(active.sum())
        v = np.zeros(self.shape + (2,)); om = np.zeros(self.shape)
        v[nodes] = np.stack([V[0::3], V[1::3]], -1); om[nodes] = V[2::3]
        at, th = self.mid + v * dt / H, self.th + om * dt
        # What is joined is carried as one body, turned exactly; only what bends it moves along a line.
        group = np.arange(n)
        def top(k):
            while group[k] != k: group[k] = group[group[k]]; k = group[k]
            return k
        for s, t, *_ in faces:
            if index[s] >= 0 and index[t] >= 0: group[top(index[s])] = top(index[t])
        tops = np.array([top(k) for k in range(n)])
        where = np.argwhere(nodes)
        for g in np.unique(tops):
            sel = tops == g
            ij = tuple(where[sel].T)
            mg, x, vg, og = m[sel], self.mid[ij] * H, v[ij], om[ij]
            middle = (mg[:, None] * x).sum(0) / mg.sum()
            r = x - middle
            vm = (mg[:, None] * vg).sum(0) / mg.sum()
            spin = ((mg * (r[:, 0] * vg[:, 1] - r[:, 1] * vg[:, 0])).sum() + (mg * H * H / 6 * og).sum()) / ((mg * (r ** 2).sum(-1)).sum() + (mg * H * H / 6).sum())
            bent = vg - vm - spin * np.stack([-r[:, 1], r[:, 0]], -1)
            turned = rot(spin * dt, r)
            at[ij] = (middle + vm * dt + turned + rot(spin * dt, bent) * dt) / H
            v[ij] = vm + spin * np.stack([-turned[:, 1], turned[:, 0]], -1) + rot(spin * dt, bent)
        self.v, self.om = v, om
        self.flow(mass, at, th)
        self.t += DT

    def flow(self, mass, at, th):
        """Matter has moved, each site's to `at`, turned `th`; each site reads what is at its middle from the sites it came from."""
        moved = self.has & ~self.fixed
        preds = []
        for d in OFFSETS:
            rel = self.mid - nb(at, d)                                               # from the moved sample to this site's middle
            xi = nb(self.xi, d) + rot(nb(th, d), rel, back=True)
            own = nb(self.own, d)
            fill = self.mine(own[:, :, None, None], xi[:, :, None, None] + rot(nb(th, d)[:, :, None, None], self.samples, back=True), moves=True).mean((2, 3))
            fill = np.where(nb(moved, d) & ~self.fixed, fill, 0.0)
            w = nb(mass, d) * (np.clip(1 - np.abs(rel[..., 0]), 0, 1) * np.clip(1 - np.abs(rel[..., 1]), 0, 1) + 1e-9)
            v = nb(self.v, d) + nb(self.om, d)[..., None] * np.stack([-rel[..., 1], rel[..., 0]], -1) * H
            preds.append((fill, w, xi, nb(th, d), v, nb(self.om, d), own))
        # A site holds whichever matter fills most of it; of that matter, each site near says what is at its middle.
        fills = np.stack([p[0] for p in preds]); ws = np.stack([p[1] for p in preds])
        first = np.argmax(fills + 1e-6 * ws / max(ws.max(), 1e-300), 0)
        take = lambda k: np.take_along_axis(np.stack([p[k] for p in preds]), first[(None,) + (...,) + (None,) * (preds[0][k].ndim - 2)], 0)[0]
        # But matter no site near would hold comes first, where the site's own is held by another: so none is left without a site.
        for _ in range(4):
            xi0, th0, own0, has0 = take(2), take(3), take(6), take(0) > 0
            said = [(nb(has0, e), nb(xi0, e) + rot(nb(th0, e), -np.array(e, float), back=True), nb(own0, e)) for e in OFFSETS]
            kept = lambda xi, own, but=None: np.any([h & (np.abs(xi - x).max(-1) < 0.5) & self.mine(own, o + 0.5) for e, (h, x, o) in zip(OFFSETS, said) if e != but], 0)
            orphan = np.stack([(p[0] > 0) & ~kept(p[2], p[6]) for p in preds])
            swap = orphan.any(0) & (~has0 | kept(xi0, own0, but=(0, 0))) & ~self.fixed
            if not swap.any(): break
            first = np.where(swap, np.argmax(np.where(orphan, fills, -1.0), 0), first)
        xi0, own0 = take(2), take(6)
        total = np.zeros(self.shape); xi = np.zeros_like(self.xi); tho = np.zeros(self.shape); vo = np.zeros_like(self.v); omo = np.zeros(self.shape)
        for fill, w, x, t, v, o, own in preds:
            w = np.where((fill > 0) & (np.abs(x - xi0).max(-1) < 0.5) & self.mine(own0, own + 0.5), w, 0.0)
            total += w; xi += w[..., None] * x; tho += w * t; vo += w[..., None] * v; omo += w * o
        new = (fills.max(0) > 0) & (total > 0) & ~self.fixed
        safe = np.maximum(total, 1e-300)
        xi = xi / safe[..., None]
        # The voxel at rest a site is matter of: of its matter, the nearest to where its middle came from.
        best, own = np.full(self.shape, np.inf), self.own.copy()
        for d in OFFSETS:
            c = np.floor(xi).astype(int) + np.array(d)
            far = np.where(self.mine(own0, c + 0.5, moves=True), ((c + 0.5 - xi) ** 2).sum(-1), np.inf)
            own = np.where((far < best)[..., None], c, own); best = np.minimum(best, far)
        new &= np.isfinite(best)
        self.has = self.fixed | new
        self.own = np.where(new[..., None], own, np.where(self.fixed[..., None], self.own, 0))
        self.xi = np.where(new[..., None], xi, np.where(self.fixed[..., None], self.xi, 0.0))
        self.th = np.where(new, tho / safe, 0.0)
        self.v = np.where(new[..., None], vo / safe[..., None], 0.0)
        self.om = np.where(new, omo / safe, 0.0)

    # What is told of it.

    def sums(self):
        mass = self.shares()
        free = self.has & ~self.fixed
        m = RHO * H ** 3 * mass[free]
        x, v, om = self.mid[free] * H, self.v[free], self.om[free]
        spin = (m * (x[:, 0] * v[:, 1] - x[:, 1] * v[:, 0])).sum() + (m * H * H / 6 * om).sum()
        return mass[free].sum(), (m[:, None] * v).sum(0), spin, 0.5 * (m * (v ** 2).sum(-1)).sum() + 0.5 * (m * H * H / 6 * om ** 2).sum()

    def fill(self):
        """How full of its own matter each site is."""
        return np.where(self.has, self.mine(self.own[:, :, None, None], self.came(self.xi[:, :, None, None], self.th[:, :, None, None], self.samples)).mean((2, 3)), 0.0)

    def picture(self):
        """Sites as letters: the fixed #, others by how full of their own matter they are."""
        fill = self.fill()
        rows = []
        for j in range(self.shape[1] - 1, -1, -1):
            rows.append("".join("#" if self.fixed[i, j] else (" " if not self.has[i, j] else ".:-=+*%@@"[int(fill[i, j] * 8)]) for i in range(self.shape[0])))
        return "\n".join(r.rstrip() for r in rows if r.strip())


def png(path, frames, scale=5):
    """Pictures side by side: each a grid of shades, 0 to 1."""
    gap = np.ones((2, frames[0].shape[1]))
    img = np.concatenate([x for f in frames for x in (f, gap)][:-1], 0)
    img = np.kron(np.flipud(img.T), np.ones((scale, scale)))
    raw = b"".join(b"\0" + bytes(row) for row in (255 * (1 - img)).astype(np.uint8))
    chunk = lambda kind, data: struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    open(path, "wb").write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", img.shape[1], img.shape[0], 8, 0, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))


def shade(w):
    return np.where(w.fixed, 0.45, np.where(w.has, 0.55 + 0.45 * w.fill(), 0.0))


def spin(T, turns=2.0, rate=3.0):
    """A beam spinning in the air: does it keep its matter, its spin and its shape?"""
    L = 24
    w = World((48, 48), [((12, 24 - T // 2), (12 + L, 24 - T // 2 + T), False)], gravity=False)
    middle = np.array([12 + L / 2, 24 - T // 2 + T / 2])
    rel = (w.mid - middle) * H
    w.om[w.has] = rate
    w.v[w.has] = rate * np.stack([-rel[..., 1], rel[..., 0]], -1)[w.has]
    m0, _, s0, e0 = w.sums()
    print(f"spin, {T} thick: matter {m0:.1f}, spin {s0:.3f}, energy {e0:.3f}", flush=True)
    steps = int(turns * 2 * math.pi / rate / DT)
    worst = 0.0
    for k in range(steps):
        w.step()
        worst = max(worst, w.used)
        if (k + 1) % (steps // 8) == 0:
            m, p, s, e = w.sums()
            print(f"  turn {(k + 1) / steps * turns:4.2f}: matter {m / m0:6.3f}  spin {s / s0:6.3f}  energy {e / e0:6.3f}  used {worst:8.2e}  sites {int((w.has & ~w.fixed).sum())}", flush=True)
            worst = 0.0
    return w


def topple(T, out=None):
    """A post on a stump, its first column on the stump's last (one and two thick: pushed over): it topples, lands, and is to lie whole."""
    w = World((60, 36), [((0, 0), (60, 2), True), ((10, 2), (14, 6), True), ((13, 6), (13 + T, 30), False)])
    if T <= 2:
        free = w.has & ~w.fixed
        rel = (w.mid - np.array([14.0, 6.0])) * H
        w.om[free] = -0.6
        w.v[free] = -0.6 * np.stack([-rel[..., 1], rel[..., 0]], -1)[free]
    return watch(w, f"topple, {T} thick", out)


def drop(T, out=None):
    """A post let go in the air, turned 30 degrees: it lands on one end, falls over, and is to lie whole."""
    w = World((60, 36), [((0, 0), (60, 2), True), ((18, 12), (42, 12 + T), False)])
    w.place((18, 12), (42, 12 + T), math.radians(-30), (0, -2))
    return watch(w, f"drop, {T} thick", out)


def snap(T, out=None):
    """A beam out of a wall, of matter too weak to bear it: it breaks off at the wall, falls, and is to lie whole, none of it lost."""
    L = 24
    # Bent by its own weight a beam is strained 3 rho g L^2 / thickness at the wall: its matter bears a third of that.
    strength = 3 * RHO * G0 * (L * H) ** 2 / (T * H) / TENSION / 3
    w = World((60, 36), [((0, 0), (60, 2), True), ((10, 2), (14, 24), True), ((14, 16), (14 + L, 16 + T), False)], welds=[(1, 2)], strength=strength)
    return watch(w, f"snap, {T} thick, of matter {strength:.4f} as strong as wood", out)


def strike(T, out=None):
    """A post topples across a second stump's edge, of matter a hundredth as strong as wood: it is to break in two there, none of it lost."""
    w = World((70, 40), [((0, 0), (70, 2), True), ((10, 2), (14, 6), True), ((13, 6), (13 + T, 36), False), ((30, 2), (33, 9), True)], strength=0.01)
    if T <= 2:
        free = w.has & ~w.fixed
        rel = (w.mid - np.array([14.0, 6.0])) * H
        w.om[free] = -0.6
        w.v[free] = -0.6 * np.stack([-rel[..., 1], rel[..., 0]], -1)[free]
    return watch(w, f"strike, {T} thick", out)


def watch(w, name, out, seconds=6.0):
    whole = int((w.solid & ~w.still).sum())
    print(f"{name}: matter {whole}")
    frames, worst, still, clock = [shade(w)], 0.0, 0, time.time()
    for k in range(int(seconds / DT)):
        w.step()
        worst = max(worst, w.used)
        free = w.has & ~w.fixed
        fastest = np.sqrt((w.v[free] ** 2).sum(-1)).max() if free.any() else 0.0
        still = still + 1 if fastest < 0.005 else 0
        if (k + 1) % 30 == 0:
            print(f"  {w.t:5.2f} s: matter {w.sums()[0] / whole:6.3f}  fastest {fastest:6.3f} m/s  used {worst:8.2e}  broke {w.broke:3d}  touching {w.touching:3d}  sites {int(free.sum()):3d}  ({time.time() - clock:.0f} s)", flush=True)
            worst = 0.0
            frames.append(shade(w))
        if still * DT > 0.5:
            print(f"  at rest at {w.t:.2f} s")
            break
    frames.append(shade(w))
    if out: png(out, frames[::2] if len(frames) > 12 else frames)
    # At rest, does it stay as it lies?
    xi, has = w.xi.copy(), w.has.copy()
    for k in range(120): w.step()
    print(f"  a second on: sites changed {int((has != w.has).sum())}, matter moved {np.abs(w.xi - xi)[has & w.has].max() * H * 1000:.4f} mm at most, matter {w.sums()[0] / whole:.3f}")
    return w


if __name__ == "__main__":
    for T in [int(a) for a in sys.argv[2:]] or [1, 2, 4]:
        w = spin(T) if sys.argv[1] == "spin" else {"topple": topple, "drop": drop, "snap": snap, "strike": strike}[sys.argv[1]](T, out=f"{sys.argv[1]}{T}.png")
        print(w.picture(), flush=True)
