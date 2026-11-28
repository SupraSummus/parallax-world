# Step 4: bodies meeting, on the lattice (2D). Each body keeps, at the corners of voxels, where its matter came from (xi)
# and how it moves (v); a voxel at its edge is its in part (share). One rule where bodies meet, the ground a body like
# any other that does not move: a voxel is not filled more than once. Where two bodies' shares of a voxel come to more
# than one, its corners are held from closing, pushed apart, and dragged as friction can, each body by the other's mass.
import numpy as np, math, sys, itertools, time

D = 2
O = np.array(list(itertools.product((0, 1), repeat=D)))
S = (O * 2 - 1) / math.sqrt(3)
NF = np.array([[np.prod((1 + (2 * o - 1) * s) / 2) for o in O] for s in S])
DN = np.array([[[(2 * o[b] - 1) / 2 * np.prod([(1 + (2 * o[k] - 1) * s[k]) / 2 for k in range(D) if k != b]) for b in range(D)] for o in O] for s in S])
GRAVITY, SOUND, MU, NU, RHO, VISCOUS = 9.81 / 0.125, 1600.0, 0.6, 0.3, 1.0, 0.05
LAM = RHO * SOUND ** 2 * NU / (1 - NU); MUE = RHO * SOUND ** 2 * (1 - 2 * NU) / (2 * (1 - NU)); ETA = VISCOUS * RHO * SOUND

class Body:
    def __init__(self, name, lo, hi, turned=0.0, v0=(0.0, 0.0), fixed=False):
        self.name, self.lo, self.hi, self.turned, self.v0, self.fixed = name, np.array(lo, float), np.array(hi, float), turned, v0, fixed

def run(name, shape, bodies, seconds, report=0.1, log=print):
    G = np.stack(np.meshgrid(*[np.arange(n) for n in shape], indexing="ij"), -1).astype(float)
    corner = lambda a, o: a[tuple(slice(o[d], a.shape[d] - 1 + o[d]) for d in range(D))]
    stack = lambda a: np.stack([corner(a, o) for o in O], -2 if a.ndim > D else -1)

    def spread(of_voxels, how=np.maximum):
        """At each corner, the most (or the sum) of what its voxels have."""
        out = np.zeros(shape)
        for o in O: corner(out, o)[...] = how(corner(out, o), of_voxels)
        return out

    def extend(fields, valid, layers=3):
        for _ in range(layers):
            totals, n = [np.zeros_like(f) for f in fields], np.zeros(valid.shape)
            for a in range(D):
                for d in (1, -1):
                    ok = ~valid & np.roll(valid, d, a) & np.roll(valid, 2 * d, a)
                    edge = [slice(None)] * D; edge[a] = slice(0, 2) if d > 0 else slice(-2, None)
                    ok[tuple(edge)] = False                               # not from past the lattice's end, round to its other
                    for t, f in zip(totals, fields): t[ok] += (2 * np.roll(f, d, a) - np.roll(f, 2 * d, a))[ok]
                    n += ok
            new = n > 0
            for t, f in zip(totals, fields): f[new] = t[new] / n[new][:, None]
            valid = valid | new
        return valid

    def look(fields, valid, p):
        i = np.floor(p).astype(int)
        i = np.stack([np.clip(i[..., d], 0, shape[d] - 2) for d in range(D)], -1); f = p - i
        out, ok = [np.zeros_like(x) for x in fields], np.ones(valid.shape, bool)
        for o in O:
            w = np.prod(np.where(o, f, 1 - f), -1); idx = tuple((i + o)[..., d] for d in range(D))
            for t, x in zip(out, fields): t += w[..., None] * x[idx]
            ok &= valid[idx] | (w < 1e-12)
        return out, ok

    for b in bodies:
        b.share = lambda xi, b=b: np.prod(np.clip(0.5 + np.minimum(xi - b.lo, b.hi - xi), 0, 1), -1)
        def own(xi, near, b=b):
            some = np.all(stack(near), -1) & (b.share(stack(xi).mean(-2)) > 0)
            return spread(some, np.logical_or).astype(bool)
        b.own = own
        centre = (b.lo + b.hi) / 2; c, s = math.cos(b.turned), math.sin(b.turned)
        b.xi = centre + (G - centre) @ np.array([[c, -s], [s, c]])
        b.v = np.zeros(shape + (D,)) + np.array(b.v0)
        b.valid = own(b.xi, np.ones(shape, bool))
        b.xi, b.v = np.where(b.valid[..., None], b.xi, 0.0), np.where(b.valid[..., None], b.v, 0.0)
        b.valid = extend([b.xi, b.v], b.valid)
        b.m0 = None

    def forces(b):
        m, f = np.zeros(shape), np.zeros(shape + (D,))
        X, V = stack(b.xi), stack(b.v)
        whole = np.all(stack(b.valid), -1)
        part = whole * b.share(X.mean(-2))
        strain = 0.0
        for g in range(len(S)):
            J = np.where(whole[..., None, None], np.einsum("...ca,cb->...ab", X, DN[g]), np.eye(D))
            det, Ji = np.linalg.det(J), np.linalg.inv(J)
            F = 0.5 * Ji
            E = 0.5 * (np.einsum("...ki,...kj->...ij", F, F) - np.eye(D))
            P = F @ (LAM * np.trace(E, axis1=-2, axis2=-1)[..., None, None] * np.eye(D) + 2 * MUE * E)
            fc = -np.einsum("...ia,...ca->...ci", P, np.einsum("cb,...ba->...ca", DN[g], Ji)) * (det * part)[..., None, None]
            gv = np.einsum("...ci,cb->...ib", V, 2 * DN[g])
            fc -= ETA * np.einsum("...ib,cb->...ci", gv + np.swapaxes(gv, -1, -2), 2 * DN[g]) * (part / len(S))[..., None, None]
            if (part > 0.5).any(): strain = max(strain, float(np.abs(E[part > 0.5]).max()))
            for k, o in enumerate(O):
                corner(m, o)[...] += RHO * NF[g, k] * det * part
                corner(f, o)[...] += fc[..., k, :]
        b.m, b.f, b.strain, b.part = m, f, strain, part

    def meet(a, b, dt):
        """A voxel is not filled more than once: where `a` and `b` would, they are kept apart, each as the other's mass says."""
        over = np.clip(a.part + b.part - 1, 0, None)
        if not over.any(): return 0.0
        deep = spread(over)
        both = (a.m > 0) & (b.m > 0) & (deep > 0)
        # Which way they part: across their shares of the voxels about the corner, from b into a.
        d = a.part - b.part
        n = np.zeros(shape + (D,)); count = np.zeros(shape)
        for o in O:
            corner(n, o)[...] += d[..., None] * (1 - 2 * o)                # the voxel lies at (1/2 - o) from this corner... its share pulls the normal toward it
            corner(count, o)[...] += 1
        length = np.linalg.norm(n, axis=-1); both &= length > 1e-9
        n = n / np.maximum(length, 1e-9)[..., None]
        ma = np.where(a.fixed, 1e30, a.m); mb = np.where(b.fixed, 1e30, b.m)
        wa, wb = mb / (ma + mb + 1e-300), ma / (ma + mb + 1e-300)          # how much of a change in their closing each takes
        rel = a.v - b.v
        closing = -(rel * n).sum(-1)
        w = np.clip(deep / 0.1, 0, 1)
        push = np.where(both, np.clip(closing + np.minimum(20.0 * deep, 8.0), 0, None) * w, 0.0)
        slide = rel + closing[..., None] * n
        speed = np.linalg.norm(slide, axis=-1)
        drag = np.where(both, np.minimum(speed, MU * push), 0.0)[..., None] * slide / np.maximum(speed, 1e-12)[..., None]
        change = push[..., None] * n - drag
        if not a.fixed: a.v += wa[..., None] * change
        if not b.fixed: b.v -= wb[..., None] * change
        return float(over.max())

    dt = 0.2 / SOUND
    steps = int(seconds / dt); every = int(report / dt)
    t0, worst = time.time(), 0.0
    for b in bodies: forces(b)
    for step in range(steps + 1):
        for b in bodies:
            if not b.fixed: forces(b)
        if step % every == 0 or step == steps:
            line = f"  t {step * dt:4.2f}"
            for b in bodies:
                if b.fixed: continue
                has = b.m > 0; x, w, vel = G[has], b.m[has], b.v[has]
                com = (w[:, None] * x).sum(0) / w.sum(); r = x - com
                val, vec = np.linalg.eigh(np.einsum("n,ni,nj->ij", w, r, r) / w.sum())
                b.m0 = b.m0 or w.sum()
                line += (f"  | {b.name}: at ({com[0]:6.2f}, {com[1]:6.2f}) axis {math.degrees(math.atan2(vec[1, -1], vec[0, -1])) % 180:6.1f}° mass {100 * w.sum() / b.m0:6.2f}% "
                         f"speed {math.sqrt((w * (vel ** 2).sum(-1)).sum() / w.sum()):6.3f} strain {b.strain:.0e}")
            total = sum(b.part for b in bodies)
            log(line + f"  | fullest voxel {total.max():.2f}, overfull by {np.clip(total - 1, 0, None).sum():.2f} in all")
            sys.stdout.flush()
            if any(not np.isfinite(b.strain) or b.strain > 1 for b in bodies): log("  unstable"); break
        for b in bodies:
            if b.fixed: continue
            acc = np.where((b.m > 0)[..., None], b.f / np.maximum(b.m, 1e-300)[..., None], 0.0)
            acc[..., 1] -= GRAVITY
            b.v = b.v + dt * acc
        for i, a in enumerate(bodies):
            for b in bodies[i + 1:]:
                if not (a.fixed and b.fixed): worst = max(worst, meet(a, b, dt))
        for b in bodies:
            if b.fixed: continue
            (vh,), okh = look([b.v], b.valid, G - 0.5 * dt * b.v)
            vh = np.where(okh[..., None], vh, b.v)
            (xi2, v2), ok = look([b.xi, b.v], b.valid, G - dt * vh)
            keep = b.own(xi2, ok & b.valid)
            b.xi, b.v = np.where(keep[..., None], xi2, 0.0), np.where(keep[..., None], v2, 0.0)
            b.valid = extend([b.xi, b.v], keep)
    log(f"  {name}: {step} steps, {time.time() - t0:.0f} s; a voxel overfull by at most {worst:.2f}")
    marks = "=ABCDEFG"
    def mark(x, y):
        best = max(range(len(bodies)), key=lambda k: bodies[k].part[x, y])
        return "." if bodies[best].part[x, y] <= 0.5 else ("=" if bodies[best].fixed else marks[best])
    log("\n".join("".join(mark(x, y) for x in range(shape[0] - 1)) for y in range(shape[1] - 2, 1, -1)))

if __name__ == "__main__":
    ground = lambda w: Body("ground", (-10, -10), (w + 10, 4), fixed=True)
    cases = {
        # as before, the ground and the stump now bodies: the post on a stump under the left half of its foot
        "stump": lambda: run("stump", (64, 36), [ground(64), Body("stump", (10, 4), (12, 5), fixed=True), Body("post", (10, 5), (14, 29))], 4.0),
        # a block lying on a block lying on the ground: nothing should move
        "stack": lambda: run("stack", (30, 20), [ground(30), Body("lower", (9, 4), (21, 8)), Body("upper", (11, 8), (19, 12))], 1.5),
        # a log lying on the ground; a post dropped upright onto its right end, half of its foot past the end
        "onto": lambda: run("onto", (64, 36), [ground(64), Body("log", (14, 4), (30, 8)), Body("post", (28, 10), (32, 30))], 4.0),
        # a block thrown sideways at a block standing on the ground: 2 m/s
        "hit": lambda: run("hit", (56, 20), [ground(56), Body("still", (26, 4), (34, 12)), Body("thrown", (10, 4), (18, 12), v0=(16.0, 0.0))], 2.0),
    }
    cases[sys.argv[1]]()
