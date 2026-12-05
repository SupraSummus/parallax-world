//! Flow: matter that moves, with no cell that has a place of its own
//! (docs/mechanics.md).
//!
//! The world at rest (`Rest`) says which voxels hold matter, which of it
//! stands still, and across which faces it holds on. A site that holds
//! matter keeps which voxel at rest it is matter of (`own`), where the
//! matter at its middle came from (`xi`), how it is turned and how it
//! moves: no more. Its matter is what at rest holds on to `own`
//! directly, near it (`Field::mine`). All else is read from those and
//! the world at rest, each step: how much matter a site has (`shares`),
//! and across each face of the lattice a beam between its two sites,
//! where their matter holds on at rest (`faces`), strained as the two
//! disagree where its middle came from.
//!
//! Two voxels at rest that hold on to each other are held by those
//! beams. Two that do not may not overlap, where their matter is now
//! (`meets`): no corner of one in the other (`corners`), no edge of one
//! across an edge of the other (`edges`), the two ways cubes come to
//! overlap. There they push apart, never pull, and drag as friction
//! can. A beam past its strength breaks: the faces at rest it lies
//! across hold no more (`crack`), which is all that makes other matter
//! of the two sides. A voxel's own matter never breaks, though several
//! sites have it.
//!
//! A step is implicit: the speeds at its end are those the beams and
//! contacts, as they would be then, leave balanced, found in rounds over
//! the octree's groups, each moved as one rigid body (`balance`), never
//! past where it balances: so rounds that end early leave matter as if
//! heavier, not faster.
//! Then matter moves, what is joined turned as one, and each site reads
//! what is now at its middle from the sites it came from, each as rigid
//! about itself (`flow`): so what has turned as a whole is carried with
//! no error, and its shape is read anew from the world at rest.
//!
//! Sites are as far across as a host has them, and the law is the same
//! at any size: a step is as long as the most speed takes across one.
//!
//! A host tells it of the world's matter, what is to move and what
//! stands still near it (`tell`), and of what is cut out (`cut`); it
//! shows each site the voxel at its middle (`shown`). The world at rest
//! is the world as it was when its matter began to move: a host keeps a
//! field no longer than that matter moves.

// Small matrices and vectors by index read as the algebra does.
#![allow(clippy::needless_range_loop)]

use lattice::{FastMap, FastSet, HOLDS_ALL, Holds, MOST_SPEED, VOXEL_FACES, opposite};

#[cfg(test)]
mod tests;

/** A material: density in kg/m³; stiffness, strength in tension, compression and shear, in pascals. */
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    pub rho: f64,
    pub e: f64,
    pub tension: f64,
    pub compression: f64,
    pub shear: f64,
}

pub const WOOD: Material = Material { rho: 600.0, e: 10e9, tension: 40e6, compression: 30e6, shear: 6e6 };

pub type V3 = [f64; 3];
pub type Q = [f64; 4];
pub type M3 = [V3; 3];

pub const ID: Q = [1.0, 0.0, 0.0, 0.0];
/** Samples a side of a site, and of a face: where shares are measured. */
const SAMPLES: usize = 4;
/** Voxels at rest about a site's own that may be its matter. */
const NEAR: i64 = 2;
/** A face's samples are asked just inside each site: a face may lie between two voxels at rest. */
const INSIDE: f64 = 1.0 - 1e-6;
/** Of what bends, how long its motion takes to die away, s. */
const DAMPING: f64 = 0.3;
/**
 * A step goes over the levels till no group's speed changes by what
 * would strain a beam TOLERANCE of what it bears, lest one break by what
 * the rounds left unsettled; MOST times at most.
 */
const TOLERANCE: f64 = 0.05;
const MOST: usize = 256;
/** How often a group's move is found again, from where the last one left the contacts it closes or opens. */
const TRIES: usize = 8;
const FRICTION: f64 = 0.6;
/** Matter meets what is as near as a step may bring the two, and SLACK of a site nearer: what pushes it may move it farther. */
const SLACK: f64 = 0.1;
/** How far inside its matter a corner is asked what it is over; how far off the faces at an edge two edges may meet: what lies flat meets at each. */
const JUST: f64 = 1e-3;
/** Edges less askew than this, as 1 - cos², do not cross: they meet by their corners. */
const SHARP: f64 = 0.05;
const NONE: u32 = u32::MAX;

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
fn len(a: V3) -> f64 {
    dot(a, a).sqrt()
}
fn times(m: &M3, v: V3) -> V3 {
    [dot(m[0], v), dot(m[1], v), dot(m[2], v)]
}
fn times_t(m: &M3, v: V3) -> V3 {
    std::array::from_fn(|c| m[0][c] * v[0] + m[1][c] * v[1] + m[2][c] * v[2])
}
pub fn qmul(a: Q, b: Q) -> Q {
    [
        a[0] * b[0] - a[1] * b[1] - a[2] * b[2] - a[3] * b[3],
        a[0] * b[1] + a[1] * b[0] + a[2] * b[3] - a[3] * b[2],
        a[0] * b[2] - a[1] * b[3] + a[2] * b[0] + a[3] * b[1],
        a[0] * b[3] + a[1] * b[2] - a[2] * b[1] + a[3] * b[0],
    ]
}
fn conj(q: Q) -> Q {
    [q[0], -q[1], -q[2], -q[3]]
}
fn normal(q: Q) -> Q {
    let l = q.iter().map(|v| v * v).sum::<f64>().sqrt();
    q.map(|v| v / l)
}
/** The turn by `w`: about it, as far as it is long. */
pub fn exp(w: V3) -> Q {
    let angle = len(w);
    let s = if angle < 1e-12 { 0.5 } else { (angle / 2.0).sin() / angle };
    normal([(angle / 2.0).cos(), w[0] * s, w[1] * s, w[2] * s])
}
fn matrix([w, x, y, z]: Q) -> M3 {
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - w * z), 2.0 * (x * z + w * y)],
        [2.0 * (x * y + w * z), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - w * x)],
        [2.0 * (x * z - w * y), 2.0 * (y * z + w * x), 1.0 - 2.0 * (x * x + y * y)],
    ]
}
/** `q`, or its opposite, the same turn: whichever is nearer `to`. */
fn aligned(q: Q, to: Q) -> Q {
    if (0..4).map(|k| q[k] * to[k]).sum::<f64>() < 0.0 { q.map(|v| -v) } else { q }
}
/** The turn from `a` to `b`, as a vector: about it, as far as it is long, to first order. */
fn between(a: Q, b: Q) -> V3 {
    let d = aligned(qmul(b, conj(a)), ID);
    [2.0 * d[1], 2.0 * d[2], 2.0 * d[3]]
}
fn real(s: [i64; 3]) -> V3 {
    s.map(|v| v as f64)
}
fn mid(s: [i64; 3]) -> V3 {
    s.map(|v| v as f64 + 0.5)
}
fn floor(p: V3) -> [i64; 3] {
    p.map(|v| v.floor() as i64)
}
fn plus(s: [i64; 3], d: [i64; 3]) -> [i64; 3] {
    [s[0] + d[0], s[1] + d[1], s[2] + d[2]]
}
/** Whether two places at rest are one, as nearly as two sites say of one matter. */
fn near(a: V3, b: V3) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() < 0.5)
}
/** The sites within `far` of a site along every axis, itself one of them. */
fn around(s: [i64; 3], far: i64) -> impl Iterator<Item = [i64; 3]> {
    let along = move || -far..=far;
    along().flat_map(move |z| along().flat_map(move |y| along().map(move |x| [s[0] + x, s[1] + y, s[2] + z])))
}
/** Where along a site's side its samples lie, from its middle. */
fn samples() -> impl Iterator<Item = f64> + Clone {
    (0..SAMPLES).map(|k| (k as f64 + 0.5) / SAMPLES as f64 - 0.5)
}
/** The samples of a site, from its middle. */
fn cube() -> impl Iterator<Item = V3> {
    samples().flat_map(|x| samples().flat_map(move |y| samples().map(move |z| [x, y, z])))
}
/** Which of a voxel's `reach` the voxel `d` from it is. */
fn bit(d: [i64; 3]) -> u32 {
    let wide = 2 * NEAR + 1;
    ((d[0] + NEAR) + wide * ((d[1] + NEAR) + wide * (d[2] + NEAR))) as u32
}

/**
 * A voxel of the world at rest that holds matter: whether it stands
 * still, no site stepped for it; and across which faces (of
 * VOXEL_FACES) it holds on.
 */
#[derive(Clone, Copy, Debug)]
pub struct Voxel {
    pub still: bool,
    pub holds: Holds,
}

/** The world at rest: its voxels that hold matter. */
pub type Rest = FastMap<[i64; 3], Voxel>;

/**
 * `voxels`, each still or not, as a world at rest: holding on across
 * every face between two that are both still or both not, and, welded,
 * between any two.
 */
pub fn rest(voxels: impl Iterator<Item = ([i64; 3], bool)>, welded: bool) -> Rest {
    let still: FastMap<[i64; 3], bool> = voxels.collect();
    let holds = |s: [i64; 3], f: usize| still.get(&plus(s, VOXEL_FACES[f].map(i64::from))).is_some_and(|&o| welded || o == still[&s]);
    still.iter().map(|(&s, &is)| (s, Voxel { still: is, holds: (0..6).filter(|&f| holds(s, f)).map(|f| 1 << f).sum() })).collect()
}

/**
 * What a site that holds matter keeps: the voxel at rest it is matter
 * of; where the matter at its middle came from, in the lattice's units;
 * how that matter is turned; how fast it moves, m/s, and turns, rad/s.
 */
#[derive(Clone, Copy, Debug)]
pub struct Site {
    pub own: [i64; 3],
    pub xi: V3,
    pub q: Q,
    pub v: V3,
    pub w: V3,
}

/** A site as a step reads it: its turn as a matrix, and whether it is matter that stands still, at rest where it is. */
#[derive(Clone, Copy)]
struct Seen {
    site: Site,
    turn: M3,
    still: bool,
}

impl Seen {
    /** Where the matter `rel` from the site's middle came from, the site's matter rigid about it. */
    fn came(&self, rel: V3) -> V3 {
        add(self.site.xi, times_t(&self.turn, rel))
    }
}

/**
 * How much of something each of the voxels a site's samples lie in has:
 * three along each axis at most, from `lo`; whether any has some, and
 * whether every one has.
 */
struct Among {
    lo: [i64; 3],
    much: [f64; 27],
    some: bool,
    every: bool,
}

impl Among {
    fn index(lo: [i64; 3], v: [i64; 3]) -> usize {
        ((v[0] - lo[0]) + 3 * (v[1] - lo[1]) + 9 * (v[2] - lo[2])) as usize
    }

    /** How much the voxel `p` is in has. */
    fn at(&self, p: V3) -> f64 {
        self.much[Among::index(self.lo, floor(p))]
    }
}

/**
 * The beam across a face of the lattice, between the site below it and
 * the site above: where it acts, the middle of what of the face holds
 * on, from the first site's middle; how much of the face that is; and
 * its second moments about that middle: all in the lattice's units.
 */
struct Face {
    at: [[i64; 3]; 2],
    axis: usize,
    arm: V3,
    share: f64,
    second: M3,
}

/**
 * A beam as a step's rounds read it: its sites, by index, none where the
 * matter stands still; where it holds each, from the site's middle, m;
 * how stiff it is, N/m, alike along and across, and against turning,
 * N m; how far apart its ends are, the second's matter from the
 * first's, m, and how far turned.
 */
#[derive(Clone, Copy)]
struct Spring {
    at: [u32; 2],
    arm: [V3; 2],
    k: f64,
    turn: M3,
    gap: V3,
    bend: V3,
}

/** How fast the second of two sites moves where something holds both, `arm` from each one's middle, and turns, as seen from the first. */
fn rate(at: [u32; 2], arm: [V3; 2], v: &[V3], w: &[V3]) -> (V3, V3) {
    let end = |k: usize| match at[k] {
        NONE => ([0.0; 3], [0.0; 3]),
        i => (add(v[i as usize], cross(w[i as usize], arm[k])), w[i as usize]),
    };
    let ((v0, w0), (v1, w1)) = (end(0), end(1));
    (sub(v1, v0), sub(w1, w0))
}

impl Spring {
    /** A site of it that moves: one always does, and if both, they are one body. */
    fn moves(&self) -> usize {
        self.at.into_iter().find(|&i| i != NONE).expect("a site that moves") as usize
    }

    /**
     * What it does to its first site, where it holds it, the sites as
     * fast as `v` and `w` have them: the force and the moment; to its
     * second, the opposite of both. `held`: how long a speed strains it.
     */
    fn pull(&self, v: &[V3], w: &[V3], held: f64) -> (V3, V3) {
        let (speed, spin) = rate(self.at, self.arm, v, w);
        (scale(add(self.gap, scale(speed, held)), self.k), times(&self.turn, add(self.bend, scale(spin, held))))
    }
}

/**
 * A voxel at rest where its matter is now, as a site has it: the site,
 * by index, NONE if it stands still, and its middle; the voxel's middle
 * and how it is turned; all in the lattice's units; the faces it
 * holds on across; and how fast its middle moves, m/s.
 */
#[derive(Clone, Copy)]
struct Placed {
    voxel: [i64; 3],
    site: u32,
    from: V3,
    middle: V3,
    turn: M3,
    holds: Holds,
    speed: V3,
}

/**
 * Where the first site's matter meets the second's: the sites, as a
 * spring's; the place, from each one's middle, m; the way out of the
 * second's matter there; and how far out of it the first's is, m, less
 * than nothing where it is in.
 */
struct Meet {
    at: [u32; 2],
    arm: [V3; 2],
    n: V3,
    gap: f64,
}

impl Meet {
    /**
     * The sites as fast as `v` and `w` have them, each moving for as
     * long as `carry` has it, s: how far out the first then is; and how
     * it holds the first site against sliding, as a spring `k` stiff
     * holds what slid in the step, as far as friction lets it; past that
     * it slides, and is held, to a round, as by the softer spring that
     * would hold it as hard: the force, and how stiff that spring is.
     */
    fn slid(&self, v: &[V3], w: &[V3], k: f64, carry: &[f64]) -> (f64, V3, f64) {
        let moved = |end: usize| match self.at[end] {
            NONE => [0.0; 3],
            i => scale(add(v[i as usize], cross(w[i as usize], self.arm[end])), carry[i as usize]),
        };
        let apart = sub(moved(1), moved(0));
        let along = -dot(apart, self.n);
        let gap = self.gap + along;
        let slide = add(apart, scale(self.n, along));
        let hold = k.min(FRICTION * k * (-gap).max(0.0) / len(slide).max(1e-300));
        (gap, scale(slide, hold), hold)
    }
}

pub struct Field {
    unit: f64,
    pub material: Material,
    pub gravity: V3,
    pub rest: Rest,
    pub sites: FastMap<[i64; 3], Site>,
    /** Of each voxel at rest, which of those within NEAR of it it holds on to directly (`bit`). */
    reach: FastMap<[i64; 3], u128>,
    /** Rounds worked in the last step; faces at rest that have broken; seconds stepped. */
    pub rounds: usize,
    pub broke: usize,
    pub time: f64,
}

impl Field {
    /** The world `rest`, its sites `unit` m across, all its matter where it is at rest. */
    pub fn new(unit: f64, material: Material, rest: Rest) -> Field {
        let sites = rest
            .iter()
            .filter(|(_, v)| !v.still)
            .map(|(&s, _)| (s, Site { own: s, xi: mid(s), q: ID, v: [0.0; 3], w: [0.0; 3] }))
            .collect();
        let reach = FastMap::default();
        let mut field = Field { unit, material, gravity: [0.0, -9.81, 0.0], rest, sites, reach, rounds: 0, broke: 0, time: 0.0 };
        let all: Vec<[i64; 3]> = field.rest.keys().copied().collect();
        field.reached(all.into_iter());
        field
    }

    /** Seconds a step is: as long as the most speed takes across a site. */
    pub fn dt(&self) -> f64 {
        self.unit / MOST_SPEED
    }

    /**
     * What each of `voxels` holds on to directly: by faces held, each a
     * step farther from it, within NEAR. Not round the end of a crack:
     * what lies across one is other matter, though it be one piece.
     */
    fn reached(&mut self, voxels: impl Iterator<Item = [i64; 3]>) {
        let mut order: Vec<[i64; 3]> = around([0; 3], NEAR).filter(|d| *d != [0; 3]).collect();
        order.sort_by_key(|d| d.iter().map(|v| v.abs()).sum::<i64>());
        for own in voxels {
            let mut reach = 1u128 << bit([0; 3]);
            for &d in &order {
                let from = |a: usize| {
                    let mut before = d;
                    before[a] -= d[a].signum();
                    let f = 2 * a + usize::from(d[a] > 0);
                    d[a] != 0 && reach >> bit(before) & 1 == 1 && self.rest[&plus(own, before)].holds >> f & 1 == 1
                };
                if (0..3).any(from) {
                    reach |= 1 << bit(d);
                }
            }
            self.reach.insert(own, reach);
        }
    }

    /** Whether the matter at rest at `p` is `own`'s: holding on to it directly, near it. */
    fn mine(&self, own: [i64; 3], p: V3) -> bool {
        let v = floor(p);
        let d = [v[0] - own[0], v[1] - own[1], v[2] - own[2]];
        d.iter().all(|x| x.abs() <= NEAR) && self.reach.get(&own).is_some_and(|r| r >> bit(d) & 1 == 1)
    }

    /** Whether what is at rest at `p` may move. */
    fn moves(&self, p: V3) -> bool {
        self.rest.get(&floor(p)).is_some_and(|v| !v.still)
    }

    /** The site at `s`, if it holds matter: what moves, or what stands still, at rest there. */
    fn seen(&self, s: [i64; 3]) -> Option<Seen> {
        match self.sites.get(&s) {
            Some(&site) => Some(Seen { site, turn: matrix(site.q), still: false }),
            None if self.rest.get(&s).is_some_and(|v| v.still) => {
                Some(Seen { site: Site { own: s, xi: mid(s), q: ID, v: [0.0; 3], w: [0.0; 3] }, turn: matrix(ID), still: true })
            }
            None => None,
        }
    }

    /**
     * `voxels`, as they are at rest, turned by `q` about their middle and
     * moved by `shift` sites: a site holds them wherever any of it is
     * their matter.
     */
    pub fn place(&mut self, voxels: &[[i64; 3]], q: Q, shift: V3) {
        let set: FastSet<[i64; 3]> = voxels.iter().copied().collect();
        self.sites.retain(|_, site| !set.contains(&site.own));
        let middle = scale(voxels.iter().fold([0.0; 3], |m, &v| add(m, mid(v))), 1.0 / voxels.len() as f64);
        let turn = matrix(q);
        let to = add(middle, shift);
        let mut cells: Vec<[i64; 3]> = voxels.iter().flat_map(|&v| around(floor(add(to, times(&turn, sub(mid(v), middle)))), 1)).collect();
        cells.sort_unstable();
        cells.dedup();
        for c in cells {
            let xi = add(middle, times_t(&turn, sub(mid(c), to)));
            let nearest =
                around(floor(xi), 1).filter(|v| set.contains(v)).min_by(|a, b| len(sub(mid(*a), xi)).total_cmp(&len(sub(mid(*b), xi))));
            let Some(own) = nearest else { continue };
            let seen = Seen { site: Site { own, xi, q, v: [0.0; 3], w: [0.0; 3] }, turn, still: false };
            if self.seen(c).is_none() && self.fill(&seen) > 0.0 {
                self.sites.insert(c, seen.site);
            }
        }
    }

    /**
     * The voxels at rest a site's samples lie in, the site's middle come
     * from `at` and its matter turned by `turn`, and how much `how` has
     * of each: so each sample is asked of what was found once.
     */
    fn among(&self, at: V3, turn: &M3, how: impl Fn([i64; 3]) -> f64) -> Among {
        let most = 0.5 - 0.5 / SAMPLES as f64;
        let wide: V3 = std::array::from_fn(|a| most * (0..3).map(|r| turn[r][a].abs()).sum::<f64>() + 1e-9);
        let (lo, hi) = (floor(sub(at, wide)), floor(add(at, wide)));
        let mut among = Among { lo, much: [0.0; 27], some: false, every: true };
        for v in (lo[0]..=hi[0]).flat_map(|x| (lo[1]..=hi[1]).flat_map(move |y| (lo[2]..=hi[2]).map(move |z| [x, y, z]))) {
            let much = how(v);
            among.much[Among::index(lo, v)] = much;
            among.some |= much > 0.0;
            among.every &= much > 0.0;
        }
        among
    }

    /** How full of its own matter a site is. */
    fn fill(&self, s: &Seen) -> f64 {
        cube().filter(|&x| self.mine(s.site.own, s.came(x))).count() as f64 / SAMPLES.pow(3) as f64
    }

    /** Whether the site at `t` holds the matter the site at `s` does: it holds on to it at rest, and says `s`'s middle came from where `s` says. */
    fn same(&self, s: [i64; 3], t: [i64; 3]) -> bool {
        let (Some(a), Some(b)) = (self.seen(s), self.seen(t)) else { return false };
        near(b.came(sub(mid(s), mid(t))), a.site.xi) && self.mine(a.site.own, mid(b.site.own))
    }

    /** The beam across the face above `lo` along `axis`, if its two sites' matter holds on there. */
    fn face(&self, lo: [i64; 3], axis: usize) -> Option<Face> {
        let mut e = [0; 3];
        e[axis] = 1;
        let hi = plus(lo, e);
        let (s, t) = (self.seen(lo)?, self.seen(hi)?);
        if s.still && t.still || !self.mine(s.site.own, mid(t.site.own)) {
            return None;
        }
        let (b, c) = ((axis + 1) % 3, (axis + 2) % 3);
        let mut held = Vec::new();
        for (u, v) in samples().flat_map(|u| samples().map(move |v| (u, v))) {
            let mut r = [0.0; 3];
            (r[axis], r[b], r[c]) = (0.5, u, v);
            let (ps, pt) = (s.came(scale(r, INSIDE)), t.came(scale(sub(r, real(e)), INSIDE)));
            if self.mine(s.site.own, ps) && self.mine(t.site.own, pt) && near(ps, pt) && self.mine(floor(ps), pt) {
                held.push(r);
            }
        }
        if held.is_empty() {
            return None;
        }
        let part = 1.0 / SAMPLES.pow(2) as f64;
        let arm = scale(held.iter().fold([0.0; 3], |m, &r| add(m, r)), 1.0 / held.len() as f64);
        // Each sample is a square of the face, with second moments of its own.
        let own = part * part / 12.0;
        let mut second = [[0.0; 3]; 3];
        (second[axis][axis], second[b][b], second[c][c]) =
            (2.0 * own * held.len() as f64, own * held.len() as f64, own * held.len() as f64);
        for r in &held {
            let d = sub(*r, arm);
            for x in 0..3 {
                for y in 0..3 {
                    second[x][y] += part * (f64::from(u8::from(x == y)) * dot(d, d) - d[x] * d[y]);
                }
            }
        }
        Some(Face { at: [lo, hi], axis, arm, share: part * held.len() as f64, second })
    }

    /** The beams: across every face of the lattice a site that moves is at. */
    fn faces(&self) -> Vec<Face> {
        let mut at: Vec<([i64; 3], usize)> = self
            .sites
            .keys()
            .flat_map(|&s| {
                (0..3).flat_map(move |a| {
                    let mut below = s;
                    below[a] -= 1;
                    [(s, a), (below, a)]
                })
            })
            .collect();
        at.sort_unstable();
        at.dedup();
        at.into_iter().filter_map(|(lo, a)| self.face(lo, a)).collect()
    }

    /**
     * The beams, once no site is one too many: a site whose matter
     * reaches no face it is joined across is no site of its own, if a
     * neighbour has that matter and is joined, or fuller of it: that one
     * has its share.
     */
    fn settle(&mut self) -> Vec<Face> {
        loop {
            let faces = self.faces();
            let joined: FastSet<[i64; 3]> = faces.iter().flat_map(|f| f.at).collect();
            let full = |s: [i64; 3]| (self.seen(s).map_or(0.0, |x| self.fill(&x)), s);
            let lone = self.sites.keys().filter(|s| !joined.contains(*s));
            let drop: Vec<[i64; 3]> = lone
                .filter(|&&s| around(s, 1).any(|t| t != s && self.same(s, t) && (joined.contains(&t) || full(t) > full(s))))
                .copied()
                .collect();
            if drop.is_empty() {
                return faces;
            }
            for s in drop {
                self.sites.remove(&s);
            }
        }
    }

    /**
     * How much matter each site that moves has, in voxels: of each sample
     * of space about it that is its matter, it has those no nearer site
     * of that matter has.
     */
    pub fn shares(&self) -> FastMap<[i64; 3], f64> {
        let mut cells: Vec<[i64; 3]> = self.sites.keys().flat_map(|&s| around(s, 1)).collect();
        cells.sort_unstable();
        cells.dedup();
        let part = 1.0 / SAMPLES.pow(3) as f64;
        let mut mass: FastMap<[i64; 3], f64> = self.sites.keys().map(|&s| (s, 0.0)).collect();
        let mut claims: Vec<(usize, V3, f64, f64)> = Vec::new();
        for c in cells {
            // The sites about it any of whose matter is in it, and how much of each voxel there is that.
            let has = |(t, seen): ([i64; 3], Seen)| {
                let matter = |v: [i64; 3]| f64::from(u8::from(self.mine(seen.site.own, mid(v))));
                let among = self.among(seen.came(sub(mid(c), mid(t))), &seen.turn, matter);
                among.some.then_some((t, seen, among))
            };
            let about: Vec<([i64; 3], Seen, Among)> = around(c, 1).filter_map(|t| self.seen(t).map(|x| (t, x))).filter_map(has).collect();
            for x in cube() {
                claims.clear();
                for (k, (t, seen, among)) in about.iter().enumerate() {
                    let rel = add(sub(mid(c), mid(*t)), x);
                    let p = seen.came(rel);
                    let matter = among.at(p);
                    if matter > 0.0 {
                        claims.push((k, p, dot(rel, rel) + 1e-9 * k as f64, matter));
                    }
                }
                for &(k, p, far, matter) in &claims {
                    // A nearer site's, if it is the same matter: from the same place at rest, and holding on to it.
                    let nearer = |&(_, p2, far2, _): &(usize, V3, f64, f64)| {
                        far2 < far && near(p, p2) && (floor(p) == floor(p2) || self.mine(floor(p), p2))
                    };
                    if !about[k].1.still && !claims.iter().any(nearer) {
                        *mass.get_mut(&about[k].0).expect("a site") += part * matter;
                    }
                }
            }
        }
        mass
    }

    /**
     * The voxels that move, where their matter is now: each as the site
     * has it whose middle came from nearest its own. `index`: the sites
     * that move.
     */
    fn placed(&self, index: &FastMap<[i64; 3], u32>) -> Vec<Placed> {
        let mut has: FastMap<[i64; 3], (f64, [i64; 3])> = FastMap::default();
        for (&s, site) in &self.sites {
            let its = |u: &[i64; 3]| self.mine(site.own, mid(*u)) && self.moves(mid(*u));
            for u in around(floor(site.xi), 1).filter(its) {
                let off = sub(mid(u), site.xi).iter().fold(0.0, |m: f64, v| m.max(v.abs()));
                if has.get(&u).is_none_or(|&was| (off, s) < was) {
                    has.insert(u, (off, s));
                }
            }
        }
        let place = |(&u, &(_, s)): (&[i64; 3], &(f64, [i64; 3]))| {
            let a = self.seen(s).expect("a site");
            let middle = add(mid(s), times(&a.turn, sub(mid(u), a.site.xi)));
            let speed = add(a.site.v, scale(cross(a.site.w, sub(middle, mid(s))), self.unit));
            Placed { voxel: u, site: index[&s], from: mid(s), middle, turn: a.turn, holds: self.rest[&u].holds, speed }
        };
        let mut moving: Vec<Placed> = has.iter().map(place).collect();
        moving.sort_unstable_by_key(|u| u.voxel);
        moving
    }

    /**
     * Where matter meets other matter: two voxels at rest that do not
     * hold on to each other, near each other now, by the corners of each
     * and the edges of both. A voxel all whose faces hold meets nothing.
     * Near: as near as a step of `dt` s may bring the two, and SLACK for
     * each that moves; so what moves together looks no farther for it.
     * `moving`: the voxels that move and may meet, where they are.
     */
    fn meets(&self, moving: &[Placed], dt: f64) -> Vec<Meet> {
        // How far a step carries each, in sites.
        let per = dt / self.unit;
        let looks = |u: &Placed| if u.site == NONE { 0.0 } else { len(u.speed) * per + SLACK };
        // The voxels by bucket, BUCKET sites along: those that move, and those that stand still where any is asked for.
        const BUCKET: i64 = 4;
        let mut by: FastMap<[i64; 3], Vec<usize>> = FastMap::default();
        for (i, u) in moving.iter().enumerate() {
            by.entry(floor(u.middle).map(|x| x.div_euclid(BUCKET))).or_default().push(i);
        }
        let standing = |b: [i64; 3]| -> Vec<Placed> {
            let cells = (0..BUCKET.pow(3)).map(|i| plus(b.map(|x| x * BUCKET), [i % BUCKET, i / BUCKET % BUCKET, i / (BUCKET * BUCKET)]));
            let still = |cell: [i64; 3]| {
                let still = self.rest.get(&cell).filter(|v| v.still && v.holds != HOLDS_ALL);
                still.map(|v| Placed {
                    voxel: cell,
                    site: NONE,
                    from: mid(cell),
                    middle: mid(cell),
                    turn: matrix(ID),
                    holds: v.holds,
                    speed: [0.0; 3],
                })
            };
            cells.filter_map(still).collect()
        };
        let mut stills: FastMap<[i64; 3], Vec<Placed>> = FastMap::default();
        let mut meets = Vec::new();
        let mut near: Vec<([i64; 3], bool, usize, Placed)> = Vec::new();
        for (i, u) in moving.iter().enumerate() {
            let (cell, far) = (floor(u.middle), (3f64.sqrt() + 2.0 * looks(u)).ceil() as i64);
            // Those near it, in the order of the sites about its own: each two once, of two that move, from the one that looks farther.
            let order = |c: [i64; 3]| [c[2] - cell[2], c[1] - cell[1], c[0] - cell[0]];
            let (lo, hi) = (cell.map(|x| (x - far).div_euclid(BUCKET)), cell.map(|x| (x + far).div_euclid(BUCKET)));
            near.clear();
            for b in (lo[0]..=hi[0]).flat_map(|x| (lo[1]..=hi[1]).flat_map(move |y| (lo[2]..=hi[2]).map(move |z| [x, y, z]))) {
                near.extend(stills.entry(b).or_insert_with(|| standing(b)).iter().map(|v| (order(v.voxel), true, 0, *v)));
                let nearer = by.get(&b).into_iter().flatten().filter(|&&j| (looks(&moving[j]), j) < (looks(u), i));
                near.extend(nearer.map(|&j| (order(floor(moving[j].middle)), false, j, moving[j])));
            }
            near.sort_unstable_by_key(|&(at, still, j, _)| (at, still, j));
            for (_, _, _, v) in &near {
                let apart = len(u.speed) + len(v.speed) - len(sub(u.speed, v.speed));
                let reach = looks(u) + looks(v) - apart * per;
                let far = len(sub(u.middle, v.middle)) >= 3f64.sqrt() + reach;
                if far || u.site == v.site || self.mine(u.voxel, mid(v.voxel)) {
                    continue;
                }
                self.corners(u, v, reach, &mut meets);
                self.corners(v, u, reach, &mut meets);
                self.edges(u, v, reach, &mut meets);
            }
        }
        meets
    }

    /** `u` and `v` meet at `p`, in the lattice's units, `gap` of them out of `v`, along `n`. */
    fn meet(&self, u: &Placed, v: &Placed, p: V3, n: V3, gap: f64) -> Meet {
        Meet { at: [u.site, v.site], arm: [u, v].map(|x| scale(sub(p, x.from), self.unit)), n, gap: gap * self.unit }
    }

    /**
     * A corner of `u` may not be in `v`: it keeps out of a face of `v`
     * that holds on to nothing, that it is over, and that the middle of
     * its own matter about it is out of; of several, the one it is least
     * far in by. Its matter about it: the voxels there that hold on to
     * `u`, and the corner is the least one's; whether it is over a face
     * is asked just inside that matter.
     */
    fn corners(&self, u: &Placed, v: &Placed, reach: f64, meets: &mut Vec<Meet>) {
        let bits = |i: i64| [i & 1, i >> 1 & 1, i >> 2 & 1];
        for c in (0..8).map(|i| plus(u.voxel, bits(i))) {
            let its: Vec<[i64; 3]> = (0..8).map(|i| plus(c, bits(i).map(|b| -b))).filter(|w| self.mine(u.voxel, mid(*w))).collect();
            if its.len() == 8 || its.iter().min() != Some(&u.voxel) {
                continue;
            }
            let p = add(u.middle, times(&u.turn, sub(real(c), mid(u.voxel))));
            // In `v`'s own frame: the corner, from its middle; and the middle of the corner's matter, from the corner.
            let inward = scale(its.iter().fold([0.0; 3], |m, w| add(m, sub(mid(*w), real(c)))), 1.0 / its.len() as f64);
            let (y, inward) = (times_t(&v.turn, sub(p, v.middle)), times_t(&v.turn, times(&u.turn, inward)));
            let over = add(y, scale(inward, JUST));
            let out = |f: usize| f64::from(VOXEL_FACES[f][f / 2]);
            let gap = |f: usize| out(f) * y[f / 2] - 0.5;
            let faces = (0..6).filter(|&f| {
                let (free, from) = (v.holds >> f & 1 == 0, gap(f) + out(f) * inward[f / 2] > 0.0);
                free && from && gap(f) < reach && (1..3).all(|j| over[(f / 2 + j) % 3].abs() <= 0.5)
            });
            let Some(f) = faces.max_by(|&a, &b| gap(a).total_cmp(&gap(b))) else { continue };
            meets.push(self.meet(u, v, p, times(&v.turn, VOXEL_FACES[f].map(f64::from)), gap(f)));
        }
    }

    /**
     * An edge of `u` may not cross an edge of `v`, each an edge between
     * two faces that hold on to nothing: they meet where the two lines
     * are nearest, within both edges, and keep apart across both: the way
     * out of the faces of each, or JUST off it, and while each voxel's
     * middle is still on its own side of the other's edge.
     */
    fn edges(&self, u: &Placed, v: &Placed, reach: f64, meets: &mut Vec<Meet>) {
        // A voxel's edges: the middle of each, the way along it, and the ways out of its two faces.
        let edges = |x: &Placed| -> Vec<(V3, V3, [V3; 2])> {
            let edge = |e: usize| {
                let (k, sides) = (e / 4, [e & 1, e >> 1 & 1]);
                let faces = [0, 1].map(|j| 2 * ((k + 1 + j) % 3) + sides[j]);
                let out = faces.map(|f| times(&x.turn, VOXEL_FACES[f].map(f64::from)));
                let free = faces.iter().all(|&f| x.holds >> f & 1 == 0);
                free.then(|| (add(x.middle, scale(add(out[0], out[1]), 0.5)), x.turn.map(|row| row[k]), out))
            };
            (0..12).filter_map(edge).collect()
        };
        let theirs = edges(v);
        for (at, along, out) in edges(u) {
            for &(at2, along2, out2) in &theirs {
                let (r, lean) = (sub(at, at2), dot(along, along2));
                let sharp = 1.0 - lean * lean;
                if sharp < SHARP {
                    continue;
                }
                let on = (lean * dot(r, along2) - dot(r, along)) / sharp;
                if on.abs() > 0.5 || (dot(r, along2) + on * lean).abs() > 0.5 {
                    continue;
                }
                let n = cross(along, along2);
                let n = scale(n, dot(n, add(out2[0], out2[1])).signum() / len(n));
                // How far each voxel's middle is behind its edge, along the way they keep apart.
                let (gap, behind) = (dot(r, n), [-0.5 * dot(n, add(out[0], out[1])), 0.5 * dot(n, add(out2[0], out2[1]))]);
                let from = behind.iter().all(|b| gap + b > 0.0);
                if out2.iter().all(|f| dot(n, *f) > -JUST) && out.iter().all(|f| dot(n, *f) < JUST) && from && gap < reach {
                    meets.push(self.meet(u, v, add(at, scale(along, on)), n, gap));
                }
            }
        }
    }

    /**
     * The beam between `s` and `t`, across a face of the lattice along
     * `axis`, `arm` from `s`'s middle, breaks: between the voxels at rest
     * the two are matter of, across the beam, the faces hold no more.
     */
    fn crack(&mut self, s: &Seen, t: &Seen, axis: usize, arm: V3) {
        let own = [s.site.own, t.site.own];
        // The axis at rest the beam lies along, of those the two voxels differ along.
        let along: V3 = std::array::from_fn(|k| (s.turn[axis][k] + t.turn[axis][k]).abs());
        let Some(way) = (0..3).filter(|&k| own[0][k] != own[1][k]).max_by(|&a, &b| along[a].total_cmp(&along[b])) else { return };
        let (lo, hi) = (own[0][way].min(own[1][way]), own[0][way].max(own[1][way]));
        let plane = (s.came(arm)[way].round() as i64).clamp(lo + 1, hi);
        let (b, c) = ((way + 1) % 3, (way + 2) % 3);
        let mut let_go = Vec::new();
        for u in own[0][b].min(own[1][b])..=own[0][b].max(own[1][b]) {
            for v in own[0][c].min(own[1][c])..=own[0][c].max(own[1][c]) {
                let mut below = [0; 3];
                (below[way], below[b], below[c]) = (plane - 1, u, v);
                let up = 2 * way + 1;
                if self.rest.get(&below).is_some_and(|x| x.holds >> up & 1 == 1) {
                    let mut above = below;
                    above[way] += 1;
                    self.rest.get_mut(&below).expect("a voxel").holds &= !(1 << up);
                    self.rest.get_mut(&above).expect("a voxel").holds &= !(1 << (up - 1));
                    self.broke += 1;
                    let_go.push(below);
                }
            }
        }
        let about: Vec<[i64; 3]> = let_go.iter().flat_map(|&v| around(v, NEAR + 1)).filter(|v| self.rest.contains_key(v)).collect();
        self.reached(about.into_iter());
    }

    /** How fast the fastest of its matter moves, m/s: a site's middle, and its corners about it. */
    pub fn fastest(&self) -> f64 {
        self.sites.values().map(|s| len(s.v) + len(s.w) * self.unit).fold(0.0, f64::max)
    }

    /**
     * Matter of the world a host tells of: each voxel, the faces it
     * would hold on across, and whether it is to move, a site at rest
     * where it is, or stands still. It holds on across those faces to
     * what there it was told of, which holds on back: a host tells both
     * alike. What was told to move before is as it is: it is where it
     * was no longer.
     */
    pub fn tell(&mut self, voxels: &[([i64; 3], Holds, bool)]) {
        let was: FastMap<[i64; 3], bool> = voxels.iter().map(|&(u, ..)| (u, self.moves(mid(u)))).collect();
        for &(u, _, moves) in voxels {
            let voxel = self.rest.entry(u).or_insert(Voxel { still: true, holds: 0 });
            if voxel.still && moves {
                voxel.still = false;
                self.sites.insert(u, Site { own: u, xi: mid(u), q: ID, v: [0.0; 3], w: [0.0; 3] });
            }
        }
        let moved = |rest: &Rest, u: [i64; 3]| was.get(&u).copied().unwrap_or_else(|| rest.get(&u).is_none_or(|voxel| !voxel.still));
        for &(u, wants, _) in voxels.iter().filter(|(u, ..)| !was[u]) {
            for f in (0..VOXEL_FACES.len()).filter(|&f| wants >> f & 1 == 1) {
                let other = plus(u, VOXEL_FACES[f].map(i64::from));
                if !moved(&self.rest, other) {
                    self.rest.get_mut(&other).expect("a voxel").holds |= 1 << opposite(f);
                    self.rest.get_mut(&u).expect("a voxel").holds |= 1 << f;
                }
            }
        }
        let near: FastSet<[i64; 3]> =
            voxels.iter().flat_map(|&(u, ..)| around(u, NEAR + 1)).filter(|v| self.rest.contains_key(v)).collect();
        self.reached(near.into_iter());
    }

    /**
     * What is where, for a host to show: of each site whose middle is in
     * matter that moves, the voxel at rest it is matter of, how that is
     * turned, and the faces across which it holds on to what the next
     * site shows, or to what stands still there. As the nearest site
     * that has such matter there says.
     */
    pub fn shown(&self) -> Vec<([i64; 3], [i64; 3], M3, Holds)> {
        let mut cells: Vec<[i64; 3]> =
            self.sites.keys().flat_map(|&s| around(s, 1)).filter(|c| !self.rest.get(c).is_some_and(|v| v.still)).collect();
        cells.sort_unstable();
        cells.dedup();
        let mut at: FastMap<[i64; 3], ([i64; 3], M3)> = FastMap::default();
        for &c in &cells {
            let says = around(c, 1).filter(|t| self.sites.contains_key(t)).filter_map(|t| {
                let (seen, rel) = (self.seen(t).expect("a site"), sub(mid(c), mid(t)));
                let xi = seen.came(rel);
                (self.mine(seen.site.own, xi) && self.moves(xi)).then_some((dot(rel, rel), floor(xi), seen.turn))
            });
            at.extend(says.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, voxel, turn)| (c, (voxel, turn))));
        }
        let holds = |c: [i64; 3], voxel: [i64; 3]| -> Holds {
            let held = |f: &usize| {
                let next = plus(c, VOXEL_FACES[*f].map(i64::from));
                match at.get(&next) {
                    Some(&(other, _)) => self.mine(voxel, mid(other)),
                    None => self.rest.get(&next).is_some_and(|v| v.still) && self.mine(voxel, mid(next)),
                }
            };
            (0..VOXEL_FACES.len()).filter(held).map(|f| 1 << f).sum()
        };
        cells.iter().filter_map(|c| at.get(c).map(|&(voxel, turn)| (*c, voxel, turn, holds(*c, voxel)))).collect()
    }

    /**
     * `voxels` taken out of the world at rest, their matter with them:
     * what held on to them holds on to nothing there.
     */
    pub fn cut(&mut self, voxels: &[[i64; 3]]) {
        let gone: FastSet<[i64; 3]> = voxels.iter().copied().collect();
        self.sites.retain(|_, site| !gone.contains(&site.own));
        let mut about = Vec::new();
        for &u in voxels {
            if self.rest.remove(&u).is_none() {
                continue;
            }
            self.reach.remove(&u);
            for f in 0..VOXEL_FACES.len() {
                let t = plus(u, VOXEL_FACES[f].map(i64::from));
                if let Some(other) = self.rest.get_mut(&t) {
                    other.holds &= !(1 << opposite(f));
                    about.push(t);
                }
            }
        }
        let near: FastSet<[i64; 3]> = about.iter().flat_map(|&t| around(t, NEAR + 1)).filter(|v| self.rest.contains_key(v)).collect();
        self.reached(near.into_iter());
    }

    /** A step: the speeds its beams and contacts leave balanced; then matter moves, and each site reads what is at its middle anew. */
    pub fn step(&mut self) {
        let (h, dt) = (self.unit, self.dt());
        self.time += dt;
        let faces = self.settle();
        let shares = self.shares();
        let mut keys: Vec<[i64; 3]> = self.sites.keys().copied().collect();
        keys.sort_unstable();
        let n = keys.len();
        if n == 0 {
            return;
        }
        let index: FastMap<[i64; 3], u32> = keys.iter().enumerate().map(|(i, &s)| (s, i as u32)).collect();
        let springs: Vec<Spring> = faces
            .iter()
            .map(|f| {
                let (s, t) = (self.seen(f.at[0]).expect("a site"), self.seen(f.at[1]).expect("a site"));
                let back = sub(f.arm, sub(mid(f.at[1]), mid(f.at[0])));
                let to = matrix(normal(std::array::from_fn(|k| s.site.q[k] + aligned(t.site.q, s.site.q)[k])));
                let stiff = self.material.e * h;
                Spring {
                    at: f.at.map(|s| index.get(&s).copied().unwrap_or(NONE)),
                    arm: [scale(f.arm, h), scale(back, h)],
                    k: stiff * f.share,
                    turn: f.second.map(|row| scale(row, stiff * h * h)),
                    gap: scale(times(&to, sub(t.came(back), s.came(f.arm))), -h),
                    bend: between(s.site.q, t.site.q),
                }
            })
            .collect();
        let mut moving = self.placed(&index);
        moving.retain(|u| u.holds != HOLDS_ALL);
        let meets = self.meets(&moving, dt);
        let site: Vec<Site> = keys.iter().map(|s| self.sites[s]).collect();
        let mass: Vec<f64> = keys.iter().map(|s| self.material.rho * h.powi(3) * shares[s].max(1e-6)).collect();
        let x: Vec<V3> = keys.iter().map(|s| scale(mid(*s), h)).collect();
        // What beams join is one body.
        let mut top: Vec<u32> = (0..n as u32).collect();
        for s in springs.iter().filter(|s| !s.at.contains(&NONE)) {
            let (a, b) = (found(&mut top, s.at[0]), found(&mut top, s.at[1]));
            top[a as usize] = b;
        }
        let mut bodies: FastMap<u32, Vec<usize>> = FastMap::default();
        for i in 0..n {
            bodies.entry(found(&mut top, i as u32)).or_default().push(i);
        }
        // The most speed: momentum carries a body for less of the step the faster its fastest matter is.
        let mut carry = vec![dt; n];
        for members in bodies.values() {
            let fastest = members.iter().map(|&i| len(site[i].v)).fold(0.0, f64::max);
            for &i in members {
                carry[i] = dt / (fastest / MOST_SPEED).hypot(1.0);
            }
        }
        let (v, w, rounds) = self.balance(&keys, &x, &mass, &site, &springs, &meets, &carry);
        self.rounds = rounds;
        for (s, t, axis, arm) in self.strained(&faces, &springs, &v, &w, &carry) {
            self.crack(&s, &t, axis, arm);
        }
        // A body is carried as one, turned exactly; only what bends it moves along a line.
        let mut moved: Vec<(V3, Site)> = site.iter().map(|s| ([0.0; 3], *s)).collect();
        for members in bodies.values() {
            let carry = carry[members[0]];
            let whole: f64 = members.iter().map(|&i| mass[i]).sum();
            let mean = |of: &[V3]| scale(members.iter().fold([0.0; 3], |m, &i| add(m, scale(of[i], mass[i]))), 1.0 / whole);
            let (middle, speed) = (mean(&x), mean(&v));
            let (mut inertia, mut momentum) = ([[0.0; 3]; 3], [0.0; 3]);
            for &i in members {
                let (r, own) = (sub(x[i], middle), mass[i] * h * h / 6.0);
                momentum = add(momentum, add(scale(cross(r, v[i]), mass[i]), scale(w[i], own)));
                for a in 0..3 {
                    for b in 0..3 {
                        inertia[a][b] += f64::from(u8::from(a == b)) * (mass[i] * dot(r, r) + own) - mass[i] * r[a] * r[b];
                    }
                }
            }
            let spin = solve(inertia, momentum);
            let turn = matrix(exp(scale(spin, carry)));
            for &i in members {
                let r = sub(x[i], middle);
                let bent = times(&turn, sub(sub(v[i], speed), cross(spin, r)));
                let turned = times(&turn, r);
                let at = add(add(middle, scale(speed, carry)), add(turned, scale(bent, carry)));
                let now = Site {
                    q: normal(qmul(exp(scale(w[i], carry)), site[i].q)),
                    v: add(add(speed, cross(spin, turned)), bent),
                    w: w[i],
                    ..site[i]
                };
                moved[i] = (scale(at, 1.0 / h), now);
            }
        }
        self.flow(&keys, &shares, &moved);
    }

    /** Whether a beam pulled, bent and slid so, Pa, is past what the material bears. */
    fn past(&self, pull: f64, bent: f64, slid: f64) -> bool {
        let m = self.material;
        ((pull + bent) / m.tension).max((bent - pull) / m.compression).max(slid / m.shear) > 1.0
    }

    /**
     * The beams that are past their strength as the step ends, each with
     * its two sites. Only a beam across a face at rest: a voxel's own
     * matter, though several sites have it, never breaks.
     */
    fn strained(&self, faces: &[Face], springs: &[Spring], v: &[V3], w: &[V3], carry: &[f64]) -> Vec<(Seen, Seen, usize, V3)> {
        let (h, e) = (self.unit, self.material.e);
        let mut strained = Vec::new();
        for (f, spring) in faces.iter().zip(springs) {
            let (s, t) = (self.seen(f.at[0]).expect("a site"), self.seen(f.at[1]).expect("a site"));
            if s.site.own == t.site.own {
                continue;
            }
            let (speed, spin) = rate(spring.at, spring.arm, v, w);
            let carry = carry[spring.moves()];
            let (gap, bend) = (add(spring.gap, scale(speed, carry)), add(spring.bend, scale(spin, carry)));
            let (b, c) = ((f.axis + 1) % 3, (f.axis + 2) % 3);
            let reach = |k: usize| (3.0 * f.second[k][k] / f.share).sqrt();
            let pull = e * gap[f.axis] / h;
            let bent = e * (bend[b].abs() * reach(b) + bend[c].abs() * reach(c));
            let slid = e / 2.0 * (1.5 * gap[b].hypot(gap[c]) / h + bend[f.axis].abs() * reach(b).hypot(reach(c)));
            if self.past(pull, bent, slid) {
                strained.push((s, t, f.axis, f.arm));
            }
        }
        strained
    }

    /**
     * The speeds as a step ends: those that leave each site balanced,
     * its beams and contacts as they would be then. Found in rounds over
     * the octree's levels, coarse to fine: each group, the sites of one
     * cube that beams within it join, moves as one rigid body by what is
     * unbalanced on it, the others as they stand; and before them all
     * that touches, as one, or things that meet in the air are each moved
     * as if the other stood, and share their momentum in rounds without
     * end. A beam pulls as
     * straight as it is strained; a contact pushes and never pulls, so a
     * group's move is found in tries, each no farther than leaves it
     * less unbalanced: a round never takes matter past where it
     * balances, and one that ends early leaves it short of there.
     * `cells`: the sites, each with where it is, m, its matter, kg, and
     * how it is; `carry`: for how long of the step each is carried, s.
     */
    #[allow(clippy::too_many_arguments)]
    fn balance(
        &self,
        cells: &[[i64; 3]],
        x: &[V3],
        mass: &[f64],
        site: &[Site],
        springs: &[Spring],
        meets: &[Meet],
        carry: &[f64],
    ) -> (Vec<V3>, Vec<V3>, usize) {
        let (n, h, dt) = (cells.len(), self.unit, self.dt());
        let held = |s: &Spring| (dt + DAMPING) * carry[s.moves()] / dt;
        // The speed that, held a step, strains a beam TOLERANCE of the least it bears.
        let m = self.material;
        let enough = TOLERANCE * m.tension.min(m.compression).min(m.shear) / m.e * h / (dt + DAMPING);
        // A contact is as stiff as half a site of the material.
        let stiff = self.material.e * h / 2.0;
        let mut of = vec![Vec::<(u32, usize)>::new(); n];
        let mut met = of.clone();
        for end in 0..2 {
            for (e, s) in springs.iter().enumerate().filter(|(_, s)| s.at[end] != NONE) {
                of[s.at[end] as usize].push((e as u32, end));
            }
            for (e, m) in meets.iter().enumerate().filter(|(_, m)| m.at[end] != NONE) {
                met[m.at[end] as usize].push((e as u32, end));
            }
        }
        // The tree: of each level, from the coarsest, each site's group, and each group's sites.
        // A beam is within the cubes of the lattice's octree from the level its two sites first share one at:
        // across a plane no cube lies across, from the coarsest there is, which so joins all that beams join.
        let within = |s: &Spring| {
            let [a, b] = s.at.map(|i| cells[i as usize]);
            (0..3).map(|k| i64::BITS - (a[k] ^ b[k]).leading_zeros()).max().expect("an axis")
        };
        let mut beams: Vec<(u32, [u32; 2])> = springs.iter().filter(|s| !s.at.contains(&NONE)).map(|s| (within(s), s.at)).collect();
        beams.sort_unstable();
        // Past the beams' levels, the coarsest: all that touches, as one.
        let touching: Vec<[u32; 2]> = meets.iter().map(|m| m.at).filter(|at| !at.contains(&NONE)).collect();
        let mut levels = beams.chunk_by(|a, b| a.0 == b.0).map(|level| level.iter().map(|&(_, at)| at).collect()).chain([touching]);
        let mut top: Vec<u32> = (0..n as u32).collect();
        let mut tree: Vec<(Vec<u32>, Vec<Vec<usize>>)> = Vec::new();
        loop {
            let mut groups: FastMap<u32, Vec<usize>> = FastMap::default();
            for i in 0..n {
                groups.entry(found(&mut top, i as u32)).or_default().push(i);
            }
            let mut groups: Vec<Vec<usize>> = groups.into_values().collect();
            groups.sort_unstable();
            let mut group = vec![0; n];
            for (g, members) in groups.iter().enumerate() {
                for &i in members {
                    group[i] = g as u32;
                }
            }
            // A level that joins no more than the one below is that one again.
            if tree.last().is_none_or(|(_, finer)| finer.len() > groups.len()) {
                tree.push((group, groups));
            }
            let Some(level) = levels.next() else { break };
            for at in level {
                let (a, b) = (found(&mut top, at[0]), found(&mut top, at[1]));
                top[a as usize] = b;
            }
        }
        tree.reverse();
        let (mut v, mut w): (Vec<V3>, Vec<V3>) = (site.iter().map(|s| s.v).collect(), site.iter().map(|s| s.w).collect());
        let mut rounds = 0;
        for _ in 0..MOST {
            rounds += 1;
            let mut most: f64 = 0.0;
            for (group, groups) in &tree {
                for (g, members) in groups.iter().enumerate() {
                    let whole: f64 = members.iter().map(|&i| mass[i]).sum();
                    let middle = scale(members.iter().fold([0.0; 3], |m, &i| add(m, scale(x[i], mass[i]))), 1.0 / whole);
                    let (mut a, mut left) = ([[0.0; 6]; 6], [0.0; 6]);
                    // The contacts out of the group: where each is, from its middle, the way out,
                    // how far out it is, which way the group's move takes it, and for how long.
                    let mut out: Vec<(V3, V3, f64, f64, f64)> = Vec::new();
                    let one = |k: f64| [[k, 0.0, 0.0], [0.0, k, 0.0], [0.0, 0.0, k]];
                    let along = |n: V3, k: [f64; 2]| -> M3 {
                        std::array::from_fn(|r| std::array::from_fn(|c| one(k[1])[r][c] + (k[0] - k[1]) * n[r] * n[c]))
                    };
                    for &i in members {
                        let (arm, own) = (sub(x[i], middle), mass[i] * h * h / 6.0);
                        let mut force = add(scale(sub(site[i].v, v[i]), mass[i] / dt), scale(self.gravity, mass[i]));
                        let mut moment = scale(sub(site[i].w, w[i]), own / dt);
                        holds(&mut a, arm, &one(mass[i] / dt), &one(own / dt));
                        let outside = |other: u32| other == NONE || group[other as usize] != g as u32;
                        for &(e, end) in &of[i] {
                            let s = &springs[e as usize];
                            let (f, m) = s.pull(&v, &w, held(s));
                            let sign = if end == 0 { 1.0 } else { -1.0 };
                            force = add(force, scale(f, sign));
                            moment = add(moment, scale(add(cross(s.arm[end], f), m), sign));
                            if outside(s.at[1 - end]) {
                                holds(&mut a, add(arm, s.arm[end]), &one(s.k * held(s)), &s.turn.map(|row| scale(row, held(s))));
                            }
                        }
                        for &(e, end) in &met[i] {
                            let m = &meets[e as usize];
                            let (gap, mut f, hold) = m.slid(&v, &w, stiff, carry);
                            let sign = if end == 0 { 1.0 } else { -1.0 };
                            if outside(m.at[1 - end]) {
                                out.push((add(arm, m.arm[end]), m.n, gap, sign, carry[i]));
                                holds(&mut a, add(arm, m.arm[end]), &along(m.n, [0.0, hold * carry[i]]), &[[0.0; 3]; 3]);
                            } else {
                                f = add(f, scale(m.n, stiff * (-gap).max(0.0)));
                            }
                            force = add(force, scale(f, sign));
                            moment = add(moment, scale(cross(m.arm[end], f), sign));
                        }
                        let about = add(moment, cross(arm, force));
                        for k in 0..3 {
                            left[k] += force[k];
                            left[3 + k] += about[k];
                        }
                    }
                    // A contact pushes and never pulls, so what is unbalanced does not grow as straight with the move
                    // as with springs alone. The unrest a move leaves: least where the group is balanced.
                    let gap = |d: &[f64; 6], &(p, n, gap, sign, carry): &(V3, V3, f64, f64, f64)| {
                        gap + carry * sign * dot(add([d[0], d[1], d[2]], cross([d[3], d[4], d[5]], p)), n)
                    };
                    let unrest = |d: &[f64; 6]| {
                        let own: f64 = (0..6).map(|r| d[r] * ((0..6).map(|c| a[r][c] * d[c]).sum::<f64>() / 2.0 - left[r])).sum();
                        own + out.iter().map(|c| stiff / (2.0 * c.4) * gap(d, c).min(0.0).powi(2)).sum::<f64>()
                    };
                    // The move that balances it, were the contacts closed now the ones that push; as much of it as leaves
                    // less unrest; and again from there. So a move is never past where the group balances, however few the tries.
                    let mut d = [0.0; 6];
                    for _ in 0..TRIES {
                        let closed: Vec<bool> = out.iter().map(|c| gap(&d, c) < 0.0).collect();
                        let (mut a, mut left) = (a, left);
                        for &(p, n, gap, sign, carry) in out.iter().zip(&closed).filter(|(_, on)| **on).map(|(c, _)| c) {
                            let f = scale(n, -stiff * gap * sign);
                            let about = cross(p, f);
                            for k in 0..3 {
                                left[k] += f[k];
                                left[3 + k] += about[k];
                            }
                            holds(&mut a, p, &along(n, [stiff * carry, 0.0]), &[[0.0; 3]; 3]);
                        }
                        let to = solve(a, left);
                        let part = |share: f64| -> [f64; 6] { std::array::from_fn(|k| d[k] + share * (to[k] - d[k])) };
                        let (was, mut share) = (unrest(&d), 1.0);
                        while share > f64::EPSILON && unrest(&part(share)) > was {
                            share /= 2.0;
                        }
                        if unrest(&part(share)) > was {
                            break;
                        }
                        d = part(share);
                        if share == 1.0 && out.iter().zip(&closed).all(|(c, on)| (gap(&d, c) < 0.0) == *on) {
                            break;
                        }
                    }
                    let (dv, dw) = ([d[0], d[1], d[2]], [d[3], d[4], d[5]]);
                    for &i in members {
                        v[i] = add(v[i], add(dv, cross(dw, sub(x[i], middle))));
                        w[i] = add(w[i], dw);
                    }
                    most = most.max(len(dv)).max(len(dw) * h);
                }
            }
            if most < enough {
                break;
            }
        }
        (v, w, rounds)
    }

    /**
     * Matter has moved, each site's to where `moved` has it, in the
     * lattice's units, turned and as fast as it is then: each site reads
     * what is at its middle from the sites it came from.
     */
    fn flow(&mut self, keys: &[[i64; 3]], shares: &FastMap<[i64; 3], f64>, moved: &[(V3, Site)]) {
        /** What a moved site says is at a site's middle, and how full of that matter the site would be. */
        struct Said {
            fill: f64,
            weight: f64,
            site: Site,
            turn: M3,
        }
        let mut from: FastMap<[i64; 3], Vec<usize>> = FastMap::default();
        for (i, &s) in keys.iter().enumerate() {
            for c in around(s, 1).filter(|c| !self.rest.get(c).is_some_and(|v| v.still)) {
                from.entry(c).or_default().push(i);
            }
        }
        let mut cells: Vec<[i64; 3]> = from.keys().copied().collect();
        cells.sort_unstable();
        let said: FastMap<[i64; 3], Vec<Said>> = cells
            .iter()
            .map(|&c| {
                let says = |&i: &usize| {
                    let (at, was) = moved[i];
                    let (rel, turn) = (sub(mid(c), at), matrix(was.q));
                    let xi = add(was.xi, times_t(&turn, rel));
                    let tent: f64 = rel.iter().map(|r| (1.0 - r.abs()).clamp(0.0, 1.0)).product();
                    // Sample by sample only where its matter is some of what is there.
                    let its = self.among(xi, &turn, |v| f64::from(u8::from(self.mine(was.own, mid(v)) && self.moves(mid(v)))));
                    let fill = match (its.some, its.every) {
                        (false, _) => 0.0,
                        (_, true) => 1.0,
                        _ => cube().filter(|x| its.at(add(xi, times_t(&turn, *x))) > 0.0).count() as f64 / SAMPLES.pow(3) as f64,
                    };
                    Said {
                        fill,
                        weight: shares[&keys[i]] * (tent + 1e-9),
                        site: Site { xi, v: add(was.v, scale(cross(was.w, rel), self.unit)), ..was },
                        turn,
                    }
                };
                (c, from[&c].iter().map(says).collect())
            })
            .collect();
        // A site holds whichever matter fills most of it.
        let fullest = |of: &[Said], which: &dyn Fn(usize) -> bool| {
            (0..of.len())
                .filter(|&k| which(k))
                .max_by(|&a, &b| (of[a].fill + 1e-6 * of[a].weight).total_cmp(&(of[b].fill + 1e-6 * of[b].weight)))
        };
        let mut first: FastMap<[i64; 3], usize> = cells.iter().map(|&c| (c, fullest(&said[&c], &|_| true).expect("a site near"))).collect();
        // But matter no site near would hold comes first, where the site's own is held by another: so none is left without a site.
        for _ in 0..4 {
            let kept = |c: [i64; 3], s: &Site, but: Option<[i64; 3]>| {
                around(c, 1).filter(|&t| Some(t) != but).any(|t| {
                    said.get(&t).map(|of| &of[first[&t]]).is_some_and(|o| {
                        o.fill > 0.0
                            && near(s.xi, add(o.site.xi, times_t(&o.turn, sub(mid(c), mid(t)))))
                            && self.mine(s.own, mid(o.site.own))
                    })
                })
            };
            let swaps: Vec<([i64; 3], usize)> = cells
                .iter()
                .filter_map(|&c| {
                    let of = &said[&c];
                    let now = &of[first[&c]];
                    let orphan = fullest(of, &|k| of[k].fill > 0.0 && !kept(c, &of[k].site, None))?;
                    (orphan != first[&c] && (now.fill == 0.0 || kept(c, &now.site, Some(c)))).then_some((c, orphan))
                })
                .collect();
            if swaps.is_empty() {
                break;
            }
            first.extend(swaps);
        }
        // Of that matter, each site near says what is at its middle.
        self.sites.clear();
        for c in cells {
            let of = &said[&c];
            let held = &of[first[&c]];
            if held.fill == 0.0 {
                continue;
            }
            let (mut total, mut xi, mut q, mut v, mut w) = (0.0, [0.0; 3], [0.0; 4], [0.0; 3], [0.0; 3]);
            for o in of.iter().filter(|o| o.fill > 0.0 && near(o.site.xi, held.site.xi) && self.mine(held.site.own, mid(o.site.own))) {
                total += o.weight;
                xi = add(xi, scale(o.site.xi, o.weight));
                v = add(v, scale(o.site.v, o.weight));
                w = add(w, scale(o.site.w, o.weight));
                let turned = aligned(o.site.q, held.site.q);
                q = std::array::from_fn(|k| q[k] + o.weight * turned[k]);
            }
            let xi = scale(xi, 1.0 / total);
            // The voxel at rest a site is matter of: of its matter, the nearest to where its middle came from.
            let its = around(floor(xi), 1).filter(|&o| self.mine(held.site.own, mid(o)) && self.moves(mid(o)));
            if let Some(own) = its.min_by(|a, b| len(sub(mid(*a), xi)).total_cmp(&len(sub(mid(*b), xi)))) {
                self.sites.insert(c, Site { own, xi, q: normal(q), v: scale(v, 1.0 / total), w: scale(w, 1.0 / total) });
            }
        }
    }
}

/** The group `i` is of, by `top`, each group's sites led to one of them. */
fn found(top: &mut [u32], mut i: u32) -> u32 {
    while top[i as usize] != i {
        top[i as usize] = top[top[i as usize] as usize];
        i = top[i as usize];
    }
    i
}

/**
 * To `a`, how what holds a rigid body at `p` from its middle, `k` stiff
 * against moving there and `turn` against turning, holds it against
 * moving and turning as a whole: the force and the moment a unit of each
 * takes.
 */
fn holds(a: &mut [[f64; 6]; 6], p: V3, k: &M3, turn: &M3) {
    let skew = [[0.0, -p[2], p[1]], [p[2], 0.0, -p[0]], [-p[1], p[0], 0.0]];
    let product = |x: &M3, y: &M3| -> M3 {
        std::array::from_fn(|r| std::array::from_fn(|c| x[r][0] * y[0][c] + x[r][1] * y[1][c] + x[r][2] * y[2][c]))
    };
    let (across, back) = (product(k, &skew), product(&skew, k));
    let about = product(&skew, &across);
    for r in 0..3 {
        for c in 0..3 {
            a[r][c] += k[r][c];
            a[r][3 + c] -= across[r][c];
            a[3 + r][c] += back[r][c];
            a[3 + r][3 + c] += turn[r][c] - about[r][c];
        }
    }
}

/** What `a` takes to `b`. */
fn solve<const N: usize>(mut a: [[f64; N]; N], mut b: [f64; N]) -> [f64; N] {
    for c in 0..N {
        let pivot = (c..N).max_by(|&x, &y| a[x][c].abs().total_cmp(&a[y][c].abs())).expect("a row");
        a.swap(c, pivot);
        b.swap(c, pivot);
        for r in c + 1..N {
            let f = a[r][c] / a[c][c];
            for k in c..N {
                a[r][k] -= f * a[c][k];
            }
            b[r] -= f * b[c];
        }
    }
    for c in (0..N).rev() {
        b[c] = (b[c] - (c + 1..N).map(|k| a[c][k] * b[k]).sum::<f64>()) / a[c][c];
    }
    b
}
