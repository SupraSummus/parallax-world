//! Sway (docs/sway.md): small motion about rest, a field on the lattice.
//! An experiment: wind in branches by a rule, as light is, not by a trick
//! of a shader. Matter stays at its sites, and nothing here falls or
//! breaks: mechanics does that (docs/mechanics.md).
//!
//! Every site holding matter is a cell, rigid, and carries how far its
//! matter is from where it was generated and how far it is turned, and
//! how fast it moves and turns. As generated it is at rest, whatever it
//! weighs: so there is no weight here. Two cells are joined across a face
//! by a beam (`Face`), as mechanics once joined them (docs/mechanics.md,
//! "Tried before, and not kept"): as much of the face as holds matter on
//! both sides, as stiff against sliding as along, strained as the two
//! disagree where it is. So a post bends as beam theory has it. What
//! bends dies away. Matter is as
//! stiff as it is heavy, one speed (`speed`) for all of it. Matter as
//! heavy as the world stays at its rest, and is no cell but the one past
//! the last, whose motion, read where there is none, is none (`STILL`):
//! what it is joined to, it holds there, and is not otherwise told apart.
//!
//! Level 0 is what is so, and a cell of any level is the cube of level-0
//! sites it is: as heavy as what it holds, joined across a face by a beam
//! for each two level-0 sites joined across it, each where they meet,
//! held at its rest by what in it is. A field is its cells at one level. A step is
//! implicit (`step`), found by levels coarser still, each measured from
//! the one below, its cells the finer moving as one (`Level::coarser`):
//! so what is large moves at once however fine the cells.

// Cells by index read as the sums over them do.
#![allow(clippy::needless_range_loop)]

use lattice::{FACE_KINDS, FastMap, VOXEL_FACES};

pub type V3 = [f64; 3];
/** How a cell moves: along, then about its middle. */
type V6 = [f64; 6];
type M3 = [V3; 3];
type M6 = [V6; 6];

/** Of what bends, how long its motion takes to die away, s: a beam holds against straining as against strain DAMPING s of it. */
const DAMPING: f64 = 0.05;
/** A step's rounds go on till one changes the speeds by TOLERANCE of what the step has changed them; MOST times at most. */
const TOLERANCE: f64 = 0.02;
const MOST: usize = 50;
/** Times a level's cells are gone over in a round, each time the half of them no two of which are neighbours, then the other. */
const SWEEPS: usize = 1;
/** Air, kg/m³. */
const AIR: f64 = 1.2;

/**
 * What level-0 sites hold: how heavy each is, kg/m³; endless, it stays
 * at its rest.
 */
pub type Matter = FastMap<[i64; 3], f64>;

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn scale(a: V3, s: f64) -> V3 {
    a.map(|v| v * s)
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn times(m: &M3, v: V3) -> V3 {
    [dot(m[0], v), dot(m[1], v), dot(m[2], v)]
}
fn along(x: &V6) -> V3 {
    [x[0], x[1], x[2]]
}
fn about(x: &V6) -> V3 {
    [x[3], x[4], x[5]]
}
fn six(a: V3, b: V3) -> V6 {
    [a[0], a[1], a[2], b[0], b[1], b[2]]
}
fn plus6(a: V6, b: V6) -> V6 {
    std::array::from_fn(|k| a[k] + b[k])
}
fn scale6(a: V6, s: f64) -> V6 {
    a.map(|v| v * s)
}
fn times6(m: &M6, x: &V6) -> V6 {
    std::array::from_fn(|r| (0..6).map(|c| m[r][c] * x[c]).sum())
}
/** How a point `r` from a cell's middle moves as the cell does. */
fn at(x: &V6, r: V3) -> V3 {
    add(along(x), cross(about(x), r))
}
/** A cell's motion as one `r` from its middle, coarser, moves: the finer cell carried with it. */
fn carried(x: &V6, r: V3) -> V6 {
    six(at(x, r), about(x))
}
/** A force and moment on a finer cell, as on one `r` from its middle, coarser. */
fn gathered(f: &V6, r: V3) -> V6 {
    six(along(f), add(about(f), cross(r, along(f))))
}

fn plus66(a: &M6, b: &M6) -> M6 {
    std::array::from_fn(|r| std::array::from_fn(|c| a[r][c] + b[r][c]))
}
/** The matrix of a linear map of motions: what it makes of each way of moving alone. */
fn matrix(map: impl Fn(&V6) -> V6) -> M6 {
    let columns: [V6; 6] = std::array::from_fn(|d| map(&std::array::from_fn(|k| f64::from(u8::from(k == d)))));
    std::array::from_fn(|r| std::array::from_fn(|c| columns[c][r]))
}
/** A finer cell's mass `m` as a coarser cell's, the finer `r` from its middle and carried with it. */
fn moved(m: &M6, r: V3) -> M6 {
    matrix(|x| gathered(&times6(m, &carried(x, r)), r))
}

fn across(s: [i64; 3]) -> impl Iterator<Item = [i64; 3]> {
    VOXEL_FACES.into_iter().map(move |d| [s[0] + i64::from(d[0]), s[1] + i64::from(d[1]), s[2] + i64::from(d[2])])
}

/** Not a cell: a cell's motion, read where none is, as nothing moving. */
const STILL: V6 = [0.0; 6];

/**
 * The beams across a face, as one: the cells at its ends, by number;
 * from each one's middle, the middle of the beams, m, the middle of how
 * stiff they are; how stiff they are, N/m, alike along and across; and
 * how stiff against turning about that middle, N m. About it, a pull
 * turns nothing and a turn pulls nothing, so the face is the same from
 * either end.
 */
struct Face {
    at: [usize; 2],
    arm: [V3; 2],
    k: f64,
    turn: M3,
}

impl Face {
    /** What it does to each of its ends, moved as `x` has them: the force, and the moment about each one's middle. */
    fn pull(&self, x: [&V6; 2]) -> [V6; 2] {
        let apart = sub(at(x[1], self.arm[1]), at(x[0], self.arm[0]));
        let f = scale(apart, self.k);
        let m = times(&self.turn, sub(about(x[1]), about(x[0])));
        let on = |end: usize| six(f, add(m, cross(self.arm[end], f)));
        [on(0), scale6(on(1), -1.0)]
    }
}

/**
 * The cells of a level: how far across, m; their sites and middles;
 * each one's cell a level up; its mass about its middle; the faces, and
 * of each cell the faces it is at, which end; and each cell's stiffness
 * against moving alone. And of a round: what is unbalanced on each cell,
 * how its motion changes, and what undoes how stiff a cell is against
 * moving alone, how long a speed strains it for as the step has it
 * (`inverse`).
 */
struct Level {
    h: f64,
    site: Vec<[i64; 3]>,
    middle: Vec<V3>,
    parent: Vec<usize>,
    mass: Vec<M6>,
    faces: Vec<Face>,
    of: Vec<Vec<(usize, usize)>>,
    stiff: Vec<M6>,
    left: Vec<V6>,
    change: Vec<V6>,
    inverse: (f64, Vec<M6>),
}

/** What solves `a x = b`: the inverse of `a`. */
fn inverse(a: &M6) -> M6 {
    let mut m = *a;
    let mut inv: M6 = matrix(|x| *x);
    for c in 0..6 {
        let p = (c..6).max_by(|&i, &j| m[i][c].abs().total_cmp(&m[j][c].abs())).expect("a row");
        m.swap(c, p);
        inv.swap(c, p);
        let d = m[c][c];
        for k in 0..6 {
            m[c][k] /= d;
            inv[c][k] /= d;
        }
        for r in (0..6).filter(|&r| r != c) {
            let f = m[r][c];
            for k in 0..6 {
                m[r][k] -= f * m[c][k];
                inv[r][k] -= f * inv[c][k];
            }
        }
    }
    inv
}

/** Which cell, by its number, a site is. */
type Index = FastMap<[i64; 3], usize>;

/**
 * The cells `sites` are of, `h` m across, in order: their sites, and
 * which each one's is; and their middles.
 */
fn cells(sites: impl Iterator<Item = [i64; 3]>, h: f64) -> (Vec<[i64; 3]>, Index, Vec<V3>) {
    let mut site: Vec<[i64; 3]> = sites.collect();
    site.sort_unstable();
    site.dedup();
    let index = site.iter().enumerate().map(|(i, &s)| (s, i)).collect();
    let middle = site.iter().map(|s| s.map(|v| (v as f64 + 0.5) * h)).collect();
    (site, index, middle)
}

/**
 * Beams as faces, by the cells they join: each beam where it acts, how
 * stiff, and how stiff against turning about where it acts; those of a
 * face summed about the middle of how stiff they are.
 */
fn merged(beams: impl Iterator<Item = ([usize; 2], V3, f64, M3)>, middle: &[V3]) -> Vec<Face> {
    // About the first end's middle, near them all: how stiff, its first moment, and against turning.
    let mut faces: FastMap<[usize; 2], (f64, V3, M3)> = FastMap::default();
    for (at, place, k, turn) in beams {
        let at = [at[0].min(at[1]), at[0].max(at[1])];
        let r = sub(place, middle[at[0]]);
        let face = faces.entry(at).or_insert((0.0, [0.0; 3], [[0.0; 3]; 3]));
        face.0 += k;
        face.1 = add(face.1, scale(r, k));
        face.2 = std::array::from_fn(|a| std::array::from_fn(|b| face.2[a][b] + turn[a][b] + k * spun(r, a, b)));
    }
    let mut faces: Vec<Face> = faces
        .into_iter()
        .map(|(at, (k, first, turn))| {
            // The middle of how stiff they are: about it, as about the first end's, but for the parallel axes.
            let d = scale(first, 1.0 / k);
            let to = add(middle[at[0]], d);
            let arm = at.map(|c| middle.get(c).map_or([0.0; 3], |m| sub(to, *m)));
            Face { at, arm, k, turn: std::array::from_fn(|a| std::array::from_fn(|b| turn[a][b] - k * spun(d, a, b))) }
        })
        .collect();
    faces.sort_unstable_by_key(|f| f.at);
    faces
}

/** How hard a point mass or a spring at `r` holds against turning, as a unit one: |r|² less r rᵀ. */
fn spun(r: V3, a: usize, b: usize) -> f64 {
    f64::from(u8::from(a == b)) * dot(r, r) - r[a] * r[b]
}

impl Level {
    /**
     * The cells of `level` of `matter`, in the order of their sites, and
     * which each site's is: each with what `speed` and the cube of
     * level-0 sites it is make it, its beams as long as from its middle
     * to the next's, or to the middle of the site that holds it.
     */
    fn of(matter: &Matter, unit: f64, level: u32, speed: f64) -> (Level, Index) {
        let cube = |s: [i64; 3]| s.map(|v| v >> level);
        let h = unit * f64::from(1u32 << level);
        let (site, index, middle) = cells(matter.iter().filter(|(_, m)| m.is_finite()).map(|(&s, _)| cube(s)), h);
        let held = site.len();
        let mut mass = vec![[[0.0; 6]; 6]; held];
        let mut beams = Vec::new();
        for (&s, &m) in matter.iter().filter(|(_, m)| m.is_finite()) {
            let i = index[&cube(s)];
            let x = s.map(|v| (v as f64 + 0.5) * unit);
            let r = sub(x, middle[i]);
            let kg = m * unit.powi(3);
            mass[i] = plus66(&mass[i], &moved(&matrix(|v| six(scale(along(v), kg), scale(about(v), kg * unit * unit / 6.0))), r));
            for (f, other) in across(s).enumerate() {
                // Each pair of sites once, from the lower end; none within a cell.
                let Some(&o) = matter.get(&other) else { continue };
                let j = if o.is_infinite() { held } else { index[&cube(other)] };
                if j <= i {
                    continue;
                }
                let long = (h + if j == held { unit } else { h }) / 2.0;
                let e = speed * speed * m.min(o);
                let way = VOXEL_FACES[f].map(f64::from);
                let (k, own) = (e * unit * unit / long, e * unit.powi(4) / long);
                // Against turning, its own: about the way across, its polar moment; about the others, a square's.
                let turn = std::array::from_fn(|a| std::array::from_fn(|b| own / 12.0 * (f64::from(u8::from(a == b)) + way[a] * way[b])));
                beams.push(([i, j], add(x, scale(way, unit / 2.0)), k, turn));
            }
        }
        let faces = merged(beams.into_iter(), &middle);
        (Level::new(h, site, middle, mass, faces), index)
    }

    /**
     * The level a level coarser, measured from this one: each of its
     * cells the cells of this in it, carried as one, with their mass,
     * and the beams between them and to what holds them as they are.
     * So no move found there strains this level's beams more than it
     * would (Galerkin's coarse level). Gives which cell each of this
     * one's is of, and after them, what holds them still: the coarser's.
     */
    fn coarser(&self) -> (Level, Vec<usize>) {
        let h = 2.0 * self.h;
        let (site, index, middle) = cells(self.site.iter().map(|s| s.map(|v| v >> 1)), h);
        let parent: Vec<usize> = self.site.iter().map(|s| index[&s.map(|v| v >> 1)]).chain([site.len()]).collect();
        let mut mass = vec![[[0.0; 6]; 6]; site.len()];
        for (i, m) in self.mass.iter().enumerate() {
            let p = parent[i];
            mass[p] = plus66(&mass[p], &moved(m, sub(self.middle[i], middle[p])));
        }
        let beams = self.faces.iter().map(|f| (f.at.map(|c| parent[c]), add(self.middle[f.at[0]], f.arm[0]), f.k, f.turn));
        let faces = merged(beams.filter(|b| b.0[0] != b.0[1]), &middle);
        (Level::new(h, site, middle, mass, faces), parent)
    }

    /** The level of these cells, `h` m across, with these masses about their middles and these faces. */
    fn new(h: f64, site: Vec<[i64; 3]>, middle: Vec<V3>, mass: Vec<M6>, faces: Vec<Face>) -> Level {
        let n = site.len();
        let mut of = vec![Vec::new(); n];
        let mut stiff = vec![[[0.0; 6]; 6]; n];
        for (e, face) in faces.iter().enumerate() {
            for end in (0..2).filter(|&end| face.at[end] < n) {
                let c = face.at[end];
                of[c].push((e, end));
                let alone = matrix(|x| {
                    let mut both = [&STILL; 2];
                    both[end] = x;
                    scale6(face.pull(both)[end], -1.0)
                });
                stiff[c] = plus66(&stiff[c], &alone);
            }
        }
        Level {
            h,
            site,
            middle,
            parent: Vec::new(),
            mass,
            faces,
            of,
            stiff,
            left: vec![[0.0; 6]; n],
            change: vec![[0.0; 6]; n],
            inverse: (f64::NAN, Vec::new()),
        }
    }

    /** What its beams do to each cell, its cells moved as `x` has them. */
    fn pulls(&self, x: &[V6]) -> Vec<V6> {
        let mut pulled = vec![[0.0; 6]; x.len()];
        for face in &self.faces {
            let pull = face.pull(face.at.map(|c| x.get(c).unwrap_or(&STILL)));
            for (end, c) in face.at.into_iter().enumerate() {
                if let Some(p) = pulled.get_mut(c) {
                    *p = plus6(*p, pull[end]);
                }
            }
        }
        pulled
    }

    /** How much `x` would leave unbalanced on each cell, `s` s of a beam's stiffness holding against a unit of speed: its mass and its beams. */
    fn holds(&self, x: &[V6], s: f64) -> Vec<V6> {
        let pulled = self.pulls(x);
        (0..x.len()).map(|i| plus6(times6(&self.mass[i], &x[i]), scale6(pulled[i], -s))).collect()
    }

    /**
     * Each cell's change made what leaves nothing of `left` unbalanced
     * on it, were its neighbours' as they are, `s` s of a beam's
     * stiffness holding against a unit of speed: the cells of one colour
     * of a chessboard, then the others, `colours` saying which first. A
     * cell's neighbours are all of the other colour.
     */
    fn settle(&mut self, s: f64, colours: [i64; 2]) {
        if self.inverse.0 != s {
            let held = |i: usize| std::array::from_fn(|r| std::array::from_fn(|c| self.mass[i][r][c] + s * self.stiff[i][r][c]));
            self.inverse = (s, (0..self.site.len()).map(|i| inverse(&held(i))).collect());
        }
        for colour in (0..2 * SWEEPS).map(|c| colours[c & 1]) {
            for i in 0..self.site.len() {
                let [x, y, z] = self.site[i];
                if (x + y + z) & 1 != colour {
                    continue;
                }
                let mut pull = self.left[i];
                for &(e, end) in &self.of[i] {
                    let face = &self.faces[e];
                    let mut both = [&STILL; 2];
                    both[1 - end] = self.change.get(face.at[1 - end]).unwrap_or(&STILL);
                    pull = plus6(pull, scale6(face.pull(both)[end], s));
                }
                self.change[i] = times6(&self.inverse.1[i], &pull);
            }
        }
    }
}

/**
 * A field: its cells, at its level, and the levels over them, each half
 * as fine, the last the coarsest; how far each cell's matter is from its
 * rest and turned, and how fast it moves and turns; what pushes it, N
 * and N m, till the next step; and of each of its faces, how much is open
 * to the air, m², and where that is from its middle, m.
 */
pub struct Field {
    pub level: u32,
    levels: Vec<Level>,
    at: Index,
    u: Vec<V6>,
    v: Vec<V6>,
    push: Vec<V6>,
    open: Vec<[(f64, V3); FACE_KINDS]>,
    pub time: f64,
    /** Rounds of every level taken. */
    pub rounds: usize,
}

impl Field {
    /**
     * The field of `matter` (level-0 sites, `unit` m a side) at `level`,
     * at rest: matter is as stiff as `speed` m/s, how fast it carries a
     * push along a beam, has it.
     */
    pub fn new(matter: &Matter, unit: f64, level: u32, speed: f64) -> Field {
        let (first, at) = Level::of(matter, unit, level, speed);
        let n = first.site.len();
        let mut open = vec![[(0.0, [0.0; 3]); FACE_KINDS]; n];
        for (&s, _) in matter.iter().filter(|(_, m)| m.is_finite()) {
            let i = at[&s.map(|v| v >> level)];
            for (f, _) in across(s).enumerate().filter(|(_, other)| !matter.contains_key(other)) {
                let p = std::array::from_fn(|k| (s[k] as f64 + 0.5 + f64::from(VOXEL_FACES[f][k]) / 2.0) * unit);
                let (area, arm) = open[i][f];
                let more = unit * unit;
                open[i][f] = (area + more, scale(add(scale(arm, area), scale(sub(p, first.middle[i]), more)), 1.0 / (area + more)));
            }
        }
        let mut levels = vec![first];
        // Coarser levels while each has fewer cells: sites either side of a plane through 0 are of one cell at none.
        loop {
            let finer = levels.last_mut().expect("a level");
            let (coarser, parent) = finer.coarser();
            if coarser.site.len() >= finer.site.len() {
                break;
            }
            finer.parent = parent;
            levels.push(coarser);
        }
        Field { level, levels, at, u: vec![[0.0; 6]; n], v: vec![[0.0; 6]; n], push: vec![[0.0; 6]; n], open, time: 0.0, rounds: 0 }
    }

    /** Its cells, each by its number from 0. */
    pub fn len(&self) -> usize {
        self.u.len()
    }

    pub fn is_empty(&self) -> bool {
        self.u.is_empty()
    }

    pub fn at(&self, site: [i64; 3]) -> Option<usize> {
        self.at.get(&site).copied()
    }

    pub fn site(&self, i: usize) -> [i64; 3] {
        self.levels[0].site[i]
    }

    /** Where cell `i`'s middle is at rest, m. */
    pub fn rest(&self, i: usize) -> V3 {
        self.levels[0].middle[i]
    }

    /** How far cell `i`'s matter at its middle is from its rest, m. */
    pub fn out(&self, i: usize) -> V3 {
        along(&self.u[i])
    }

    pub fn speed(&self, i: usize) -> V3 {
        along(&self.v[i])
    }

    /** Has each of its cells that `from`, a field of its level, has too as far out and as fast as it is there. */
    pub fn carry(&mut self, from: &Field) {
        for i in 0..self.len() {
            if let Some(j) = from.at(self.site(i)) {
                (self.u[i], self.v[i]) = (from.u[j], from.v[j]);
            }
        }
    }

    /** Pushes cell `i` by `force`, N, at its middle, for the next step. */
    pub fn push(&mut self, i: usize, force: V3) {
        self.push[i] = plus6(self.push[i], six(force, [0.0; 3]));
    }

    /**
     * Pushes each cell as `wind`, m/s where it is, blows on it for the
     * next step: on each face open to the air and turned against the
     * wind, where it is, by the air that meets it, as fast as it passes
     * the cell. So what moves in still air is slowed.
     */
    pub fn blow(&mut self, wind: impl Fn(V3) -> V3) {
        for i in 0..self.len() {
            let passing = sub(wind(self.rest(i)), self.speed(i));
            for (f, n) in VOXEL_FACES.iter().enumerate() {
                let (area, arm) = self.open[i][f];
                let against = -dot(passing, n.map(f64::from));
                if against > 0.0 {
                    let force = scale(passing, 0.5 * AIR * area * against);
                    self.push[i] = plus6(self.push[i], six(force, cross(arm, force)));
                }
            }
        }
    }

    /**
     * The change to each cell's motion that undoes what `left` leaves
     * unbalanced on it, nearly: the levels down, each settling what the
     * finer left it and leaving the coarser what it did not, each cell
     * of that its finer cells' about its middle; and up, each finer level
     * carried with its coarser cells as one and settled again, the other
     * colour first. A V-cycle, the same either way, so conjugate
     * gradients may go by it.
     */
    fn cycle(&mut self, left: Vec<V6>, s: f64) -> Vec<V6> {
        self.levels[0].left = left;
        for l in 0..self.levels.len() {
            let (finer, coarser) = self.levels.split_at_mut(l + 1);
            let finer = &mut finer[l];
            finer.change.fill([0.0; 6]);
            finer.settle(s, [0, 1]);
            let Some(coarser) = coarser.first_mut() else { break };
            let held = finer.holds(&finer.change, s);
            coarser.left.fill([0.0; 6]);
            for i in 0..finer.site.len() {
                let p = finer.parent[i];
                let unbalanced = std::array::from_fn(|k| finer.left[i][k] - held[i][k]);
                coarser.left[p] = plus6(coarser.left[p], gathered(&unbalanced, sub(finer.middle[i], coarser.middle[p])));
            }
        }
        for l in (0..self.levels.len()).rev() {
            let (finer, coarser) = self.levels.split_at_mut(l + 1);
            let finer = &mut finer[l];
            if let Some(coarser) = coarser.first() {
                for i in 0..finer.site.len() {
                    let p = finer.parent[i];
                    finer.change[i] = plus6(finer.change[i], carried(&coarser.change[p], sub(finer.middle[i], coarser.middle[p])));
                }
            }
            finer.settle(s, [1, 0]);
        }
        self.levels[0].change.clone()
    }

    /**
     * A step of `dt` s, implicit: the speeds at its end are those that
     * leave nothing unbalanced, the cells as far out as they then are.
     * Found by conjugate gradients, each round going by a cycle of the
     * levels (`cycle`), till a round changes the speeds by little. Gives
     * how many rounds. The longer the step, the more of what bends it
     * damps itself, as DAMPING longer by the step would.
     */
    pub fn step(&mut self, dt: f64) -> usize {
        let s = dt * (dt + DAMPING);
        let (n, h) = (self.len(), self.levels[0].h);
        let dots = |a: &[V6], b: &[V6]| a.iter().zip(b).map(|(a, b)| (0..6).map(|k| a[k] * b[k]).sum::<f64>()).sum::<f64>();
        let mut to = self.v.clone();
        let (pulled, holding) = (self.levels[0].pulls(&self.u), self.levels[0].holds(&to, s));
        let mut left: Vec<V6> = (0..n)
            .map(|i| {
                let r = plus6(times6(&self.levels[0].mass[i], &self.v[i]), scale6(plus6(self.push[i], pulled[i]), dt));
                std::array::from_fn(|k| r[k] - holding[i][k])
            })
            .collect();
        // Turning as a cell's rim moves.
        let fast = |x: &V6| dot(along(x), along(x)) + dot(about(x), about(x)) * h * h;
        let mut z = self.cycle(left.clone(), s);
        let (mut way, mut along_z) = (z.clone(), dots(&left, &z));
        let mut rounds = 0;
        while rounds < MOST && along_z > 0.0 {
            rounds += 1;
            let held = self.levels[0].holds(&way, s);
            let far = along_z / dots(&way, &held);
            for i in 0..n {
                to[i] = plus6(to[i], scale6(way[i], far));
                left[i] = plus6(left[i], scale6(held[i], -far));
            }
            let changed: f64 = (0..n).map(|i| fast(&std::array::from_fn(|k| to[i][k] - self.v[i][k]))).sum();
            if far * far * way.iter().map(fast).sum::<f64>() <= TOLERANCE * TOLERANCE * changed {
                break;
            }
            z = self.cycle(left.clone(), s);
            let next = dots(&left, &z);
            for i in 0..n {
                way[i] = plus6(z[i], scale6(way[i], next / along_z));
            }
            along_z = next;
        }
        for i in 0..n {
            self.v[i] = to[i];
            self.u[i] = plus6(self.u[i], scale6(to[i], dt));
        }
        self.push.fill([0.0; 6]);
        self.time += dt;
        self.rounds += rounds;
        rounds
    }
}

/**
 * A wind of `wind` m/s along x, in gusts, at `x`, `time` s on: each gust
 * a wave passing along it, so what stands in a row sways one after
 * another.
 */
pub fn gusts(wind: f64, x: V3, time: f64) -> V3 {
    let gust = |every: f64, long: f64| (std::f64::consts::TAU * (time / every - x[0] / long)).sin();
    [wind * (1.0 + 0.5 * gust(3.1, 40.0) + 0.3 * gust(1.3, 15.0)), 0.0, 0.0]
}

#[cfg(test)]
mod tests;
