//! A step's speeds at the sites (`System::solve`): those at which their
//! mass and the matter between them, strained as the step would leave it,
//! balance what pushes them. By conjugate gradients, each round going by
//! a cycle over the octree (`Levels`): groups of sites, each moving as a
//! rigid thing, then groups of those, coarse to fine and back, so that
//! what is stiff and large moves at once, however fine its sites. A
//! group's stiffness is the finer level's under its motions (Galerkin),
//! not made anew, so it is never softer than the matter in it: wood is
//! stiff enough that a cycle that is not finds nothing.

use super::*;

type V6 = [f64; 6];
type M6 = [[f64; 6]; 6];

/**
 * How hard a point holds the sites it reaches to its own motion, along
 * and turning and straining as one: so much of its stiffness. Matter one
 * cell thick reaches sites it weighs little at, which may move against
 * those it weighs much at and strain it not at all: so it bends with
 * nothing to stop it (an hourglass, as finite elements call it).
 */
const HOURGLASS: f64 = 0.1;

/** How hard the point `p`, `stiff` (Pa) at sites `d` (4/h²) apart, holds them to its motion over a step `dt`, kg. */
fn hourglass(p: &Point, stiff: f64, d: f64, dt: f64) -> f64 {
    HOURGLASS * stiff * p.volume * d * dt * dt
}

/** Groups at the coarsest level, at most: they are solved at once. */
const FEWEST: usize = 64;
/** Rounds of the finest level's smoothing are as long as this share of what its stiffest motion takes. */
const SMOOTH: f64 = 0.6;

/**
 * What a step's speeds at the sites are found from: the sites' speeds,
 * by number, the mass of each, where it is and whose piece it is; the
 * points and how far they reach, and how stiff each is; which sites are
 * held still; where voxels of two pieces meet; h, and the step, s.
 */
pub(crate) struct System<'a> {
    pub mass: &'a [f64],
    pub site: &'a [[i64; 3]],
    pub piece: &'a [u32],
    pub reach: &'a [Reach],
    pub points: &'a [Point],
    pub stiff: &'a [[f64; 2]],
    pub still: &'a [bool],
    pub meets: &'a [Meet],
    pub h: f64,
    pub dt: f64,
}

/** What is resisted of a speed `v` into what is met the way `out`, held and dragged so hard: its going in, and its sliding. */
fn resisted(out: V3, held: f64, drag: f64, v: V3) -> V3 {
    let going = dot(v, out);
    add(scale(out, held * going), scale(sub(v, scale(out, going)), drag))
}

fn skew(r: V3) -> M3 {
    [[0.0, -r[2], r[1]], [r[2], 0.0, -r[0]], [-r[1], r[0], 0.0]]
}

fn sym(a: &M3) -> M3 {
    std::array::from_fn(|i| std::array::from_fn(|j| 0.5 * (a[i][j] + a[j][i])))
}

fn inner(a: &M3, b: &M3) -> f64 {
    (0..3).map(|i| dot(a[i], b[i])).sum()
}

fn times6(m: &M6, x: &V6) -> V6 {
    std::array::from_fn(|r| (0..6).map(|c| m[r][c] * x[c]).sum())
}

fn product6(a: &M6, b: &M6) -> M6 {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..6).map(|k| a[r][k] * b[k][c]).sum()))
}

fn transposed6(a: &M6) -> M6 {
    std::array::from_fn(|r| std::array::from_fn(|c| a[c][r]))
}

/** How a group's motion about `r` from it moves what is there, as six numbers: along, then about. */
fn carried(r: V3) -> M6 {
    let s = skew(r);
    std::array::from_fn(|i| {
        std::array::from_fn(|j| match (i < 3, j < 3) {
            (true, true) | (false, false) => f64::from(u8::from(i == j)),
            (true, false) => -s[i][j - 3],
            (false, true) => 0.0,
        })
    })
}

/** What solves `a x = b` for any `b`: `a`'s inverse, a little more than nothing added along each motion it does not resist. */
fn inverse(a: &M6) -> M6 {
    let most = (0..6).map(|i| a[i][i].abs()).fold(0.0, f64::max).max(1e-300);
    let mut m = *a;
    for i in 0..6 {
        m[i][i] += 1e-9 * most;
    }
    let mut inv: M6 = std::array::from_fn(|r| std::array::from_fn(|c| f64::from(u8::from(r == c))));
    for c in 0..6 {
        let pivot = (c..6).max_by(|&x, &y| m[x][c].abs().total_cmp(&m[y][c].abs())).expect("a row");
        m.swap(c, pivot);
        inv.swap(c, pivot);
        let p = m[c][c];
        for k in 0..6 {
            m[c][k] /= p;
            inv[c][k] /= p;
        }
        for r in 0..6 {
            if r != c {
                let f = m[r][c];
                for k in 0..6 {
                    m[r][k] -= f * m[c][k];
                    inv[r][k] -= f * inv[c][k];
                }
            }
        }
    }
    inv
}

/**
 * The groups of one level: each one's cube, and whose piece it moves, or
 * none's; its middle, m; and its row of what resists its motion, by the
 * groups it is joined to.
 */
struct Level {
    cube: Vec<[i64; 3]>,
    piece: Vec<Option<u32>>,
    middle: Vec<V3>,
    rows: Vec<Vec<(u32, M6)>>,
    diagonal: Vec<M6>,
}

impl Level {
    /** A level of groups, of `cube` and `piece`, at the given middles, their matrix gathered by pairs. */
    fn new(cube: Vec<[i64; 3]>, piece: Vec<Option<u32>>, middle: Vec<V3>, pairs: FastMap<(u32, u32), M6>) -> Level {
        let mut rows: Vec<Vec<(u32, M6)>> = vec![Vec::new(); cube.len()];
        for ((a, b), m) in pairs {
            rows[a as usize].push((b, m));
        }
        for row in &mut rows {
            row.sort_unstable_by_key(|(b, _)| *b);
        }
        let diagonal = rows
            .iter()
            .enumerate()
            .map(|(a, row)| inverse(&row.iter().find(|(b, _)| *b as usize == a).map_or([[0.0; 6]; 6], |(_, m)| *m)))
            .collect();
        Level { cube, piece, middle, rows, diagonal }
    }

    fn apply(&self, x: &[V6]) -> Vec<V6> {
        self.rows
            .iter()
            .map(|row| row.iter().fold([0.0; 6], |s, (b, m)| std::array::from_fn(|k| s[k] + times6(m, &x[*b as usize])[k])))
            .collect()
    }

    /** A sweep of Gauss and Seidel over the groups, one way or back, towards `a x = b`. */
    fn sweep(&self, x: &mut [V6], b: &[V6], back: bool) {
        let n = self.rows.len();
        for k in 0..n {
            let a = if back { n - 1 - k } else { k };
            let mut left = b[a];
            for (c, m) in &self.rows[a] {
                if *c as usize != a {
                    let o = times6(m, &x[*c as usize]);
                    left = std::array::from_fn(|i| left[i] - o[i]);
                }
            }
            x[a] = times6(&self.diagonal[a], &left);
        }
    }

    /**
     * The next level up: groups of eight of these, by the octree, of a
     * piece each, or of any once `whole`, each moving as one rigid thing;
     * and of each of these, its group.
     */
    fn coarser(&self, h: f64, level: u32, whole: bool) -> (Level, Vec<u32>) {
        let mut index: FastMap<([i64; 3], Option<u32>), u32> = FastMap::default();
        let (mut cube, mut piece) = (Vec::new(), Vec::new());
        let group: Vec<u32> = (0..self.cube.len())
            .map(|a| {
                let up = (self.cube[a].map(|v| v >> 1), self.piece[a].filter(|_| !whole));
                *index.entry(up).or_insert_with(|| {
                    cube.push(up.0);
                    piece.push(up.1);
                    cube.len() as u32 - 1
                })
            })
            .collect();
        let middle: Vec<V3> = cube.iter().map(|c| middle_of(*c, level, h)).collect();
        let moved: Vec<M6> = (0..self.cube.len()).map(|a| carried(sub(self.middle[a], middle[group[a] as usize]))).collect();
        let mut pairs: FastMap<(u32, u32), M6> = FastMap::default();
        for (a, row) in self.rows.iter().enumerate() {
            let ta = transposed6(&moved[a]);
            for (b, m) in row {
                let block = product6(&ta, &product6(m, &moved[*b as usize]));
                let into = pairs.entry((group[a], group[*b as usize])).or_insert([[0.0; 6]; 6]);
                for i in 0..6 {
                    for j in 0..6 {
                        into[i][j] += block[i][j];
                    }
                }
            }
        }
        (Level::new(cube, piece, middle, pairs), group)
    }
}

/** The middle of the cube `c` of the octree at `level` over the sites, m: level 0 a site. */
fn middle_of(c: [i64; 3], level: u32, h: f64) -> V3 {
    let n = (1i64 << level) as f64;
    c.map(|v| (v as f64 * n + (n - 1.0) / 2.0) * h)
}

/**
 * The levels over the sites: of each site its group at the first; then
 * each level, of each group its group at the next; the coarsest solved
 * at once, its matrix in full, eliminated.
 */
struct Levels {
    group: Vec<u32>,
    levels: Vec<Level>,
    up: Vec<Vec<u32>>,
    coarsest: Vec<Vec<f64>>,
    pivots: Vec<usize>,
}

impl Levels {
    /** `b` restricted from the sites to the first level's groups: the force on each and its moment about its middle. */
    fn gather(&self, system: &System, r: &[V3]) -> Vec<V6> {
        let first = &self.levels[0];
        let mut b = vec![[0.0; 6]; first.cube.len()];
        for (i, &g) in self.group.iter().enumerate() {
            let arm = sub(system.at(i), first.middle[g as usize]);
            let moment = cross(arm, r[i]);
            let into = &mut b[g as usize];
            for k in 0..3 {
                into[k] += r[i][k];
                into[3 + k] += moment[k];
            }
        }
        b
    }

    /** The first level's motions at the sites. */
    fn spread(&self, system: &System, x: &[V6]) -> Vec<V3> {
        let first = &self.levels[0];
        (0..self.group.len())
            .map(|i| {
                let g = self.group[i] as usize;
                let arm = sub(system.at(i), first.middle[g]);
                let m = &x[g];
                system.keep(i, add([m[0], m[1], m[2]], cross([m[3], m[4], m[5]], arm)))
            })
            .collect()
    }

    /** A cycle from level `l` up and back: what it finds solves `a x = b` there, nearly. */
    fn cycle(&self, l: usize, b: &[V6]) -> Vec<V6> {
        let level = &self.levels[l];
        if l + 1 == self.levels.len() {
            return self.direct(b);
        }
        let mut x = vec![[0.0; 6]; b.len()];
        level.sweep(&mut x, b, false);
        let ax = level.apply(&x);
        let up = &self.up[l];
        let next = &self.levels[l + 1];
        let mut rc = vec![[0.0; 6]; next.cube.len()];
        for a in 0..b.len() {
            let g = up[a] as usize;
            let left: V6 = std::array::from_fn(|k| b[a][k] - ax[a][k]);
            let t = transposed6(&carried(sub(level.middle[a], next.middle[g])));
            let o = times6(&t, &left);
            for k in 0..6 {
                rc[g][k] += o[k];
            }
        }
        let xc = self.cycle(l + 1, &rc);
        for a in 0..b.len() {
            let g = up[a] as usize;
            let o = times6(&carried(sub(level.middle[a], next.middle[g])), &xc[g]);
            for k in 0..6 {
                x[a][k] += o[k];
            }
        }
        level.sweep(&mut x, b, true);
        x
    }

    /** The coarsest level's matrix in full, eliminated (with partial pivoting), a little added along what it does not resist. */
    fn eliminate(level: &Level) -> (Vec<Vec<f64>>, Vec<usize>) {
        let n = 6 * level.cube.len();
        let mut a = vec![vec![0.0; n]; n];
        for (r, row) in level.rows.iter().enumerate() {
            for (c, m) in row {
                for i in 0..6 {
                    for j in 0..6 {
                        a[6 * r + i][6 * *c as usize + j] = m[i][j];
                    }
                }
            }
        }
        let most = (0..n).map(|i| a[i][i].abs()).fold(0.0, f64::max).max(1e-300);
        for i in 0..n {
            a[i][i] += 1e-9 * most;
        }
        let mut pivots = vec![0; n];
        for c in 0..n {
            let p = (c..n).max_by(|&x, &y| a[x][c].abs().total_cmp(&a[y][c].abs())).expect("a row");
            a.swap(c, p);
            pivots[c] = p;
            for r in c + 1..n {
                let f = a[r][c] / a[c][c];
                a[r][c] = f;
                for k in c + 1..n {
                    a[r][k] -= f * a[c][k];
                }
            }
        }
        (a, pivots)
    }

    fn direct(&self, b: &[V6]) -> Vec<V6> {
        let a = &self.coarsest;
        let n = a.len();
        let mut x: Vec<f64> = b.iter().flatten().copied().collect();
        for c in 0..n {
            x.swap(c, self.pivots[c]);
        }
        for c in 0..n {
            for r in c + 1..n {
                x[r] -= a[r][c] * x[c];
            }
        }
        for c in (0..n).rev() {
            x[c] = (x[c] - (c + 1..n).map(|k| a[c][k] * x[k]).sum::<f64>()) / a[c][c];
        }
        x.chunks(6).map(|c| std::array::from_fn(|k| c[k])).collect()
    }
}

impl System<'_> {
    /** Where the site `i` is, m. */
    fn at(&self, i: usize) -> V3 {
        self.site[i].map(|v| v as f64 * self.h)
    }

    /** What of `v` at the site `i` is left as it is held. */
    fn keep(&self, i: usize, v: V3) -> V3 {
        if self.still[i] { [0.0; 3] } else { v }
    }

    /** How far the point `p` reaches, if a point: what stands still reaches none. */
    fn reach(&self, p: Option<u32>) -> Option<&Reach> {
        p.map(|p| &self.reach[p as usize])
    }

    /** Whether the site `i` does not move at all. */
    fn still(&self, i: usize) -> bool {
        self.still[i]
    }

    /** What a speed `u` at the sites is resisted by: their mass, and how stiff the matter between them is, held a step. */
    pub fn apply(&self, u: &[V3], out: &mut [V3]) {
        for i in 0..u.len() {
            out[i] = scale(u[i], self.mass[i]);
        }
        let (d, dt) = (4.0 / (self.h * self.h), self.dt);
        let along = |r: Option<&Reach>| r.map_or([0.0; 3], |r| r.motion(u, d).0);
        for m in self.meets {
            let (p, q) = (self.reach(Some(m.p)), self.reach(m.q));
            let push = resisted(m.out, m.held, m.drag, sub(along(p), along(q)));
            for (r, way) in [(p, 1.0), (q, -1.0)] {
                let Some(r) = r else { continue };
                for k in 0..27 {
                    let i = r.at[k] as usize;
                    out[i] = add(out[i], scale(push, way * r.w[k]));
                }
            }
        }
        for ((p, r), &[mu2, lambda]) in self.points.iter().zip(self.reach).zip(self.stiff) {
            if mu2 == 0.0 && lambda == 0.0 {
                continue;
            }
            let (along, g) = r.motion(u, d);
            let tau = plus(&scaled(&sym(&g), mu2), &scaled(&ID, lambda * trace(&g)));
            let held = hourglass(p, mu2 + lambda, d, dt);
            for k in 0..27 {
                let i = r.at[k] as usize;
                out[i] = add(out[i], scale(times(&tau, r.d[k]), p.volume * r.w[k] * d * dt * dt));
                let off = sub(u[i], add(along, times(&g, r.d[k])));
                out[i] = add(out[i], scale(off, held * r.w[k]));
            }
        }
    }

    /** Each site's own part of `apply`, along each axis. */
    fn diagonal(&self) -> Vec<V3> {
        let mut diagonal: Vec<V3> = self.mass.iter().map(|&m| [m; 3]).collect();
        for m in self.meets {
            for r in [self.reach(Some(m.p)), self.reach(m.q)].into_iter().flatten() {
                for k in 0..27 {
                    let i = r.at[k] as usize;
                    for a in 0..3 {
                        diagonal[i][a] += r.w[k] * r.w[k] * (m.held * m.out[a] * m.out[a] + m.drag * (1.0 - m.out[a] * m.out[a]));
                    }
                }
            }
        }
        let (d, dt) = (4.0 / (self.h * self.h), self.dt);
        for ((p, r), &[mu2, lambda]) in self.points.iter().zip(self.reach).zip(self.stiff) {
            let held = hourglass(p, mu2 + lambda, d, dt);
            for k in 0..27 {
                let g = scale(r.d[k], r.w[k] * d);
                let i = r.at[k] as usize;
                for a in 0..3 {
                    diagonal[i][a] += p.volume * dt * dt * (mu2 / 2.0 * (dot(g, g) + g[a] * g[a]) + lambda * g[a] * g[a]);
                    diagonal[i][a] += held * r.w[k] * (1.0 - r.w[k] - r.d[k][a] * g[a]);
                }
            }
        }
        diagonal.iter().map(|d| d.map(|v| v.max(1e-300))).collect()
    }

    /**
     * The levels: the sites in cubes of eight, each moving as a rigid
     * thing, what resists it gathered from the points' stiffness and the
     * sites' mass under those motions; then cubes of those, up the
     * octree, till few are left or they no longer join.
     */
    fn levels(&self) -> Levels {
        let (h, d, dt) = (self.h, 4.0 / (self.h * self.h), self.dt);
        let mut index: FastMap<([i64; 3], u32), u32> = FastMap::default();
        let (mut cube, mut piece) = (Vec::new(), Vec::new());
        let group: Vec<u32> = (0..self.site.len())
            .map(|i| {
                let up = (self.site[i].map(|v| v >> 1), self.piece[i]);
                *index.entry(up).or_insert_with(|| {
                    cube.push(up.0);
                    piece.push(Some(up.1));
                    cube.len() as u32 - 1
                })
            })
            .collect();
        let middle: Vec<V3> = cube.iter().map(|c| middle_of(*c, 1, h)).collect();
        // How each motion of its group moves a site, as it is held.
        let motions = |i: usize| -> [V3; 6] {
            let m = carried(sub(self.at(i), middle[group[i] as usize]));
            std::array::from_fn(|c| self.keep(i, [m[0][c], m[1][c], m[2][c]]))
        };
        let mut pairs: FastMap<(u32, u32), M6> = FastMap::default();
        // Where pieces meet, what holds them apart and drags them, under the motions of the groups each point is moved by.
        let alongs = |r: Option<&Reach>| -> Vec<(u32, [V3; 6])> {
            let mut by: Vec<(u32, [V3; 6])> = Vec::with_capacity(8);
            let Some(r) = r else { return by };
            for k in (0..27).filter(|&k| !self.still(r.at[k] as usize)) {
                let i = r.at[k] as usize;
                let slot = by.iter().position(|(g, _)| *g == group[i]).unwrap_or_else(|| {
                    by.push((group[i], [[0.0; 3]; 6]));
                    by.len() - 1
                });
                for (m, u) in motions(i).into_iter().enumerate() {
                    by[slot].1[m] = add(by[slot].1[m], scale(u, r.w[k]));
                }
            }
            by
        };
        for m in self.meets {
            let (p, q) = (alongs(self.reach(Some(m.p))), alongs(self.reach(m.q)));
            let moved: Vec<(u32, [V3; 6], f64)> = p.iter().map(|&(g, u)| (g, u, 1.0)).chain(q.iter().map(|&(g, u)| (g, u, -1.0))).collect();
            for &(ga, ua, sa) in &moved {
                for &(gb, ub, sb) in &moved {
                    let into = pairs.entry((ga, gb)).or_insert([[0.0; 6]; 6]);
                    for r in 0..6 {
                        for c in 0..6 {
                            into[r][c] += sa * sb * dot(ua[r], resisted(m.out, m.held, m.drag, ub[c]));
                        }
                    }
                }
            }
        }
        for i in (0..self.site.len()).filter(|&i| !self.still(i)) {
            let u = motions(i);
            let into = pairs.entry((group[i], group[i])).or_insert([[0.0; 6]; 6]);
            for r in 0..6 {
                for c in 0..6 {
                    into[r][c] += self.mass[i] * dot(u[r], u[c]);
                }
            }
        }
        // Each point's stiffness, under its groups' motions: what it strains as each moves along or about each axis.
        for ((p, r), &[mu2, lambda]) in self.points.iter().zip(self.reach).zip(self.stiff) {
            if mu2 == 0.0 && lambda == 0.0 {
                continue;
            }
            let mut groups: Vec<u32> = Vec::with_capacity(8);
            let mut strains: Vec<[M3; 6]> = Vec::with_capacity(8);
            // Of each group, how its motions move the point along with them, and the sites they move, as the point weighs
            // them, by each pair of its motions.
            let mut alongs: Vec<[V3; 6]> = Vec::with_capacity(8);
            let mut own: Vec<M6> = Vec::with_capacity(8);
            for k in 0..27 {
                let i = r.at[k] as usize;
                if self.still(i) {
                    continue;
                }
                let g = group[i];
                let slot = groups.iter().position(|&x| x == g).unwrap_or_else(|| {
                    groups.push(g);
                    strains.push([ZERO; 6]);
                    alongs.push([[0.0; 3]; 6]);
                    own.push([[0.0; 6]; 6]);
                    groups.len() - 1
                });
                let grad = scale(r.d[k], r.w[k] * d);
                let moved = motions(i);
                for (m, u) in moved.into_iter().enumerate() {
                    strains[slot][m] = plus(&strains[slot][m], &outer(u, grad));
                    alongs[slot][m] = add(alongs[slot][m], scale(u, r.w[k]));
                }
                for a in 0..6 {
                    for b in 0..6 {
                        own[slot][a][b] += r.w[k] * dot(moved[a], moved[b]);
                    }
                }
            }
            // What the hourglass holds of a pair of motions: the sites they move, less as much as moves along with the
            // point or strains it (a site is of one group, and what the point weighs is as affine as it is).
            let held = hourglass(p, mu2 + lambda, d, dt);
            let symmetric: Vec<[(M3, f64); 6]> = strains.iter().map(|e| e.map(|e| (sym(&e), trace(&e)))).collect();
            let k = p.volume * dt * dt;
            for (a, ea) in symmetric.iter().enumerate() {
                for (b, eb) in symmetric.iter().enumerate() {
                    let into = pairs.entry((groups[a], groups[b])).or_insert([[0.0; 6]; 6]);
                    for i in 0..6 {
                        for j in 0..6 {
                            into[i][j] += k * (mu2 * inner(&ea[i].0, &eb[j].0) + lambda * ea[i].1 * eb[j].1);
                            let mut hourglass = -dot(alongs[a][i], alongs[b][j]) - inner(&strains[a][i], &strains[b][j]) / d;
                            if a == b {
                                hourglass += own[a][i][j];
                            }
                            into[i][j] += held * hourglass;
                        }
                    }
                }
            }
        }
        let mut levels = vec![Level::new(cube, piece, middle, pairs)];
        let mut up = Vec::new();
        // Up the octree, a piece's groups apart from another's while that makes fewer; then all as one.
        let mut whole = false;
        while levels.last().expect("a level").cube.len() > FEWEST {
            let last = levels.last().expect("a level");
            let (next, groups) = last.coarser(h, levels.len() as u32 + 1, whole);
            if next.cube.len() == last.cube.len() && !whole {
                whole = true;
                continue;
            }
            levels.push(next);
            up.push(groups);
        }
        let (coarsest, pivots) = Levels::eliminate(levels.last().expect("a level"));
        Levels { group, levels, up, coarsest, pivots }
    }

    /**
     * The speeds `v` at which `apply` gives `b`, each site kept as it is
     * held: by conjugate gradients, what the sites are held to kept out
     * of every round (Baraff and Witkin), each round going by a cycle
     * over the levels, from `v` as it is. The rounds it took.
     */
    pub fn solve(&self, b: &[V3], v: &mut [V3], enough: f64, stiffest: &mut f64) -> usize {
        let n = v.len();
        let diagonal = self.diagonal();
        let levels = self.levels();
        // How far a round of smoothing at the sites may go: as far as their stiffest motion lets it, found by its powers,
        // once a step: how the sites are held changes it little.
        if *stiffest == 0.0 {
            let mut x: Vec<V3> = (0..n).map(|i| self.keep(i, [1.0, 0.7, 0.3].map(|c| c * (1.0 + (i % 7) as f64)))).collect();
            let mut ax = vec![[0.0; 3]; n];
            for _ in 0..16 {
                self.apply(&x, &mut ax);
                let y: Vec<V3> = (0..n).map(|i| self.keep(i, std::array::from_fn(|a| ax[i][a] / diagonal[i][a]))).collect();
                let size = |z: &[V3]| z.iter().map(|z| dot(*z, *z)).sum::<f64>().sqrt();
                *stiffest = size(&y) / size(&x).max(1e-300);
                x = y.iter().map(|y| scale(*y, 1.0 / stiffest.max(1e-300))).collect();
            }
        }
        let omega = SMOOTH / *stiffest;
        let smooth = |r: &[V3], x: &mut [V3]| {
            for i in 0..n {
                x[i] = add(x[i], self.keep(i, std::array::from_fn(|a| omega * r[i][a] / diagonal[i][a])));
            }
        };
        let mut scratch = vec![[0.0; 3]; n];
        let mut precondition = |r: &[V3]| -> Vec<V3> {
            let mut x = vec![[0.0; 3]; n];
            smooth(r, &mut x);
            self.apply(&x, &mut scratch);
            let left: Vec<V3> = (0..n).map(|i| self.keep(i, sub(r[i], scratch[i]))).collect();
            let found = levels.cycle(0, &levels.gather(self, &left));
            for (x, s) in x.iter_mut().zip(levels.spread(self, &found)) {
                *x = add(*x, s);
            }
            self.apply(&x, &mut scratch);
            let left: Vec<V3> = (0..n).map(|i| self.keep(i, sub(r[i], scratch[i]))).collect();
            smooth(&left, &mut x);
            x
        };
        let mut av = vec![[0.0; 3]; n];
        self.apply(v, &mut av);
        let mut r: Vec<V3> = (0..n).map(|i| self.keep(i, sub(b[i], av[i]))).collect();
        let mut z = precondition(&r);
        let mut p = z.clone();
        let mut rz: f64 = (0..n).map(|i| dot(r[i], z[i])).sum();
        let mut ap = vec![[0.0; 3]; n];
        for round in 0..ROUNDS {
            if (0..n).map(|i| dot(r[i], r[i])).sum::<f64>() <= enough || rz <= 0.0 {
                return round;
            }
            self.apply(&p, &mut ap);
            let alpha = rz / (0..n).map(|i| dot(p[i], self.keep(i, ap[i]))).sum::<f64>();
            for i in 0..n {
                v[i] = add(v[i], scale(p[i], alpha));
                r[i] = sub(r[i], scale(self.keep(i, ap[i]), alpha));
            }
            z = precondition(&r);
            let next: f64 = (0..n).map(|i| dot(r[i], z[i])).sum();
            for i in 0..n {
                p[i] = add(z[i], scale(p[i], next / rz));
            }
            rz = next;
        }
        ROUNDS
    }
}
