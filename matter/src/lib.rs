//! Matter (docs/mechanics.md): what stands, bends, breaks, falls and flows,
//! by one law, from a tree toppling to ground torn by a blast.
//!
//! Its mass is in points, a voxel each (`Point`), carried where they move;
//! its laws act on the lattice, at sites two voxels apart, which never
//! move: a step gathers the points' mass, momentum and stress to the
//! sites (`Grid`), finds the sites' speeds as the step ends (`solve`), and
//! hands each point back the speed about it, which carries it and strains
//! it (the material point method, MLS-MPM with APIC; docs/reading.md).
//! Nothing is a body: what is rigid is matter as stiff as wood, and two
//! pieces of matter meet where their voxels do (`Meet`), what stands still
//! as what moves.
//!
//! The law (`Point::yields`): matter is elastic, turned as it likes,
//! within its strength; past it, it is broken, and from then on holds
//! together only as it is pressed, by friction (Drucker–Prager). So a
//! tree is wood whole, a crack is wood broken, and soil torn up is soil
//! broken, a heap that slides as sand does. Matter that stands still
//! (`stand`) is the world about what moves, met as any other is.

// Small matrices and vectors by index read as the algebra does.
#![allow(clippy::needless_range_loop)]

use lattice::{FastMap, FastSet};

mod host;
mod solve;
#[cfg(test)]
mod tests;

pub use host::Voxel;
use solve::System;

pub type V3 = [f64; 3];
pub type M3 = [V3; 3];
pub type Q = [f64; 4];

/**
 * A material: density, kg/m³; stiffness, Pa, and Poisson's ratio; its
 * strength in tension while whole, Pa; and its friction, as the tangent
 * of the angle it slides past, whole or broken.
 */
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    pub rho: f64,
    pub e: f64,
    pub nu: f64,
    pub strength: f64,
    pub friction: f64,
}

pub const WOOD: Material = Material { rho: 600.0, e: 10e9, nu: 0.3, strength: 40e6, friction: 0.6 };
/** Soil: earth bound a little by roots and water, which broken is a heap of sand. */
pub const SOIL: Material = Material { rho: 1600.0, e: 50e6, nu: 0.3, strength: 10e3, friction: 0.7 };

impl Material {
    /** Twice its shear modulus, and Lamé's first parameter, Pa. */
    fn lame(&self) -> [f64; 2] {
        [self.e / (1.0 + self.nu), self.e * self.nu / ((1.0 + self.nu) * (1.0 - 2.0 * self.nu))]
    }

    /**
     * How far it may be sheared for how hard it is pressed: the cone of
     * Drucker–Prager that Mohr–Coulomb's friction meets in compression,
     * as the deviatoric stress's norm over the pressure.
     */
    fn cone(&self) -> f64 {
        let s = self.friction.atan().sin();
        (2.0f64 / 3.0).sqrt() * 6.0 * s / (3.0 - s)
    }

    /** How far into tension whole matter holds, as a pressure, Pa: so that pulled along a line it breaks at its strength. */
    fn holds(&self) -> f64 {
        self.strength / 3.0 + (2.0f64 / 3.0).sqrt() * self.strength / self.cone()
    }
}

/** The drag on matter pressed `back` hard into other matter, N s, of `friction`, sliding at `v` over it: as it slides, just its friction; as it creeps, no more than that. */
fn drag(friction: f64, back: f64, v: V3) -> f64 {
    friction * back / len(v).max(CREEP)
}

/** What creeps slower than this, m/s, over what it is pressed into is stuck to it. */
const CREEP: f64 = 1e-4;
/**
 * How far two voxels may sink into each other, of a voxel: as much as
 * would not be full of both, were each as full as it is evenly (a full one
 * as far into another as that is empty); short of half a voxel, or the
 * two would pass.
 */
const GIVE: f64 = 0.4;
/** What has sunk into other matter comes out of it so much of the way a step. */
const RISE: f64 = 0.2;
/** Sites are this many voxels apart. */
const APART: f64 = 2.0;
/** A step carries matter at most this much of the way between sites, and turns or strains it at most so far. */
const CARRY: f64 = 0.25;
const TURN: f64 = 0.02;
/** The speeds at the sites are found till what is unbalanced is this much of their momentum, or what falling a step gives; in so many rounds at most. */
const TOLERANCE: f64 = 1e-2;
const ROUNDS: usize = 1000;
/** How often a step guesses how its points answer and which voxels press each other, at most. */
const GUESSES: usize = 6;

const ID: M3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
const ZERO: M3 = [[0.0; 3]; 3];
const NONE: Q = [1.0, 0.0, 0.0, 0.0];

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn scale(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn len(a: V3) -> f64 {
    dot(a, a).sqrt()
}
fn times(m: &M3, v: V3) -> V3 {
    [dot(m[0], v), dot(m[1], v), dot(m[2], v)]
}
fn product(a: &M3, b: &M3) -> M3 {
    std::array::from_fn(|r| std::array::from_fn(|c| a[r][0] * b[0][c] + a[r][1] * b[1][c] + a[r][2] * b[2][c]))
}
fn transposed(a: &M3) -> M3 {
    std::array::from_fn(|r| std::array::from_fn(|c| a[c][r]))
}
fn plus(a: &M3, b: &M3) -> M3 {
    std::array::from_fn(|r| add(a[r], b[r]))
}
fn scaled(a: &M3, s: f64) -> M3 {
    [scale(a[0], s), scale(a[1], s), scale(a[2], s)]
}
fn outer(a: V3, b: V3) -> M3 {
    std::array::from_fn(|r| scale(b, a[r]))
}
fn trace(a: &M3) -> f64 {
    a[0][0] + a[1][1] + a[2][2]
}
fn norm(a: &M3) -> f64 {
    a.iter().map(|row| dot(*row, *row)).sum::<f64>().sqrt()
}
fn column(a: &M3, c: usize) -> V3 {
    [a[0][c], a[1][c], a[2][c]]
}
fn qmul(a: Q, b: Q) -> Q {
    [
        a[0] * b[0] - a[1] * b[1] - a[2] * b[2] - a[3] * b[3],
        a[0] * b[1] + a[1] * b[0] + a[2] * b[3] - a[3] * b[2],
        a[0] * b[2] - a[1] * b[3] + a[2] * b[0] + a[3] * b[1],
        a[0] * b[3] + a[1] * b[2] - a[2] * b[1] + a[3] * b[0],
    ]
}
/** The turn by `w`: about it, as far as it is long. */
fn exp(w: V3) -> Q {
    let angle = len(w);
    let s = if angle < 1e-12 { 0.5 } else { (angle / 2.0).sin() / angle };
    let q = [(angle / 2.0).cos(), w[0] * s, w[1] * s, w[2] * s];
    let l = q.iter().map(|v| v * v).sum::<f64>().sqrt();
    q.map(|v| v / l)
}
/** A turn as a matrix. */
pub fn matrix([w, x, y, z]: Q) -> M3 {
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - w * z), 2.0 * (x * z + w * y)],
        [2.0 * (x * y + w * z), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - w * x)],
        [2.0 * (x * z - w * y), 2.0 * (y * z + w * x), 1.0 - 2.0 * (x * x + y * y)],
    ]
}

/**
 * How `a` is turned, as `q` is taken nearer it: the turn whose axes lie
 * along a's as nearly as they may (Müller, Bender, Chentanez, Macklin,
 * "A robust method to extract the rotational part of deformations",
 * 2016), started where it was last.
 */
fn turn_of(a: &M3, q: &mut Q) {
    for _ in 0..16 {
        let r = matrix(*q);
        let (mut num, mut den) = ([0.0; 3], 0.0);
        for c in 0..3 {
            num = add(num, cross(column(&r, c), column(a, c)));
            den += dot(column(&r, c), column(a, c));
        }
        let w = scale(num, 1.0 / (den.abs() + 1e-9));
        if len(w) < 1e-12 {
            break;
        }
        *q = qmul(exp(w), *q);
    }
}

/**
 * How matter answers being strained, as a step ends: it bears it,
 * elastic; broken and pressed, it slides as friction lets it; or broken
 * and pulled, it comes apart and bears nothing.
 */
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Bears,
    Slides,
    Parts,
}

/** What the law makes of matter: how it answers; how it is turned; the stress it bears, in its own frame, Pa; whether it is broken. */
struct Law {
    answer: Answer,
    turn: Q,
    sigma: M3,
    broken: bool,
}

/**
 * The law: matter of `m`, strained and turned as `f` has it, its turn
 * found from `turn`. Elastic within its strength, turned as it likes;
 * past it, broken for good, and then it bears no pull, and only as much
 * shear as friction lets it for how hard it is pressed (Drucker–Prager).
 */
fn law(m: &Material, f: &M3, mut turn: Q, broken: bool) -> Law {
    turn_of(f, &mut turn);
    let s = product(&transposed(&matrix(turn)), f);
    let strain: M3 = std::array::from_fn(|i| std::array::from_fn(|j| 0.5 * (s[i][j] + s[j][i]) - ID[i][j]));
    let [mu2, lambda] = m.lame();
    let sigma = plus(&scaled(&strain, mu2), &scaled(&ID, lambda * trace(&strain)));
    let pressure = -trace(&sigma) / 3.0;
    let dev = plus(&sigma, &scaled(&ID, pressure));
    let (cone, shear) = (m.cone(), norm(&dev));
    let holds = |broken: bool| if broken { 0.0 } else { m.holds() };
    let broken = broken || pressure + holds(broken) < 0.0 || shear > cone * (pressure + holds(broken));
    let bound = pressure + holds(broken);
    if bound <= 0.0 {
        Law { answer: Answer::Parts, turn, sigma: scaled(&ID, -holds(broken)), broken }
    } else if shear > cone * bound {
        Law { answer: Answer::Slides, turn, sigma: plus(&scaled(&dev, cone * bound / shear), &scaled(&ID, -pressure)), broken }
    } else {
        Law { answer: Answer::Bears, turn, sigma, broken }
    }
}

/**
 * A point of matter: the voxel at rest it is; its material, by number;
 * whether at rest it holds on to matter that stands still next to it,
 * and across which of its faces (in the order of `VOXEL_FACES`) to what
 * moves (`pieces`);
 * how much of it there is, kg, and how much room it took at rest, m³;
 * where it is, m, and how fast it moves, m/s.
 * Whether it is broken: then it holds on to nothing. How it answered
 * its strain as the last step ended, and how it is turned. How fast its
 * speed changes across it, 1/s (`c`); how it is strained and turned,
 * elastically (`f`); and the stress it bears, Pa (Kirchhoff's).
 */
#[derive(Clone, Copy, Debug)]
pub struct Point {
    pub voxel: [i64; 3],
    pub material: u8,
    pub anchored: bool,
    pub holds: lattice::Holds,
    pub mass: f64,
    pub volume: f64,
    pub x: V3,
    pub v: V3,
    pub broken: bool,
    pub answer: Answer,
    pub turn: Q,
    c: M3,
    f: M3,
    stress: M3,
}

impl Point {
    /** The law, as the step ends: what it bears, strained as it is; what it bears no more is strain no more, it has flowed. Whether it broke. */
    fn yields(&mut self, m: &Material) -> bool {
        let law = law(m, &self.f, self.turn, self.broken);
        let broke = law.broken && !self.broken;
        (self.answer, self.turn, self.broken) = (law.answer, law.turn, law.broken);
        let [mu2, lambda] = m.lame();
        let mean = trace(&law.sigma) / 3.0;
        let strain = plus(&scaled(&plus(&law.sigma, &scaled(&ID, -mean)), 1.0 / mu2), &scaled(&ID, mean / (3.0 * lambda + mu2)));
        let r = matrix(self.turn);
        self.f = product(&r, &plus(&ID, &strain));
        self.stress = product(&product(&r, &law.sigma), &transposed(&r));
        broke
    }
}

/**
 * How stiff matter of `m` that answers so is against straining further
 * in a step, as twice the shear modulus and Lamé's first parameter.
 * What slides, `pressed` so hard (Pa) and shearing `sheared` as far in
 * a step, bears as much shear as friction lets it however fast it
 * shears: as stiff as gives that, as it shears so far, no stiffer than
 * it is whole. Shear it bore as the step began would push what it
 * reaches, unopposed, at any speed (a viscosity, found anew as a step
 * is guessed at, as friction is: `Meet`).
 */
fn stiffness(m: &Material, answer: Answer, pressed: f64, sheared: f64) -> [f64; 2] {
    let [mu2, lambda] = m.lame();
    match answer {
        Answer::Bears => [mu2, lambda],
        Answer::Slides => {
            let shear = (m.cone() * pressed.max(0.0) / sheared.max(1e-12)).min(mu2);
            [shear, lambda + (mu2 - shear) / 3.0]
        }
        Answer::Parts => [0.0, 0.0],
    }
}

/** How fast `c`, a gradient of speed, shears what it moves, 1/s: its deviator's norm. */
fn shearing(c: &M3) -> f64 {
    let rate: M3 = std::array::from_fn(|i| std::array::from_fn(|j| 0.5 * (c[i][j] + c[j][i])));
    norm(&plus(&rate, &scaled(&ID, -trace(&rate) / 3.0)))
}

/**
 * Two voxels of two pieces that touch (`apart`): a point, and a point or
 * a voxel that stands still. The way out of the second for the first;
 * how hard they are held apart, and dragged as they slide, kg (impulse a
 * m/s): as stiff as the softer, and friction as smooth as IPC's, as much
 * as they press for any speed but the least, sticking only as they creep
 * (`CREEP`); how fast they are to part, as far as they have sunk.
 */
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Meet {
    pub p: u32,
    pub q: Option<u32>,
    pub out: V3,
    pub held: f64,
    pub rise: f64,
    pub friction: f64,
    pub drag: f64,
}

impl Meet {
    /** Its two that move: the first, and less the second. */
    fn sides(&self) -> impl Iterator<Item = (u32, f64)> {
        [Some((self.p, 1.0)), self.q.map(|q| (q, -1.0))].into_iter().flatten()
    }

    /** How fast the first goes as the second sees it, of the speeds `v` at the sites. */
    fn by(&self, reach: &[Reach], v: &[V3]) -> V3 {
        self.sides().fold([0.0; 3], |by, (p, way)| add(by, scale(reach[p as usize].speed(v), way)))
    }
}

/** The voxel next to `v` across its face `f` (of `VOXEL_FACES`). */
fn next(v: [i64; 3], f: usize) -> [i64; 3] {
    std::array::from_fn(|a| v[a] + i64::from(lattice::VOXEL_FACES[f][a]))
}

/**
 * How far `x` is from a voxel's cube about `middle`, `size` across,
 * turned as `turn` has it, m, and the way out of it to `x`: from its
 * nearest point, or from its middle, if in it.
 */
fn from_cube(x: V3, middle: V3, turn: &M3, size: f64) -> (f64, V3) {
    let off = sub(x, middle);
    let beyond = times(&transposed(turn), off).map(|v| v.signum() * (v.abs() - size / 2.0).max(0.0));
    let far = len(beyond);
    let way = if far > 1e-9 * size { times(turn, beyond) } else { off };
    (far, scale(way, 1.0 / len(way).max(1e-30)))
}

/**
 * How far two voxels are from meeting, each where its middle is, turned
 * and as full as it is, of a voxel `size` across: the middle of either
 * and the other's cube, the nearer of the two, less half a voxel and as
 * far as they may sink into each other (`GIVE`); and the way out of the
 * second for the first. As far from the one as from the other.
 */
fn apart(a: (V3, &M3, f64), b: (V3, &M3, f64), size: f64) -> (f64, V3) {
    let give = (1.0 - a.2 * b.2).min(GIVE);
    let into = from_cube(a.0, b.0, b.1, size);
    let out = from_cube(b.0, a.0, a.1, size);
    let (far, way) = if into.0 <= out.0 { into } else { (out.0, scale(out.1, -1.0)) };
    (far - (0.5 - give) * size, way)
}

/**
 * The sites a point reaches, 27 of them, each by number; and, along each
 * axis, how much it weighs at each of the three, and the way to them, m.
 * A site's weight is the product of its three, and its way their ways:
 * a quarter of the room of each weight and way kept apart.
 */
struct Reach {
    at: [u32; 27],
    w: [[f64; 3]; 3],
    d: [[f64; 3]; 3],
}

impl Reach {
    /** Each site it reaches: by number, how much it weighs there, and the way from it to the site, m. */
    #[inline(always)]
    fn each(&self, mut f: impl FnMut(usize, f64, V3)) {
        for z in 0..3 {
            for y in 0..3 {
                for x in 0..3 {
                    let k = x + 3 * y + 9 * z;
                    f(self.at[k] as usize, self.w[0][x] * self.w[1][y] * self.w[2][z], [self.d[0][x], self.d[1][y], self.d[2][z]]);
                }
            }
        }
    }

    /** How fast a point moves, of the speeds `v` at the sites. */
    fn speed(&self, v: &[V3]) -> V3 {
        let mut speed = [0.0; 3];
        self.each(|i, w, _| speed = add(speed, scale(v[i], w)));
        speed
    }

    /** How fast a point moves, of the speeds `v` at the sites, and how fast that changes across it (`c`), the sites `d` (4/h²) apart. */
    fn motion(&self, v: &[V3], d: f64) -> (V3, M3) {
        let (mut speed, mut c) = ([0.0; 3], ZERO);
        self.each(|i, w, way| {
            let (s, g) = measured(v[i], w, way, d);
            (speed, c) = (add(speed, s), plus(&c, &g));
        });
        (speed, c)
    }

    /** `motion` transposed: what pushes the sites, of a push `f` on the point and a stress `s` across it, added to `out`. */
    #[inline(always)]
    fn spread(&self, (f, s): (V3, M3), d: f64, out: &mut [V3]) {
        self.each(|i, w, way| out[i] = add(out[i], scale(add(f, times(&s, scale(way, d))), w)));
    }
}

/** What a point measures of a speed `u` at a site it weighs `w`, `way` from it: `motion`'s part of it. */
#[inline(always)]
fn measured(u: V3, w: f64, way: V3, d: f64) -> (V3, M3) {
    (scale(u, w), outer(scale(u, w), scale(way, d)))
}

/**
 * The sites, for a step: those any point reaches, a speed at each for
 * each piece of matter there (`pieces`), each by number; and what was
 * gathered there of the piece.
 */
#[derive(Default)]
struct Grid {
    index: FastMap<([i64; 3], u32), u32>,
    site: Vec<[i64; 3]>,
    piece: Vec<u32>,
    mass: Vec<f64>,
    momentum: Vec<V3>,
    anchored: Vec<bool>,
}

impl Grid {
    fn at(&mut self, s: [i64; 3], piece: u32) -> u32 {
        let n = self.site.len() as u32;
        *self.index.entry((s, piece)).or_insert_with(|| {
            self.site.push(s);
            self.piece.push(piece);
            self.mass.push(0.0);
            self.momentum.push([0.0; 3]);
            self.anchored.push(false);
            n
        })
    }
}

/**
 * Each point's piece of matter: matter whole and held on to across faces
 * at rest, each holding on to the other (`Point::holds`), is a piece, a
 * continuum, which may pull on itself; what is broken is all one piece,
 * a heap, which may not. Each piece has speeds of its own at the sites
 * it reaches (as Bardenhagen's contact has it; docs/reading.md), and
 * pieces meet where their voxels touch (`Meet`): they push each other
 * and rub, but never pull. So a cut parts what it cuts, and what meets does
 * not stick, however near the sites are.
 */
fn pieces(points: &[Point], index: &FastMap<[i64; 3], u32>) -> Vec<u32> {
    let mut parent: Vec<usize> = (0..points.len()).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    for (i, p) in points.iter().enumerate().filter(|(_, p)| !p.broken) {
        for f in [1, 3, 5] {
            if let Some(&j) = index.get(&next(p.voxel, f))
                && p.holds >> f & 1 == 1
                && points[j as usize].holds >> lattice::opposite(f) & 1 == 1
                && !points[j as usize].broken
            {
                let (a, b) = (root(&mut parent, i), root(&mut parent, j as usize));
                parent[a] = b;
            }
        }
    }
    (0..points.len()).map(|i| if points[i].broken { 0 } else { root(&mut parent, i) as u32 + 1 }).collect()
}

/**
 * Each point's weight at the sites about it, by the quadratic B-spline,
 * and the mass and momentum gathered there of its piece, each point
 * moving as `motion` has it: at a speed, and that changing across it
 * (`c`).
 */
fn gather(points: &[Point], pieces: &[u32], h: f64, motion: impl Fn(&Point) -> (V3, M3)) -> (Grid, Vec<Reach>) {
    let mut grid = Grid::default();
    let mut reach: Vec<Reach> = Vec::with_capacity(points.len());
    let d = 4.0 / (h * h);
    for (p, &piece) in points.iter().zip(pieces) {
        let (v, c) = motion(p);
        let at = p.x.map(|v| v / h);
        let base = at.map(|v| (v - 0.5).floor() as i64);
        let fx: V3 = std::array::from_fn(|a| at[a] - base[a] as f64);
        let w: [[f64; 3]; 3] = std::array::from_fn(|a| {
            let f = fx[a];
            [0.5 * (1.5 - f).powi(2), 0.75 - (f - 1.0).powi(2), 0.5 * (f - 0.5).powi(2)]
        });
        let mut r = Reach { at: [0; 27], w, d: std::array::from_fn(|a| std::array::from_fn(|o| (o as f64 - fx[a]) * h)) };
        for k in 0..27 {
            r.at[k] = grid.at([base[0] + k as i64 % 3, base[1] + k as i64 / 3 % 3, base[2] + k as i64 / 9], piece);
        }
        r.each(|i, w, _| {
            grid.mass[i] += w * p.mass;
            grid.anchored[i] |= p.anchored && !p.broken;
        });
        r.spread((scale(v, p.mass), scaled(&c, p.mass / d)), d, &mut grid.momentum);
        reach.push(r);
    }
    (grid, reach)
}

/** Matter, some of it moving, the rest standing still about it, on sites `APART` voxels of `size` m apart. */
pub struct Field {
    size: f64,
    materials: Vec<Material>,
    pub points: Vec<Point>,
    still: FastMap<[i64; 3], u8>,
    /** Of each point, by the voxel it is at rest, its number. */
    index: FastMap<[i64; 3], u32>,
    pub gravity: V3,
    /** Seconds stepped; rounds the last step took to find its speeds; points broken. */
    pub time: f64,
    pub rounds: usize,
    pub broke: usize,
}

impl Field {
    /** A field of voxels `size` m across, of these materials, holding nothing yet. */
    pub fn new(size: f64, materials: &[Material]) -> Field {
        Field {
            size,
            materials: materials.to_vec(),
            points: Vec::new(),
            still: FastMap::default(),
            index: FastMap::default(),
            gravity: [0.0, -9.81, 0.0],
            time: 0.0,
            rounds: 0,
            broke: 0,
        }
    }

    /** How far apart the sites are, m. */
    pub fn spacing(&self) -> f64 {
        APART * self.size
    }

    /**
     * Matter that moves: a point of the voxel `voxel`, at rest at its
     * middle, of `material`, `fill` of it full; holding on across the
     * faces `holds` to what moves, if that holds on to it; `anchored` if
     * it holds on to matter that stands still next to it.
     */
    pub fn add(&mut self, voxel: [i64; 3], material: u8, fill: f64, holds: lattice::Holds, anchored: bool) {
        let m = self.materials[material as usize];
        let volume = self.size.powi(3) * fill;
        self.index.insert(voxel, self.points.len() as u32);
        self.points.push(Point {
            voxel,
            material,
            anchored,
            holds,
            mass: m.rho * volume,
            volume,
            x: voxel.map(|v| (v as f64 + 0.5) * self.size),
            v: [0.0; 3],
            broken: false,
            answer: Answer::Bears,
            turn: NONE,
            c: ZERO,
            f: ID,
            stress: ZERO,
        });
    }

    /** Matter that stands still, at the voxel `voxel`, of `material`: it holds the sites about it. */
    pub fn stand(&mut self, voxel: [i64; 3], material: u8) {
        self.still.insert(voxel, material);
    }

    /** The voxels that stand still. */
    pub fn standing(&self) -> impl Iterator<Item = &[i64; 3]> {
        self.still.keys()
    }

    /**
     * Energy let go at `at`, J: the matter about it thrown out of it as it
     * swells, the faster the nearer, within `radius` of it, m; as much
     * more energy in it as the sites carry. Smoothly, as the sites can
     * carry it, over a few of them at least: what differs across a site
     * the sites do not carry, and what they do not, nothing feels.
     */
    pub fn blast(&mut self, at: V3, radius: f64, energy: f64) {
        let h = self.spacing();
        let reach = radius.max(2.0 * h);
        // Swelling as fast as `(1 - q)²` of how far out, q its distance squared over the reach's.
        let swells = |x: V3| -> (V3, M3) {
            let r = sub(x, at);
            let q = dot(r, r) / (reach * reach);
            if q >= 1.0 {
                return ([0.0; 3], ZERO);
            }
            let s = (1.0 - q) * (1.0 - q);
            (scale(r, s), plus(&scaled(&ID, s), &outer(r, scale(r, -4.0 * (1.0 - q) / (reach * reach)))))
        };
        let (grid, _) = gather(&self.points, &pieces(&self.points, &self.index), h, |p| swells(p.x));
        let carried: f64 = (0..grid.site.len()).map(|i| 0.5 * dot(grid.momentum[i], grid.momentum[i]) / grid.mass[i].max(1e-30)).sum();
        let rate = (energy / carried.max(1e-30)).sqrt();
        for p in &mut self.points {
            let (v, c) = swells(p.x);
            p.v = add(p.v, scale(v, rate));
            p.c = plus(&p.c, &scaled(&c, rate));
        }
    }

    /** How fast the fastest point moves, m/s. */
    pub fn fastest(&self) -> f64 {
        self.points.iter().map(|p| len(p.v)).fold(0.0, f64::max)
    }

    /** Whether the site `s` is held: matter whole that holds on to what stands still reaches it, and that is about its corner. */
    fn held(&self, s: [i64; 3], anchored: bool) -> bool {
        let corner = s.map(|v| v * APART as i64);
        anchored && (0..8).any(|i| self.still.contains_key(&[corner[0] - (i & 1), corner[1] - (i >> 1 & 1), corner[2] - (i >> 2 & 1)]))
    }

    /**
     * The voxels that meet, of two pieces: each two points, and each point
     * and voxel that stands still, that touch (`apart`); each held apart as
     * stiff as the softer of the two (`held`, of each point), to come no
     * nearer, and to part as far as they have sunk into each other over a
     * step `dt` and a few more (`RISE`).
     */
    fn meeting(&self, piece: &[u32], held: &[f64], dt: f64) -> Vec<Meet> {
        let size = self.size;
        let turns: Vec<M3> = self.points.iter().map(|p| matrix(p.turn)).collect();
        let friction = |m: u8| self.materials[m as usize].friction;
        let mut meeting = Vec::new();
        let mut meet = |p: usize, q: Option<u32>, (gap, out): (f64, V3), material: u8, stiff: f64| {
            if gap < 0.0 {
                meeting.push(Meet {
                    p: p as u32,
                    q,
                    out,
                    held: held[p].min(stiff),
                    rise: -RISE * gap / dt,
                    friction: 0.5 * (friction(self.points[p].material) + friction(material)),
                    drag: 0.0,
                });
            }
        };
        // Points by the cube of sites they are in: two that meet are nearer than a site.
        let cell = |x: V3| x.map(|v| (v / self.spacing()).floor() as i64);
        let mut cells: FastMap<[i64; 3], Vec<u32>> = FastMap::default();
        for (i, p) in self.points.iter().enumerate() {
            cells.entry(cell(p.x)).or_default().push(i as u32);
        }
        let seen = |i: usize| (self.points[i].x, &turns[i], self.points[i].volume / size.powi(3));
        for (i, p) in self.points.iter().enumerate() {
            let c = cell(p.x);
            for o in 0..27 {
                let near = [c[0] + o % 3 - 1, c[1] + o / 3 % 3 - 1, c[2] + o / 9 - 1];
                for &j in cells.get(&near).into_iter().flatten().filter(|&&j| j as usize > i && piece[j as usize] != piece[i]) {
                    let q = &self.points[j as usize];
                    meet(i, Some(j), apart(seen(i), seen(j as usize), size), q.material, held[j as usize]);
                }
            }
            // What stands still is matter that does not move: as stiff as anything, full.
            let v = p.x.map(|v| (v / size).floor() as i64);
            for o in (0..27).take_while(|_| !self.still.is_empty()) {
                let voxel = [v[0] + o % 3 - 1, v[1] + o / 3 % 3 - 1, v[2] + o / 9 - 1];
                if let Some(&m) = self.still.get(&voxel) {
                    meet(i, None, apart(seen(i), (voxel.map(|v| (v as f64 + 0.5) * size), &ID, 1.0), size), m, f64::INFINITY);
                }
            }
        }
        meeting
    }

    /**
     * A step, of `most` seconds at most, and shorter as matter moves,
     * turns or strains fast: so that it never goes far between sites in
     * one, and what turns stays as long as it was. How long it was.
     *
     * Its speeds are found as matter is as the step ends (backward
     * Euler): how each point answers then (`law`), and which voxels that
     * meet press each other, and how hard, are guessed, the speeds found
     * for that, and guessed again from what they found, till the guesses
     * hold.
     */
    pub fn step(&mut self, most: f64) -> f64 {
        let h = self.spacing();
        let d = 4.0 / (h * h);
        let piece = pieces(&self.points, &self.index);
        let (grid, reach) = gather(&self.points, &piece, h, |p| (p.v, p.c));
        let n = grid.site.len();
        // How long the step is: as the speeds gathered at the sites have it, how fast matter moves and turns or strains
        // there, whatever it was told it did.
        let speeds: Vec<V3> = (0..n).map(|i| scale(grid.momentum[i], 1.0 / grid.mass[i].max(1e-30))).collect();
        let (fastest, quickest) = reach.iter().fold((0.0f64, 0.0f64), |(most, quick), r| {
            let (v, c) = r.motion(&speeds, d);
            (most.max(len(v)), quick.max(norm(&c)))
        });
        let dt = most.min(CARRY * h / fastest.max(1e-9)).min(TURN / quickest.max(1e-9));
        let still: Vec<bool> = (0..n).map(|i| self.held(grid.site[i], grid.anchored[i])).collect();
        // What each site would move at as the step ends, falling, pushed by nothing but its weight: not as it is pushed by the
        // stress as the step began, as what stiff matter pushes over a whole step is far from what it does.
        let fell: Vec<V3> = (0..n)
            .map(|i| if still[i] { [0.0; 3] } else { add(scale(grid.momentum[i], 1.0 / grid.mass[i].max(1e-30)), scale(self.gravity, dt)) })
            .collect();
        // How hard each point would be held out of what it meets, as stiff as it is.
        let held: Vec<f64> = self
            .points
            .iter()
            .map(|p| {
                let [mu2, lambda] = self.materials[p.material as usize].lame();
                p.mass + (mu2 + lambda) * p.volume * d * dt * dt
            })
            .collect();
        let meeting = self.meeting(&piece, &held, dt);
        // Those that press each other as the speeds `v` have them: how hard, for `weight` of them, and so how much they drag.
        let pressing = |v: &[V3], weight: &dyn Fn(&Meet) -> f64| -> Vec<Option<Meet>> {
            meeting
                .iter()
                .map(|m| {
                    let by = m.by(&reach, v);
                    let back = weight(m) * (m.rise - dot(by, m.out));
                    (back > 0.0).then(|| Meet { drag: drag(m.friction, back, sub(by, scale(m.out, dot(by, m.out)))), ..*m })
                })
                .collect()
        };
        // At first, as their weight would drag them falling.
        let mass = |p: Option<u32>| p.map_or(f64::INFINITY, |p| self.points[p as usize].mass);
        let mut meets = pressing(&fell, &|m| mass(Some(m.p)).min(mass(m.q)));
        let mut answers: Vec<Answer> = self.points.iter().map(|p| p.answer).collect();
        let mut rates: Vec<f64> = self.points.iter().map(|p| shearing(&p.c)).collect();
        let mut v = fell.clone();
        // Enough: what is left unbalanced at each site small beside its momentum, or what it gains falling a step: the
        // pushes back from what stands still are read from it.
        let fall = len(self.gravity) * dt;
        let enough = TOLERANCE
            * TOLERANCE
            * (0..n)
                .map(|i| {
                    let speed = len(grid.momentum[i]) / grid.mass[i].max(1e-30) + fall;
                    (grid.mass[i] * speed).powi(2)
                })
                .sum::<f64>();
        self.rounds = 0;
        let mut kept = solve::Kept::default();
        let volume: Vec<f64> = self.points.iter().map(|p| p.volume).collect();
        for _ in 0..GUESSES {
            let stiff: Vec<[f64; 2]> = (0..self.points.len())
                .map(|i| {
                    let p = &self.points[i];
                    stiffness(&self.materials[p.material as usize], answers[i], -trace(&p.stress) / 3.0, rates[i] * dt)
                })
                .collect();
            // What the sites would move at as the step ends, pushed by the stress as it began and their weight.
            let mut force = vec![[0.0; 3]; n];
            for ((p, r), &a) in self.points.iter().zip(&reach).zip(&answers) {
                // What slides bears its shear as it flows (`stiffness`): of what it bore, only its pressure is kept.
                let stress = match a {
                    Answer::Bears => p.stress,
                    Answer::Slides => scaled(&ID, trace(&p.stress) / 3.0),
                    Answer::Parts => continue,
                };
                r.spread(([0.0; 3], scaled(&stress, -p.volume)), d, &mut force);
            }
            let free: Vec<V3> = (0..n)
                .map(|i| {
                    let m = grid.mass[i].max(1e-30);
                    add(scale(grid.momentum[i], 1.0 / m), scale(add(self.gravity, scale(force[i], 1.0 / m)), dt))
                })
                .collect();
            let mut b: Vec<V3> = (0..n).map(|i| scale(free[i], grid.mass[i])).collect();
            for m in meets.iter().flatten() {
                for (p, way) in m.sides() {
                    reach[p as usize].spread((scale(m.out, way * m.held * m.rise), ZERO), d, &mut b);
                }
            }
            let met: Vec<Meet> = meets.iter().flatten().copied().collect();
            let system = System::new(&grid.mass, &grid.site, &grid.piece, &reach, &volume, &stiff, &still, &met, h, dt);
            self.rounds += system.solve(&b, &mut v, enough, &mut kept);
            // How each point would answer, and how hard what meets presses.
            let (next, flows): (Vec<Answer>, Vec<f64>) = self
                .points
                .iter()
                .zip(&reach)
                .map(|(p, r)| {
                    let c = r.motion(&v, d).1;
                    let f = product(&plus(&ID, &scaled(&c, dt)), &p.f);
                    (law(&self.materials[p.material as usize], &f, p.turn, p.broken).answer, shearing(&c))
                })
                .unzip();
            rates = flows;
            let pressing = pressing(&v, &|m| m.held);
            let alike = |a: Option<f64>, b: Option<f64>| match (a, b) {
                (Some(a), Some(b)) => (a - b).abs() <= 0.1 * a.max(b),
                (a, b) => a.is_none() && b.is_none(),
            };
            let same = next == answers && pressing.iter().zip(&meets).all(|(a, b)| alike(a.map(|m| m.drag), b.map(|m| m.drag)));
            (answers, meets) = (next, pressing);
            if same {
                break;
            }
        }
        for (p, r) in self.points.iter_mut().zip(&reach) {
            (p.v, p.c) = r.motion(&v, d);
            p.x = add(p.x, scale(p.v, dt));
            p.f = product(&plus(&ID, &scaled(&p.c, dt)), &p.f);
            if p.yields(&self.materials[p.material as usize]) {
                self.broke += 1;
            }
        }
        self.time += dt;
        dt
    }
}
