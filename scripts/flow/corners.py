# Step 2: dynamics on the lattice with no contact. Each site keeps where its matter came from (xi) and how it moves (v).
# Between sites, the cube with them at its corners is strained as xi differs across it; that pushes the sites; then xi and v
# are carried along with the flow, by looking back. Nothing knows of turning: a beam set spinning should keep spinning.
import numpy as np, math, sys, itertools, time

def run(D, size, grid, mach, turns, report=4, safety=0.2, nu=0.3, log=print):
    E_, rho = 1.0, 1.0
    lam, mu = E_ * nu / ((1 + nu) * (1 - 2 * nu)), E_ / (2 * (1 + nu))
    c = math.sqrt((lam + 2 * mu) / rho)
    shape = (grid,) * 2 + ((size[2] + 8,) if D == 3 else ())
    G = np.stack(np.meshgrid(*[np.arange(n) for n in shape], indexing="ij"), -1).astype(float)
    mid = np.array([n / 2 - 0.5 for n in shape])
    lo = np.array([shape[d] // 2 - size[d] // 2 for d in range(D)]); hi = lo + np.array(size[:D])
    centre = (lo + hi) / 2
    inside = lambda xi, m=0.0: np.all((xi >= lo - m) & (xi < hi + m), -1)
    # How much of a voxel is the beam's, by where its middle came from: whole half a voxel inside its face, none half a voxel outside.
    share = lambda xi: np.prod(np.clip(0.5 + np.minimum(xi - lo, hi - xi), 0, 1), -1)
    omega = mach * c / (size[0] / 2)
    spin = (lambda r: np.stack([-omega * r[..., 1], omega * r[..., 0]] + ([0 * r[..., 0]] if D == 3 else []), -1))
    O = np.array(list(itertools.product((0, 1), repeat=D)))                       # an element's corners
    S = (O * 2 - 1) / math.sqrt(3)                                                # its Gauss points
    Nf = np.array([[np.prod((1 + (2 * o - 1) * s) / 2) for o in O] for s in S])   # [g, c]
    dN = np.array([[[(2 * o[b] - 1) / 2 * np.prod([(1 + (2 * o[k] - 1) * s[k]) / 2 for k in range(D) if k != b]) for b in range(D)] for o in O] for s in S])  # [g, c, b]
    corner = lambda a, o: a[tuple(slice(o[d], a.shape[d] - 1 + o[d]) for d in range(D))]

    def extend(fields, valid, layers=3):
        for _ in range(layers):
            totals, n = [np.zeros_like(f) for f in fields], np.zeros(valid.shape)
            for a in range(D):
                for d in (1, -1):
                    ok = ~valid & np.roll(valid, d, a) & np.roll(valid, 2 * d, a)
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

    def forces(xi, valid):
        """Each site's mass and the push on it, from the elements about it: only where an element's matter is the beam's."""
        m, f = np.zeros(shape), np.zeros(shape + (D,))
        X = np.stack([corner(xi, o) for o in O], -2)                              # [..., c, D]
        whole = np.all(np.stack([corner(valid, o) for o in O], -1), -1)
        strain = 0.0
        for g in range(len(S)):
            J = np.einsum("...ca,cb->...ab", X, dN[g])                            # d xi / d s
            det = np.linalg.det(np.where(whole[..., None, None], J, np.eye(D)))
            Ji = np.linalg.inv(np.where(whole[..., None, None], J, np.eye(D)))
            here = whole * share(X.mean(-2))
            F = 0.5 * Ji                                                          # d x / d xi: the lattice's cube, a site across
            Eg = 0.5 * (np.einsum("...ki,...kj->...ij", F, F) - np.eye(D))
            Sg = lam * np.trace(Eg, axis1=-2, axis2=-1)[..., None, None] * np.eye(D) + 2 * mu * Eg
            P = F @ Sg
            grad = np.einsum("cb,...ba->...ca", dN[g], Ji)                        # d N / d xi
            fc = -np.einsum("...ia,...ca->...ci", P, grad) * (det * here)[..., None, None]
            if (here > 0.5).any(): strain = max(strain, float(np.abs(Eg[here > 0.5]).max()))
            for k, o in enumerate(O):
                corner(m, o)[...] += rho * Nf[g, k] * det * here
                corner(f, o)[...] += fc[..., k, :]
        return m, f, strain

    xi = G.copy(); valid = inside(xi, 1.5)
    v = spin(G - centre)
    valid = extend([xi, v], valid)
    dt = safety / c
    steps = int(turns * 2 * math.pi / omega / dt); every = max(1, steps // (report * turns))
    first, t0 = None, time.time()
    for step in range(steps + 1):
        m, f, strain = forces(xi, valid)
        has = m > 0
        if step % every == 0 or step == steps:
            x, w = G[has], m[has]
            com = (w[:, None] * x).sum(0) / w.sum(); r = x - com
            vel = v[has]
            L = (w * (r[:, 0] * vel[:, 1] - r[:, 1] * vel[:, 0])).sum()
            ke = 0.5 * (w * (vel ** 2).sum(-1)).sum()
            cov = np.einsum("n,ni,nj->ij", w, r, r) / w.sum()
            val, vec = np.linalg.eigh(cov)
            length = math.sqrt(12 * val[-1])
            angle = math.degrees(math.atan2(vec[1, -1], vec[0, -1])) % 180
            now = dict(mass=w.sum(), L=L, ke=ke, length=length)
            first = first or now
            log(f"  turn {step * dt * omega / (2 * math.pi):5.2f}  axis at {angle:6.1f}° (as given {math.degrees(step * dt * omega) % 180:6.1f}°)  mass {100 * now['mass'] / first['mass']:6.2f}%  "
                f"angular momentum {100 * L / first['L']:6.2f}%  energy of motion {100 * ke / first['ke']:6.2f}%  length {100 * length / first['length']:6.2f}%  "
                f"strain ≤ {strain:.1e}  drift of middle {np.abs(com - centre).max():.2f}")
            sys.stdout.flush()
            if not np.isfinite(ke) or ke > 100 * first["ke"] + 1: log("  unstable"); return
        v = v + dt * np.where(has[..., None], f / np.maximum(m, 1e-300)[..., None], 0.0)
        # Carried: each site takes what was where its matter came from, a step ago (looked back half a step, then a whole).
        (vh,), okh = look([v], valid, G - 0.5 * dt * v)
        vh = np.where(okh[..., None], vh, v)
        (xi2, v2), ok = look([xi, v], valid, G - dt * vh)
        near = ok & valid & inside(xi2, 1.5)
        # Only the beam's own corners keep what they carry: past it, each step, it is as they say (else what no force moves leaks in).
        whole = np.all(np.stack([corner(near, o) for o in O], -1), -1)
        active = whole & (share(np.stack([corner(xi2, o) for o in O], -2).mean(-2)) > 0)
        keep = np.zeros(shape, bool)
        for o in O: corner(keep, o)[...] |= active
        xi, v = np.where(keep[..., None], xi2, 0.0), np.where(keep[..., None], v2, 0.0)
        valid = extend([xi, v], keep)
    log(f"  {steps} steps, {time.time() - t0:.0f} s")

if __name__ == "__main__":
    D = int(sys.argv[1]); mach = float(sys.argv[2]); turns = int(sys.argv[3])
    print(f"{D}D beam 24 by 2{' by 2' if D == 3 else ''}, its end at {mach} of the speed of sound in it")
    thick = int(sys.argv[4]) if len(sys.argv) > 4 else 2
    run(D, (24, thick, thick), 36, mach, turns)
