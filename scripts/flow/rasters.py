# Step 1: a post carried through the lattice by a given rigid turn, two ways.
#  mass:   each site's fill flows across faces (upwind, or sharpened: limited downwind, Després-Lagoutière).
#  whence: each site keeps where its matter came from (xi); xi is carried, and a site is full where xi lies in the post at rest.
import numpy as np, math, sys

N = 56
LO, HI = np.array([26, 8, 26]), np.array([30, 48, 30])     # the post at rest: sites LO..HI-1
C = np.array([27.5, 27.5, 27.5])                           # turned about its middle
G = np.stack(np.meshgrid(*[np.arange(N)] * 3, indexing="ij"), -1).astype(float)

def unit(a): a = np.array(a, float); return a / np.linalg.norm(a)
def rot(axis, t):
    k = unit(axis); K = np.array([[0, -k[2], k[1]], [k[2], 0, -k[0]], [-k[1], k[0], 0]])
    return np.eye(3) + math.sin(t) * K + (1 - math.cos(t)) * K @ K
def inside(xi): return np.all((xi >= LO - 0.5) & (xi < HI - 0.5), -1)
def exact(axis, t): return inside((G - C) @ rot(axis, t) + C)       # xi = R^T (x - C) + C
REST = exact((0, 0, 1), 0.0)

def sweep(phi, u, a, sharp):
    """Fill carried along axis `a` at `u` sites a step (the same along `a`): flux form, so mass is kept."""
    nu = np.abs(u)
    def face(don, up, down):
        if not sharp: return don
        m, M = np.minimum(don, up), np.maximum(don, up)
        with np.errstate(divide="ignore", invalid="ignore"):
            b = np.where(nu > 1e-12, (don - M) / nu + M, don); B = np.where(nu > 1e-12, (don - m) / nu + m, don)
        return np.clip(down, np.maximum(b, np.minimum(don, down)), np.minimum(B, np.maximum(don, down)))
    r = lambda k: np.roll(phi, -k, a)                                # r(k)[i] = phi[i+k]
    f = np.where(u > 0, face(r(0), r(-1), r(1)), face(r(1), r(2), r(0))) * u   # through the face between i and i+1
    return phi - (f - np.roll(f, 1, a))

def mass(axis, turns, steps, sharp):
    """The post's fill, turned by `turns` (a list of angles, one after another), `steps` to the radian."""
    phi, k = REST.astype(float), unit(axis)
    out = []
    for n, turn in enumerate(turns):
        count = max(1, int(abs(turn) * steps)); w = k * turn / count
        v = np.cross(w, G - C)                                       # sites a step
        for s in range(count):
            for a in ((0, 1, 2), (2, 1, 0))[s % 2]: phi = sweep(phi, v[..., a], a, sharp)
        out.append(phi.copy())
    return out

def whence(axis, turns, steps, halo=3):
    """The same turns, each site keeping where its matter came from: carried by looking back along the flow."""
    xi, valid, k = G.copy(), REST.copy(), unit(axis)
    def extend(xi, valid):
        for _ in range(halo):                                        # past the matter, as its neighbours two deep say
            total, n = np.zeros_like(xi), np.zeros(valid.shape)
            for a in range(3):
                for d in (1, -1):
                    one, two = np.roll(valid, d, a), np.roll(valid, 2 * d, a)
                    ok = ~valid & one & two
                    total[ok] += (2 * np.roll(xi, d, a) - np.roll(xi, 2 * d, a))[ok]; n += ok
            new = n > 0
            xi[new] = total[new] / n[new][:, None]; valid = valid | new
        return xi, valid
    xi, valid = extend(xi, valid)
    out = []
    for turn in turns:
        count = max(1, int(abs(turn) * steps)); w = k * turn / count
        back = (G - C) @ rot(axis, turn / count) + C                 # where each site's matter was a step ago, along its arc
        for s in range(count):
            p = back; i = np.floor(p).astype(int); f = p - i
            i = np.clip(i, 0, N - 2)
            new, ok = np.zeros_like(xi), np.ones(valid.shape, bool)
            for c in range(8):
                o = np.array([(c >> b) & 1 for b in range(3)])
                wgt = np.prod(np.where(o, f, 1 - f), -1)
                idx = tuple((i + o)[..., b] for b in range(3))
                new += wgt[..., None] * xi[idx]; ok &= valid[idx] | (wgt < 1e-12)
            full = ok & inside(new)
            xi, valid = extend(np.where(full[..., None], new, 0.0), full)
        out.append((full.copy(), xi.copy()))
    return out

def differ(a, b): return int(np.sum(a != b))
def bonds(full, xi):
    """Of sites side by side both full: how far apart at rest their matter was; and the post's sites at rest no site holds, or more than one."""
    r = np.rint(xi).astype(int); hist = {}
    for a in range(3):
        both = full & np.roll(full, -1, a)
        d = np.abs(r - np.roll(r, -1, a))[both]
        for key in map(tuple, np.sort(d, -1)[:, ::-1]): hist[key] = hist.get(key, 0) + 1
    seen = {}
    for s in map(tuple, r[full]): seen[s] = seen.get(s, 0) + 1
    total = sum(hist.values())
    return {"".join(map(str, k)): f"{100 * v / total:.1f}%" for k, v in sorted(hist.items())}, f"rest sites unheld {int(REST.sum()) - len(seen)}, held twice or more {sum(1 for v in seen.values() if v > 1)}"

if __name__ == "__main__":
    q, steps = math.pi / 2, 42                                       # the post's end moves under half a site a step
    print("post:", int(REST.sum()), "sites")
    for axis in [(0, 0, 1), (1, 2, 3)]:
        turns = [q / 2, q / 2, -q] ; names = ["45°", "90°", "back"]
        want = [exact(axis, q / 2), exact(axis, q), REST]
        print(f"\naxis {axis}")
        for name, sharp in [("mass, upwind", False), ("mass, sharpened", True)]:
            for label, phi, w in zip(names, mass(axis, turns, steps, sharp), want):
                print(f"  {name:16} {label:5} mass {phi.sum():7.2f}  sites over half {int((phi > 0.5).sum()):4}  wrong {differ(phi > 0.5, w):4}  smeared (1%..99%) {int(((phi > 0.01) & (phi < 0.99)).sum()):5}  most {phi.max():.3f}")
        for label, (full, xi), w in zip(names, whence(axis, turns, steps), want):
            print(f"  {'whence':16} {label:5} sites {int(full.sum()):4}  wrong {differ(full, w):4}  ", *bonds(full, xi))
        sys.stdout.flush()
    print("\nfour whole turns about (1,2,3), then compared with the post at rest")
    turns = [q] * 16
    for name, sharp in [("mass, upwind", False), ("mass, sharpened", True)]:
        phi = mass((1, 2, 3), turns, steps, sharp)[-1]
        print(f"  {name:16} mass {phi.sum():7.2f}  sites over half {int((phi > 0.5).sum()):4}  wrong {differ(phi > 0.5, REST):4}  smeared {int(((phi > 0.01) & (phi < 0.99)).sum()):5}")
    full, xi = whence((1, 2, 3), turns, steps)[-1]
    print(f"  {'whence':16} sites {int(full.sum()):4}  wrong {differ(full, REST):4}  xi off by at most {np.abs(xi - G)[full].max():.2e}")
