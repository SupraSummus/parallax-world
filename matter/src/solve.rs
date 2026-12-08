//! A step's speeds at the sites (`System::solve`): those at which their
//! mass and the matter between them, strained as the step would leave it,
//! balance what pushes them. By conjugate gradients, each round going by
//! a cycle over the octree (`Levels`): groups of sites, each moving as a
//! rigid thing, then groups of those, coarse to fine and back, so that
//! what is stiff and large moves at once, however fine its sites. A
//! group's stiffness is the finer level's under its motions (Galerkin),
//! not made anew, so it is never much softer than the matter in it: wood
//! is stiff enough that a cycle that is not finds nothing. A step keeps
//! its levels till what they were made of strays by more than `SLACK`.
//!
//! What resists the sites' speeds has one form: each site's heft
//! (`System::heft`), and of each point and each meet, what it measures of
//! the sites' motion (`Reach::motion`), resisted (`Resists::push`,
//! `resisting`), and pushed back with to the sites (`Reach::spread`).
//! Applied (`System::apply`) and its levels are made of that form; its
//! diagonal is that form worked out for a site alone. A test holds the
//! three to agree.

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

/** Groups at the coarsest level, at most: they are solved at once. */
const FEWEST: usize = 64;
/** Rounds of the finest level's smoothing are as long as this share of what its stiffest motion takes. */
const SMOOTH: f64 = 0.6;
/** Powers taken to find the stiffest motion; and from that the step before found. */
const POWERS: usize = 16;
const WARM: usize = 4;
/**
 * How far a point's or a meet's stiffness may stray, of the larger, from
 * what the levels were made of: they only lead the rounds, which apply it
 * as it is.
 */
const SLACK: f64 = 0.5;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= SLACK * a.abs().max(b.abs())
}

/**
 * How a point resists the sites' motion over a step, as stiff as it is:
 * the stress its strain bears, of twice its shear modulus and Lamé's first
 * parameter, each times its room and the step squared; and its hourglass,
 * how hard it holds the sites to its motion (`HOURGLASS`); the sites `d`
 * (4/h²) apart.
 */
#[derive(Clone, Copy)]
struct Resists {
    mu2: f64,
    lambda: f64,
    held: f64,
    d: f64,
}

impl Resists {
    /**
     * What the point pushes back with, its motion measured as `motion`
     * has it: the stress its strain bears; and its hourglass,
     * ½·held·Σ w|u − along − g·way|² over the sites it reaches,
     * less what the sites' heft holds of it (held·Σ w|u|²),
     * as the ways about a point add to nothing and spread as 1/d.
     */
    #[inline(always)]
    fn push(&self, (along, g): (V3, M3)) -> (V3, M3) {
        let stress = plus(&scaled(&sym(&g), self.mu2), &scaled(&ID, self.lambda * trace(&g)));
        (scale(along, -self.held), plus(&stress, &scaled(&g, -self.held / self.d)))
    }
}

/** What a meet resists of how fast its two go, the one less the other: their going into each other, held, and their sliding, dragged. */
fn resisting(m: &Meet) -> M3 {
    plus(&scaled(&ID, m.drag), &scaled(&outer(m.out, m.out), m.held - m.drag))
}

/**
 * What a step's solves keep from one to the next, as its sites are the
 * same: how far a round of smoothing may go; the first level's groups;
 * how stiff each point was and how each meet held as the levels were
 * made, and what those resist at the first level; the levels.
 */
#[derive(Default)]
pub(crate) struct Kept {
    stiffest: f64,
    /** The stiffest motion at the sites, as the step before found it where they were its sites too; then as this step finds it. */
    pub way: Vec<Option<V3>>,
    first: Option<First>,
    stiff: Vec<[f64; 2]>,
    met: Vec<Option<Meet>>,
    blocks: Vec<M6>,
    levels: Option<Levels>,
}

/**
 * The first level's groups, for a step: of each site its group; of each
 * group its cube, whose piece it moves and its middle; and which groups
 * a point or a meet joins it to, row by row (`start`), each row sorted.
 */
struct First {
    group: Vec<u32>,
    cube: Vec<[i64; 3]>,
    piece: Vec<Option<u32>>,
    middle: Vec<V3>,
    start: Vec<usize>,
    column: Vec<u32>,
}

impl First {
    /** Where the block of the groups `a` and `b` is. */
    fn block(&self, a: u32, b: u32) -> usize {
        let row = self.start[a as usize]..self.start[a as usize + 1];
        row.start + self.column[row].binary_search(&b).expect("groups joined")
    }
}

fn add6(into: &mut M6, m: &M6, by: f64) {
    for i in 0..6 {
        for j in 0..6 {
            into[i][j] += by * m[i][j];
        }
    }
}

/**
 * What a step's speeds at the sites are found from: the sites' speeds,
 * by number, the heft of each (`heft`), where it is and whose piece it
 * is; the points' reach, and how stiff each is and how much room it takes;
 * which sites are held still; where voxels of two pieces may meet, and
 * of each, whether they do and how hard; h, and the step, s.
 */
pub(crate) struct System<'a> {
    heft: Vec<f64>,
    site: &'a [[i64; 3]],
    piece: &'a [u32],
    reach: &'a [Reach],
    volume: &'a [f64],
    stiff: &'a [[f64; 2]],
    still: &'a [bool],
    meeting: &'a [Meet],
    meets: &'a [Option<Meet>],
    h: f64,
    dt: f64,
}

fn sym(a: &M3) -> M3 {
    std::array::from_fn(|i| std::array::from_fn(|j| 0.5 * (a[i][j] + a[j][i])))
}

#[inline(always)]
fn times6(m: &M6, x: &V6) -> V6 {
    m.map(|row| row[0] * x[0] + row[1] * x[1] + row[2] * x[2] + row[3] * x[3] + row[4] * x[4] + row[5] * x[5])
}

fn product6(a: &M6, b: &M6) -> M6 {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..6).map(|k| a[r][k] * b[k][c]).sum()))
}

fn transposed6(a: &M6) -> M6 {
    std::array::from_fn(|r| std::array::from_fn(|c| a[c][r]))
}

/** How a group's motion `x` (along, then about) moves what is `r` from its middle. */
fn carry(r: V3, x: &V6) -> V6 {
    let about = [x[3], x[4], x[5]];
    let along = add([x[0], x[1], x[2]], cross(about, r));
    [along[0], along[1], along[2], about[0], about[1], about[2]]
}

/** What `y`, pushing what is `r` from a group's middle, pushes the group with: `carry` transposed, a force and its moment. */
fn gathered(r: V3, y: &V6) -> V6 {
    let along = [y[0], y[1], y[2]];
    let about = add([y[3], y[4], y[5]], cross(r, along));
    [along[0], along[1], along[2], about[0], about[1], about[2]]
}

/** `carry` as a matrix: by columns, what each of a group's six motions moves. */
fn carried(r: V3) -> M6 {
    transposed6(&std::array::from_fn(|c| carry(r, &std::array::from_fn(|k| f64::from(u8::from(k == c))))))
}

/**
 * A matrix in full, row by row, `n` across, eliminated (with partial
 * pivoting), a little added along what it does not resist: what solves
 * it for any right side.
 */
struct Lu {
    a: Vec<f64>,
    pivots: Vec<usize>,
}

impl Lu {
    fn new(mut a: Vec<f64>, n: usize) -> Lu {
        let most = (0..n).map(|i| a[i * n + i].abs()).fold(0.0, f64::max).max(1e-300);
        for i in 0..n {
            a[i * n + i] += 1e-9 * most;
        }
        let mut pivots = vec![0; n];
        for c in 0..n {
            let p = (c..n).max_by(|&x, &y| a[x * n + c].abs().total_cmp(&a[y * n + c].abs())).expect("a row");
            if p != c {
                let (top, bottom) = a.split_at_mut(p * n);
                top[c * n..][..n].swap_with_slice(&mut bottom[..n]);
            }
            pivots[c] = p;
            let (top, rest) = a.split_at_mut((c + 1) * n);
            let pivot = &top[c * n..];
            for row in rest.chunks_exact_mut(n) {
                let f = row[c] / pivot[c];
                row[c] = f;
                for (x, y) in row[c + 1..].iter_mut().zip(&pivot[c + 1..]) {
                    *x -= f * y;
                }
            }
        }
        Lu { a, pivots }
    }

    /** `x` where the matrix times it is `x` as it was. */
    fn solve(&self, x: &mut [f64]) {
        let (a, n) = (&self.a, self.pivots.len());
        for c in 0..n {
            x.swap(c, self.pivots[c]);
        }
        for c in 0..n {
            for r in c + 1..n {
                x[r] -= a[r * n + c] * x[c];
            }
        }
        for c in (0..n).rev() {
            let row = &a[c * n..][..n];
            x[c] = (x[c] - (c + 1..n).map(|k| row[k] * x[k]).sum::<f64>()) / row[c];
        }
    }
}

/** `a`'s inverse, as `Lu` solves it. */
fn inverse(a: &M6) -> M6 {
    let lu = Lu::new(a.as_flattened().to_vec(), 6);
    let columns: M6 = std::array::from_fn(|c| {
        let mut x: V6 = std::array::from_fn(|k| f64::from(u8::from(k == c)));
        lu.solve(&mut x);
        x
    });
    transposed6(&columns)
}

/**
 * The groups whose sites a point weighs, or two that meet, at most eight
 * each: of each group, what the point measures of each of its motions
 * (`Reach::motion`), how fast it goes and how that changes across it.
 */
#[derive(Default)]
struct Slots {
    n: usize,
    group: [u32; 16],
    measured: [[(V3, M3); 6]; 16],
}

impl Slots {
    fn clear(&mut self) {
        self.n = 0;
    }

    /** A site of the group `g`, which its motions move as `moved`, weighed `w`, the way to it `way`; the sites `d` apart. */
    fn add(&mut self, g: u32, moved: &[V3; 6], w: f64, way: V3, d: f64) {
        let s = self.group[..self.n].iter().position(|&x| x == g).unwrap_or_else(|| {
            let s = self.n;
            (self.group[s], self.measured[s]) = (g, [([0.0; 3], ZERO); 6]);
            self.n += 1;
            s
        });
        for (m, &u) in moved.iter().enumerate() {
            let (along, c) = &mut self.measured[s][m];
            let (a, g) = measured(u, w, way, d);
            (*along, *c) = (add(*along, a), plus(c, &g));
        }
    }

    /**
     * Into the first level's blocks, what resists each two motions of the
     * groups, as `columns` has each (six to a group), what pushes back as
     * it moves and what it moves, as numbers: the one's push times the
     * other's motion, summed, as much as the other's push times the one's.
     */
    fn scatter(&self, first: &First, blocks: &mut [M6], columns: &[([f64; 12], [f64; 12]); 48]) {
        for a in 0..self.n {
            for b in a..self.n {
                let block: M6 = std::array::from_fn(|i| {
                    let push = &columns[6 * a + i].0;
                    std::array::from_fn(|j| {
                        let moved = &columns[6 * b + j].1;
                        (0..12).fold(0.0, |s, k| s + push[k] * moved[k])
                    })
                });
                add6(&mut blocks[first.block(self.group[a], self.group[b])], &block, 1.0);
                if a != b {
                    add6(&mut blocks[first.block(self.group[b], self.group[a])], &transposed6(&block), 1.0);
                }
            }
        }
    }

    /**
     * What a meet resisting `r` adds, between the groups of the two sides,
     * `self` the first's and `other` the second's: less the one's motion
     * resisted times the other's, each way.
     */
    fn across(&self, other: &Slots, r: &M3, first: &First, blocks: &mut [M6]) {
        for a in 0..self.n {
            for b in 0..other.n {
                let block: M6 =
                    std::array::from_fn(|i| std::array::from_fn(|j| -dot(times(r, self.measured[a][i].0), other.measured[b][j].0)));
                add6(&mut blocks[first.block(self.group[a], other.group[b])], &block, 1.0);
                add6(&mut blocks[first.block(other.group[b], self.group[a])], &transposed6(&block), 1.0);
            }
        }
    }
}

/** A motion and how it changes across a point, as twelve numbers. */
fn numbers((along, c): (V3, M3)) -> [f64; 12] {
    let mut numbers = [0.0; 12];
    numbers[..3].copy_from_slice(&along);
    numbers[3..].copy_from_slice(c.as_flattened());
    numbers
}

/**
 * The groups of one level: each one's cube, and whose piece it moves, or
 * none's; its middle, m; and what resists its motion, by the groups it is
 * joined to, row by row (`start`): of each, its number and the block.
 */
struct Level {
    cube: Vec<[i64; 3]>,
    piece: Vec<Option<u32>>,
    middle: Vec<V3>,
    start: Vec<usize>,
    column: Vec<u32>,
    block: Vec<M6>,
    diagonal: Vec<M6>,
}

impl Level {
    /** A level of groups, of `cube` and `piece`, at the given middles, their matrix row by row. */
    fn new(cube: Vec<[i64; 3]>, piece: Vec<Option<u32>>, middle: Vec<V3>, start: Vec<usize>, column: Vec<u32>, block: Vec<M6>) -> Level {
        let diagonal = (0..cube.len())
            .map(|a| {
                let row = start[a]..start[a + 1];
                inverse(&column[row.clone()].iter().position(|&b| b as usize == a).map_or([[0.0; 6]; 6], |k| block[row.start + k]))
            })
            .collect();
        Level { cube, piece, middle, start, column, block, diagonal }
    }

    /** Of the group `a`, each group it is joined to and the block. */
    fn row(&self, a: usize) -> impl Iterator<Item = (usize, &M6)> {
        let row = self.start[a]..self.start[a + 1];
        self.column[row.clone()].iter().map(|&b| b as usize).zip(&self.block[row])
    }

    fn apply(&self, x: &[V6]) -> Vec<V6> {
        (0..self.cube.len()).map(|a| self.row(a).fold([0.0; 6], |s, (b, m)| std::array::from_fn(|k| s[k] + times6(m, &x[b])[k]))).collect()
    }

    /** A sweep of Gauss and Seidel over the groups, one way or back, towards `a x = b`. */
    fn sweep(&self, x: &mut [V6], b: &[V6], back: bool) {
        let n = self.cube.len();
        for k in 0..n {
            let a = if back { n - 1 - k } else { k };
            let mut left = b[a];
            for (c, m) in self.row(a) {
                if c != a {
                    let o = times6(m, &x[c]);
                    left = std::array::from_fn(|i| left[i] - o[i]);
                }
            }
            x[a] = times6(&self.diagonal[a], &left);
        }
    }

    /** The whole matrix, row by row, eliminated. */
    fn eliminated(&self) -> Lu {
        let n = 6 * self.cube.len();
        let mut a = vec![0.0; n * n];
        for r in 0..self.cube.len() {
            for (c, m) in self.row(r) {
                for i in 0..6 {
                    a[(6 * r + i) * n + 6 * c..][..6].copy_from_slice(&m[i]);
                }
            }
        }
        Lu::new(a, n)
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
        // Row by row, each group's blocks by the group they join it to, few enough to look through.
        let mut rows: Vec<Vec<(u32, M6)>> = vec![Vec::new(); cube.len()];
        for a in 0..self.cube.len() {
            let ta = transposed6(&moved[a]);
            let row = &mut rows[group[a] as usize];
            for (b, m) in self.row(a) {
                let block = product6(&ta, &product6(m, &moved[b]));
                match row.iter_mut().find(|(c, _)| *c == group[b]) {
                    Some((_, into)) => add6(into, &block, 1.0),
                    None => row.push((group[b], block)),
                }
            }
        }
        let mut start = vec![0];
        let (mut column, mut block) = (Vec::new(), Vec::new());
        for mut row in rows {
            row.sort_unstable_by_key(|(c, _)| *c);
            column.extend(row.iter().map(|(c, _)| *c));
            block.extend(row.iter().map(|(_, m)| *m));
            start.push(column.len());
        }
        (Level::new(cube, piece, middle, start, column, block), group)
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
    coarsest: Lu,
}

impl Levels {
    /** `r` at the sites, as it pushes the first level's groups (`gathered`). */
    fn gather(&self, system: &System, r: &[V3]) -> Vec<V6> {
        let first = &self.levels[0];
        let mut b = vec![[0.0; 6]; first.cube.len()];
        for (i, &g) in self.group.iter().enumerate() {
            let o = gathered(sub(system.at(i), first.middle[g as usize]), &[r[i][0], r[i][1], r[i][2], 0.0, 0.0, 0.0]);
            let into = &mut b[g as usize];
            *into = std::array::from_fn(|k| into[k] + o[k]);
        }
        b
    }

    /** The first level's motions at the sites (`carry`), as each is held. */
    fn spread(&self, system: &System, x: &[V6]) -> Vec<V3> {
        let first = &self.levels[0];
        (0..self.group.len())
            .map(|i| {
                let g = self.group[i] as usize;
                let m = carry(sub(system.at(i), first.middle[g]), &x[g]);
                system.keep(i, [m[0], m[1], m[2]])
            })
            .collect()
    }

    /** A cycle from level `l` up and back: what it finds solves `a x = b` there, nearly. */
    fn cycle(&self, l: usize, b: &[V6]) -> Vec<V6> {
        if l + 1 == self.levels.len() {
            let mut x: Vec<f64> = b.iter().flatten().copied().collect();
            self.coarsest.solve(&mut x);
            return x.chunks(6).map(|c| std::array::from_fn(|k| c[k])).collect();
        }
        let level = &self.levels[l];
        let mut x = vec![[0.0; 6]; b.len()];
        level.sweep(&mut x, b, false);
        let ax = level.apply(&x);
        let up = &self.up[l];
        let next = &self.levels[l + 1];
        let mut rc = vec![[0.0; 6]; next.cube.len()];
        for a in 0..b.len() {
            let g = up[a] as usize;
            let left: V6 = std::array::from_fn(|k| b[a][k] - ax[a][k]);
            let o = gathered(sub(level.middle[a], next.middle[g]), &left);
            rc[g] = std::array::from_fn(|k| rc[g][k] + o[k]);
        }
        let xc = self.cycle(l + 1, &rc);
        for a in 0..b.len() {
            let o = carry(sub(level.middle[a], next.middle[up[a] as usize]), &xc[up[a] as usize]);
            x[a] = std::array::from_fn(|k| x[a][k] + o[k]);
        }
        level.sweep(&mut x, b, true);
        x
    }
}

impl<'a> System<'a> {
    /**
     * The system, as the sites' mass, and the rest as it is told; each
     * site as hefty as its mass and as the points' hourglasses hold it to
     * rest, as each weighs it.
     */
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        mass: &[f64],
        site: &'a [[i64; 3]],
        piece: &'a [u32],
        reach: &'a [Reach],
        volume: &'a [f64],
        stiff: &'a [[f64; 2]],
        still: &'a [bool],
        meeting: &'a [Meet],
        meets: &'a [Option<Meet>],
        h: f64,
        dt: f64,
    ) -> System<'a> {
        let mut system = System { heft: mass.to_vec(), site, piece, reach, volume, stiff, still, meeting, meets, h, dt };
        for (p, r) in reach.iter().enumerate() {
            let held = system.resists(p, stiff[p]).held;
            r.each(|i, w, _| system.heft[i] += held * w);
        }
        system
    }

    /** The sites `d` apart: 4/h². */
    fn d(&self) -> f64 {
        4.0 / (self.h * self.h)
    }

    /** How the point `p` resists the sites' motion, were it as stiff as `[mu2, lambda]` (Pa). */
    fn resists(&self, p: usize, [mu2, lambda]: [f64; 2]) -> Resists {
        let (k, d) = (self.volume[p] * self.dt * self.dt, self.d());
        Resists { mu2: k * mu2, lambda: k * lambda, held: HOURGLASS * (mu2 + lambda) * k * d, d }
    }

    /** Where the site `i` is, m. */
    fn at(&self, i: usize) -> V3 {
        self.site[i].map(|v| v as f64 * self.h)
    }

    /** What of `v` at the site `i` is left as it is held. */
    fn keep(&self, i: usize, v: V3) -> V3 {
        if self.still[i] { [0.0; 3] } else { v }
    }

    /** What a speed `u` at the sites is resisted by: their heft, and the points and meets, held a step. */
    pub fn apply(&self, u: &[V3], out: &mut [V3]) {
        for i in 0..u.len() {
            out[i] = scale(u[i], self.heft[i]);
        }
        let d = self.d();
        for m in self.meets.iter().flatten() {
            let push = times(&resisting(m), m.by(self.reach, u));
            for (p, way) in m.sides() {
                self.reach[p as usize].spread((scale(push, way), ZERO), d, out);
            }
        }
        for (p, (r, &stiff)) in self.reach.iter().zip(self.stiff).enumerate() {
            if stiff != [0.0; 2] {
                r.spread(self.resists(p, stiff).push(r.motion(u, d)), d, out);
            }
        }
    }

    /** Each site's own part of `apply`, along each axis: what a speed at it alone is resisted by there. */
    fn diagonal(&self) -> Vec<V3> {
        let mut diagonal: Vec<V3> = self.heft.iter().map(|&m| [m; 3]).collect();
        let d = self.d();
        for m in self.meets.iter().flatten() {
            let r = resisting(m);
            for (p, _) in m.sides() {
                self.reach[p as usize].each(|i, w, _| {
                    for a in 0..3 {
                        diagonal[i][a] += w * w * r[a][a];
                    }
                });
            }
        }
        // A speed along `a` at a site moves the point `w` and changes across it as w·d·way, along `a`: what
        // `Resists::push` makes of that, times it, is this.
        for (p, (r, &stiff)) in self.reach.iter().zip(self.stiff).enumerate() {
            let Resists { mu2, lambda, held, .. } = self.resists(p, stiff);
            r.each(|i, w, way| {
                let far = dot(way, way);
                for a in 0..3 {
                    let along = way[a] * way[a];
                    diagonal[i][a] += w * w * (d * d * (0.5 * mu2 * (far + along) + lambda * along) - held * (1.0 + d * far));
                }
            });
        }
        diagonal.iter().map(|d| d.map(|v| v.max(1e-300))).collect()
    }

    /**
     * The first level's groups: the sites in cubes of eight, of a piece
     * each; and which a point joins, or a meet that may be.
     */
    fn first(&self) -> First {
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
        let middle: Vec<V3> = cube.iter().map(|c| middle_of(*c, 1, self.h)).collect();
        // Of each point, or each meet, the groups whose sites it weighs, joined to each other: few to a row, looked through.
        // A group of sites all held still is joined to none, not even itself: nothing it does moves anything.
        let mut rows: Vec<Vec<u32>> = vec![Vec::new(); cube.len()];
        let mut groups = Vec::new();
        let mut join = |groups: &[u32]| {
            for &a in groups {
                for &b in groups {
                    if !rows[a as usize].contains(&b) {
                        rows[a as usize].push(b);
                    }
                }
            }
        };
        let weighs = |p: u32, groups: &mut Vec<u32>| {
            self.reach[p as usize].each(|i, _, _| {
                if !self.still[i] && !groups.contains(&group[i]) {
                    groups.push(group[i]);
                }
            })
        };
        for p in 0..self.reach.len() as u32 {
            groups.clear();
            weighs(p, &mut groups);
            join(&groups);
        }
        for m in self.meeting.iter().filter(|m| m.q.is_some()) {
            groups.clear();
            for (p, _) in m.sides() {
                weighs(p, &mut groups);
            }
            join(&groups);
        }
        let mut start = vec![0];
        let mut column = Vec::new();
        for mut row in rows {
            row.sort_unstable();
            column.extend(row);
            start.push(column.len());
        }
        First { group, cube, piece, middle, start, column }
    }

    /** How each motion of its first-level group moves the site `i`, as it is held. */
    fn motions(&self, first: &First, i: usize) -> [V3; 6] {
        let m = carried(sub(self.at(i), first.middle[first.group[i] as usize]));
        std::array::from_fn(|c| self.keep(i, [m[0][c], m[1][c], m[2][c]]))
    }

    /** Into `slots`, of each first-level group whose sites `r` weighs, what it measures of the group's motions. */
    fn measure(&self, first: &First, r: &Reach, slots: &mut Slots) {
        slots.clear();
        r.each(|i, w, way| {
            if !self.still[i] {
                slots.add(first.group[i], &self.motions(first, i), w, way, self.d());
            }
        })
    }

    /**
     * The levels: the sites in cubes of eight, each moving as a rigid
     * thing, what resists it gathered from the sites' heft and the points'
     * and meets' resistance under those motions; then cubes of those, up
     * the octree, till few are left or they no longer join. Kept from one
     * solve of a step to the next, and made again only once what they
     * were made of has strayed (`SLACK`).
     */
    fn levels<'k>(&self, kept: &'k mut Kept) -> &'k Levels {
        if kept.first.is_none() {
            let first = self.first();
            kept.blocks = vec![[[0.0; 6]; 6]; first.column.len()];
            kept.stiff = vec![[0.0; 2]; self.reach.len()];
            kept.met = vec![None; self.meets.len()];
            kept.first = Some(first);
        }
        if self.strayed(kept) || kept.levels.is_none() {
            kept.levels = Some(self.made(kept.first.as_ref().expect("the first level"), &kept.blocks));
        }
        kept.levels.as_ref().expect("the levels")
    }

    /**
     * Into what the points and meets resist at the first level, what of
     * that has strayed since: of each point whose stiffness has, and each
     * meet whose hold has, as much as it changed. Whether any had.
     */
    fn strayed(&self, kept: &mut Kept) -> bool {
        let Kept { first, stiff: was_stiff, met: was_met, blocks, .. } = kept;
        let first = first.as_ref().expect("the first level");
        let (mut slots, mut other) = (Slots::default(), Slots::default());
        // A meet that changed is added with the points it holds, what it resists of each as their own (`own`); and here
        // what it resists between the two.
        let mut again: Vec<bool> =
            self.stiff.iter().zip(was_stiff.iter()).map(|(s, was)| !near(s[0], was[0]) || !near(s[1], was[1])).collect();
        let mut own: FastMap<u32, M3> = FastMap::default();
        for (m, was) in self.meets.iter().zip(was_met.iter_mut()) {
            let alike = match (m, &was) {
                (Some(m), Some(w)) => near(m.held, w.held) && near(m.drag, w.drag),
                (m, w) => m.is_none() && w.is_none(),
            };
            if alike {
                continue;
            }
            let r = plus(&m.as_ref().map_or(ZERO, resisting), &scaled(&was.as_ref().map_or(ZERO, resisting), -1.0));
            let at = m.or(*was).expect("a meet");
            for (p, _) in at.sides() {
                again[p as usize] = true;
                let into = own.entry(p).or_insert(ZERO);
                *into = plus(into, &r);
            }
            if let Some(q) = at.q {
                self.measure(first, &self.reach[at.p as usize], &mut slots);
                self.measure(first, &self.reach[q as usize], &mut other);
                slots.across(&other, &r, first, blocks);
            }
            *was = *m;
        }
        let mut columns = [([0.0; 12], [0.0; 12]); 48];
        for p in (0..self.reach.len()).filter(|&p| again[p]) {
            let (stiff, was) = (self.stiff[p], &mut was_stiff[p]);
            let resists = self.resists(p, [stiff[0] - was[0], stiff[1] - was[1]]);
            *was = stiff;
            let meets = own.get(&(p as u32)).copied().unwrap_or(ZERO);
            self.measure(first, &self.reach[p], &mut slots);
            for c in 0..6 * slots.n {
                let measured = slots.measured[c / 6][c % 6];
                let (along, g) = resists.push(measured);
                columns[c] = (numbers((add(along, times(&meets, measured.0)), g)), numbers(measured));
            }
            slots.scatter(first, blocks, &columns);
        }
        again.contains(&true)
    }

    /** The levels, of what the points and meets resist at the first (`blocks`) and the sites' heft. */
    fn made(&self, first: &First, blocks: &[M6]) -> Levels {
        let mut blocks = blocks.to_vec();
        for i in (0..self.site.len()).filter(|&i| !self.still[i]) {
            let (u, g) = (self.motions(first, i), first.group[i]);
            let heft: M6 = std::array::from_fn(|r| std::array::from_fn(|c| dot(u[r], u[c])));
            add6(&mut blocks[first.block(g, g)], &heft, self.heft[i]);
        }
        let (cube, piece, middle) = (first.cube.clone(), first.piece.clone(), first.middle.clone());
        let mut levels = vec![Level::new(cube, piece, middle, first.start.clone(), first.column.clone(), blocks)];
        let mut up = Vec::new();
        // Up the octree, a piece's groups apart from another's while that makes fewer; then all as one.
        let mut whole = false;
        while levels.last().expect("a level").cube.len() > FEWEST {
            let last = levels.last().expect("a level");
            let (next, groups) = last.coarser(self.h, levels.len() as u32 + 1, whole);
            if next.cube.len() == last.cube.len() && !whole {
                whole = true;
                continue;
            }
            levels.push(next);
            up.push(groups);
        }
        let coarsest = levels.last().expect("a level").eliminated();
        Levels { group: first.group.clone(), levels, up, coarsest }
    }

    /**
     * The speeds `v` at which `apply` gives `b`, each site kept as it is
     * held: by conjugate gradients, what the sites are held to kept out
     * of every round (Baraff and Witkin), each round going by a cycle
     * over the levels, from `v` as it is. The rounds it took.
     */
    pub fn solve(&self, b: &[V3], v: &mut [V3], enough: f64, kept: &mut Kept) -> usize {
        let n = v.len();
        let mut av = vec![[0.0; 3]; n];
        self.apply(v, &mut av);
        let mut r: Vec<V3> = (0..n).map(|i| self.keep(i, sub(b[i], av[i]))).collect();
        let balanced = |r: &[V3]| (0..n).map(|i| dot(r[i], r[i])).sum::<f64>() <= enough;
        // As the last guess found them, they may do: then nothing is to be made of the levels.
        if balanced(&r) {
            return 0;
        }
        let diagonal = self.diagonal();
        // How far a round of smoothing at the sites may go: as far as their stiffest motion lets it, found by its powers,
        // once a step: how the sites are held changes it little.
        if kept.stiffest == 0.0 {
            // From the stiffest motion the step before found, where it found one: matter moves little in a step.
            kept.way.resize(n, None);
            let warm = kept.way.iter().filter(|w| w.is_some()).count() >= n - n / 10;
            let mut x: Vec<V3> =
                (0..n).map(|i| self.keep(i, kept.way[i].unwrap_or([1.0, 0.7, 0.3].map(|c| c * (1.0 + (i % 7) as f64))))).collect();
            let mut ax = vec![[0.0; 3]; n];
            for _ in 0..if warm { WARM } else { POWERS } {
                self.apply(&x, &mut ax);
                let y: Vec<V3> = (0..n).map(|i| self.keep(i, std::array::from_fn(|a| ax[i][a] / diagonal[i][a]))).collect();
                let size = |z: &[V3]| z.iter().map(|z| dot(*z, *z)).sum::<f64>().sqrt();
                kept.stiffest = size(&y) / size(&x).max(1e-300);
                x = y.iter().map(|y| scale(*y, 1.0 / kept.stiffest.max(1e-300))).collect();
            }
            kept.way = x.into_iter().map(Some).collect();
        }
        let omega = SMOOTH / kept.stiffest;
        let levels = self.levels(kept);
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
        let mut z = precondition(&r);
        let mut p = z.clone();
        let mut rz: f64 = (0..n).map(|i| dot(r[i], z[i])).sum();
        let mut ap = vec![[0.0; 3]; n];
        for round in 0..ROUNDS {
            if balanced(&r) || rz <= 0.0 {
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

#[cfg(test)]
mod tests {
    use super::*;

    /** Numbers that look random, the same every run. */
    fn any(k: usize) -> f64 {
        (k as f64 * 0.618_034).fract() - 0.5
    }

    /**
     * What `apply` resists, its diagonal and its levels are of one form,
     * so they agree, as the levels are kept and partly made again: on a
     * post on the ground, its top broken and sunk a little into the rest,
     * so that two pieces and what stands still meet.
     */
    #[test]
    fn the_levels_and_the_diagonal_are_what_apply_resists() {
        let size = 0.125;
        let mut field = Field::new(size, &[WOOD]);
        for x in -3..5 {
            for z in -3..5 {
                field.stand([x, -1, z], 0);
            }
        }
        for y in 0..8 {
            for (x, z) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                field.add([x, y, z], 0, 1.0, lattice::HOLDS_ALL, y == 0);
            }
        }
        for p in &mut field.points {
            p.x[1] -= if p.voxel[1] >= 4 { 0.02 } else { 0.01 } * size;
            p.broken = p.voxel[1] >= 4;
        }
        let (h, dt) = (field.spacing(), 0.01);
        let piece = pieces(&field.points, &field.index);
        let (grid, reach) = gather(&field.points, &piece, h, |p| (p.v, p.c));
        let still: Vec<bool> = (0..grid.site.len()).map(|i| field.held(grid.site[i], grid.anchored[i])).collect();
        let meeting = field.meeting(&piece, &vec![1e3; field.points.len()], dt);
        assert!(meeting.iter().any(|m| m.q.is_some()) && meeting.iter().any(|m| m.q.is_none()), "two pieces and the ground meet");
        let volume: Vec<f64> = field.points.iter().map(|p| p.volume).collect();
        let moduli = WOOD.moduli();
        let mut kept = Kept::default();
        // Made of one stiffness, then partly made again of another: some points stiffer, some meets let go.
        for again in [false, true] {
            let stiff: Vec<[f64; 2]> =
                (0..volume.len()).map(|p| [moduli.mu2, moduli.lambda].map(|s| if again && p % 3 == 0 { 3.0 * s } else { s })).collect();
            let meets: Vec<Option<Meet>> =
                (0..meeting.len()).map(|k| (!again || k % 4 != 0).then_some(Meet { drag: 0.3 * meeting[k].held, ..meeting[k] })).collect();
            let system = System::new(&grid.mass, &grid.site, &grid.piece, &reach, &volume, &stiff, &still, &meeting, &meets, h, dt);
            let n = grid.site.len();
            let resisted = |u: &[V3]| {
                let mut out = vec![[0.0; 3]; n];
                system.apply(u, &mut out);
                out
            };
            let dot_all = |a: &[V3], b: &[V3]| (0..n).map(|i| dot(a[i], b[i])).sum::<f64>();
            let (u, w): (Vec<V3>, Vec<V3>) =
                (0..n).map(|i| (std::array::from_fn(|a| any(3 * i + a)), std::array::from_fn(|a| any(7 * i + a + 1)))).unzip();
            let (au, aw) = (resisted(&u), resisted(&w));
            let close = |a: f64, b: f64| (a - b).abs() <= 1e-9 * a.abs().max(b.abs());
            assert!(close(dot_all(&w, &au), dot_all(&u, &aw)), "apply is symmetric");
            let diagonal = system.diagonal();
            for i in (0..n).step_by(7).filter(|&i| !still[i]) {
                let mut e = vec![[0.0; 3]; n];
                e[i][1] = 1.0;
                assert!(close(resisted(&e)[i][1], diagonal[i][1]), "the diagonal at site {i}");
            }
            let levels = system.levels(&mut kept);
            let first = &levels.levels[0];
            let x: Vec<V6> = (0..first.cube.len()).map(|g| std::array::from_fn(|k| any(6 * g + k))).collect();
            let at_sites = levels.spread(&system, &x);
            let ax = first.apply(&x);
            let by_groups = (0..x.len()).map(|g| (0..6).map(|k| x[g][k] * ax[g][k]).sum::<f64>()).sum::<f64>();
            assert!(close(by_groups, dot_all(&at_sites, &resisted(&at_sites))), "the first level, made again {again}");
        }
    }
}
