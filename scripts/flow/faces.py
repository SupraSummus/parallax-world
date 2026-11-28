# One field, rules across faces, no bodies, and matter that breaks (2D, squares).
# The world at rest says where matter is, which of it never moves, and across which faces it holds on (`held`).
# A voxel holds matter of one place at rest or none: where it came from (xi), how it moves (v); `own` is the voxel
# at rest nearest xi that it is matter of. Across each face, by its two voxels alone:
#   matter that holds on at rest (the same voxel, or across faces held)  ->  strained as their xi differ; past its
#                                                                            strength, the face at rest holds no more;
#   other matter                                                          ->  they may not overlap, and drag as friction can;
#   one empty                                                             ->  nothing.
# Then each voxel's matter flows, and a voxel holds whichever matter fills most of it.
# Matter too small to be solid is loose: where at rest it holds on to nothing along some axis, it cannot tell how it
# is turned, so it keeps no xi: it is fill and momentum only, flowing across faces into what room there is, its mass
# kept. It falls, lies on what is under it, and runs off an edge it lies at; what it is stopped by takes its push.
import numpy as np, math, sys, time

GRAVITY, SOUND, MU, NU, RHO, VISCOUS = 9.81 / 0.125, 1600.0, 0.6, 0.3, 1.0, 0.05
LEAST = 0.02
LAM = RHO * SOUND ** 2 * NU / (1 - NU); MUE = RHO * SOUND ** 2 * (1 - 2 * NU) / (2 * (1 - NU)); ETA = VISCOUS * RHO * SOUND
YOUNG = MUE * (3 * LAM + 2 * MUE) / (LAM + MUE)
I2 = np.eye(2)

def run(name, shape, boxes, seconds, welds=(), strength=None, gravity=True, report=0.1, log=print, picture=True):
    """`boxes`: (name, lo, hi, turned, velocity or spin, fixed); `welds`: pairs of boxes holding on to each other; `strength`: (pulled, slid), of Young's modulus."""
    W, H = shape
    G = np.stack(np.meshgrid(np.arange(W), np.arange(H), indexing="ij"), -1).astype(float)
    # The world at rest.
    label = np.full(shape, -1); still = np.zeros(shape, bool)
    for i, b in enumerate(boxes):
        label[b[1][0]:b[2][0], b[1][1]:b[2][1]] = i; still[b[1][0]:b[2][0], b[1][1]:b[2][1]] = b[5]
    joined = lambda a, b: (a >= 0) & (b >= 0) & ((a == b) | np.isin(a * len(boxes) + b, [i * len(boxes) + j for i, j in list(welds) + [w[::-1] for w in welds]]))
    held = [joined(label, np.roll(label, -1, a)) for a in range(2)]          # held[a][r]: across the face between r and r + e_a
    for a in range(2):
        edge = [slice(None)] * 2; edge[a] = slice(-1, None); held[a][tuple(edge)] = False
    runs = {}
    def measure():
        """Along each axis, how far the matter each voxel at rest holds on to runs: what a voxel's matter is bounded by."""
        for a in range(2):
            lo, hi = np.zeros(shape, int), np.zeros(shape, int)
            idx = np.arange(shape[a]).reshape([-1, 1] if a == 0 else [1, -1]) * np.ones(shape, int)
            start = idx.copy()
            for i in range(1, shape[a]):
                s = [slice(None)] * 2; s[a] = i; p = [slice(None)] * 2; p[a] = i - 1
                start[tuple(s)] = np.where(held[a][tuple(p)], start[tuple(p)], i)
            end = idx.copy()
            for i in range(shape[a] - 2, -1, -1):
                s = [slice(None)] * 2; s[a] = i; n = [slice(None)] * 2; n[a] = i + 1
                end[tuple(s)] = np.where(held[a][tuple(s)], end[tuple(n)], i)
            runs[a] = (start, end)
    measure()
    at = lambda arr, r: arr[np.clip(r[..., 0], 0, W - 1), np.clip(r[..., 1], 0, H - 1)]
    def bounds(own):
        return (np.stack([at(runs[0][0], own), at(runs[1][0], own)], -1), np.stack([at(runs[0][1], own), at(runs[1][1], own)], -1))
    def share(xi, own, occ):
        """How much of a voxel is `own`'s matter, by where its middle came from: whole half a voxel inside the matter's face."""
        lo, hi = bounds(own)
        return np.where(occ, np.prod(np.clip(0.5 + np.minimum(xi - (lo - 0.5), (hi + 0.5) - xi), 0, 1), -1), 0.0)
    def face_held(r, a, step):
        """Does matter hold on across the face at rest between r and r + step * e_a?"""
        base = r.copy(); base[..., a] = np.minimum(r[..., a], r[..., a] + step)
        return at(held[a], base)
    def holds(oa, ob):
        """Is `oa`'s matter at rest `ob`'s, or holding on to it: across a face, or round a corner either way?"""
        d = ob - oa; ad = np.abs(d)
        sx, sy = np.sign(d[..., 0]), np.sign(d[..., 1])
        ex, ey = np.zeros_like(oa), np.zeros_like(oa); ex[..., 0] = sx; ey[..., 1] = sy
        fx, fy = face_held(oa, 0, sx), face_held(oa, 1, sy)
        round_corner = (fx & face_held(oa + ex, 1, sy)) | (fy & face_held(oa + ey, 0, sx))
        return np.where((ad == 0).all(-1), True, np.where((ad[..., 0] == 1) & (ad[..., 1] == 0), fx, np.where((ad[..., 0] == 0) & (ad[..., 1] == 1), fy,
                        np.where((ad == 1).all(-1), round_corner, False))))

    occ = np.zeros(shape, bool); own = np.zeros(shape + (2,), int); xi = np.zeros(shape + (2,)); v = np.zeros(shape + (2,))
    for i, (_, blo, bhi, turned, motion, _) in enumerate(boxes):
        centre = (np.array(blo, float) + np.array(bhi, float) - 1) / 2
        c, s = math.cos(turned), math.sin(turned)
        x0 = centre + (G - centre) @ np.array([[c, -s], [s, c]])
        o0 = np.clip(np.rint(x0).astype(int), np.array(blo), np.array(bhi) - 1)
        inside = np.prod(np.clip(0.5 + np.minimum(x0 - (np.array(blo) - 0.5), (np.array(bhi) - 0.5) - x0), 0, 1), -1)   # of the box alone, whatever it is welded to
        here = (inside > LEAST) & ~occ
        occ[here], own[here], xi[here] = True, o0[here], x0[here]
        r = (G - centre)[here]
        v[here] = np.array(motion) if np.ndim(motion) else motion * np.stack([-r[:, 1], r[:, 0]], -1)

    loose = np.zeros(shape); drift = np.zeros(shape + (2,))                 # loose matter: how full of it a voxel is, and its momentum
    def crumble():
        """Matter at rest that moves and holds on to nothing along some axis is loose from now on: its voxels' shares become fill."""
        gone = np.zeros(shape, bool)
        while True:
            along = [held[a] | np.roll(held[a], 1, a) for a in range(2)]
            lone = (label >= 0) & ~still & ~(along[0] & along[1])
            if not lone.any(): break
            gone |= lone; label[lone] = -1
            for a in range(2):
                held[a][lone] = False; held[a][np.roll(lone, -1, a)] = False
        if gone.any():
            sel = occ & at(gone, own)
            part = share(xi, own, occ) * sel
            loose[...] += part; drift[...] += part[..., None] * v
            occ[sel] = False
            measure()

    def pour(solid, solid_mass, fixed, dt):
        """Loose matter flows: across each face as fast as it moves, into what room is there; stopped, it stops, and pushes what stopped it."""
        nonlocal v
        room = lambda: np.clip(1 - solid - loose, 0, None)
        speed = lambda: np.where((loose > 1e-9)[..., None], drift / np.maximum(loose, 1e-9)[..., None], 0.0)
        def move(moved, d, a, carried):
            loose[...] += np.roll(moved, d, a) - moved
            drift[...] += np.roll(carried, d, a) - moved[..., None] * speed_now
        if gravity: drift[..., 1] -= GRAVITY * dt * loose
        # Where solid matter has come into its voxel, it is pushed on to the neighbours with room, at the solid's speed.
        over = np.clip(loose - (1 - solid), 0, None)
        if over.any():
            rooms = [np.roll(room(), -d, a) for a in range(2) for d in (1, -1)]
            total = sum(rooms); speed_now = speed(); k = 0
            for a in range(2):
                for d in (1, -1):
                    moved = np.where(total > 0, np.minimum(over, total) * rooms[k] / np.maximum(total, 1e-12), 0.0); k += 1
                    move(moved, d, a, moved[..., None] * np.where(occ[..., None], v, speed_now))
        for a in range(2):
            for d in (1, -1):
                u = speed()
                want = loose * np.clip(d * u[..., a], 0, None) * dt
                moved = np.minimum(want, np.roll(room(), -d, a))
                stopped = np.where(want > 0, 1 - moved / np.maximum(want, 1e-300), 0.0)      # of its speed that way, how much is lost
                loss = np.abs(u[..., a]) * stopped
                # What stops it takes its push, if it is matter that moves; and it drags along what stopped it as friction can.
                push = np.zeros(shape + (2,)); push[..., a] = d * loose * loss
                gain = np.roll(push, d, a) * (occ & ~fixed)[..., None]
                v = v + np.where((solid_mass > 0)[..., None], gain / np.maximum(solid_mass, 1e-300)[..., None], 0.0)
                u[..., a] *= 1 - stopped
                u[..., 1 - a] -= np.sign(u[..., 1 - a]) * np.minimum(np.abs(u[..., 1 - a]), MU * loss)
                drift[...] = loose[..., None] * u
                speed_now = u
                move(moved, d, a, moved[..., None] * u)
        # Lying on what is full, at an edge with room beside and below that, it runs off: so it heaps no steeper than a voxel a voxel.
        rate = math.sqrt(GRAVITY) * dt
        for d in (1, -1):
            below_full = np.roll(room(), 1, 1) < 1e-3
            side, side_below = np.roll(room(), -d, 0), np.roll(np.roll(room(), -d, 0), 1, 1)
            moved = np.where(below_full & (side_below > 1e-3), np.minimum(loose * rate, side), 0.0)
            speed_now = speed()
            move(moved, d, 0, moved[..., None] * speed_now)

    def one(axis):
        o2, x2 = np.roll(own, -1, axis), np.roll(xi, -1, axis)
        # By way of the matter half way between them: two voxels strained apart may be of places at rest two apart.
        lo, hi = bounds(own)
        mid = np.clip(np.rint((xi + x2) / 2).astype(int), lo, hi)
        return occ & np.roll(occ, -1, axis) & (np.linalg.norm(x2 - xi, axis=-1) < 1.5) & holds(own, mid) & holds(mid, o2)

    def gradient(f, same):
        cols, known = [], []
        for a in range(2):
            plus, minus = same[a], np.roll(same[a], 1, a)
            dp, dm = np.roll(f, -1, a) - f, f - np.roll(f, 1, a)
            cols.append(np.where((plus & minus)[..., None], (dp + dm) / 2, np.where(plus[..., None], dp, np.where(minus[..., None], dm, 0.0))))
            known.append(plus | minus)
        return cols, known

    def derived():
        same = [one(0), one(1)]
        cols, known = gradient(xi, same)
        turn = lambda c, sign: sign * np.stack([-c[..., 1], c[..., 0]], -1)
        a0 = np.where(known[0][..., None], cols[0], np.where(known[1][..., None], turn(cols[1], -1), I2[:, 0]))
        a1 = np.where(known[1][..., None], cols[1], np.where(known[0][..., None], turn(cols[0], 1), I2[:, 1]))
        return same, np.stack([a0, a1], -1)

    def velocity_gradient(same):
        cols, known = gradient(v, same)
        g0 = np.where(known[0][..., None], cols[0], np.stack([np.zeros(shape), -cols[1][..., 0]], -1) * known[1][..., None])
        g1 = np.where(known[1][..., None], cols[1], np.stack([-cols[0][..., 1], np.zeros(shape)], -1) * known[0][..., None])
        return np.stack([g0, g1], -1)

    crumble()
    dt = 0.2 / SOUND
    steps = int(seconds / dt); every = max(1, int(report / dt))
    t0, first, broke = time.time(), {}, []
    for step in range(steps + 1):
        same, A = derived()
        part = share(xi, own, occ)
        mass = RHO * part
        fixed = occ & at(still, own)
        Gv = velocity_gradient(same)
        force = np.zeros(shape + (2,)); strain = np.zeros(shape); snapped = False
        for a in range(2):
            o = 1 - a
            nxt = lambda f: np.roll(f, -1, a)
            Af = np.zeros(shape + (2, 2)); Af[..., a] = nxt(xi) - xi; Af[..., o] = (A[..., o] + nxt(A)[..., o]) / 2
            Af = np.where(same[a][..., None, None], Af, I2)
            F = np.linalg.inv(Af); J = np.linalg.det(F)
            E = 0.5 * (np.swapaxes(F, -1, -2) @ F - I2)
            Sg = LAM * np.trace(E, axis1=-2, axis2=-1)[..., None, None] * I2 + 2 * MUE * E
            sigma = F @ Sg @ np.swapaxes(F, -1, -2) / J[..., None, None]
            if strength:
                # Pulled or slid past its strength, the face at rest between their matter holds no more.
                d = nxt(own) - own
                over = same[a] & ~(fixed & nxt(fixed)) & (np.abs(d).sum(-1) == 1) & ((sigma[..., a, a] > strength[0] * YOUNG) | (np.abs(sigma[..., o, a]) > strength[1] * YOUNG))
                for x, y in zip(*np.nonzero(over)):
                    ra, dd = own[x, y], d[x, y]; k = int(np.abs(dd).argmax()); base = ra.copy(); base[k] = min(ra[k], ra[k] + dd[k])
                    if held[k][base[0], base[1]]:
                        held[k][base[0], base[1]] = False; broke.append((step * dt, k, int(base[0]), int(base[1]))); snapped = True
            Gf = np.zeros(shape + (2, 2)); Gf[..., a] = nxt(v) - v; Gf[..., o] = (Gv[..., o] + nxt(Gv)[..., o]) / 2
            sigma = sigma + ETA * (Gf + np.swapaxes(Gf, -1, -2))
            pull = sigma[..., a] * (np.minimum(part, nxt(part)) * same[a])[..., None]
            force += pull - np.roll(pull, 1, a)
            e = np.abs(E).max((-1, -2)) * same[a]
            strain = np.maximum(strain, np.maximum(e, np.roll(e, 1, a)))
        if snapped:
            measure(); crumble()
            part = share(xi, own, occ); mass = RHO * part
        if step % every == 0 or step == steps:
            line = f"  t {step * dt:4.2f}"
            lab = np.where(occ, at(label, own), -1)
            for i, b in enumerate(boxes):
                if b[5]: continue
                has = lab == i
                if not has.any(): line += f"  | {b[0]}: gone"; continue
                x, w, vel = G[has], mass[has], v[has]
                com = (w[:, None] * x).sum(0) / w.sum(); r = x - com
                val, vec = np.linalg.eigh(np.einsum("n,ni,nj->ij", w, r, r) / w.sum())
                L = (w * (r[:, 0] * vel[:, 1] - r[:, 1] * vel[:, 0])).sum()
                f0 = first.setdefault(i, dict(m=w.sum(), L=L))
                line += (f"  | {b[0]}: at ({com[0]:6.2f}, {com[1]:6.2f}) axis {math.degrees(math.atan2(vec[1, -1], vec[0, -1])) % 180:6.1f}° mass {100 * w.sum() / f0['m']:6.2f}% "
                         + (f"spin {100 * L / f0['L']:6.2f}% long {math.sqrt(12 * val[-1]):5.2f} " if not gravity else "") +
                         f"speed {math.sqrt((w * (vel ** 2).sum(-1)).sum() / w.sum()):6.3f} strain {strain[has & (part > 0.5)].max(initial=0):.0e}")
            log(line + f"  | faces broken {len(broke)}  | loose {loose.sum():6.2f}, all matter that moves {100 * (loose.sum() + mass[occ & ~fixed].sum()) / first.setdefault('all', loose.sum() + mass[occ & ~fixed].sum()):6.2f}%"); sys.stdout.flush()
            if not np.isfinite(strain).all() or strain[part > 0.5].max(initial=0) > 1: log("  unstable"); break
        moving = occ & ~fixed
        acc = np.where(moving[..., None], force / np.maximum(mass, 1e-300)[..., None], 0.0)
        if gravity: acc[..., 1] -= GRAVITY * moving
        v = v + dt * acc
        change = np.zeros(shape + (2,))
        for a in range(2):
            nxt = lambda f: np.roll(f, -1, a)
            meet = occ & nxt(occ) & ~same[a] & ~(fixed & nxt(fixed))
            into_next = share(xi + A[..., a], own, occ)
            into_this = share(nxt(xi) - nxt(A)[..., a], nxt(own), nxt(occ))
            over = np.clip(np.maximum(part + into_this, nxt(part) + into_next) - 1, 0, None) * meet
            ma, mb = np.where(fixed, 1e30, mass), np.where(nxt(fixed), 1e30, nxt(mass))
            wa, wb = mb / (ma + mb + 1e-300), ma / (ma + mb + 1e-300)
            rel = nxt(v) - v
            push = np.clip(-rel[..., a] + np.minimum(20.0 * over, 8.0), 0, None) * np.clip(over / 0.1, 0, 1)
            slide = rel[..., 1 - a]
            drag = np.sign(slide) * np.minimum(np.abs(slide), MU * push)
            d = np.zeros(shape + (2,)); d[..., a] = push; d[..., 1 - a] = -drag
            change -= wa[..., None] * d
            change += np.roll(wb[..., None] * d, 1, a)
        v = np.where(moving[..., None], v + change, v)
        Gv = velocity_gradient(same)
        back = -dt * v
        best_xi = np.where(fixed[..., None], xi, xi + np.einsum("...ij,...j->...i", A, back))
        best_v = np.where(fixed[..., None], v, v + np.einsum("...ij,...j->...i", Gv, back))
        best_own = own.copy()
        best = share(best_xi, best_own, occ)
        best_occ = best > LEAST
        best = np.where(best_occ, best, LEAST)
        for a in range(2):
            for d in (1, -1):
                from_ = lambda f: np.roll(f, d, a)
                reach = from_(back) + d * I2[a]
                cx = from_(xi) + np.einsum("...ij,...j->...i", from_(A), reach)
                cv = from_(v) + np.einsum("...ij,...j->...i", from_(Gv), reach)
                cs = np.where(from_(fixed), 0.0, share(cx, from_(own), from_(occ)))
                edge = [slice(None)] * 2; edge[a] = slice(0, 1) if d > 0 else slice(-1, None)
                cs[tuple(edge)] = 0
                linked = np.roll(same[a], 1, a) if d > 0 else same[a]
                take = (cs > best) & ~fixed & ~linked
                best_xi, best_v = np.where(take[..., None], cx, best_xi), np.where(take[..., None], cv, best_v)
                best_own, best, best_occ = np.where(take[..., None], from_(own), best_own), np.where(take, cs, best), best_occ | take
        lo, hi = bounds(best_own)
        occ = best_occ
        own = np.where(occ[..., None], np.clip(np.rint(best_xi).astype(int), lo, hi), 0)
        xi, v = np.where(occ[..., None], best_xi, 0.0), np.where(occ[..., None], best_v, 0.0)
        if loose.any():
            part = share(xi, own, occ)
            pour(part, RHO * part, occ & at(still, own), dt)
    log(f"  {name}: {step} steps, {time.time() - t0:.0f} s")
    if broke:
        log(f"  faces broken: {len(broke)}, the first at t {broke[0][0]:.3f}; between voxels at rest " + ", ".join(f"({x},{y})|({x + (k == 0)},{y + (k == 1)})" for _, k, x, y in broke[:8]) + (" ..." if len(broke) > 8 else ""))
    if picture:
        part = share(xi, own, occ); lab = np.where(occ, at(label, own), -1)
        mark = lambda x, y: (":" if loose[x, y] > 0.5 else "," if loose[x, y] > 0.1 else ".") if part[x, y] <= 0.5 else ("=" if at(still, own)[x, y] else "ABCDEFG"[lab[x, y] % 7])
        rows = ["".join(mark(x, y) for x in range(W)) for y in range(H - 1, -1, -1)]
        log("\n".join(r for r in rows if r.strip(".")))

if __name__ == "__main__":
    ground = lambda w: ("ground", (0, 0), (w, 4), 0.0, (0.0, 0.0), True)
    box = lambda name, lo, hi, turned=0.0, motion=(0.0, 0.0): (name, lo, hi, turned, motion, False)
    wall = ("wall", (4, 4), (8, 26), 0.0, (0.0, 0.0), True)
    wood = (0.004, 0.002)
    spin = 0.05 * SOUND / 12
    turn = 2 * math.pi / spin
    spun = lambda lo, hi: lambda: run("spin", (36, 36), [box("beam", lo, hi, motion=spin)], 4 * turn, gravity=False, report=turn / 4, picture=False)
    cases = {
        # loose matter alone: a heap dropped on the ground, and a beam one voxel thick, which is loose as soon as it moves
        "heap": lambda: run("heap", (40, 24), [ground(40), box("strip", (18, 8), (22, 9)), box("strip", (18, 10), (22, 11)), box("strip", (18, 12), (22, 13)), box("strip", (18, 14), (22, 15))], 1.5),
        # a beam four thick and thirty long out of a wall, of a tough material: it breaks off whole, and shatters where it lands
        "tough": lambda: run("tough", (56, 30), [ground(56), wall, box("beam", (8, 14), (38, 18))], 3.0, welds=[(1, 2)], strength=(0.02, 0.02)),
        "thin": lambda: run("thin", (40, 24), [ground(40), wall, box("beam", (8, 16), (20, 17))], 1.5, welds=[(1, 2)], strength=wood),
        # a beam 24 long set spinning in the air, its end at a twentieth of the speed of sound: 1, 2 and 4 thick
        "spin1": spun((6, 18), (30, 19)), "spin2": spun((6, 17), (30, 19)), "spin4": spun((6, 16), (30, 20)),
        # a post dropped upright; a block sliding at 2 m/s, which friction should stop in 2.7 voxels
        "drop": lambda: run("drop", (20, 40), [ground(20), box("post", (8, 7), (12, 31))], 1.5),
        "slide": lambda: run("slide", (40, 14), [ground(40), box("block", (8, 4), (16, 8), motion=(16.0, 0.0))], 1.5),
        # a post dropped onto the end of a log lying; a block thrown at a block standing
        "onto": lambda: run("onto", (64, 36), [ground(64), box("log", (14, 4), (30, 8)), box("post", (28, 10), (32, 30))], 4.0),
        "hit": lambda: run("hit", (56, 20), [ground(56), box("still", (22, 4), (30, 12)), box("thrown", (10, 4), (18, 12), motion=(32.0, 0.0))], 2.0),
        # a post on a stump under half its foot; a block on a block; a block dropped on its corner
        "stump": lambda: run("stump", (64, 36), [ground(64), ("stump", (10, 4), (12, 5), 0.0, (0.0, 0.0), True), box("post", (10, 5), (14, 29))], 4.0),
        "stack": lambda: run("stack", (30, 20), [ground(30), box("lower", (9, 4), (21, 8)), box("upper", (11, 8), (19, 12))], 1.5),
        "corner": lambda: run("corner", (36, 24), [ground(36), box("block", (11, 8), (19, 16), turned=math.radians(30))], 2.0),
        # a beam 2 thick out of a wall, holding on to it: short, it holds; long, it breaks at the wall and falls
        "short": lambda: run("short", (40, 30), [ground(40), wall, box("beam", (8, 16), (12, 18))], 1.5, welds=[(1, 2)], strength=wood),
        "long": lambda: run("long", (40, 30), [ground(40), wall, box("beam", (8, 16), (22, 18))], 2.5, welds=[(1, 2)], strength=wood),
        # a plank dropped across a stump under its middle
        "snap": lambda: run("snap", (48, 24), [ground(48), ("stump", (22, 4), (24, 8), 0.0, (0.0, 0.0), True), box("plank", (10, 12), (36, 14))], 2.5, strength=(0.003, 0.002)),
    }
    cases[sys.argv[1]]()
