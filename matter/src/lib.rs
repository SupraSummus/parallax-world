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

mod crew;
mod host;
mod solve;
#[cfg(test)]
mod tests;

pub use crew::Crew;
use crew::Part;
pub use host::{HOLDS_ALL, Holds, Lies, Voxel};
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
    /** What the law asks of it, found once. */
    fn moduli(&self) -> Moduli {
        let s = self.friction.atan().sin();
        let cone = (2.0f64 / 3.0).sqrt() * 6.0 * s / (3.0 - s);
        Moduli {
            rho: self.rho,
            friction: self.friction,
            mu2: self.e / (1.0 + self.nu),
            lambda: self.e * self.nu / ((1.0 + self.nu) * (1.0 - 2.0 * self.nu)),
            cone,
            holds: self.strength / 3.0 + (2.0f64 / 3.0).sqrt() * self.strength / cone,
        }
    }
}

/**
 * A material as the law asks of it: its density and friction; twice its
 * shear modulus, and Lamé's first parameter, Pa; how far it may be
 * sheared for how hard it is pressed, the cone of Drucker–Prager that
 * Mohr–Coulomb's friction meets in compression, as the deviatoric
 * stress's norm over the pressure; and how far into tension it holds
 * whole, as a pressure, Pa, so that pulled along a line it breaks at its
 * strength.
 */
#[derive(Clone, Copy, Debug)]
struct Moduli {
    rho: f64,
    friction: f64,
    mu2: f64,
    lambda: f64,
    cone: f64,
    holds: f64,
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
/**
 * The speeds at the sites are found till what is left unbalanced at each
 * is this much of what the step changes its momentum by, or of what
 * falling a step gives it; in so many rounds at most. Not of its
 * momentum: a step is shorter the faster matter goes, and pushes it less,
 * till all it is pushed by would be as good as balanced.
 */
const TOLERANCE: f64 = 1e-2;
const ROUNDS: usize = 1000;
/** What is left unbalanced at a site is found no nearer than this much of its momentum: as that is rounded. */
const ROUNDING: f64 = 1e-9;
/** How often a step guesses how its points answer and which voxels press each other, at most. */
const GUESSES: usize = 6;
/**
 * Matter lies still when no point of it moves, as a step begins or ends,
 * as fast as this share of what its weight gives it over the step: so
 * none is pushed by more than twice this share of its weight either.
 * Balanced, not only slow.
 */
const SETTLED: f64 = 0.01;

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
 * 2016), started where it was last. Each turn is Newton's, done in two
 * or so; theirs, a third of the way each, where Newton's would not do.
 */
fn turn_of(a: &M3, q: &mut Q) {
    for _ in 0..16 {
        let r = matrix(*q);
        let (mut num, mut den) = ([0.0; 3], 0.0);
        for c in 0..3 {
            num = add(num, cross(column(&r, c), column(a, c)));
            den += dot(column(&r, c), column(a, c));
        }
        // How what they turn by changes as it turns (the Hessian): tr(s) - s, s the symmetric part of a's axes on r's.
        let m = product(a, &transposed(&r));
        let hessian: M3 = std::array::from_fn(|i| std::array::from_fn(|j| ID[i][j] * den - 0.5 * (m[i][j] + m[j][i])));
        let w = match solved(&hessian, num) {
            Some(w) if dot(w, num) > 0.0 && len(w) < 1.0 => w,
            _ => scale(num, 1.0 / (den.abs() + 1e-9)),
        };
        if len(w) < 1e-12 {
            break;
        }
        *q = qmul(exp(w), *q);
    }
}

/** `x` where `m` times it is `b`, if `m` is far from singular. */
fn solved(m: &M3, b: V3) -> Option<V3> {
    let cofactor: M3 = std::array::from_fn(|i| cross(m[(i + 1) % 3], m[(i + 2) % 3]));
    let det = dot(m[0], cofactor[0]);
    (det.abs() > 1e-12 * norm(m).powi(3)).then(|| scale(times(&transposed(&cofactor), b), 1.0 / det))
}

/**
 * How matter answers being strained, as a step ends: it bears it,
 * elastic; broken and pressed, it slides as friction lets it; or broken
 * and pulled, it comes apart and bears nothing.
 */
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Answer {
    #[default]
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
fn law(m: &Moduli, f: &M3, mut turn: Q, broken: bool) -> Law {
    turn_of(f, &mut turn);
    let s = product(&transposed(&matrix(turn)), f);
    let strain: M3 = std::array::from_fn(|i| std::array::from_fn(|j| 0.5 * (s[i][j] + s[j][i]) - ID[i][j]));
    let (mu2, lambda) = (m.mu2, m.lambda);
    let sigma = plus(&scaled(&strain, mu2), &scaled(&ID, lambda * trace(&strain)));
    let pressure = -trace(&sigma) / 3.0;
    let dev = plus(&sigma, &scaled(&ID, pressure));
    let (cone, shear) = (m.cone, norm(&dev));
    let holds = |broken: bool| if broken { 0.0 } else { m.holds };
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
    pub holds: Holds,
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
    fn yields(&mut self, m: &Moduli) -> bool {
        let law = law(m, &self.f, self.turn, self.broken);
        let broke = law.broken && !self.broken;
        (self.answer, self.turn, self.broken) = (law.answer, law.turn, law.broken);
        let (mu2, lambda) = (m.mu2, m.lambda);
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
fn stiffness(m: &Moduli, answer: Answer, pressed: f64, sheared: f64) -> [f64; 2] {
    let (mu2, lambda) = (m.mu2, m.lambda);
    match answer {
        Answer::Bears => [mu2, lambda],
        Answer::Slides => {
            let shear = (m.cone * pressed.max(0.0) / sheared.max(1e-12)).min(mu2);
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
 * (`CREEP`); how fast they are to part, as far as they have sunk. Which
 * two voxels at rest they are, the same from step to step (`Touch`).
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
    pub touch: Touch,
}

/** Two voxels that meet, each where it was at rest, the lesser first: the same whichever is the point. */
type Touch = [[i64; 3]; 2];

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
 * The sites a point reaches, 27 of them, each by number; and where it is
 * among them along each axis, of the way between two, the sites `h` m
 * apart: what it weighs each and the way to each are found from that.
 */
struct Reach {
    at: [u32; 27],
    fx: V3,
    h: f64,
}

impl Reach {
    /** Each site it reaches: by number, how much it weighs there, and the way from it to the site, m. */
    #[inline(always)]
    fn each(&self, mut f: impl FnMut(usize, f64, V3)) {
        let (w, d) = self.axes();
        for z in 0..3 {
            for y in 0..3 {
                for x in 0..3 {
                    let k = x + 3 * y + 9 * z;
                    f(self.at[k] as usize, w[0][x] * w[1][y] * w[2][z], [d[0][x], d[1][y], d[2][z]]);
                }
            }
        }
    }

    /** Along each axis, how much it weighs at each of the three sites, by the quadratic B-spline, and the way to them, m. */
    #[inline(always)]
    fn axes(&self) -> ([V3; 3], [V3; 3]) {
        let w = self.fx.map(|f| [0.5 * (1.5 - f) * (1.5 - f), 0.75 - (f - 1.0) * (f - 1.0), 0.5 * (f - 0.5) * (f - 0.5)]);
        (w, self.fx.map(|f| [-f * self.h, (1.0 - f) * self.h, (2.0 - f) * self.h]))
    }

    /** How fast a point moves, of the speeds `v` at the sites. */
    fn speed(&self, v: &[V3]) -> V3 {
        let mut speed = [0.0; 3];
        self.each(|i, w, _| speed = add(speed, scale(v[i], w)));
        speed
    }

    /**
     * How fast a point moves, of the speeds `v` at the sites, and how fast
     * that changes across it (`c`), the sites `d` (4/h²) apart: what it
     * `measured` of each, summed axis by axis, as a site's weight and way
     * are its three axes'.
     */
    #[inline(always)]
    fn motion(&self, v: &[V3], d: f64) -> (V3, M3) {
        let (w, way) = self.axes();
        let mut sums = [[0.0; 3]; 4];
        for x in 0..3 {
            let mut ys = [[0.0; 3]; 3];
            for y in 0..3 {
                let (mut zs, mut along) = ([0.0; 3], [0.0; 3]);
                for z in 0..3 {
                    let u = scale(v[self.at[x + 3 * y + 9 * z] as usize], w[2][z]);
                    (zs, along) = (add(zs, u), add(along, scale(u, way[2][z])));
                }
                ys[0] = add(ys[0], scale(zs, w[1][y]));
                ys[1] = add(ys[1], scale(zs, w[1][y] * way[1][y]));
                ys[2] = add(ys[2], scale(along, w[1][y]));
            }
            sums[0] = add(sums[0], scale(ys[0], w[0][x]));
            sums[1] = add(sums[1], scale(ys[0], w[0][x] * way[0][x]));
            sums[2] = add(sums[2], scale(ys[1], w[0][x]));
            sums[3] = add(sums[3], scale(ys[2], w[0][x]));
        }
        (sums[0], std::array::from_fn(|r| [d * sums[1][r], d * sums[2][r], d * sums[3][r]]))
    }

    /** `motion` transposed: what pushes the sites, of a push `f` on the point and a stress `s` across it, each site's to `into`. */
    #[inline(always)]
    fn spread(&self, (f, s): (V3, M3), d: f64, mut into: impl FnMut(usize, V3)) {
        let (w, way) = self.axes();
        let across: [V3; 3] = std::array::from_fn(|a| scale(column(&s, a), d));
        let zs: [V3; 3] = std::array::from_fn(|z| scale(across[2], way[2][z]));
        for x in 0..3 {
            let fx = add(f, scale(across[0], way[0][x]));
            for y in 0..3 {
                let (fy, wy) = (add(fx, scale(across[1], way[1][y])), w[0][x] * w[1][y]);
                for z in 0..3 {
                    into(self.at[x + 3 * y + 9 * z] as usize, scale(add(fy, zs[z]), wy * w[2][z]));
                }
            }
        }
    }
}

/** What adds what a point spreads to the sites, as `Cubes::scatter` hands them. */
fn adding<'a>(into: &'a mut Part<'_, V3>) -> impl FnMut(usize, V3) + 'a {
    |i, v| {
        let o = into.at(i);
        *o = add(*o, v);
    }
}

/**
 * Things by colour, none of a colour touching what another of it does:
 * so those of a colour are done side by side, on any threads, and what
 * they add to one place is added in one order, colour by colour, however
 * many threads.
 */
#[derive(Default)]
struct Colours {
    order: Vec<u32>,
    /** Where each colour begins in `order`, and where the last ends. */
    starts: Vec<usize>,
}

impl Colours {
    /** Of things each of the colour it has. */
    fn new(colour: &[usize]) -> Colours {
        let mut order: Vec<u32> = (0..colour.len() as u32).collect();
        order.sort_by_key(|&a| colour[a as usize]);
        let mut starts = vec![0];
        for (k, &a) in order.iter().enumerate() {
            while starts.len() <= colour[a as usize] {
                starts.push(k);
            }
        }
        starts.push(order.len());
        Colours { order, starts }
    }

    /**
     * `f` of each thing, colour by colour, the other way if `back`: those
     * of a colour in runs, `least` long at least, on any thread, each run
     * with what `with` makes it.
     */
    fn each<S>(&self, crew: &Crew, back: bool, least: usize, with: impl Fn() -> S + Sync, f: impl Fn(&mut S, usize) + Sync) {
        let colours = self.starts.len() - 1;
        for k in 0..colours {
            let c = if back { colours - 1 - k } else { k };
            let things = &self.order[self.starts[c]..self.starts[c + 1]];
            crew.runs(things.len(), least, |run| {
                let mut with = with();
                for &a in &things[run] {
                    f(&mut with, a as usize);
                }
            });
        }
    }
}

/**
 * The points by the cube of eight sites their reach begins in, each
 * cube's in order, and the cubes by colour: a point reaches three sites
 * along each axis from where it begins, in its cube and the next, so two
 * cubes of a colour, two apart along some axis, reach no site in common.
 */
struct Cubes {
    points: Vec<u32>,
    /** Where each cube's points begin, and where the last's end. */
    starts: Vec<usize>,
    colours: Colours,
}

impl Cubes {
    /** Of the points, where each one's reach begins, in sites. */
    fn new(begins: &[[i64; 3]]) -> Cubes {
        let cube = |p: u32| begins[p as usize].map(|v| v.div_euclid(2));
        let mut points: Vec<u32> = (0..begins.len() as u32).collect();
        points.sort_by_key(|&p| cube(p));
        let starts: Vec<usize> =
            (0..=points.len()).filter(|&k| k == 0 || k == points.len() || cube(points[k]) != cube(points[k - 1])).collect();
        let colour: Vec<usize> = starts[..starts.len() - 1]
            .iter()
            .map(|&k| cube(points[k]).iter().enumerate().map(|(a, v)| (v.rem_euclid(2) as usize) << a).sum())
            .collect();
        Cubes { points, starts, colours: Colours::new(&colour) }
    }

    /** `f` of each point, adding into `out` (`Part`) at the sites it reaches alone, with what `with` makes each run. */
    fn scatter<T: Send, S>(&self, crew: &Crew, out: &mut [T], with: impl Fn() -> S + Sync, f: impl Fn(&mut S, &mut Part<T>, usize) + Sync) {
        let out = Part::new(out);
        self.colours.each(
            crew,
            false,
            1,
            || (with(), out.again()),
            |(with, into), cube| {
                for &p in &self.points[self.starts[cube]..self.starts[cube + 1]] {
                    f(with, into, p as usize);
                }
            },
        );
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
fn gather(crew: &Crew, points: &[Point], pieces: &[u32], h: f64, motion: impl Fn(&Point) -> (V3, M3) + Sync) -> (Grid, Vec<Reach>, Cubes) {
    let mut grid = Grid::default();
    let begins: Vec<[i64; 3]> = points.iter().map(|p| p.x.map(|v| (v / h - 0.5).floor() as i64)).collect();
    let mut reach: Vec<Reach> = points
        .iter()
        .zip(&begins)
        .map(|(p, base)| Reach { at: [0; 27], fx: std::array::from_fn(|a| p.x[a] / h - base[a] as f64), h })
        .collect();
    let cubes = Cubes::new(&begins);
    // The sites numbered as the points are, cube by cube: what is near in the lattice is near in memory, and threads
    // that write sites apart write apart.
    for &p in &cubes.points {
        let (base, piece) = (begins[p as usize], pieces[p as usize]);
        for k in 0..27 {
            reach[p as usize].at[k] = grid.at([base[0] + k as i64 % 3, base[1] + k as i64 / 3 % 3, base[2] + k as i64 / 9], piece);
        }
    }
    let d = 4.0 / (h * h);
    let mut gathered = vec![(0.0, [0.0; 3], false); grid.site.len()];
    cubes.scatter(
        crew,
        &mut gathered,
        || (),
        |_, into, i| {
            let (p, r) = (&points[i], &reach[i]);
            let (v, c) = motion(p);
            r.each(|i, w, _| {
                let (mass, _, anchored) = into.at(i);
                (*mass, *anchored) = (*mass + w * p.mass, *anchored || p.anchored && !p.broken);
            });
            r.spread((scale(v, p.mass), scaled(&c, p.mass / d)), d, |i, m| {
                let momentum = &mut into.at(i).1;
                *momentum = add(*momentum, m);
            });
        },
    );
    (grid.mass, grid.momentum, grid.anchored) =
        (gathered.iter().map(|g| g.0).collect(), gathered.iter().map(|g| g.1).collect(), gathered.iter().map(|g| g.2).collect());
    (grid, reach, cubes)
}

/** Matter, some of it moving, the rest standing still about it, on sites `APART` voxels of `size` m apart. */
pub struct Field {
    size: f64,
    materials: Vec<Moduli>,
    pub points: Vec<Point>,
    still: FastMap<[i64; 3], u8>,
    /** Of each point, by the voxel it is at rest, its number. */
    index: FastMap<[i64; 3], u32>,
    /** The sites' stiffest motion as the last step found it, each site by where it is and whose piece (`solve::Kept`). */
    stiffest: FastMap<([i64; 3], u32), V3>,
    /** How hard each two voxels that met as the last step ended dragged as they slid, where that held (`Meet`). */
    dragged: FastMap<Touch, f64>,
    pub gravity: V3,
    /** The threads a step's work is shared among. */
    pub crew: Crew,
    /** Seconds stepped; rounds the last step took to find its speeds; points broken. */
    pub time: f64,
    pub rounds: usize,
    pub broke: usize,
    /** Whether it lies still, as the last step found it (`SETTLED`). */
    pub settled: bool,
}

impl Field {
    /** A field of voxels `size` m across, of these materials, holding nothing yet. */
    pub fn new(size: f64, materials: &[Material]) -> Field {
        Field {
            size,
            materials: materials.iter().map(Material::moduli).collect(),
            points: Vec::new(),
            still: FastMap::default(),
            index: FastMap::default(),
            stiffest: FastMap::default(),
            dragged: FastMap::default(),
            gravity: [0.0, -9.81, 0.0],
            crew: Crew::alone(),
            time: 0.0,
            rounds: 0,
            broke: 0,
            settled: false,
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
    pub fn add(&mut self, voxel: [i64; 3], material: u8, fill: f64, holds: Holds, anchored: bool) {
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
        let (grid, ..) = gather(&self.crew, &self.points, &pieces(&self.points, &self.index), h, |p| swells(p.x));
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
        let mut meet = |p: usize, q: Option<u32>, (gap, out): (f64, V3), material: u8, stiff: f64, other: [i64; 3]| {
            if gap < 0.0 {
                let voxel = self.points[p].voxel;
                meeting.push(Meet {
                    p: p as u32,
                    q,
                    out,
                    held: held[p].min(stiff),
                    rise: -RISE * gap / dt,
                    friction: 0.5 * (friction(self.points[p].material) + friction(material)),
                    drag: 0.0,
                    touch: [voxel.min(other), voxel.max(other)],
                });
            }
        };
        // Points by the cube of sites they are in, in order: two that meet are nearer than a site, so in the same cube or
        // next to each other; each two cubes looked at once.
        let cell = |x: V3| x.map(|v| (v / self.spacing()).floor() as i64);
        let mut order: Vec<([i64; 3], u32)> = self.points.iter().enumerate().map(|(i, p)| (cell(p.x), i as u32)).collect();
        order.sort_unstable();
        let mut runs: FastMap<[i64; 3], (usize, usize)> = FastMap::default();
        for (k, &(c, _)) in order.iter().enumerate() {
            runs.entry(c).or_insert((k, k)).1 = k + 1;
        }
        let seen = |i: usize| (self.points[i].x, &turns[i], self.points[i].volume / size.powi(3));
        let points = |(from, to): (usize, usize)| order[from..to].iter().map(|&(_, i)| i as usize);
        let mut still = Vec::new();
        for (&c, &run) in &runs {
            for o in 0..27 {
                let near = [c[0] + o % 3 - 1, c[1] + o / 3 % 3 - 1, c[2] + o / 9 - 1];
                if near < c {
                    continue;
                }
                let Some(&other) = runs.get(&near) else { continue };
                for i in points(run) {
                    for j in points(other).filter(|&j| (near != c || j > i) && piece[j] != piece[i]) {
                        let (p, q) = (i.min(j), i.max(j));
                        meet(p, Some(q as u32), apart(seen(p), seen(q), size), self.points[q].material, held[q], self.points[q].voxel);
                    }
                }
            }
            // What stands still is matter that does not move: as stiff as anything, full. A voxel next to one in this
            // cube is within one of it.
            still.clear();
            for o in 0..64 {
                let voxel = [2 * c[0] - 1 + o % 4, 2 * c[1] - 1 + o / 4 % 4, 2 * c[2] - 1 + o / 16];
                if let Some(&m) = self.still.get(&voxel) {
                    still.push((voxel, m));
                }
            }
            for i in points(run) {
                let v = self.points[i].x.map(|v| (v / size).floor() as i64);
                for &(voxel, m) in still.iter().filter(|(s, _)| (0..3).all(|a| (s[a] - v[a]).abs() <= 1)) {
                    meet(i, None, apart(seen(i), (voxel.map(|v| (v as f64 + 0.5) * size), &ID, 1.0), size), m, f64::INFINITY, voxel);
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
        let began = self.fastest();
        let h = self.spacing();
        let d = 4.0 / (h * h);
        let piece = pieces(&self.points, &self.index);
        let crew = &self.crew.clone();
        let (grid, reach, cubes) = gather(crew, &self.points, &piece, h, |p| (p.v, p.c));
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
        let fell: Vec<V3> = (0..n).map(|i| if still[i] { [0.0; 3] } else { add(speeds[i], scale(self.gravity, dt)) }).collect();
        // How hard each point would be held out of what it meets, as stiff as it is.
        let held: Vec<f64> = self
            .points
            .iter()
            .map(|p| {
                let m = &self.materials[p.material as usize];
                p.mass + (m.mu2 + m.lambda) * p.volume * d * dt * dt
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
        // At first, as the step before left them, where they met then; else as their weight would drag them falling.
        let mass = |p: Option<u32>| p.map_or(f64::INFINITY, |p| self.points[p as usize].mass);
        let mut meets = pressing(&fell, &|m| mass(Some(m.p)).min(mass(m.q)));
        for (m, meet) in meets.iter_mut().zip(&meeting) {
            if let Some(&drag) = self.dragged.get(&meet.touch) {
                *m = Some(Meet { drag, ..*meet });
            }
        }
        let mut answers: Vec<Answer> = self.points.iter().map(|p| p.answer).collect();
        // How each point is turned, as the last guess found it: the next is found from there.
        let mut turns: Vec<Q> = self.points.iter().map(|p| p.turn).collect();
        let mut rates: Vec<f64> = self.points.iter().map(|p| shearing(&p.c)).collect();
        // From the speeds gathered: what lies still is found still at once, what falls in a few rounds.
        let mut v: Vec<V3> = (0..n).map(|i| if still[i] { [0.0; 3] } else { speeds[i] }).collect();
        // Enough, were the sites' speeds `v`: what is left unbalanced at each site small beside what they change its momentum
        // by over the step, or what it gains falling one: the pushes back from what stands still are read from it.
        let fall = len(self.gravity) * dt;
        let enough = |v: &[V3]| {
            (0..n)
                .filter(|&i| !still[i])
                .map(|i| {
                    let (was, mass) = (grid.momentum[i], grid.mass[i]);
                    (TOLERANCE * (len(sub(scale(v[i], mass), was)) + mass * fall) + ROUNDING * len(was)).powi(2)
                })
                .sum::<f64>()
        };
        self.rounds = 0;
        let mut kept = solve::Kept::default();
        // The stiffest motion of the sites as the step before found it, where they are sites still.
        kept.way = grid.site.iter().zip(&grid.piece).map(|(s, piece)| self.stiffest.get(&(*s, *piece)).copied()).collect();
        let volume: Vec<f64> = self.points.iter().map(|p| p.volume).collect();
        // Whether each meet's drag held over the last guess: what the next step is first guessed to drag.
        let mut steady = Vec::new();
        let alike = |a: Option<Meet>, b: Option<Meet>| match (a, b) {
            (Some(a), Some(b)) => (a.drag - b.drag).abs() <= 0.1 * a.drag.max(b.drag),
            (a, b) => a.is_none() && b.is_none(),
        };
        for _ in 0..GUESSES {
            let stiff: Vec<[f64; 2]> = (0..self.points.len())
                .map(|i| {
                    let p = &self.points[i];
                    stiffness(&self.materials[p.material as usize], answers[i], -trace(&p.stress) / 3.0, rates[i] * dt)
                })
                .collect();
            // What pushes the sites over the step, as their momentum carries them: their weight; and of each point, the
            // stress it bore as the step began, and what it meets, to part as far as it has sunk.
            let mut rises = vec![[0.0; 3]; self.points.len()];
            for m in meets.iter().flatten() {
                for (p, way) in m.sides() {
                    rises[p as usize] = add(rises[p as usize], scale(m.out, way * m.held * m.rise));
                }
            }
            let mut b: Vec<V3> = (0..n).map(|i| add(grid.momentum[i], scale(self.gravity, grid.mass[i] * dt))).collect();
            cubes.scatter(
                crew,
                &mut b,
                || (),
                |_, into, i| {
                    let p = &self.points[i];
                    // What slides bears its shear as it flows (`stiffness`): of what it bore, only its pressure is kept.
                    let stress = match answers[i] {
                        Answer::Bears => p.stress,
                        Answer::Slides => scaled(&ID, trace(&p.stress) / 3.0),
                        Answer::Parts => ZERO,
                    };
                    reach[i].spread((rises[i], scaled(&stress, -p.volume * dt)), d, adding(into));
                },
            );
            let system = System::new(crew, &cubes, &grid, &reach, &volume, &stiff, &still, &meeting, &meets, h, dt);
            self.rounds += system.solve(&b, &mut v, enough, &mut kept);
            // How each point would answer, and how hard what meets presses.
            let found: Vec<(Answer, Q, f64)> = crew.map(self.points.len(), |i| {
                let p = &self.points[i];
                let c = reach[i].motion(&v, d).1;
                let f = product(&plus(&ID, &scaled(&c, dt)), &p.f);
                let law = law(&self.materials[p.material as usize], &f, turns[i], p.broken);
                (law.answer, law.turn, shearing(&c))
            });
            let next: Vec<Answer> = found.iter().map(|f| f.0).collect();
            (turns, rates) = found.iter().map(|f| (f.1, f.2)).unzip();
            let pressing = pressing(&v, &|m| m.held);
            steady = pressing.iter().zip(&meets).map(|(a, b)| alike(*a, *b)).collect();
            let same = next == answers && !steady.contains(&false);
            (answers, meets) = (next, pressing);
            if same {
                break;
            }
        }
        let (materials, broke) = (&self.materials, std::sync::atomic::AtomicUsize::new(0));
        crew.fill(&mut self.points, |i, p| {
            ((p.v, p.c), p.turn) = (reach[i].motion(&v, d), turns[i]);
            p.x = add(p.x, scale(p.v, dt));
            p.f = product(&plus(&ID, &scaled(&p.c, dt)), &p.f);
            if p.yields(&materials[p.material as usize]) {
                broke.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
        });
        self.broke += broke.into_inner();
        self.settled = began.max(self.fastest()) < SETTLED * fall;
        self.dragged = meets.iter().zip(steady).filter_map(|(m, steady)| m.filter(|_| steady).map(|m| (m.touch, m.drag))).collect();
        self.stiffest = (0..n).filter_map(|i| Some(((grid.site[i], grid.piece[i]), kept.way[i]?))).collect();
        self.time += dt;
        dt
    }
}
