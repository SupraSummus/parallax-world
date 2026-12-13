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

pub use lattice::material::{Material, SOIL, STONE, WOOD};
use lattice::{FastMap, FastSet};

mod crew;
mod gas;
mod host;
mod solve;
#[cfg(test)]
mod tests;
mod tick;

pub use crew::Crew;
use crew::Part;
use gas::Gas;
pub use gas::swells_to;
pub use host::{HOLDS_ALL, Holds, Lies, Voxel};
use solve::System;

pub type V3 = [f64; 3];
pub type M3 = [V3; 3];
pub type Q = [f64; 4];

/**
 * What a point is of, as the law asks of it: twice its shear modulus, and
 * Lamé's first parameter, Pa; how far it may be sheared for how hard it
 * is pressed, the cone of Drucker–Prager that Mohr–Coulomb's friction
 * meets in compression, as the deviatoric stress's norm over the
 * pressure; and how far into tension it holds whole, as a pressure, Pa,
 * so that pulled along a line it breaks at its strength.
 */
#[derive(Clone, Copy, Debug)]
struct Moduli {
    mu2: f64,
    lambda: f64,
    cone: f64,
    holds: f64,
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
/**
 * What has sunk into other matter comes out of it in so long, seconds: by
 * the step, short steps would throw it out.
 */
const RISE: f64 = 0.05;
/** Two voxels whose middles are farther apart than this, of a voxel, do not meet: the middle of neither is within half a voxel of the other's cube. */
const NEAR: f64 = 1.4;
/** Sites are this many voxels apart. */
const APART: f64 = 2.0;
/** A step carries matter at most this much of the way between sites, and turns or strains it at most so far. */
const CARRY: f64 = 0.25;
const TURN: f64 = 0.02;
/**
 * The speeds at the sites are found till what is left unbalanced at each
 * is this much of what the step changes its momentum by, or of what
 * falling a step gives it; in so many rounds at most. Not of its
 * momentum: beside that, all that pushes fast matter over a short step
 * would be small enough to leave out.
 */
const TOLERANCE: f64 = 1e-2;
const ROUNDS: usize = 1000;
/** What is left unbalanced at a site is found no nearer than this much of its momentum: as that is rounded. */
const ROUNDING: f64 = 1e-9;
/**
 * How often a step solves for its speeds, at most (`Field::step`); and how
 * much of what was left unbalanced a solve after the first may leave: no
 * less than the solve before it did, and that again.
 */
const SOLVES: usize = 6;
const LOOSE: f64 = 0.3;
/** How often a place along a solve's way is tried, at most; and how level it is taken for level, of how steeply the way fell at first (`downhill`). */
const SEEKS: usize = 8;
const LEVEL: f64 = 0.1;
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
fn sym(a: &M3) -> M3 {
    std::array::from_fn(|i| std::array::from_fn(|j| 0.5 * (a[i][j] + a[j][i])))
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
 * How stiff matter is against straining further in a step: twice its
 * shear modulus and Lamé's first parameter, Pa; and as it slides, the way
 * it slides (`slip`: its shear's way, as long as the root of twice that
 * modulus), along which sliding further is not resisted at all.
 */
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Stiff {
    pub mu2: f64,
    pub lambda: f64,
    pub slip: M3,
}

impl Stiff {
    /** The stress that straining by `strain` adds, Pa. */
    #[inline(always)]
    fn stress(&self, strain: &M3) -> M3 {
        let along: f64 = (0..3).map(|r| dot(self.slip[r], strain[r])).sum();
        plus(&plus(&scaled(strain, self.mu2), &scaled(&ID, self.lambda * trace(strain))), &scaled(&self.slip, -along))
    }
}

impl Moduli {
    /** What the law asks of what a point is of, found once. */
    fn of(m: &Material) -> Moduli {
        let s = m.friction.atan().sin();
        let cone = (2.0f64 / 3.0).sqrt() * 6.0 * s / (3.0 - s);
        Moduli {
            mu2: m.e / (1.0 + m.nu),
            lambda: m.e * m.nu / ((1.0 + m.nu) * (1.0 - 2.0 * m.nu)),
            cone,
            holds: m.strength / 3.0 + (2.0f64 / 3.0).sqrt() * m.strength / cone,
        }
    }

    /** As stiff as it is whole and elastic. */
    fn whole(&self) -> Stiff {
        Stiff { mu2: self.mu2, lambda: self.lambda, slip: ZERO }
    }

    /** How far into tension it holds, as a pressure, Pa: broken, not at all. */
    fn holding(&self, broken: bool) -> f64 {
        if broken { 0.0 } else { self.holds }
    }
}

/** What matter bears (`bears`): the stress, Pa; how stiff it is there; how hard it is pressed, Pa; and whether it gave. */
#[derive(Clone, Copy, Default)]
struct Borne {
    sigma: M3,
    stiff: Stiff,
    pressed: f64,
    gave: bool,
}

/**
 * The law: what matter of `m` bears of `trial`, the stress it would bear
 * were it whole and elastic, Pa. No more pull than it `holds`, as a
 * pressure; and no more shear than `most`, or, given none, than friction
 * lets it for how hard it is pressed (Drucker–Prager's cone). Of what it
 * may bear, that nearest `trial`: its shear shortened, its pull cut off.
 *
 * With `most` given, this is what a potential gives as `trial` changes
 * (the nearest of a convex set that does not change): so a step, its
 * points' `most` held, is the least of a convex function of the sites'
 * speeds, and may be sought downhill. By its own pressure it is not:
 * friction has no potential.
 */
fn bears(m: &Moduli, trial: &M3, holds: f64, most: Option<f64>) -> Borne {
    let pressure = -trace(trial) / 3.0;
    let dev = plus(trial, &scaled(&ID, pressure));
    let shear = norm(&dev);
    let pressed = pressure.max(-holds);
    let most = most.unwrap_or(m.cone * (pressed + holds));
    let share = (most / shear.max(1e-300)).min(1.0);
    let mu2 = share * m.mu2;
    let bulk = if pressed > pressure { 0.0 } else { m.lambda + m.mu2 / 3.0 };
    let slip = if share < 1.0 { scaled(&dev, mu2.sqrt() / shear.max(1e-300)) } else { ZERO };
    Borne {
        sigma: plus(&scaled(&dev, share), &scaled(&ID, -pressed)),
        stiff: Stiff { mu2, lambda: bulk - mu2 / 3.0, slip },
        pressed,
        gave: pressed > pressure || share < 1.0,
    }
}

/**
 * A point of matter: the voxel at rest it is; what it is of, as its
 * host said, and as the law asks of that (`moduli`);
 * whether at rest it holds on to matter that stands still next to it,
 * and across which of its faces (in the order of `VOXEL_FACES`) to what
 * moves (`pieces`);
 * how much of it there is, kg, and how much room it took at rest, m³;
 * where it is, m, and how fast it moves, m/s.
 * Whether it is broken: then it holds on to nothing. How it is turned.
 * How fast its speed changes across it, 1/s (`c`); how it is strained
 * and turned, elastically (`f`); and the stress it bears, Pa
 * (Kirchhoff's). How hard what it met pressed it as the last step
 * ended, N (`pressed`).
 */
#[derive(Clone, Copy, Debug)]
pub struct Point {
    pub voxel: [i64; 3],
    pub of: Material,
    moduli: Moduli,
    pub anchored: bool,
    pub holds: Holds,
    pub mass: f64,
    pub volume: f64,
    pub x: V3,
    pub v: V3,
    pub broken: bool,
    pub turn: Q,
    c: M3,
    f: M3,
    stress: M3,
    pressed: f64,
}

impl Point {
    /**
     * The law, as the step ends: what it bears, strained as it is; what
     * it bears no more is strain no more, it has flowed. Whole, it holds
     * to its strength; taken past that it is broken, for good, and holds
     * only as it is pressed. Whether it broke.
     */
    fn yields(&mut self) -> bool {
        let m = &self.moduli;
        turn_of(&self.f, &mut self.turn);
        let r = matrix(self.turn);
        let s = product(&transposed(&r), &self.f);
        let strain: M3 = std::array::from_fn(|i| std::array::from_fn(|j| 0.5 * (s[i][j] + s[j][i]) - ID[i][j]));
        let trial = m.whole().stress(&strain);
        let mut borne = bears(m, &trial, m.holding(self.broken), None);
        let broke = borne.gave && !self.broken;
        if broke {
            self.broken = true;
            borne = bears(m, &trial, 0.0, None);
        }
        let (mu2, lambda) = (m.mu2, m.lambda);
        let mean = trace(&borne.sigma) / 3.0;
        let strain = plus(&scaled(&plus(&borne.sigma, &scaled(&ID, -mean)), 1.0 / mu2), &scaled(&ID, mean / (3.0 * lambda + mu2)));
        self.f = product(&r, &plus(&ID, &strain));
        self.stress = product(&product(&r, &borne.sigma), &transposed(&r));
        broke
    }
}

/**
 * Two voxels of two pieces that touch (`apart`): a point, and a point or
 * a voxel that stands still. The way out of the second for the first;
 * how hard they are held apart, and dragged as they slide, kg (impulse a
 * m/s), as what steps them has it (a step: as stiff as the softer; a
 * tick: as heavy as the two are to each other); friction as smooth as IPC's, as much
 * as they press for any speed but the least, sticking only as they creep
 * (`CREEP`); how fast they are to part, as far as they have sunk. The
 * way they slide on, if a step takes them to (`slides`): dragged against
 * that as hard however fast, so not resisting along it.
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
    pub slides: V3,
}

impl Meet {
    /** Its two that move: the first, and less the second. */
    fn sides(&self) -> impl Iterator<Item = (u32, f64)> {
        [Some((self.p, 1.0)), self.q.map(|q| (q, -1.0))].into_iter().flatten()
    }
}

/** What a point is near enough to meet (`Field::near`): another, or a voxel that stands still, with its friction. */
#[derive(Clone, Copy)]
pub(crate) enum Near {
    Point(u32),
    Still([i64; 3], f64),
}

/** The voxel next to `v` across its face `f` (of `VOXEL_FACES`). */
fn next(v: [i64; 3], f: usize) -> [i64; 3] {
    std::array::from_fn(|a| v[a] + i64::from(lattice::VOXEL_FACES[f][a]))
}

/**
 * A voxel as another meets it: where its middle is, how it is turned,
 * how full it is, and whether its piece goes on next to it along an axis
 * of its own, on a side.
 */
type Seen<'a> = (V3, &'a M3, f64, &'a dyn Fn(usize, i64) -> bool);

/**
 * How far the middle of the voxel `a` is from the cube of `b`, `size`
 * across, m, and the way out of that to it: from its nearest point, or
 * from its middle, if in it. Not near at all past a face that the piece
 * of `b` goes on across, or that the piece of `a` goes on towards: the
 * voxel next to either there is as near, and meets flat on; or what
 * slides over a floor would catch on each voxel's edge.
 */
fn from_cube(a: Seen, b: Seen, size: f64) -> (f64, V3) {
    let off = sub(a.0, b.0);
    let beyond = times(&transposed(b.1), off).map(|v| v.signum() * (v.abs() - size / 2.0).max(0.0));
    let far = len(beyond);
    let on = |k: usize| {
        let side = beyond[k].signum();
        // The axis of `a` most along this one of `b`, and the side of it towards `b`.
        let back = times(&transposed(a.1), scale(std::array::from_fn(|i| b.1[i][k]), -side));
        let most = (0..3).max_by(|&i, &j| back[i].abs().total_cmp(&back[j].abs())).expect("three axes");
        b.3(k, side as i64) || a.3(most, back[most].signum() as i64)
    };
    if far < size / 2.0 && (0..3).any(|k| beyond[k] != 0.0 && on(k)) {
        return (f64::INFINITY, [0.0; 3]);
    }
    let way = if far > 1e-9 * size { times(b.1, beyond) } else { off };
    (far, scale(way, 1.0 / len(way).max(1e-30)))
}

/**
 * How far two voxels are from meeting, each where its middle is, turned
 * and as full as it is, of a voxel `size` across: the middle of either
 * and the other's cube, the nearer of the two, less half a voxel and as
 * far as they may sink into each other (`GIVE`); and the way out of the
 * second for the first. As far from the one as from the other.
 */
fn apart(a: Seen, b: Seen, size: f64) -> (f64, V3) {
    let give = (1.0 - a.2 * b.2).min(GIVE);
    let into = from_cube(a, b, size);
    let out = from_cube(b, a, size);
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
 * How far along a way a function that curves up falls: it falls as
 * steeply as `-slope` where the way begins, and `rising` is how steeply it
 * rises so far along. All the way, if it still falls there; else to where
 * it is level, nearly, sought between where it falls and where it rises.
 */
fn downhill(slope: f64, rising: impl Fn(f64) -> f64) -> f64 {
    let end = rising(1.0);
    if slope >= 0.0 || end <= LEVEL * -slope {
        return 1.0;
    }
    let (mut falls, mut rises) = ((0.0, slope), (1.0, end));
    for _ in 0..SEEKS {
        let wide = rises.0 - falls.0;
        let at = (falls.0 + wide * falls.1 / (falls.1 - rises.1)).clamp(falls.0 + 0.1 * wide, rises.0 - 0.1 * wide);
        let steep = rising(at);
        if steep <= 0.0 {
            falls = (at, steep)
        } else {
            rises = (at, steep)
        }
        if steep.abs() <= LEVEL * slope.abs() {
            return at;
        }
    }
    if falls.0 > 0.0 { falls.0 } else { rises.0 }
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
    // Points that begin at one site, of one piece, reach the same sites: found once.
    let mut reached: FastMap<([i64; 3], u32), [u32; 27]> = FastMap::default();
    for &p in &cubes.points {
        let (base, piece) = (begins[p as usize], pieces[p as usize]);
        reach[p as usize].at = *reached.entry((base, piece)).or_insert_with(|| {
            std::array::from_fn(|k| grid.at([base[0] + k as i64 % 3, base[1] + k as i64 / 3 % 3, base[2] + k as i64 / 9], piece))
        });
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

/**
 * What a step begins with (`Field::begin`): each point's piece; the sites
 * and what was gathered there, each point's reach among them, and the
 * points by cube; the sites' speeds as gathered, and whether each is held
 * still; how long the step is, s; and what gas pushes each point by and
 * how it leaks (`Field::blown`).
 */
struct Begun {
    piece: Vec<u32>,
    grid: Grid,
    reach: Vec<Reach>,
    cubes: Cubes,
    speeds: Vec<V3>,
    still: Vec<bool>,
    dt: f64,
    blown: Vec<V3>,
    leaking: Vec<(f64, f64)>,
}

/** Matter, some of it moving, the rest standing still about it, on sites `APART` voxels of `size` m apart. */
pub struct Field {
    size: f64,
    pub points: Vec<Point>,
    /** The voxels that stand still, each with what it is of. */
    still: FastMap<[i64; 3], Material>,
    /** Of each point, by the voxel it is at rest, its number. */
    index: FastMap<[i64; 3], u32>,
    /** The sites' stiffest motion as the last step found it, each site by where it is and whose piece (`solve::Kept`). */
    stiffest: FastMap<([i64; 3], u32), V3>,
    /** The gas blasts let go that presses still (`gas.rs`). */
    gas: Vec<Gas>,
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
    /** A field of voxels `size` m across, holding nothing yet. */
    pub fn new(size: f64) -> Field {
        Field {
            size,
            points: Vec::new(),
            still: FastMap::default(),
            index: FastMap::default(),
            stiffest: FastMap::default(),
            gas: Vec::new(),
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
     * middle, of `of`, `fill` of it full; holding on across the
     * faces `holds` to what moves, if that holds on to it; `anchored` if
     * it holds on to matter that stands still next to it.
     */
    pub fn add(&mut self, voxel: [i64; 3], of: Material, fill: f64, holds: Holds, anchored: bool) {
        let volume = self.size.powi(3) * fill;
        self.index.insert(voxel, self.points.len() as u32);
        self.points.push(Point {
            voxel,
            of,
            moduli: Moduli::of(&of),
            anchored,
            holds,
            mass: of.rho * volume,
            volume,
            x: voxel.map(|v| (v as f64 + 0.5) * self.size),
            v: [0.0; 3],
            broken: false,
            turn: NONE,
            c: ZERO,
            f: ID,
            stress: ZERO,
            pressed: 0.0,
        });
    }

    /** Matter that stands still, at the voxel `voxel`, of `of`: it holds the sites about it. */
    pub fn stand(&mut self, voxel: [i64; 3], of: Material) {
        self.still.insert(voxel, of);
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
     * the sites do not carry, and what they do not, nothing feels. A
     * kick, all at once: what it throws depends on how long the steps
     * after it are, as what gas throws (`Field::gas`) does not.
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
     * The voxels near enough to meet (`NEAR`), and to still be so once
     * each point has strayed `slack` voxels at most from where it is:
     * each two points, and each point and voxel that stands still, with
     * its friction. Of any pieces: a point's piece changes as it breaks.
     */
    fn near(&self, slack: f64) -> Vec<(u32, Near)> {
        let size = self.size;
        let (far, wide) = ((NEAR + 2.0 * slack) * size, 1 + slack.ceil() as i64);
        // Points by the cube of sites they are in, in order: two so near are nearer than a site, so in the same cube
        // or next to each other; each two cubes looked at once.
        assert!(far <= self.spacing(), "no more slack than leaves two that are near within a site of each other");
        let cell = |x: V3| x.map(|v| (v / self.spacing()).floor() as i64);
        let mut order: Vec<([i64; 3], u32)> = self.points.iter().enumerate().map(|(i, p)| (cell(p.x), i as u32)).collect();
        order.sort_unstable();
        let mut runs: FastMap<[i64; 3], (usize, usize)> = FastMap::default();
        for (k, &(c, _)) in order.iter().enumerate() {
            runs.entry(c).or_insert((k, k)).1 = k + 1;
        }
        let points = |(from, to): (usize, usize)| order[from..to].iter().map(|&(_, i)| i as usize);
        let (mut near, mut still) = (Vec::new(), Vec::new());
        for (&c, &run) in &runs {
            for o in 0..27 {
                let next = [c[0] + o % 3 - 1, c[1] + o / 3 % 3 - 1, c[2] + o / 9 - 1];
                if next < c {
                    continue;
                }
                let Some(&other) = runs.get(&next) else { continue };
                for i in points(run) {
                    for j in points(other).filter(|&j| (next != c || j > i) && len(sub(self.points[i].x, self.points[j].x)) < far) {
                        near.push((i.min(j) as u32, Near::Point(i.max(j) as u32)));
                    }
                }
            }
            // What stands still within `wide` voxels of this cube's.
            still.clear();
            let side = 2 + 2 * wide;
            for o in 0..side.pow(3) {
                let voxel = [2 * c[0] - wide + o % side, 2 * c[1] - wide + o / side % side, 2 * c[2] - wide + o / (side * side)];
                if let Some(of) = self.still.get(&voxel) {
                    still.push((voxel, of.friction));
                }
            }
            for i in points(run) {
                let v = self.points[i].x.map(|v| (v / size).floor() as i64);
                for &(voxel, m) in still.iter().filter(|(s, _)| (0..3).all(|a| (s[a] - v[a]).abs() <= wide)) {
                    near.push((i as u32, Near::Still(voxel, m)));
                }
            }
        }
        near
    }

    /**
     * The voxels that meet, of two pieces, among those `near`: each two
     * points, and each point and voxel that stands still, that touch
     * (`apart`); each to come no nearer, and to part as far as they have
     * sunk into each other in a while (`RISE`), a step `dt` where that is
     * longer. How hard they are held apart is for what steps them to say.
     */
    fn meeting(&self, near: &[(u32, Near)], piece: &[u32], dt: f64) -> Vec<Meet> {
        let size = self.size;
        let turns: Vec<M3> = self.points.iter().map(|p| matrix(p.turn)).collect();
        let mut meeting = Vec::new();
        let mut meet = |p: usize, q: Option<u32>, (gap, out): (f64, V3), friction: f64| {
            if gap < 0.0 {
                meeting.push(Meet {
                    p: p as u32,
                    q,
                    out,
                    held: 0.0,
                    rise: -gap / RISE.max(dt),
                    friction: 0.5 * (self.points[p].of.friction + friction),
                    drag: 0.0,
                    slides: [0.0; 3],
                });
            }
        };
        // Whether a point's piece goes on next to it, whole: what is broken has flowed.
        let joined = |i: usize| {
            move |a: usize, side: i64| {
                let mut next = self.points[i].voxel;
                next[a] += side;
                !self.points[i].broken && self.index.get(&next).is_some_and(|&j| piece[j as usize] == piece[i])
            }
        };
        let fill = |i: usize| self.points[i].volume / size.powi(3);
        for &(p, other) in near {
            let p = p as usize;
            let seen = (self.points[p].x, &turns[p], fill(p), &joined(p) as &dyn Fn(usize, i64) -> bool);
            match other {
                Near::Point(q) if piece[q as usize] != piece[p] => {
                    let q = q as usize;
                    let far = apart(seen, (self.points[q].x, &turns[q], fill(q), &joined(q)), size);
                    meet(p, Some(q as u32), far, self.points[q].of.friction);
                }
                Near::Point(_) => {}
                // What stands still is matter that does not move, full.
                Near::Still(voxel, m) => {
                    let v = self.points[p].x.map(|v| (v / size).floor() as i64);
                    if (0..3).any(|a| (voxel[a] - v[a]).abs() > 1) {
                        continue;
                    }
                    let stands = |a: usize, side: i64| {
                        let mut next = voxel;
                        next[a] += side;
                        self.still.contains_key(&next)
                    };
                    let far = apart(seen, (voxel.map(|v| (v as f64 + 0.5) * size), &ID, 1.0, &stands), size);
                    meet(p, None, far, m);
                }
            }
        }
        meeting
    }

    /**
     * What a step begins with, however its speeds are then found
     * (`Begun`): the points' mass and momentum gathered to the sites, and
     * how long it is, of `most` seconds at most, and shorter as matter
     * moves, turns or strains fast: so that it never goes far between
     * sites in one, and what turns stays as long as it was.
     */
    fn begin(&self, most: f64) -> Begun {
        let h = self.spacing();
        let d = 4.0 / (h * h);
        let piece = pieces(&self.points, &self.index);
        let (grid, reach, cubes) = gather(&self.crew, &self.points, &piece, h, |p| (p.v, p.c));
        let n = grid.site.len();
        // How long the step is: as the speeds gathered at the sites have it, how fast matter moves and turns or strains
        // there, whatever it was told it did.
        let speeds: Vec<V3> = (0..n).map(|i| scale(grid.momentum[i], 1.0 / grid.mass[i].max(1e-30))).collect();
        let (fastest, quickest) = reach.iter().fold((0.0f64, 0.0f64), |(most, quick), r| {
            let (v, c) = r.motion(&speeds, d);
            (most.max(len(v)), quick.max(norm(&c)))
        });
        let mut dt = most.min(CARRY * h / fastest.max(1e-9)).min(TURN / quickest.max(1e-9));
        // Gas presses on the matter about it, and shortens the step (`gas.rs`).
        let (blown, leaking) = self.blown(&mut dt);
        let still: Vec<bool> = (0..n).map(|i| self.held(grid.site[i], grid.anchored[i])).collect();
        Begun { piece, grid, reach, cubes, speeds, still, dt, blown, leaking }
    }

    /**
     * A step's end, of `dt` seconds, its points moving as `motion` has
     * them: each carried and strained so, and the law's as it ends
     * (`Point::yields`); gas having done its work (`leaking`); each point
     * pressed as hard as what it met pressed it, each of `meeting` as
     * `pressing` has it, N.
     */
    fn end(&mut self, leaking: &[(f64, f64)], motion: &[(V3, M3)], meeting: &[Meet], pressing: &[f64], dt: f64) {
        self.spent(leaking, motion, dt);
        let broke = std::sync::atomic::AtomicUsize::new(0);
        self.crew.clone().fill(&mut self.points, |i, p| {
            (p.v, p.c) = motion[i];
            p.x = add(p.x, scale(p.v, dt));
            p.f = product(&plus(&ID, &scaled(&p.c, dt)), &p.f);
            p.pressed = 0.0;
            if p.yields() {
                broke.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
        });
        self.broke += broke.into_inner();
        for (m, pressed) in meeting.iter().zip(pressing) {
            m.sides().for_each(|(p, _)| self.points[p as usize].pressed += pressed);
        }
        self.time += dt;
    }

    /** Whether matter lies still (`SETTLED`), having moved no faster than `began` m/s as `over` seconds of it began. */
    fn lies(&self, began: f64, over: f64) -> bool {
        self.gas.is_empty() && began.max(self.fastest()) < SETTLED * len(self.gravity) * over
    }

    /**
     * A step, of `most` seconds at most, and shorter as matter moves,
     * turns or strains fast: so that it never goes far between sites in
     * one, and what turns stays as long as it was. How long it was.
     *
     * Its speeds are found as matter is as the step ends (backward
     * Euler). With what friction may bear held as it was pressed when the
     * step began (each point's shear, each meet's rub), those speeds are
     * the least of a function that curves up everywhere (`bears`), so
     * they are sought downhill: the step solved as it is about the speeds
     * so far (Newton's step: `System`), gone along as far as the function
     * falls (`downhill`), till little is left unbalanced. Then friction
     * bears what that presses it to, and the least is sought again, till
     * both hold. Matter whole holds to its strength all the step, and
     * breaks as it ends (`Point::yields`): where it gives way the more it
     * is strained, there is no least.
     */
    pub fn step(&mut self, most: f64) -> f64 {
        let began = self.fastest();
        let h = self.spacing();
        let d = 4.0 / (h * h);
        let crew = &self.crew.clone();
        let Begun { piece, grid, reach, cubes, speeds, still, dt, blown, leaking } = self.begin(most);
        let n = grid.site.len();
        // How hard each point would be held out of what it meets, as stiff as it is.
        let held: Vec<f64> = self
            .points
            .iter()
            .map(|p| {
                let m = &p.moduli;
                p.mass + (m.mu2 + m.lambda) * p.volume * d * dt * dt
            })
            .collect();
        // Each two that meet, held apart as stiff as the softer.
        let softer = |m: &Meet| m.sides().map(|(p, _)| held[p as usize]).fold(f64::INFINITY, f64::min);
        let meeting: Vec<Meet> = self.meeting(&self.near(0.0), &piece, dt).into_iter().map(|m| Meet { held: softer(&m), ..m }).collect();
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
        let count = self.points.len();
        let volume: Vec<f64> = self.points.iter().map(|p| p.volume).collect();
        let matter = |i: usize| &self.points[i].moduli;
        // How hard each point holds the sites it reaches to its own motion: whole, or broken and pressed, as grains
        // pressed together hold each other; and each site's heft with that.
        let hourglass: Vec<f64> = (0..count)
            .map(|i| {
                let p = &self.points[i];
                if p.broken && trace(&p.stress) >= 0.0 { 0.0 } else { solve::hourglass(&matter(i).whole(), volume[i] * dt * dt, d) }
            })
            .collect();
        let mut heft = grid.mass.clone();
        cubes.scatter(crew, &mut heft, || (), |_, into, p| reach[p].each(|i, w, _| *into.at(i) += hourglass[p] * w));
        // What pushes the sites over the step whatever their speeds: their momentum, as it carries them, and their weight.
        let mut carried: Vec<V3> = (0..n).map(|i| add(grid.momentum[i], scale(self.gravity, grid.mass[i] * dt))).collect();
        if !blown.is_empty() {
            cubes.scatter(crew, &mut carried, || (), |_, into, i| reach[i].spread((scale(blown[i], dt), ZERO), d, adding(into)));
        }
        // What friction may bear, held while the speeds are sought (so that there is a least to seek: `bears`): each
        // point's shear, for how hard it was pressed as the step began; each meet's rub, below.
        let holds: Vec<f64> = (0..count).map(|i| matter(i).holding(self.points[i].broken)).collect();
        let mut most: Vec<f64> = (0..count).map(|i| matter(i).cone * (holds[i] - trace(&self.points[i].stress) / 3.0).max(0.0)).collect();
        // What a point bears as the step ends, the sites' speeds changing across it as `g` has them.
        let borne = |i: usize, g: &M3, most: &[f64]| -> Borne {
            let (p, m) = (&self.points[i], matter(i));
            bears(m, &plus(&p.stress, &m.whole().stress(&scaled(&sym(g), dt))), holds[i], Some(most[i]))
        };
        // How fast a meet's first goes as its second sees it, each point going as `motion` has it.
        let by = |m: &Meet, motion: &[(V3, M3)]| m.sides().fold([0.0; 3], |by, (p, way)| add(by, scale(motion[p as usize].0, way)));
        let aside = |m: &Meet, by: V3| sub(by, scale(m.out, dot(by, m.out)));
        // Each point's motion, as the sites' speeds `v` have it.
        let mut motion: Vec<(V3, M3)> = crew.map(count, |i| reach[i].motion(&v, d));
        // Each meet's rub, N s, as hard as its points were pressed as the step began, the harder of the two, shared
        // evenly among what each meets now: a point that slides on to another voxel is pressed as hard on that.
        let mut met = vec![0.0f64; count];
        for m in &meeting {
            m.sides().for_each(|(p, _)| met[p as usize] += 1.0);
        }
        let mut rubs: Vec<f64> = meeting
            .iter()
            .map(|m| m.friction * dt * m.sides().map(|(p, _)| self.points[p as usize].pressed / met[p as usize]).fold(0.0, f64::max))
            .collect();
        // Whether what friction may bear is as `v` has it.
        let mut fresh = false;
        let mut solves = 0;
        // The meets taken to press, if not those that do at `v`: at first all of them, as what has sunk mostly does, and
        // from where none press yet a solve finds few of them.
        let mut taken = Some(vec![true; meeting.len()]);
        // What was left unbalanced where the last solve began, if `v` is where it led; and how much of that is left at
        // `v`, squared.
        let mut before = None;
        let mut fell = 0.0f64;
        // Where least was left unbalanced, of what would be enough there, for what friction might bear then, and how
        // much: where the step ends, should its solves run out.
        let mut least: Option<(f64, Vec<(V3, M3)>)> = None;
        // How each meet slid where the last solve began.
        let mut slid: Option<Vec<V3>> = None;
        loop {
            // The step about `v`: what each point bears there and how stiff it is, which meets press, and how they drag.
            let about: Vec<Borne> = crew.map(count, |i| borne(i, &motion[i].1, &most));
            let stiff: Vec<Stiff> = about.iter().map(|b| b.stiff).collect();
            let passing: Vec<V3> = meeting.iter().map(|m| by(m, &motion)).collect();
            let presses: Vec<bool> = meeting.iter().zip(&passing).map(|(m, by)| m.rise > dot(*by, m.out)).collect();
            let taken = taken.take().unwrap_or_else(|| presses.clone());
            // What pushes each point as it meets: to part as far as it has sunk, and against its sliding, as hard as it
            // rubs. And what a meet taken to press that does not would pull it by: not left unbalanced, in truth.
            let (mut rises, mut pulls) = (vec![[0.0; 3]; count], vec![[0.0; 3]; count]);
            let sliding: Vec<V3> = meeting.iter().zip(&passing).map(|(m, by)| aside(m, *by)).collect();
            let meets: Vec<Option<Meet>> = (0..meeting.len())
                .map(|k| {
                    let (m, by) = (&meeting[k], passing[k]);
                    // Dragged as hard as it rubs, were it to slide as fast as it does at `v`: no less than it is, at any
                    // speed, so that the step falls all the way, as Newton's step, which has it dragged as hard however
                    // fast, does not for what is to stop. But what slides fast that way comes to its speed slowly: what
                    // the last solve did not slow by half slides on, as Newton's step has it.
                    let fast = len(sliding[k]);
                    let drag = rubs[k] / fast.max(CREEP);
                    let on = fast > CREEP && slid.as_ref().is_some_and(|slid| 2.0 * dot(sliding[k], slid[k]) > dot(slid[k], slid[k]));
                    let slides = if on { scale(sliding[k], 1.0 / fast) } else { [0.0; 3] };
                    for (p, way) in m.sides() {
                        let p = p as usize;
                        rises[p] = add(rises[p], scale(slides, -way * rubs[k]));
                        if taken[k] {
                            rises[p] = add(rises[p], scale(m.out, way * m.held * m.rise));
                        }
                        if taken[k] && !presses[k] {
                            pulls[p] = add(pulls[p], scale(m.out, way * m.held * (m.rise - dot(by, m.out))));
                        }
                    }
                    (taken[k] || drag > 0.0).then(|| Meet { held: if taken[k] { m.held } else { 0.0 }, drag, slides, ..*m })
                })
                .collect();
            // What pushes the sites: of each point, what it bears about `v`, less what its stiffness there makes of its
            // straining so far, which `apply` has; and what it meets.
            let mut b = carried.clone();
            cubes.scatter(
                crew,
                &mut b,
                || (),
                |_, into, i| {
                    let strained = about[i].stiff.stress(&scaled(&sym(&motion[i].1), dt));
                    let stress = plus(&about[i].sigma, &scaled(&strained, -1.0));
                    reach[i].spread((rises[i], scaled(&stress, -volume[i] * dt)), d, adding(into));
                },
            );
            let system = System::new(crew, &cubes, &grid, &reach, &volume, &stiff, &hourglass, &heft, &still, &meeting, &meets, h, dt);
            // What is left unbalanced at `v`, as the meets are taken; and in truth, which is how the step's function falls
            // there: balanced, `v` is its least.
            let model = system.left(&b, &v);
            let mut left = model.clone();
            if taken != presses {
                let mut pulled = vec![[0.0; 3]; n];
                cubes.scatter(crew, &mut pulled, || (), |_, into, i| reach[i].spread((pulls[i], ZERO), d, adding(into)));
                for i in (0..n).filter(|&i| !still[i]) {
                    left[i] = sub(left[i], pulled[i]);
                }
            }
            let unbalanced = left.iter().map(|r| dot(*r, *r)).sum::<f64>();
            if let Some(was) = before.take() {
                fell = unbalanced / was;
            }
            let small = enough(&v);
            if least.as_ref().is_none_or(|least| unbalanced < least.0 * small) {
                least = Some((unbalanced / small, motion.clone()));
            }
            if unbalanced <= small {
                if fresh {
                    break;
                }
                // The least for what friction might bear: what it may, pressed as hard as that has it. What was found
                // for less or more is no nearer it.
                for i in 0..count {
                    most[i] = matter(i).cone * (about[i].pressed + holds[i]).max(0.0);
                }
                for (rub, m) in rubs.iter_mut().zip(&meeting) {
                    *rub = m.friction * m.held * (m.rise - dot(by(m, &motion), m.out)).max(0.0);
                }
                (fresh, least) = (true, None);
                continue;
            }
            if solves == SOLVES {
                motion = least.expect("found above").1;
                break;
            }
            // Newton's step from `v`, then as far that way as the function falls. The first found closely, as most steps
            // need no other; the next no nearer than the last one's came, and that again: where much gives, a step about
            // `v` is far from the step, and not worth finding closely.
            let mut to = v.clone();
            let near = (fell * fell).min(LOOSE * LOOSE) * model.iter().map(|r| dot(*r, *r)).sum::<f64>();
            self.rounds += system.solve(model, &mut to, |v| enough(v).max(near), &mut kept);
            solves += 1;
            let way: Vec<V3> = (0..n).map(|i| sub(to[i], v[i])).collect();
            let turn: Vec<(V3, M3)> = crew.map(count, |i| reach[i].motion(&way, d));
            let inner = |a: &M3, b: &M3| (0..3).map(|r| dot(a[r], b[r])).sum::<f64>();
            let (steep, curve) = (0..n).fold((0.0, 0.0), |(slope, curve), i| {
                (slope + dot(way[i], sub(scale(v[i], heft[i]), carried[i])), curve + heft[i] * dot(way[i], way[i]))
            });
            // How steeply the step's function rises along `way`, `a` of it gone.
            let rising = |a: f64| -> f64 {
                let points = crew.map(count, |i| {
                    let (along, g) = (add(motion[i].0, scale(turn[i].0, a)), plus(&motion[i].1, &scaled(&turn[i].1, a)));
                    volume[i] * dt * inner(&borne(i, &g, &most).sigma, &turn[i].1)
                        - hourglass[i] * (dot(along, turn[i].0) + inner(&g, &turn[i].1) / d)
                });
                let meets = meeting.iter().zip(&rubs).map(|(m, &rub)| {
                    let (was, turns) = (by(m, &motion), by(m, &turn));
                    let by = add(was, scale(turns, a));
                    let slides = aside(m, by);
                    rub * dot(slides, turns) / len(slides).max(CREEP) - m.held * (m.rise - dot(by, m.out)).max(0.0) * dot(turns, m.out)
                });
                steep + a * curve + points.iter().sum::<f64>() + meets.sum::<f64>()
            };
            let slope = -(0..n).map(|i| dot(left[i], way[i])).sum::<f64>();
            if slope >= 0.0 && taken != presses {
                // Not downhill: the meets were taken wrongly. From `v` again, with those that press there.
                continue;
            }
            let a = downhill(slope, rising);
            for i in 0..n {
                v[i] = add(v[i], scale(way[i], a));
            }
            for i in 0..count {
                motion[i] = (add(motion[i].0, scale(turn[i].0, a)), plus(&motion[i].1, &scaled(&turn[i].1, a)));
            }
            fresh = false;
            before = Some(unbalanced);
            slid = Some(sliding);
        }
        let pressing: Vec<f64> = meeting.iter().map(|m| m.held * (m.rise - dot(by(m, &motion), m.out)).max(0.0) / dt).collect();
        self.end(&leaking, &motion, &meeting, &pressing, dt);
        self.settled = self.lies(began, dt);
        self.stiffest = (0..n).filter_map(|i| Some(((grid.site[i], grid.piece[i]), kept.way[i]?))).collect();
        dt
    }
}
