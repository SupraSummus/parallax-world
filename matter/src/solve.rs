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

/**
 * Groups at the coarsest level, at most: they are solved at once, their
 * matrix eliminated in full whenever the levels are made; a level more
 * costs a round less than that does.
 */
const FEWEST: usize = 8;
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

/** How hard a point holds the sites it reaches to its own motion, as stiff as `whole`, over a step: `k` its room times the step squared, the sites `d` (4/h²) apart. */
pub(crate) fn hourglass(whole: &Stiff, k: f64, d: f64) -> f64 {
    HOURGLASS * (whole.mu2 + whole.lambda) * k * d
}

/**
 * How a point resists the sites' motion over a step, as stiff as it is
 * (`Stiff`, each of its moduli times its room and the step squared, its
 * slip times their root); and its hourglass, how hard it holds the sites
 * to its motion (`HOURGLASS`); the sites `d` (4/h²) apart.
 */
#[derive(Clone, Copy, Default)]
pub(crate) struct Resists {
    stiff: Stiff,
    held: f64,
    /** `held` over `d`. */
    across: f64,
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
        (scale(along, -self.held), plus(&self.stiff.stress(&sym(&g)), &scaled(&g, -self.across)))
    }

    /** Whether it resists nearly as `other` does (`SLACK`). */
    fn near(&self, other: &Resists) -> bool {
        let (a, b) = (&self.stiff, &other.stiff);
        let slip = norm(&plus(&a.slip, &scaled(&b.slip, -1.0)));
        near(a.mu2, b.mu2) && near(a.lambda, b.lambda) && near(self.held, other.held) && slip * slip <= SLACK * a.mu2.max(b.mu2)
    }
}

/** What a meet resists of how fast its two go, the one less the other: their going into each other, held, and their sliding, dragged, but for the way it slides on (`Meet::slides`). */
fn resisting(m: &Meet) -> M3 {
    plus(&plus(&scaled(&ID, m.drag), &scaled(&outer(m.out, m.out), m.held - m.drag)), &scaled(&outer(m.slides, m.slides), -m.drag))
}

/**
 * What a step's solves keep from one to the next, as its sites are the
 * same: how far a round of smoothing may go; how stiff each point was and
 * how each meet held as the first level was made of them; the levels.
 */
#[derive(Default)]
pub(crate) struct Kept {
    stiffest: f64,
    /** The stiffest motion at the sites, as the step before found it where they were its sites too; then as this step finds it. */
    pub way: Vec<Option<V3>>,
    stiff: Vec<Resists>,
    met: Vec<Option<Meet>>,
    levels: Option<Levels>,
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
    crew: &'a Crew,
    cubes: &'a Cubes,
    mass: &'a [f64],
    heft: &'a [f64],
    site: &'a [[i64; 3]],
    piece: &'a [u32],
    reach: &'a [Reach],
    volume: &'a [f64],
    stiff: &'a [Stiff],
    hourglass: &'a [f64],
    still: &'a [bool],
    meeting: &'a [Meet],
    meets: &'a [Option<Meet>],
    h: f64,
    dt: f64,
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
 * (`Reach::motion`), how fast it goes and how that changes across it;
 * and its sites' heft under each two of its motions, as the point weighs them.
 */
#[derive(Default)]
struct Slots {
    n: usize,
    group: [u32; 16],
    measured: [[(V3, M3); 6]; 16],
    heft: [M6; 16],
}

impl Slots {
    fn clear(&mut self) {
        self.n = 0;
    }

    /** A site of the group `g`, which its motions move as `moved`, weighed `w`, the way to it `way`; the sites `d` apart. */
    fn add(&mut self, g: u32, moved: &[V3; 6], w: f64, way: V3, d: f64) {
        let s = self.group[..self.n].iter().position(|&x| x == g).unwrap_or_else(|| {
            let s = self.n;
            (self.group[s], self.measured[s], self.heft[s]) = (g, [([0.0; 3], ZERO); 6], [[0.0; 6]; 6]);
            self.n += 1;
            s
        });
        for r in 0..6 {
            for c in 0..6 {
                self.heft[s][r][c] += w * dot(moved[r], moved[c]);
            }
        }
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
     * other's motion, summed, as much as the other's push times the one's;
     * and what holds the sites it weighs, `held`.
     */
    fn scatter(&self, first: &Level, columns: &[([f64; 12], [f64; 12]); 48], held: f64, mut into: impl FnMut(usize, &M6)) {
        for a in 0..self.n {
            for b in a..self.n {
                let block: M6 = std::array::from_fn(|i| {
                    let push = &columns[6 * a + i].0;
                    std::array::from_fn(|j| {
                        let moved = &columns[6 * b + j].1;
                        (0..12).fold(0.0, |s, k| s + push[k] * moved[k])
                    })
                });
                into(first.block(self.group[a], self.group[b]), &block);
                if a != b {
                    into(first.block(self.group[b], self.group[a]), &transposed6(&block));
                }
            }
            let mut heft = self.heft[a];
            heft.iter_mut().flatten().for_each(|v| *v *= held);
            into(first.block(self.group[a], self.group[a]), &heft);
        }
    }

    /**
     * What a meet resisting `r` adds, between the groups of the two sides,
     * `self` the first's and `other` the second's: less the one's motion
     * resisted times the other's, each way.
     */
    fn across(&self, other: &Slots, r: &M3, first: &Level, blocks: &mut [M6]) {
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
 * joined to, row by row (`start`): of each, its number and the block; and
 * its groups by colour, none joined to another of its colour.
 */
struct Level {
    cube: Vec<[i64; 3]>,
    piece: Vec<Option<u32>>,
    middle: Vec<V3>,
    start: Vec<usize>,
    column: Vec<u32>,
    block: Vec<M6>,
    diagonal: Vec<M6>,
    colours: Colours,
}

impl Level {
    /** A level of groups, of `cube` and `piece`, at the given middles, their matrix row by row; each coloured the first colour none joined to it has. */
    fn new(cube: Vec<[i64; 3]>, piece: Vec<Option<u32>>, middle: Vec<V3>, start: Vec<usize>, column: Vec<u32>, block: Vec<M6>) -> Level {
        let mut colour = vec![usize::MAX; cube.len()];
        let mut taken = Vec::new();
        for a in 0..cube.len() {
            taken.clear();
            for &b in column[start[a]..start[a + 1]].iter().filter(|&&b| colour[b as usize] != usize::MAX) {
                taken.resize(taken.len().max(colour[b as usize] + 1), false);
                taken[colour[b as usize]] = true;
            }
            colour[a] = taken.iter().position(|&t| !t).unwrap_or(taken.len());
        }
        Level { cube, piece, middle, start, column, block, diagonal: Vec::new(), colours: Colours::new(&colour) }
    }

    /** Where the block of the groups `a` and `b` is. */
    fn block(&self, a: u32, b: u32) -> usize {
        let row = self.start[a as usize]..self.start[a as usize + 1];
        row.start + self.column[row].binary_search(&b).expect("groups joined")
    }

    /** Each group's own block, inverted, as the blocks are now. */
    fn invert(&mut self, crew: &Crew) {
        self.diagonal = crew.map(self.cube.len(), |a| {
            let row = self.start[a]..self.start[a + 1];
            inverse(&self.column[row.clone()].iter().position(|&b| b as usize == a).map_or([[0.0; 6]; 6], |k| self.block[row.start + k]))
        });
    }

    /** Of the group `a`, each group it is joined to and the block. */
    fn row(&self, a: usize) -> impl Iterator<Item = (usize, &M6)> {
        let row = self.start[a]..self.start[a + 1];
        self.column[row.clone()].iter().map(|&b| b as usize).zip(&self.block[row])
    }

    fn apply(&self, crew: &Crew, x: &[V6]) -> Vec<V6> {
        crew.map(self.cube.len(), |a| self.row(a).fold([0.0; 6], |s, (b, m)| std::array::from_fn(|k| s[k] + times6(m, &x[b])[k])))
    }

    /**
     * A sweep of Gauss and Seidel over the groups, colour by colour, one
     * way or back, towards `a x = b`: the groups of a colour are joined
     * to none of each other, so each is found of the others' colours, on
     * any thread.
     */
    fn sweep(&self, crew: &Crew, x: &mut [V6], b: &[V6], back: bool) {
        let x = Part::new(x);
        // What a run writes is its groups' alone, and what it reads, of other colours, none writes meanwhile.
        self.colours.each(
            crew,
            back,
            32,
            || x.again(),
            |x, a| {
                let mut left = b[a];
                for (c, m) in self.row(a) {
                    if c != a {
                        let o = times6(m, x.at(c));
                        left = std::array::from_fn(|i| left[i] - o[i]);
                    }
                }
                *x.at(a) = times6(&self.diagonal[a], &left);
            },
        );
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
    fn coarser(&self, crew: &Crew, h: f64, level: u32, whole: bool) -> (Level, Vec<u32>) {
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
        let mut children: Vec<Vec<u32>> = vec![Vec::new(); cube.len()];
        for (a, &g) in group.iter().enumerate() {
            children[g as usize].push(a as u32);
        }
        // Row by row, each group's blocks by the group they join it to, few enough to look through.
        let rows: Vec<Vec<(u32, M6)>> = crew.map(cube.len(), |g| {
            let mut row: Vec<(u32, M6)> = Vec::new();
            for &a in &children[g] {
                let ta = transposed6(&moved[a as usize]);
                for (b, m) in self.row(a as usize) {
                    let block = product6(&ta, &product6(m, &moved[b]));
                    match row.iter_mut().find(|(c, _)| *c == group[b]) {
                        Some((_, into)) => add6(into, &block, 1.0),
                        None => row.push((group[b], block)),
                    }
                }
            }
            row.sort_unstable_by_key(|(c, _)| *c);
            row
        });
        let mut start = vec![0];
        let (mut column, mut block) = (Vec::new(), Vec::new());
        for row in rows {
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
 * at once, its matrix in full, eliminated, once the levels are made.
 */
struct Levels {
    group: Vec<u32>,
    levels: Vec<Level>,
    up: Vec<Vec<u32>>,
    coarsest: Option<Lu>,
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
    fn cycle(&self, crew: &Crew, l: usize, b: &[V6]) -> Vec<V6> {
        if l + 1 == self.levels.len() {
            let mut x: Vec<f64> = b.iter().flatten().copied().collect();
            self.coarsest.as_ref().expect("the levels made").solve(&mut x);
            return x.chunks(6).map(|c| std::array::from_fn(|k| c[k])).collect();
        }
        let level = &self.levels[l];
        let mut x = vec![[0.0; 6]; b.len()];
        level.sweep(crew, &mut x, b, false);
        let ax = level.apply(crew, &x);
        let up = &self.up[l];
        let next = &self.levels[l + 1];
        let mut rc = vec![[0.0; 6]; next.cube.len()];
        for a in 0..b.len() {
            let g = up[a] as usize;
            let left: V6 = std::array::from_fn(|k| b[a][k] - ax[a][k]);
            let o = gathered(sub(level.middle[a], next.middle[g]), &left);
            rc[g] = std::array::from_fn(|k| rc[g][k] + o[k]);
        }
        let xc = self.cycle(crew, l + 1, &rc);
        for a in 0..b.len() {
            let o = carry(sub(level.middle[a], next.middle[up[a] as usize]), &xc[up[a] as usize]);
            x[a] = std::array::from_fn(|k| x[a][k] + o[k]);
        }
        level.sweep(crew, &mut x, b, true);
        x
    }
}

impl<'a> System<'a> {
    /** The system, as it is told: the sites' mass, and each one's heft, its mass and as the points' hourglasses hold it to rest, as each weighs it. */
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        crew: &'a Crew,
        cubes: &'a Cubes,
        grid: &'a Grid,
        reach: &'a [Reach],
        volume: &'a [f64],
        stiff: &'a [Stiff],
        hourglass: &'a [f64],
        heft: &'a [f64],
        still: &'a [bool],
        meeting: &'a [Meet],
        meets: &'a [Option<Meet>],
        h: f64,
        dt: f64,
    ) -> System<'a> {
        let (site, piece, mass) = (&grid.site[..], &grid.piece[..], &grid.mass[..]);
        System { crew, cubes, mass, heft, site, piece, reach, volume, stiff, hourglass, still, meeting, meets, h, dt }
    }

    /** The sites `d` apart: 4/h². */
    fn d(&self) -> f64 {
        4.0 / (self.h * self.h)
    }

    /** How the point `p` resists the sites' motion. */
    fn resists(&self, p: usize) -> Resists {
        let (k, stiff) = (self.volume[p] * self.dt * self.dt, &self.stiff[p]);
        let stiff = Stiff { mu2: k * stiff.mu2, lambda: k * stiff.lambda, slip: scaled(&stiff.slip, k.sqrt()) };
        Resists { stiff, held: self.hourglass[p], across: self.hourglass[p] / self.d() }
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
        let d = self.d();
        // Of each point, how fast it goes, and what pushes the sites back as it is strained; then what pushes it as it meets.
        let mut pushes: Vec<(V3, (V3, M3))> = self.crew.map(self.reach.len(), |p| {
            let motion = self.reach[p].motion(u, d);
            (motion.0, self.resists(p).push(motion))
        });
        for m in self.meets.iter().flatten() {
            let by = m.sides().fold([0.0; 3], |by, (p, way)| add(by, scale(pushes[p as usize].0, way)));
            let push = times(&resisting(m), by);
            for (p, way) in m.sides() {
                let along = &mut pushes[p as usize].1.0;
                *along = add(*along, scale(push, way));
            }
        }
        self.crew.fill(out, |i, out| *out = scale(u[i], self.heft[i]));
        self.cubes.scatter(self.crew, out, || (), |_, into, p| self.reach[p].spread(pushes[p].1, d, adding(into)));
    }

    /** Each site's own part of `apply`, along each axis: what a speed at it alone is resisted by there. */
    fn diagonal(&self) -> Vec<V3> {
        let mut diagonal: Vec<V3> = self.heft.iter().map(|&m| [m; 3]).collect();
        let d = self.d();
        // What each point meets resists, as its own.
        let mut met = vec![[0.0; 3]; self.reach.len()];
        for m in self.meets.iter().flatten() {
            let r = resisting(m);
            for (p, _) in m.sides() {
                met[p as usize] = add(met[p as usize], [r[0][0], r[1][1], r[2][2]]);
            }
        }
        // A speed along `a` at a site moves the point `w` and changes across it as w·d·way, along `a`: what
        // `Resists::push` makes of that, times it, is this.
        self.cubes.scatter(
            self.crew,
            &mut diagonal,
            || (),
            |_, into, p| {
                let Resists { stiff: Stiff { mu2, lambda, slip }, held, .. } = self.resists(p);
                self.reach[p].each(|i, w, way| {
                    let (far, slips) = (dot(way, way), times(&slip, way));
                    let into = into.at(i);
                    for a in 0..3 {
                        let along = way[a] * way[a];
                        let strained = 0.5 * mu2 * (far + along) + lambda * along - slips[a] * slips[a];
                        into[a] += w * w * (met[p][a] + d * d * strained - held * (1.0 + d * far));
                    }
                });
            },
        );
        diagonal.iter().map(|d| d.map(|v| v.max(1e-300))).collect()
    }

    /**
     * The first level: the sites in cubes of eight, of a piece each, as a
     * point or a meet that may be joins them; what resists their motions,
     * of the sites' mass alone, till the points and meets add what they
     * resist (`strayed`).
     */
    fn first(&self) -> Levels {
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
        let blocks = vec![[[0.0; 6]; 6]; column.len()];
        let mut levels =
            Levels { group, levels: vec![Level::new(cube, piece, middle, start, column, blocks)], up: Vec::new(), coarsest: None };
        for i in (0..self.site.len()).filter(|&i| !self.still[i]) {
            let u = self.motions(&levels, i);
            let g = levels.group[i];
            let first = &mut levels.levels[0];
            let k = first.block(g, g);
            add6(&mut first.block[k], &std::array::from_fn(|r| std::array::from_fn(|c| dot(u[r], u[c]))), self.mass[i]);
        }
        levels
    }

    /** How each motion of its first-level group moves the site `i`, as it is held. */
    fn motions(&self, levels: &Levels, i: usize) -> [V3; 6] {
        let m = carried(sub(self.at(i), levels.levels[0].middle[levels.group[i] as usize]));
        std::array::from_fn(|c| self.keep(i, [m[0][c], m[1][c], m[2][c]]))
    }

    /** Into `slots`, of each first-level group whose sites `r` weighs, what it measures of the group's motions. */
    fn measure(&self, levels: &Levels, r: &Reach, slots: &mut Slots) {
        slots.clear();
        r.each(|i, w, way| {
            if !self.still[i] {
                slots.add(levels.group[i], &self.motions(levels, i), w, way, self.d());
            }
        })
    }

    /**
     * The levels: the sites in cubes of eight, each moving as a rigid
     * thing, what resists it gathered from the sites' mass and the points'
     * and meets' resistance under those motions; then cubes of those, up
     * the octree, till few are left or they no longer join. Kept from one
     * solve of a step to the next: the first changed as the points and
     * meets have strayed from what it was made of (`SLACK`), and the rest
     * made again of it.
     */
    fn levels<'k>(&self, kept: &'k mut Kept) -> &'k Levels {
        let levels = kept.levels.get_or_insert_with(|| self.first());
        kept.stiff.resize(self.reach.len(), Resists::default());
        kept.met.resize(self.meets.len(), None);
        // The first level's blocks, changed apart from what else of it they are read with.
        let mut blocks = std::mem::take(&mut levels.levels[0].block);
        let strayed = self.strayed(&mut kept.stiff, &mut kept.met, levels, &mut blocks);
        levels.levels[0].block = blocks;
        if strayed || levels.coarsest.is_none() {
            self.made(levels);
        }
        levels
    }

    /**
     * Into what the points and meets resist at the first level, `blocks`,
     * what of that has strayed since: of each point whose stiffness has,
     * and each meet whose hold has, as much as it changed. Whether any had.
     */
    fn strayed(&self, was_stiff: &mut [Resists], was_met: &mut [Option<Meet>], levels: &Levels, blocks: &mut [M6]) -> bool {
        let first = &levels.levels[0];
        let (mut slots, mut other) = (Slots::default(), Slots::default());
        // A meet that changed is added with the points it holds, what it resists of each as their own (`own`); and here
        // what it resists between the two.
        let mut again: Vec<bool> = (0..self.reach.len()).map(|p| !self.resists(p).near(&was_stiff[p])).collect();
        let mut own: FastMap<u32, M3> = FastMap::default();
        for (m, was) in self.meets.iter().zip(was_met.iter_mut()) {
            let alike = match (m, &was) {
                (Some(m), Some(w)) => {
                    let turned = sub(m.slides, w.slides);
                    near(m.held, w.held) && near(m.drag, w.drag) && dot(turned, turned) <= SLACK
                }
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
                self.measure(levels, &self.reach[at.p as usize], &mut slots);
                self.measure(levels, &self.reach[q as usize], &mut other);
                slots.across(&other, &r, first, blocks);
            }
            *was = *m;
        }
        // Of each point that strayed, how it resists, and how it did.
        let changed: Vec<Option<[Resists; 2]>> = (0..self.reach.len())
            .map(|p| again[p].then(|| [self.resists(p), std::mem::replace(&mut was_stiff[p], self.resists(p))]))
            .collect();
        // A point's groups are those of the sites it reaches, and what it adds is in their rows: as apart as the sites.
        let scratch = || (Slots::default(), [([0.0; 12], [0.0; 12]); 48]);
        self.cubes.scatter(self.crew, blocks, scratch, |(slots, columns), into, p| {
            let Some([resists, was]) = changed[p] else { return };
            let meets = own.get(&(p as u32)).copied().unwrap_or(ZERO);
            self.measure(levels, &self.reach[p], slots);
            for c in 0..6 * slots.n {
                let measured = slots.measured[c / 6][c % 6];
                let ((along, g), (was_along, was_g)) = (resists.push(measured), was.push(measured));
                let along = add(sub(along, was_along), times(&meets, measured.0));
                columns[c] = (numbers((along, plus(&g, &scaled(&was_g, -1.0)))), numbers(measured));
            }
            slots.scatter(first, columns, resists.held - was.held, |k, m| add6(into.at(k), m, 1.0));
        });
        again.contains(&true)
    }

    /** The levels above the first, made again of it as it is; and each level's own blocks inverted. */
    fn made(&self, levels: &mut Levels) {
        levels.levels.truncate(1);
        levels.up.clear();
        // Up the octree, a piece's groups apart from another's while that makes fewer; then all as one.
        let mut whole = false;
        while levels.levels.last().expect("a level").cube.len() > FEWEST {
            let last = levels.levels.last().expect("a level");
            let (next, groups) = last.coarser(self.crew, self.h, levels.levels.len() as u32 + 1, whole);
            if next.cube.len() == last.cube.len() && !whole {
                whole = true;
                continue;
            }
            levels.levels.push(next);
            levels.up.push(groups);
        }
        for level in &mut levels.levels {
            level.invert(self.crew);
        }
        levels.coarsest = Some(levels.levels.last().expect("a level").eliminated());
    }

    /** What `b` pushes the sites by that `apply` does not resist at the speeds `v`: what is left unbalanced there, each site kept as it is held. */
    pub fn left(&self, b: &[V3], v: &[V3]) -> Vec<V3> {
        let mut av = vec![[0.0; 3]; v.len()];
        self.apply(v, &mut av);
        (0..v.len()).map(|i| self.keep(i, sub(b[i], av[i]))).collect()
    }

    /**
     * The speeds at which nothing is left unbalanced, from `v`, where `r`
     * is (`left`): by conjugate gradients, what the sites are held to
     * kept out of every round (Baraff and Witkin), each round going by a
     * cycle over the levels, till what is left unbalanced, squared, is
     * `enough` for the speeds found. The rounds it took.
     */
    pub fn solve(&self, mut r: Vec<V3>, v: &mut [V3], enough: impl Fn(&[V3]) -> f64, kept: &mut Kept) -> usize {
        let n = v.len();
        let balanced = |r: &[V3], v: &[V3]| (0..n).map(|i| dot(r[i], r[i])).sum::<f64>() <= enough(v);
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
            let found = levels.cycle(self.crew, 0, &levels.gather(self, &left));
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
            if balanced(&r, v) || rz <= 0.0 {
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
        let mut field = Field::new(size);
        for x in -3..5 {
            for z in -3..5 {
                field.stand([x, -1, z], WOOD);
            }
        }
        for y in 0..8 {
            for (x, z) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                field.add([x, y, z], WOOD, 1.0, HOLDS_ALL, y == 0);
            }
        }
        for p in &mut field.points {
            p.x[1] -= if p.voxel[1] >= 4 { 0.02 } else { 0.01 } * size;
            p.broken = p.voxel[1] >= 4;
        }
        let (h, dt) = (field.spacing(), 0.01);
        let piece = pieces(&field.points, &field.index);
        let crew = Crew::new(3, |work| _ = std::thread::spawn(work));
        let (grid, reach, cubes) = gather(&crew, &field.points, &piece, h, |p| (p.v, p.c));
        let still: Vec<bool> = (0..grid.site.len()).map(|i| field.held(grid.site[i], grid.anchored[i])).collect();
        let mut meeting = field.meeting(&field.near(0.0), &piece, dt);
        meeting.iter_mut().for_each(|m| m.held = 1e3);
        assert!(meeting.iter().any(|m| m.q.is_some()) && meeting.iter().any(|m| m.q.is_none()), "two pieces and the ground meet");
        let volume: Vec<f64> = field.points.iter().map(|p| p.volume).collect();
        let moduli = Moduli::of(&WOOD);
        let d = 4.0 / (h * h);
        let hourglass: Vec<f64> = volume.iter().map(|v| hourglass(&moduli.whole(), v * dt * dt, d)).collect();
        let mut heft = grid.mass.clone();
        cubes.scatter(&crew, &mut heft, || (), |_, into, p| reach[p].each(|i, w, _| *into.at(i) += hourglass[p] * w));
        let mut kept = Kept::default();
        // Made of one stiffness, then partly made again of another: some points stiffer, some sliding, some meets let go,
        // some sliding on.
        let way = [[0.5, 0.3, 0.0], [0.3, -0.7, 0.1], [0.0, 0.1, 0.2]];
        for again in [false, true] {
            let stiff: Vec<Stiff> = (0..volume.len())
                .map(|p| {
                    let by = if again && p % 3 == 0 { 3.0 } else { 1.0 };
                    let slip = if again && p % 2 == 0 { scaled(&way, (0.9 * by * moduli.mu2).sqrt() / norm(&way)) } else { ZERO };
                    Stiff { mu2: by * moduli.mu2, lambda: by * moduli.lambda, slip }
                })
                .collect();
            let meets: Vec<Option<Meet>> = (0..meeting.len())
                .map(|k| {
                    let m = &meeting[k];
                    let across = cross(m.out, [0.3, 0.5, 0.8]);
                    let slides = if again && k % 3 == 1 { scale(across, 1.0 / len(across)) } else { [0.0; 3] };
                    (!again || k % 4 != 0).then_some(Meet { drag: 0.3 * m.held, slides, ..*m })
                })
                .collect();
            let system = System::new(&crew, &cubes, &grid, &reach, &volume, &stiff, &hourglass, &heft, &still, &meeting, &meets, h, dt);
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
            let ax = first.apply(&crew, &x);
            let by_groups = (0..x.len()).map(|g| (0..6).map(|k| x[g][k] * ax[g][k]).sum::<f64>()).sum::<f64>();
            assert!(close(by_groups, dot_all(&at_sites, &resisted(&at_sites))), "the first level, made again {again}");
        }
    }
}
