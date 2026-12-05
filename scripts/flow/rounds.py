# Can a step of flow.py be found locally? Its speeds are solved there over all sites at once. Here the same balance,
# of the beams alone, is found in rounds as mechanics/ finds its own: over the quadtree's levels, coarse to fine, each
# group (the sites of one square that beams within it join) moved as one rigid body by what is unbalanced on it.
# Printed: what is left of the step's change in speed after so many rounds, of its most.
# `python3 scripts/flow/rounds.py` (numpy).
import numpy as np
from flow import World, H


def groups(where, pairs, level):
    """Of each of the quadtree's squares at `level`, the sites in it that beams within it join."""
    top = np.arange(len(where))
    def found(k):
        while top[k] != k: top[k] = top[top[k]]; k = top[k]
        return k
    square = where >> level
    for k, l in pairs:
        if (square[k] == square[l]).all(): top[found(k)] = found(l)
    tops = np.array([found(k) for k in range(len(where))])
    return [np.nonzero(tops == g)[0] for g in np.unique(tops)]


def rounds(A, b, V, where, pairs, counts):
    exact = np.linalg.solve(A, b)
    change = np.abs(exact - V).max()
    levels = int(np.ceil(np.log2(np.ptp(where, 0).max() + 1))) + 1
    tree = [groups(where, pairs, l) for l in range(levels, -1, -1)]
    left = []
    for done in range(1, max(counts) + 1):
        for level in tree:
            for g in level:
                # The group's rigid motions about its middle: along each axis, and a turn.
                r = (where[g] - where[g].mean(0)) * H
                P = np.zeros((3 * len(g), 3))
                P[0::3, 0] = P[1::3, 1] = P[2::3, 2] = 1
                P[0::3, 2], P[1::3, 2] = -r[:, 1], r[:, 0]
                dof = (3 * g[:, None] + np.arange(3)).ravel()
                V[dof] += P @ np.linalg.solve(P.T @ A[np.ix_(dof, dof)] @ P, P.T @ (b[dof] - A[dof] @ V))
        if done in counts: left.append(np.abs(V - exact).max() / change)
    return left


def falling(T):
    """A post toppling off a stump, half a second on: it moves all but rigidly."""
    w = World((60, 36), [((0, 0), (60, 2), True), ((10, 2), (14, 6), True), ((13, 6), (13 + T, 30), False)])
    free = w.has & ~w.fixed
    rel = (w.mid - np.array([14.0, 6.0])) * H
    w.om[free] = -0.6
    w.v[free] = -0.6 * np.stack([-rel[..., 1], rel[..., 0]], -1)[free]
    for _ in range(60): w.step()
    return w


def sagging(T):
    """A beam out of a wall, let go three steps ago: it bends."""
    w = World((60, 36), [((0, 0), (60, 2), True), ((10, 2), (14, 24), True), ((14, 16), (38, 16 + T), False)], welds=[(1, 2)])
    for _ in range(3): w.step()
    return w


if __name__ == "__main__":
    counts = (1, 4, 16, 64)
    print("what is left of a step's change after", ", ".join(map(str, counts)), "rounds")
    for name, scene in (("a post toppling", falling), ("a beam sagging", sagging)):
        for T in (1, 2, 4):
            w = scene(T)
            faces = w.settle_sites()
            nodes = w.has & ~w.fixed
            index = -np.ones(w.shape, int); index[nodes] = np.arange(nodes.sum())
            pairs = [(index[s], index[t]) for s, t, *_ in faces if index[s] >= 0 and index[t] >= 0]
            w.step()
            A, b, V0 = w.balance
            left = rounds(A, b, V0.copy(), np.argwhere(nodes), pairs, counts)
            print(f"  {name}, {T} thick, {int(nodes.sum())} sites:", "  ".join(f"{x:.1e}" for x in left), flush=True)
