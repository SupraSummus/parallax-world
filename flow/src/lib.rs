//! Flow, an experiment (docs/todo.md, "Matter that flows through the
//! sites"): matter that moves, with no cell that has a place of its own.
//!
//! The world at rest (`Rest`) says which voxels hold matter, which of it
//! never moves, and across which faces it holds on. A site that holds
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
//! A step is implicit, as mechanics' is: the speeds at its end are those
//! the beams and contacts, as they would be then, leave balanced, found
//! in rounds over the octree's groups, each moved as one rigid body
//! (`balance`), never past where it balances: so rounds that end early
//! leave matter as if heavier, not faster.
//! Then matter moves, what is joined turned as one, and each site reads
//! what is now at its middle from the sites it came from, each as rigid
//! about itself (`flow`): so what has turned as a whole is carried with
//! no error, and its shape is read anew from the world at rest.
//!
//! The world at rest is the world as it was last drawn, HORIZON steps
//! ago at most. Then it is drawn anew, as it is (`anew`): each voxel
//! that moves a site of its own, along the lattice, unstrained, and
//! nothing reaches farther back. What lies along the lattice is drawn
//! where it was. Two voxels that held on, drawn with only an edge or a
//! corner between them, hold on across it: what is one voxel thick,
//! drawn askew, has no faces to hold on across.
//!
//! A level up, sites are twice as far across (`over`): a voxel there is
//! the eight in its cube, as much of it matter as of them, where what
//! moves in the cube is one thing, whole (`coarser`). Where it is not,
//! the eight stay voxels to step; the levels are stepped side by side,
//! as one, at the pace of the finest that has sites, and all else is the
//! same at each. Where voxels stepped at different levels hold on to
//! each other, the faces of the finest level they do so across bear it
//! (`ties`).
//!
//! The finest level is what is so. The world is drawn anew there, and
//! each level above read from the one below (`redraw`); what matter
//! meets is found there, whichever level's sites have it (`met`); what
//! stands still is a voxel there alone; and matter breaks there alone.
//! A level up is for what is whole and alone: a voxel one of whose beams
//! is past its strength, or which is matter only in part and has another
//! of its level come near, is stepped as its eight from there on
//! (`split`), till the world is drawn anew.
//!
//! A host tells it of the world's matter that stands still, as what
//! moves comes near it (`tell`), and wakes what a cut sets moving
//! (`wake`); it shows each site the voxel at its middle (`shown`), and
//! follows each voxel through the drawings of the world (`drew`).
//!
//! So a horizon that begins as the last one began would end as it
//! ended, and need not be stepped: what holds together, none of it
//! having left its site in a horizon, is asleep, and to what touches it
//! it is the world, standing still. It wakes, all of it, when cut
//! (`cut`), or when what it may have rested on leaves its site (`step`).
//! What never moves is the worlds' to say.

// Small matrices and vectors by index read as the algebra does.
#![allow(clippy::needless_range_loop)]

use lattice::{FastMap, FastSet, HOLDS_ALL, Holds, MOST_SPEED, VOXEL_FACES, opposite};
pub use mechanics::{Material, WOOD};

#[cfg(test)]
mod tests;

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
/** Of what bends, how long its motion takes to die away, s, as mechanics has it. */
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
/** Steps after which the world is drawn anew (`Field::anew`): as far back as anything in it reaches. */
const HORIZON: usize = 256;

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
 * still, no site stepped for it, and whether it does so for ever, as
 * what never moves; across which faces (of VOXEL_FACES) it holds on;
 * and across which of its edges and corners (of `askew`), as what has
 * been drawn askew may.
 */
#[derive(Clone, Copy, Debug)]
pub struct Voxel {
    pub still: bool,
    pub fixed: bool,
    pub holds: Holds,
    pub joins: u32,
    /** How much of it is matter: all, at the finest level. */
    pub matter: f64,
    /** Whether it is one of the eight of a voxel a level up, which is stepped in its place. */
    pub within: bool,
}

/** The ways from a voxel to those it meets at an edge or a corner: each the opposite of the one as far from the other end. */
fn askew() -> impl Iterator<Item = [i64; 3]> {
    around([0; 3], 1).filter(|d| d.iter().filter(|v| **v != 0).count() > 1)
}
const ASKEW: usize = 20;

/** The ways from a voxel to those it holds on to: across the faces of `holds`, the edges and corners of `joins`. */
fn ways(holds: Holds, joins: u32) -> impl Iterator<Item = [i64; 3]> {
    let faces = (0..VOXEL_FACES.len()).filter(move |&f| holds >> f & 1 == 1).map(|f| VOXEL_FACES[f].map(i64::from));
    faces.chain(askew().enumerate().filter(move |(k, _)| joins >> k & 1 == 1).map(|(_, g)| g))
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
    still
        .iter()
        .map(|(&s, &is)| {
            (
                s,
                Voxel {
                    still: is,
                    fixed: is,
                    holds: (0..6).filter(|&f| holds(s, f)).map(|f| 1 << f).sum(),
                    joins: 0,
                    matter: 1.0,
                    within: false,
                },
            )
        })
        .collect()
}

/**
 * What moves of `rest`, a level up: a cube is a voxel where what moves
 * in its eight is one thing, as whole as a solid: all of it holding
 * together within the cube, each of the eight holding on to each it
 * lies against. It is as much matter as they are of it, and holds on
 * wherever one of them holds on to one of another's; the eight are
 * marked as within it. Where a cube holds things that do not hold on,
 * or one cut most of the way through, its eight stay voxels to step,
 * and it is none: such cubes are told of too, as those a level down
 * were in `loose`, for no cube over one is a voxel. What stands still is
 * no voxel there: it is not stepped, and is met at the finest level.
 */
fn coarser(rest: &mut Rest, loose: &FastSet<[i64; 3]>) -> (Rest, FastSet<[i64; 3]>) {
    let up = |u: [i64; 3]| u.map(|x| x.div_euclid(2));
    let mut cubes: FastMap<[i64; 3], Vec<[i64; 3]>> = loose.iter().map(|&u| (up(u), Vec::new())).collect();
    for (&u, _) in rest.iter().filter(|(_, v)| !v.still) {
        cubes.entry(up(u)).or_default().push(u);
    }
    let one = |c: &[i64; 3], eight: &[[i64; 3]]| {
        let Some(&first) = eight.first() else { return false };
        let (mut seen, mut todo) = (vec![first], vec![first]);
        while let Some(u) = todo.pop() {
            for to in ways(rest[&u].holds, rest[&u].joins).map(|way| plus(u, way)) {
                if eight.contains(&to) && !seen.contains(&to) {
                    seen.push(to);
                    todo.push(to);
                }
            }
        }
        let against = |u: &[i64; 3], f: usize| eight.contains(&plus(*u, VOXEL_FACES[f].map(i64::from)));
        let whole = eight.iter().all(|u| (0..VOXEL_FACES.len()).all(|f| rest[u].holds >> f & 1 == 1 || !against(u, f)));
        whole && seen.len() == eight.len() && !(0..8).any(|i| loose.contains(&plus(c.map(|x| 2 * x), [i & 1, i >> 1 & 1, i >> 2 & 1])))
    };
    let whole = |eight: &[[i64; 3]]| Voxel {
        still: false,
        fixed: false,
        holds: 0,
        joins: 0,
        matter: eight.iter().map(|u| rest[u].matter).sum::<f64>() / 8.0,
        within: false,
    };
    let mut coarse: Rest = cubes.iter().filter(|(c, eight)| one(c, eight)).map(|(&c, eight)| (c, whole(eight))).collect();
    for (c, eight) in &cubes {
        for u in eight {
            let (holds, joins) = (rest[u].holds, rest[u].joins);
            rest.get_mut(u).expect("a voxel").within = coarse.contains_key(c);
            let moves = |to: &[i64; 3]| rest.get(to).is_some_and(|v| !v.still) && up(*to) != *c && coarse.contains_key(&up(*to));
            let out: Vec<[i64; 3]> = ways(holds, joins).map(|way| plus(*u, way)).filter(moves).map(up).collect();
            for to in out {
                let Some(voxel) = coarse.get_mut(c) else { continue };
                match (VOXEL_FACES.iter().position(|f| plus(*c, f.map(i64::from)) == to), askew().position(|g| plus(*c, g) == to)) {
                    (Some(f), _) => voxel.holds |= 1 << f,
                    (_, Some(k)) => voxel.joins |= 1 << k,
                    _ => unreachable!("a neighbour"),
                }
            }
        }
    }
    let loose = cubes.keys().filter(|c| !coarse.contains_key(*c)).copied().collect();
    (coarse, loose)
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

/** A site as a step reads it: its turn as a matrix, and whether it is matter that never moves, at rest where it is. */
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
 * matter never moves; where it holds each, from the site's middle, m;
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
 * by index, NONE if it never moves, and its middle; the voxel's middle
 * and how it is turned; all in the lattice's units; the faces it
 * holds on across; how fast its middle moves, m/s, and it turns; and
 * how near it meets what does not move, stepped at its level: `reach`.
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
    spin: V3,
    reach: f64,
}

/**
 * A voxel at rest as the world is drawn anew from it: where its middle
 * is now, in the lattice's units, how it is turned, and how fast its
 * matter moves there, m/s, and turns.
 */
#[derive(Clone, Copy)]
struct Moved {
    voxel: [i64; 3],
    middle: V3,
    turn: M3,
    v: V3,
    w: V3,
}

/**
 * A voxel of the finest level as a drawing of the world moved it: where
 * it was at rest, where it is drawn, and how it had turned: a way from
 * it at rest, times `turn`, row by row, is that way as it was drawn.
 */
#[derive(Clone, Copy, Debug)]
pub struct Drawn {
    pub from: [i64; 3],
    pub to: [i64; 3],
    pub turn: M3,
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

/**
 * The beam between two voxels that hold on to each other, as they are
 * placed, in sites `h` m across, each turned as `q` has it: at the
 * middle of what lies between them, as stiff as one of `e` across a
 * face, `long` m from end to end.
 */
fn link(e: f64, h: f64, long: f64, a: &Placed, b: &Placed, q: [Q; 2]) -> Spring {
    let half = scale(real([b.voxel[0] - a.voxel[0], b.voxel[1] - a.voxel[1], b.voxel[2] - a.voxel[2]]), 0.5);
    let (from, to) = (add(a.middle, times(&a.turn, half)), sub(b.middle, times(&b.turn, half)));
    let (at, stiff) = (scale(add(from, to), 0.5), e * h * h / long);
    Spring {
        at: [a.site, b.site],
        arm: [scale(sub(at, a.from), h), scale(sub(at, b.from), h)],
        k: stiff,
        turn: std::array::from_fn(|r| std::array::from_fn(|c| f64::from(u8::from(r == c)) * stiff * h * h / 12.0)),
        gap: scale(sub(to, from), h),
        bend: between(q[0], q[1]),
    }
}

/**
 * What a level brings to a step: its sites, in order, counted among all
 * the step's from `base`; how much matter each has; its beams, those
 * across the lattice's faces, then those across edges and corners, each
 * between two of the voxels it steps; and those voxels, where they are.
 */
struct Part {
    base: usize,
    keys: Vec<[i64; 3]>,
    shares: FastMap<[i64; 3], f64>,
    faces: Vec<Face>,
    joints: Vec<(usize, usize)>,
    springs: Vec<Spring>,
    moving: Vec<Placed>,
}

pub struct Field {
    unit: f64,
    pub material: Material,
    pub gravity: V3,
    pub rest: Rest,
    pub sites: FastMap<[i64; 3], Site>,
    /** Of each voxel at rest, which of those within NEAR of it it holds on to directly (`bit`). */
    reach: FastMap<[i64; 3], u128>,
    /** Steps since the world was drawn, and the voxels that have woken since. */
    drawn: usize,
    woken: FastSet<[i64; 3]>,
    /** Rounds worked in the last step; faces at rest that have broken; seconds stepped. */
    pub rounds: usize,
    pub broke: usize,
    pub time: f64,
    /** Of the finest level: the drawings of the world since a host last took them (`drew`). */
    drew: Vec<Vec<Drawn>>,
    /** The level below, its sites half as far across, if this is not the finest: what this one's world at rest is read from. */
    pub finer: Option<Box<Field>>,
    /** Above the finest level: the cubes that hold something standing still that may be met; and those that hold what moves, and are no voxel. */
    stills: FastSet<[i64; 3]>,
    loose: FastSet<[i64; 3]>,
    /**
     * Of the level a step is asked of: the voxels of the finest level
     * that hold on to each other and are stepped at different levels, or
     * one within a coarser voxel and one standing still: what no level's
     * own beams bear.
     */
    ties: Vec<([i64; 3], [i64; 3])>,
}

impl Field {
    /** The world `rest`, its sites `unit` m across, all its matter where it is at rest. */
    pub fn new(unit: f64, material: Material, rest: Rest) -> Field {
        let sites = rest
            .iter()
            .filter(|(_, v)| !v.still)
            .map(|(&s, _)| (s, Site { own: s, xi: mid(s), q: ID, v: [0.0; 3], w: [0.0; 3] }))
            .collect();
        let mut field = Field {
            unit,
            material,
            gravity: [0.0, -9.81, 0.0],
            rest,
            sites,
            reach: FastMap::default(),
            drawn: 0,
            woken: FastSet::default(),
            rounds: 0,
            broke: 0,
            time: 0.0,
            drew: Vec::new(),
            finer: None,
            stills: FastSet::default(),
            loose: FastSet::default(),
            ties: Vec::new(),
        };
        let all: Vec<[i64; 3]> = field.rest.keys().copied().collect();
        field.reached(all.into_iter());
        field
    }

    /** The level above `finer`, all of which is at rest where it is: sites twice as far across, the world at rest read from that one. */
    pub fn over(mut finer: Field) -> Field {
        let mut field =
            Field { unit: 2.0 * finer.unit, sites: FastMap::default(), ..Field::new(finer.unit, finer.material, Rest::default()) };
        field.gravity = finer.gravity;
        field.read(&mut finer);
        field.finer = Some(Box::new(finer));
        field.tie();
        field
    }

    /** This level and those below it, coarse to fine. */
    pub fn levels(&self) -> Vec<&Field> {
        std::iter::successors(Some(self), |field| field.finer.as_deref()).collect()
    }

    /** The levels below this one, coarse to fine, taken apart from it; and put together again. */
    fn apart(&mut self) -> Vec<Field> {
        let mut below = Vec::new();
        let mut next = self.finer.take();
        while let Some(mut field) = next {
            next = field.finer.take();
            below.push(*field);
        }
        below
    }
    fn together(&mut self, mut below: Vec<Field>) {
        let mut finer = None;
        while let Some(mut field) = below.pop() {
            field.finer = finer;
            finer = Some(Box::new(field));
        }
        self.finer = finer;
    }

    /** The ties, found anew: see `ties`. */
    fn tie(&mut self) {
        let levels = self.levels();
        let last = levels.len() - 1;
        // The level a voxel of the finest is stepped at.
        let stepped = |u: [i64; 3]| {
            let (mut k, mut c) = (last, u);
            while levels[k].rest.get(&c).is_some_and(|v| v.within) {
                (k, c) = (k - 1, c.map(|x| x.div_euclid(2)));
            }
            k
        };
        let mut ties = Vec::new();
        for (&u, voxel) in levels[last].rest.iter().filter(|(_, v)| !v.still) {
            let own = stepped(u);
            for t in ways(voxel.holds, voxel.joins).map(|way| plus(u, way)) {
                let tied = match levels[last].rest.get(&t) {
                    Some(other) if other.still => own != last,
                    Some(_) => u < t && stepped(t) != own,
                    None => false,
                };
                if tied {
                    ties.push((u, t));
                }
            }
        }
        ties.sort_unstable();
        self.ties = ties;
    }

    /**
     * This level read from the one below, drawn anew: its world at
     * rest; and of each voxel a site, at rest there, moving as its eight
     * do, which then have none.
     */
    fn read(&mut self, finer: &mut Field) {
        (self.rest, self.loose) = coarser(&mut finer.rest, &finer.loose);
        let met = finer.rest.iter().filter(|(_, v)| v.still && v.holds != HOLDS_ALL).map(|(u, _)| u);
        let met: Vec<&[i64; 3]> = if finer.finer.is_some() { finer.stills.iter().collect() } else { met.collect() };
        self.stills = met.into_iter().map(|u| u.map(|x| x.div_euclid(2))).collect();
        let mut eight: Vec<[i64; 3]> = finer.sites.keys().filter(|s| finer.rest[*s].within).copied().collect();
        eight.sort_unstable();
        let mut sums: FastMap<[i64; 3], (V3, V3, f64)> = FastMap::default();
        for s in eight {
            let (site, matter) = (finer.sites.remove(&s).expect("a site"), finer.rest[&s].matter);
            let sum = sums.entry(s.map(|x| x.div_euclid(2))).or_insert(([0.0; 3], [0.0; 3], 0.0));
            *sum = (add(sum.0, scale(site.v, matter)), add(sum.1, scale(site.w, matter)), sum.2 + matter);
        }
        let site = |(c, (v, w, matter)): ([i64; 3], (V3, V3, f64))| {
            (c, Site { own: c, xi: mid(c), q: ID, v: scale(v, 1.0 / matter), w: scale(w, 1.0 / matter) })
        };
        self.sites = sums.into_iter().map(site).collect();
        self.reach.clear();
        let all: Vec<[i64; 3]> = self.rest.keys().copied().collect();
        self.reached(all.into_iter());
        self.woken.clear();
    }

    /** Seconds a step is: as long as the most speed takes across a site, of the finest level that steps any. */
    pub fn dt(&self) -> f64 {
        self.levels().iter().filter(|field| !field.sites.is_empty()).map(|field| field.unit).fold(self.unit, f64::min) / MOST_SPEED
    }

    /**
     * What each of `voxels` holds on to directly: by faces, edges and
     * corners held, each a step farther from it, within NEAR. Not round
     * the end of a crack: what lies across one is other matter, though it
     * be one piece.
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
                let by = |(k, g): (usize, [i64; 3])| {
                    let before = [d[0] - g[0], d[1] - g[1], d[2] - g[2]];
                    (0..3).all(|a| g[a] == 0 || g[a] == d[a].signum())
                        && reach >> bit(before) & 1 == 1
                        && self.rest[&plus(own, before)].joins >> k & 1 == 1
                };
                if (0..3).any(from) || askew().enumerate().any(by) {
                    reach |= 1 << bit(d);
                }
            }
            self.reach.insert(own, reach);
        }
    }

    /** Whether what is at rest at `p` holds on to `own` directly, near it. */
    fn bound(&self, own: [i64; 3], p: V3) -> bool {
        let v = floor(p);
        let d = [v[0] - own[0], v[1] - own[1], v[2] - own[2]];
        d.iter().all(|x| x.abs() <= NEAR) && self.reach.get(&own).is_some_and(|r| r >> bit(d) & 1 == 1)
    }

    /** Whether the matter at rest at `p` is `own`'s: holding on to it, near it, and a voxel to step at this level, as `own` is. */
    fn mine(&self, own: [i64; 3], p: V3) -> bool {
        self.bound(own, p) && self.rest.get(&floor(p)).is_some_and(|v| !v.within)
    }

    /** Whether what is at rest at `p` may move. */
    fn moves(&self, p: V3) -> bool {
        self.rest.get(&floor(p)).is_some_and(|v| !v.still)
    }

    /** The site at `s`, if it holds matter: what moves, or what never does, at rest there. */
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
                let matter = |v: [i64; 3]| if self.mine(seen.site.own, mid(v)) { self.rest[&v].matter } else { 0.0 };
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
     * The voxels that move, of those `which` has, where their matter is
     * now: each as the site has it whose middle came from nearest its
     * own. `index`: the sites that move.
     */
    fn placed(&self, index: &FastMap<[i64; 3], u32>, which: impl Fn(&Voxel) -> bool) -> Vec<Placed> {
        let mut has: FastMap<[i64; 3], (f64, [i64; 3])> = FastMap::default();
        for (&s, site) in &self.sites {
            let its = |u: &[i64; 3]| self.mine(site.own, mid(*u)) && self.moves(mid(*u)) && which(&self.rest[u]);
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
            Placed {
                voxel: u,
                site: index[&s],
                from: mid(s),
                middle,
                turn: a.turn,
                holds: self.rest[&u].holds,
                speed,
                spin: a.site.w,
                reach: len(speed) / MOST_SPEED + SLACK,
            }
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
                self.rest.get(&cell).filter(|v| v.still && v.holds != HOLDS_ALL).map(|v| Placed {
                    voxel: cell,
                    site: NONE,
                    from: mid(cell),
                    middle: mid(cell),
                    turn: matrix(ID),
                    holds: v.holds,
                    speed: [0.0; 3],
                    spin: [0.0; 3],
                    reach: 0.0,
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
                if far || u.site == v.site || self.bound(u.voxel, mid(v.voxel)) {
                    continue;
                }
                self.corners(u, v, reach, &mut meets);
                self.corners(v, u, reach, &mut meets);
                self.edges(u, v, reach, &mut meets);
            }
        }
        meets
    }

    /**
     * Where the voxels the levels step meet other matter: found at the
     * finest level, as `meets` finds it, each voxel's eight where it has
     * them, down from those other matter is near; the sites are those
     * that have the voxels. `dt`: the step, s.
     */
    fn met(levels: &[&Field], parts: &[Part], dt: f64) -> Vec<Meet> {
        let mut here: Vec<Placed> = Vec::new();
        for (k, field) in levels.iter().enumerate() {
            here.extend(parts[k].moving.iter().copied());
            let Some(finer) = levels.get(k + 1) else { break };
            // The cubes that hold what a finer level steps; and how far anything here may look.
            let mut busy: FastSet<[i64; 3]> = FastSet::default();
            let mut most = here.iter().map(|u| u.reach).fold(0.0, f64::max);
            for (j, part) in parts.iter().enumerate().skip(k + 1) {
                let wide = f64::from(1u32 << (j - k));
                busy.extend(part.moving.iter().map(|u| floor(scale(u.middle, 1.0 / wide))));
                most = part.moving.iter().map(|u| u.reach / wide).fold(most, f64::max);
            }
            let mut by: FastMap<[i64; 3], Vec<usize>> = FastMap::default();
            for (i, u) in here.iter().enumerate() {
                by.entry(floor(u.middle)).or_default().push(i);
            }
            let other = |u: &Placed, j: &usize| here[*j].site != u.site && !field.bound(u.voxel, mid(here[*j].voxel));
            let near = |u: &&Placed| {
                around(floor(u.middle), (3f64.sqrt() + u.reach + most).ceil() as i64).any(|cell| {
                    field.stills.contains(&cell)
                        || busy.contains(&cell)
                        || by.get(&cell).is_some_and(|there| there.iter().any(|j| other(u, j)))
                })
            };
            let mut eight = Vec::new();
            for u in here.iter().filter(near) {
                for t in (0..8).map(|i| plus(u.voxel.map(|x| 2 * x), [i & 1, i >> 1 & 1, i >> 2 & 1])) {
                    if let Some(voxel) = finer.rest.get(&t).filter(|v| !v.still) {
                        let middle = add(scale(u.middle, 2.0), times(&u.turn, sub(mid(t), scale(mid(u.voxel), 2.0))));
                        let speed = add(u.speed, scale(cross(u.spin, sub(middle, scale(u.middle, 2.0))), finer.unit));
                        let (from, reach) = (scale(u.from, 2.0), 2.0 * u.reach);
                        eight.push(Placed { voxel: t, site: u.site, from, middle, holds: voxel.holds, speed, reach, ..*u });
                    }
                }
            }
            here = eight;
        }
        here.retain(|u| u.holds != HOLDS_ALL);
        levels.last().expect("a level").meets(&here, dt)
    }

    /**
     * The beams of the ties: of each whose two voxels different sites
     * have, which tie it is, its beam, the way from one voxel to the
     * other, as they are, and how long the beam is: from the middle of
     * one's site to the other's, each as far across as its level has it.
     * `site`: the step's sites.
     */
    fn tied(&self, levels: &[&Field], parts: &[Part], site: &[Site]) -> Vec<(usize, Spring, V3, f64)> {
        let last = levels.len() - 1;
        let index = |part: &Part| part.moving.iter().enumerate().map(|(i, u)| (u.voxel, i)).collect();
        let which: Vec<FastMap<[i64; 3], usize>> = parts.iter().map(index).collect();
        // A voxel of the finest level where the voxel that is stepped for it has it; what stands still, where it stands.
        let placed = |u: [i64; 3]| -> Option<(Placed, f64)> {
            let voxel = levels[last].rest.get(&u)?;
            if voxel.still {
                let (turn, none) = (matrix(ID), [0.0; 3]);
                let still = Placed {
                    voxel: u,
                    site: NONE,
                    from: mid(u),
                    middle: mid(u),
                    turn,
                    holds: voxel.holds,
                    speed: none,
                    spin: none,
                    reach: 0.0,
                };
                return Some((still, levels[last].unit));
            }
            let (mut k, mut c, mut wide) = (last, u, 1.0);
            while levels[k].rest.get(&c).is_some_and(|v| v.within) {
                (k, c, wide) = (k - 1, c.map(|x| x.div_euclid(2)), 2.0 * wide);
            }
            let over = parts[k].moving[*which[k].get(&c)?];
            let middle = add(scale(over.middle, wide), times(&over.turn, sub(mid(u), scale(mid(c), wide))));
            Some((Placed { voxel: u, from: scale(over.from, wide), middle, ..over }, levels[k].unit))
        };
        let turned = |u: &Placed| if u.site == NONE { ID } else { site[u.site as usize].q };
        let beam = |(i, &(a, b)): (usize, &([i64; 3], [i64; 3]))| {
            let ((a, wide), (b, wide2)) = (placed(a)?, placed(b)?);
            let (way, long) = (sub(b.middle, a.middle), (wide + wide2) / 2.0);
            let beam = link(self.material.e, levels[last].unit, long, &a, &b, [turned(&a), turned(&b)]);
            (a.site != b.site).then(|| (i, beam, scale(way, 1.0 / len(way)), long))
        };
        self.ties.iter().enumerate().filter_map(beam).collect()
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
            let its: Vec<[i64; 3]> = (0..8).map(|i| plus(c, bits(i).map(|b| -b))).filter(|w| self.bound(u.voxel, mid(*w))).collect();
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

    /** Two voxels next to each other hold on to each other no more. */
    fn part(&mut self, a: [i64; 3], b: [i64; 3]) {
        let to = |from: [i64; 3], to: [i64; 3]| [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
        for (u, way) in [(a, to(a, b)), (b, to(b, a))] {
            let voxel = self.rest.get_mut(&u).expect("a voxel");
            match (VOXEL_FACES.iter().position(|f| f.map(i64::from) == way), askew().position(|g| g == way)) {
                (Some(f), _) => voxel.holds &= !(1 << f),
                (_, Some(k)) => voxel.joins &= !(1 << k),
                _ => unreachable!("a neighbour"),
            }
        }
        let about: FastSet<[i64; 3]> = [a, b].iter().flat_map(|&v| around(v, NEAR + 1)).filter(|v| self.rest.contains_key(v)).collect();
        self.reached(about.into_iter());
    }

    /** Whether any of it is stepped: not all asleep. */
    pub fn awake(&self) -> bool {
        self.levels().iter().any(|field| !field.sites.is_empty())
    }

    /**
     * Matter of the world a host tells of, of the finest level, standing
     * still: each voxel, the faces it would hold on across, and whether
     * it never moves, or is asleep and may be woken. It holds on across
     * those faces to what stands still there, which holds on back: a
     * host tells both alike. Told of again, a voxel that stands still is
     * as it is told then.
     */
    pub fn tell(&mut self, voxels: &[([i64; 3], Holds, bool)]) {
        let mut below = self.apart();
        let levels = below.len();
        below.last_mut().map_or(&mut *self, |finest| finest).stand(voxels);
        // What moves a level up may meet it: see `stills`.
        for (k, field) in std::iter::once(&mut *self).chain(below.iter_mut()).enumerate().take(levels) {
            field.stills.extend(voxels.iter().map(|(u, ..)| u.map(|x| x >> (levels - k))));
        }
        self.together(below);
    }

    /** `voxels` stand still in this level's world at rest: see `tell`. */
    fn stand(&mut self, voxels: &[([i64; 3], Holds, bool)]) {
        for &(u, _, fixed) in voxels {
            let voxel = self.rest.entry(u).or_insert(Voxel { still: true, fixed, holds: 0, joins: 0, matter: 1.0, within: false });
            if voxel.still {
                voxel.fixed = fixed;
            }
        }
        for &(u, wants, _) in voxels {
            let stands = |rest: &Rest, u: [i64; 3]| rest.get(&u).is_some_and(|voxel| voxel.still);
            for f in (0..VOXEL_FACES.len()).filter(|&f| wants >> f & 1 == 1) {
                let other = plus(u, VOXEL_FACES[f].map(i64::from));
                if stands(&self.rest, u) && stands(&self.rest, other) {
                    self.rest.get_mut(&other).expect("a voxel").holds |= 1 << opposite(f);
                    self.rest.get_mut(&u).expect("a voxel").holds |= 1 << f;
                }
            }
        }
        let near: FastSet<[i64; 3]> =
            voxels.iter().flat_map(|&(u, ..)| around(u, NEAR + 1)).filter(|v| self.rest.contains_key(v)).collect();
        self.reached(near.into_iter());
    }

    /** The drawings of the world since this was last asked, in order: of each, the voxels it moved. */
    pub fn drew(&mut self) -> Vec<Vec<Drawn>> {
        let mut finest = self;
        while finest.finer.is_some() {
            finest = finest.finer.as_deref_mut().expect("a level");
        }
        std::mem::take(&mut finest.drew)
    }

    /**
     * What is where, for a host to show: of each site of the finest
     * level whose middle is in matter that moves, the voxel of that
     * level at rest it is matter of, and how that is turned. As the
     * nearest site that has such matter there says, of whichever level.
     */
    pub fn shown(&self) -> Vec<([i64; 3], [i64; 3], M3)> {
        let levels = self.levels();
        let finest = levels.last().expect("a level");
        let mut shown = Vec::new();
        for (k, field) in levels.iter().enumerate() {
            let wide = 1i64 << (levels.len() - 1 - k);
            let mut cells: Vec<[i64; 3]> = field.sites.keys().flat_map(|&s| around(s, 1)).collect();
            cells.sort_unstable();
            cells.dedup();
            for c in cells {
                let about: Vec<([i64; 3], Seen)> =
                    around(c, 1).filter(|t| field.sites.contains_key(t)).map(|t| (t, field.seen(t).expect("a site"))).collect();
                for f in (0..wide.pow(3)).map(|i| plus(c.map(|x| x * wide), [i % wide, i / wide % wide, i / (wide * wide)])) {
                    let p = scale(mid(f), 1.0 / wide as f64);
                    let says = about.iter().filter_map(|(t, seen)| {
                        let rel = sub(p, mid(*t));
                        let xi = seen.came(rel);
                        (field.mine(seen.site.own, xi) && field.moves(xi)).then_some((dot(rel, rel), xi, seen.turn))
                    });
                    let Some((_, xi, turn)) = says.min_by(|a, b| a.0.total_cmp(&b.0)) else { continue };
                    let voxel = floor(scale(xi, wide as f64));
                    if finest.rest.get(&voxel).is_some_and(|v| !v.still) {
                        shown.push((f, voxel, turn));
                    }
                }
            }
        }
        shown
    }

    /** The matter asleep at `at`, a voxel of the finest level, wakes, and all that holds on to it. */
    pub fn wake(&mut self, at: [i64; 3]) {
        let mut below = self.apart();
        below.last_mut().map_or(&mut *self, |finest| finest).rouse(at);
        self.together(below);
        self.tie();
    }

    /** The matter asleep at `at` wakes, and all that holds on to it: each voxel a site again, at rest where it is. */
    fn rouse(&mut self, at: [i64; 3]) {
        let mut todo = vec![at];
        while let Some(u) = todo.pop() {
            let Some(voxel) = self.rest.get_mut(&u).filter(|v| v.still && !v.fixed) else { continue };
            voxel.still = false;
            let (holds, joins) = (voxel.holds, voxel.joins);
            self.sites.insert(u, Site { own: u, xi: mid(u), q: ID, v: [0.0; 3], w: [0.0; 3] });
            self.woken.insert(u);
            todo.extend(ways(holds, joins).map(|way| plus(u, way)));
        }
    }

    /**
     * `voxels`, of the finest level, taken out of the world at rest,
     * their matter with them: what held on to them holds on to nothing
     * there, and what was asleep about them wakes. Where coarser levels
     * step, the world is then drawn anew, for them to be read from it.
     */
    pub fn cut(&mut self, voxels: &[[i64; 3]]) {
        let mut below = self.apart();
        below.last_mut().map_or(&mut *self, |finest| finest).excise(voxels);
        let levels = !below.is_empty();
        self.together(below);
        if levels {
            self.anew();
        }
    }

    /** `voxels` taken out of this level's world at rest: see `cut`. */
    fn excise(&mut self, voxels: &[[i64; 3]]) {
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
            for (k, g) in askew().enumerate() {
                if let Some(other) = self.rest.get_mut(&plus(u, g)) {
                    other.joins &= !(1 << (ASKEW - 1 - k));
                }
            }
        }
        let near: FastSet<[i64; 3]> = about.iter().flat_map(|&t| around(t, NEAR + 1)).filter(|v| self.rest.contains_key(v)).collect();
        self.reached(near.into_iter());
        // What was by them is as if woken: it is not to sleep for having stood till now.
        for t in about {
            self.rouse(t);
            self.woken.insert(t);
        }
    }

    /**
     * The world drawn anew, as it is now: each voxel that moves a site of
     * its own, at rest there, its matter as fast as it was. From here
     * the world at rest is this one, and what was strained is not.
     */
    pub fn anew(&mut self) {
        self.drawn = 0;
        self.redraw(Vec::new());
        self.tie();
    }

    /** The voxels this level steps, as the world is drawn anew from them. */
    fn moved(&self) -> Vec<Moved> {
        let mut keys: Vec<[i64; 3]> = self.sites.keys().copied().collect();
        keys.sort_unstable();
        let index: FastMap<[i64; 3], u32> = keys.iter().enumerate().map(|(i, &s)| (s, i as u32)).collect();
        let moved = |u: &Placed| {
            let was = self.sites[&keys[u.site as usize]];
            let v = add(was.v, scale(cross(was.w, sub(u.middle, u.from)), self.unit));
            Moved { voxel: u.voxel, middle: u.middle, turn: u.turn, v, w: was.w }
        };
        self.placed(&index, |_| true).iter().map(moved).collect()
    }

    /**
     * The world drawn anew, at the finest level, which is what is so,
     * from the voxels this level steps and `moving`, those a level up
     * had within them: there each of a voxel's eight is as the voxel has
     * it, rigid, the voxel's momentum theirs; and each level above is
     * read from the one below.
     */
    fn redraw(&mut self, mut moving: Vec<Moved>) {
        moving.extend(self.moved());
        let Some(mut finer) = self.finer.take() else { return self.draw(&moving) };
        let mut within = Vec::new();
        for u in &moving {
            let eight = (0..8).map(|i| plus(u.voxel.map(|x| 2 * x), [i & 1, i >> 1 & 1, i >> 2 & 1]));
            let eight: Vec<(V3, V3, f64)> = eight
                .filter(|t| finer.rest.get(t).is_some_and(|v| !v.still))
                .map(|t| (t, add(scale(u.middle, 2.0), times(&u.turn, sub(mid(t), scale(mid(u.voxel), 2.0)))), finer.rest[&t].matter))
                .map(|(t, middle, matter)| (real(t), middle, matter))
                .collect();
            let matter: f64 = eight.iter().map(|each| each.2).sum();
            let centre = scale(eight.iter().fold([0.0; 3], |m, each| add(m, scale(each.1, each.2))), 1.0 / matter);
            for &(t, middle, _) in &eight {
                let v = add(u.v, scale(cross(u.w, sub(middle, centre)), finer.unit));
                within.push(Moved { voxel: floor(t), middle, turn: u.turn, v, w: u.w });
            }
        }
        finer.redraw(within);
        self.read(&mut finer);
        self.finer = Some(finer);
    }

    /**
     * The world, at the finest level, drawn anew from `moving`. The
     * fullest site first takes the voxel nearest it, of those left that
     * lie in it in part: so matter gathers in whole sites, where most of
     * it is, and none is lost. Two voxels hold on where they are
     * neighbours now and held on to each other directly before: across a
     * face, or an edge or a corner that no faces held lead round.
     */
    fn draw(&mut self, moving: &[Moved]) {
        let free = |c: &[i64; 3]| !self.rest.get(c).is_some_and(|v| v.still);
        // How much of what moves each site has, in samples; and the voxels left, by the site each one's middle is in.
        let mut share: FastMap<[i64; 3], u32> = FastMap::default();
        let mut left: FastMap<[i64; 3], Vec<usize>> = FastMap::default();
        for (i, u) in moving.iter().enumerate() {
            for x in cube() {
                *share.entry(floor(add(u.middle, times(&u.turn, x)))).or_default() += 1;
            }
            left.entry(floor(u.middle)).or_default().push(i);
        }
        let mut drawn: FastMap<[i64; 3], usize> = FastMap::default();
        let mut far = 1;
        while !left.is_empty() {
            let mut order: Vec<(std::cmp::Reverse<u32>, [i64; 3])> = left
                .keys()
                .flat_map(|&b| around(b, far))
                .filter(|c| free(c) && !drawn.contains_key(c))
                .map(|c| (std::cmp::Reverse(share.get(&c).copied().unwrap_or(0)), c))
                .collect();
            order.sort_unstable();
            order.dedup();
            for (_, c) in order {
                // A site may have been given a voxel since, by one before it.
                if drawn.contains_key(&c) {
                    continue;
                }
                let off = |&(_, i): &([i64; 3], usize)| len(sub(moving[i].middle, mid(c)));
                let near = around(c, far).flat_map(|b| left.get(&b).into_iter().flatten().map(move |&i| (b, i)));
                let near = near.filter(|&(_, i)| sub(moving[i].middle, mid(c)).iter().all(|d| d.abs() < far as f64));
                let Some((b, i)) = near.min_by(|x, y| off(x).total_cmp(&off(y)).then(x.1.cmp(&y.1))) else { continue };
                // A site the voxel does not lie in takes its neighbour's, towards it, and that one's site the next one's:
                // so none is drawn far from where it lay, nor from those it held on to.
                let mut site = c;
                loop {
                    let to = sub(moving[i].middle, mid(site));
                    let a = (0..3).max_by(|&x, &y| to[x].abs().total_cmp(&to[y].abs())).expect("an axis");
                    let mut next = site;
                    next[a] += to[a].signum() as i64;
                    if to[a].abs() < 1.0 || !free(&next) {
                        break;
                    }
                    if let Some(j) = drawn.remove(&next) {
                        drawn.insert(site, j);
                    }
                    site = next;
                }
                drawn.insert(site, i);
                let of = left.get_mut(&b).expect("voxels");
                of.retain(|&o| o != i);
                if of.is_empty() {
                    left.remove(&b);
                }
            }
            far += 1;
        }
        let held = |c: [i64; 3], i: usize, f: usize| {
            let t = plus(c, VOXEL_FACES[f].map(i64::from));
            match drawn.get(&t) {
                Some(&j) => self.bound(moving[i.min(j)].voxel, mid(moving[i.max(j)].voxel)),
                None => !free(&t) && self.bound(moving[i].voxel, mid(t)),
            }
        };
        // Two drawn with only an edge or a corner between them hold on across it as across a face,
        // unless faces held lead from one to the other through what is drawn between them.
        let joined = |c: [i64; 3], i: usize| -> u32 {
            let mut joins = 0;
            for (k, to) in askew().map(|way| plus(c, way)).enumerate() {
                let Some(&j) = drawn.get(&to) else { continue };
                if !self.bound(moving[i.min(j)].voxel, mid(moving[i.max(j)].voxel)) {
                    continue;
                }
                let between = |t: &[i64; 3]| (0..3).all(|a| t[a] == c[a] || t[a] == to[a]) && drawn.contains_key(t);
                let (mut seen, mut todo) = (vec![c], vec![c]);
                while let Some(t) = todo.pop() {
                    for f in (0..VOXEL_FACES.len()).filter(|&f| held(t, drawn[&t], f)) {
                        let next = plus(t, VOXEL_FACES[f].map(i64::from));
                        if between(&next) && !seen.contains(&next) {
                            seen.push(next);
                            todo.push(next);
                        }
                    }
                }
                if !seen.contains(&to) {
                    joins |= 1 << k;
                }
            }
            joins
        };
        let draw = |(&c, &i): (&[i64; 3], &usize)| {
            let u = &moving[i];
            let holds: Holds = (0..VOXEL_FACES.len()).filter(|&f| held(c, i, f)).map(|f| 1 << f).sum();
            let site = Site { own: c, xi: mid(c), q: ID, v: u.v, w: u.w };
            (c, holds, joined(c, i), site, u.voxel == c && !self.woken.contains(&c))
        };
        let now: Vec<([i64; 3], Holds, u32, Site, bool)> = drawn.iter().map(draw).collect();
        if !drawn.is_empty() {
            self.drew.push(drawn.iter().map(|(&c, &i)| Drawn { from: moving[i].voxel, to: c, turn: moving[i].turn }).collect());
        }
        // What holds together sleeps together: where no voxel of it has left its site since the world was drawn,
        // nor woken since, it would only do again what it did, and stands still till it is woken.
        let at: FastMap<[i64; 3], u32> = now.iter().enumerate().map(|(k, each)| (each.0, k as u32)).collect();
        let mut top: Vec<u32> = (0..now.len() as u32).collect();
        for (k, &(c, holds, joins, ..)) in now.iter().enumerate() {
            for way in ways(holds, joins) {
                if let Some(&other) = at.get(&plus(c, way)) {
                    let (a, b) = (found(&mut top, k as u32), found(&mut top, other));
                    top[a as usize] = b;
                }
            }
        }
        let mut stirred = vec![false; now.len()];
        for (k, each) in now.iter().enumerate() {
            stirred[found(&mut top, k as u32) as usize] |= !each.4;
        }
        self.woken.clear();
        let mut changed: Vec<[i64; 3]> = self.rest.iter().filter(|(_, v)| !v.still).map(|(&u, _)| u).collect();
        for u in &changed {
            self.rest.remove(u);
            self.reach.remove(u);
        }
        self.sites.clear();
        for (k, &(c, holds, joins, site, _)) in now.iter().enumerate() {
            let still = !stirred[found(&mut top, k as u32) as usize];
            self.rest.insert(c, Voxel { still, fixed: false, holds, joins, matter: 1.0, within: false });
            if !still {
                self.sites.insert(c, site);
            }
            changed.push(c);
        }
        // What never moves holds on to what holds on to it.
        let mut about: Vec<[i64; 3]> = changed.iter().flat_map(|&u| around(u, NEAR + 1)).filter(|v| self.rest.contains_key(v)).collect();
        about.sort_unstable();
        about.dedup();
        let still: Vec<[i64; 3]> = about.iter().filter(|t| self.rest[*t].still).copied().collect();
        for t in still {
            for f in 0..VOXEL_FACES.len() {
                let holds = match self.rest.get(&plus(t, VOXEL_FACES[f].map(i64::from))) {
                    Some(other) if other.still => continue,
                    Some(other) => other.holds >> opposite(f) & 1,
                    None => 0,
                };
                let own = &mut self.rest.get_mut(&t).expect("a voxel").holds;
                *own = *own & !(1 << f) | holds << f;
            }
        }
        self.reached(about.into_iter());
    }

    /** A step: the speeds its beams and contacts leave balanced; then matter moves, and each site reads what is at its middle anew. */
    pub fn step(&mut self) {
        if self.drawn == HORIZON {
            self.anew();
        }
        self.drawn += 1;
        let mut below = self.apart();
        if self.refine(&mut below) {
            self.together(below);
            self.tie();
            below = self.apart();
        }
        self.time += self.dt_of(&below);
        let woke = self.stepped(&mut below);
        self.broke += below.iter_mut().map(|field| std::mem::take(&mut field.broke)).sum::<usize>();
        self.together(below);
        if woke {
            self.tie();
        }
    }

    /**
     * The voxels of this level, not all matter, that another of them
     * comes as near as to meet, which does not hold on to it. Where one
     * is not matter, other matter may come to be, and a site cannot hold
     * both.
     */
    fn crowded(&self) -> FastSet<[i64; 3]> {
        let mut keys: Vec<[i64; 3]> = self.sites.keys().copied().collect();
        keys.sort_unstable();
        let index: FastMap<[i64; 3], u32> = keys.iter().enumerate().map(|(i, &s)| (s, i as u32)).collect();
        let moving = self.placed(&index, |_| true);
        let speed = |u: &Placed| {
            let site = self.sites[&keys[u.site as usize]];
            add(site.v, scale(cross(site.w, sub(u.middle, u.from)), self.unit))
        };
        let mut by: FastMap<[i64; 3], Vec<usize>> = FastMap::default();
        for (i, u) in moving.iter().enumerate() {
            by.entry(floor(u.middle)).or_default().push(i);
        }
        let comes = |u: &Placed, o: &Placed| {
            let way = sub(o.middle, u.middle);
            let closing = dot(sub(speed(u), speed(o)), way) / len(way).max(JUST);
            o.site != u.site && !self.bound(u.voxel, mid(o.voxel)) && len(way) < 3f64.sqrt() + 2.0 * SLACK + closing.max(0.0) / MOST_SPEED
        };
        let most = moving.iter().map(|u| u.reach).fold(0.0, f64::max);
        let near = |u: &&Placed| {
            around(floor(u.middle), (3f64.sqrt() + u.reach + most).ceil() as i64)
                .any(|cell| by.get(&cell).is_some_and(|there| there.iter().any(|&o| comes(u, &moving[o]))))
        };
        moving.iter().filter(|u| self.rest[&u.voxel].matter < 1.0).filter(near).map(|u| u.voxel).collect()
    }

    /**
     * Each level's crowded voxels are stepped as their eights from here,
     * and so on down: at the finest level a voxel is all matter. Whether
     * any was. `below`: the levels below this one.
     */
    fn refine(&mut self, below: &mut [Field]) -> bool {
        let mut any = false;
        for k in 0..below.len() {
            let (above, finer) = below.split_at_mut(k);
            let field = above.last_mut().map_or(&mut *self, |field| field);
            let crowded = field.crowded();
            if !crowded.is_empty() {
                field.split(&mut finer[0], &crowded);
                any = true;
            }
        }
        any
    }

    /**
     * `voxels` of this level are stepped as their eights from here, at
     * `finer`, the level below: where a site has matter of one, the eight
     * sites in it have it, each as that site does.
     */
    fn split(&mut self, finer: &mut Field, voxels: &FastSet<[i64; 3]>) {
        let eight = |c: [i64; 3]| (0..8).map(move |i| plus(c.map(|x| 2 * x), [i & 1, i >> 1 & 1, i >> 2 & 1]));
        for t in voxels.iter().flat_map(|&u| eight(u)) {
            if let Some(voxel) = finer.rest.get_mut(&t) {
                voxel.within = false;
            }
        }
        let mut cells: Vec<[i64; 3]> = self.sites.keys().copied().collect();
        cells.sort_unstable();
        let mut gone = Vec::new();
        for c in cells {
            let s = self.seen(c).expect("a site");
            if !around(floor(s.site.xi), 1).any(|u| voxels.contains(&u) && self.mine(s.site.own, mid(u))) {
                continue;
            }
            let has = |o: &[i64; 3]| self.sites.get(o).is_some_and(|site| self.mine(s.site.own, mid(site.own)));
            let about: Vec<([i64; 3], Seen)> = around(c, 1).filter(has).map(|o| (o, self.seen(o).expect("a site"))).collect();
            for t in eight(c) {
                // What is at its middle, as `flow` reads it: from the sites about it that have that matter, the nearer the more.
                let at = scale(mid(t), 0.5);
                let held = s.came(sub(at, mid(c)));
                let (mut total, mut xi, mut q, mut v, mut w) = (0.0, [0.0; 3], [0.0; 4], [0.0; 3], [0.0; 3]);
                for (o, seen) in &about {
                    let rel = sub(at, mid(*o));
                    let weight: f64 = rel.iter().map(|r| (1.0 - r.abs()).clamp(0.0, 1.0)).product();
                    if weight == 0.0 || !near(seen.came(rel), held) {
                        continue;
                    }
                    total += weight;
                    xi = add(xi, scale(seen.came(rel), weight));
                    v = add(v, scale(add(seen.site.v, scale(cross(seen.site.w, rel), self.unit)), weight));
                    w = add(w, scale(seen.site.w, weight));
                    let turned = aligned(seen.site.q, s.site.q);
                    q = std::array::from_fn(|k| q[k] + weight * turned[k]);
                }
                let xi = scale(xi, 2.0 / total);
                let parted = |o: &[i64; 3]| voxels.contains(&o.map(|x| x.div_euclid(2))) && finer.rest.get(o).is_some_and(|v| !v.still);
                let nearest = around(floor(xi), 1).filter(parted).min_by(|a, b| len(sub(mid(*a), xi)).total_cmp(&len(sub(mid(*b), xi))));
                let Some(own) = nearest else { continue };
                let site = Site { own, xi, q: normal(q), v: scale(v, 1.0 / total), w: scale(w, 1.0 / total) };
                if finer.seen(t).is_none() && finer.fill(&Seen { site, turn: matrix(site.q), still: false }) > 0.0 {
                    finer.sites.insert(t, site);
                }
            }
            if voxels.contains(&s.site.own) {
                gone.push(c);
            }
        }
        for c in gone {
            self.sites.remove(&c);
        }
        // They are voxels of this level no more, and nothing here holds on to them.
        let mut about = Vec::new();
        for &u in voxels {
            let Some(voxel) = self.rest.remove(&u) else { continue };
            self.reach.remove(&u);
            self.loose.insert(u);
            for f in (0..VOXEL_FACES.len()).filter(|&f| voxel.holds >> f & 1 == 1) {
                let t = plus(u, VOXEL_FACES[f].map(i64::from));
                self.rest.get_mut(&t).expect("a voxel").holds &= !(1 << opposite(f));
                about.push(t);
            }
            for (k, g) in askew().enumerate().filter(|(k, _)| voxel.joins >> k & 1 == 1) {
                self.rest.get_mut(&plus(u, g)).expect("a voxel").joins &= !(1 << (ASKEW - 1 - k));
                about.push(plus(u, g));
            }
        }
        let near: FastSet<[i64; 3]> = about.iter().flat_map(|&t| around(t, NEAR + 1)).filter(|v| self.rest.contains_key(v)).collect();
        self.reached(near.into_iter());
    }

    /** What this level brings to a step, its sites counted from `base`. */
    fn gather(&mut self, base: usize) -> Part {
        let faces = self.settle();
        let shares = self.shares();
        let mut keys: Vec<[i64; 3]> = self.sites.keys().copied().collect();
        keys.sort_unstable();
        let index: FastMap<[i64; 3], u32> = keys.iter().enumerate().map(|(i, &s)| (s, (base + i) as u32)).collect();
        let h = self.unit;
        let mut springs: Vec<Spring> = faces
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
        let moving = self.placed(&index, |_| true);
        // Between two voxels that hold on across an edge or a corner, a beam at the middle of it.
        let which: FastMap<[i64; 3], usize> = moving.iter().enumerate().map(|(i, u)| (u.voxel, i)).collect();
        let turned = |u: &Placed| self.sites[&keys[u.site as usize - base]].q;
        let mut joints = Vec::new();
        for (i, u) in moving.iter().enumerate() {
            let joins = self.rest[&u.voxel].joins;
            for (_, g) in askew().enumerate().take(ASKEW / 2).filter(|(k, _)| joins >> k & 1 == 1) {
                let Some(&j) = which.get(&plus(u.voxel, g)) else { continue };
                joints.push((i, j));
                springs.push(link(self.material.e, h, h, u, &moving[j], [turned(u), turned(&moving[j])]));
            }
        }
        Part { base, keys, shares, faces, joints, springs, moving }
    }

    /**
     * Whether a beam between two voxels that hold on to each other, `way`
     * from one to the other as they are, in sites `h` m across, `long` m
     * from end to end, is past its strength as the step ends: pulled
     * along `way`, bent and slid across it.
     */
    #[allow(clippy::too_many_arguments)]
    fn parted(&self, h: f64, long: f64, spring: &Spring, way: V3, v: &[V3], w: &[V3], carry: &[f64]) -> bool {
        let (speed, spin) = rate(spring.at, spring.arm, v, w);
        let carry = carry[spring.moves()];
        let (gap, bend) = (add(spring.gap, scale(speed, carry)), add(spring.bend, scale(spin, carry)));
        let (along, twist) = (dot(gap, way), dot(bend, way));
        let (across, bent) = (len(sub(gap, scale(way, along))), len(sub(bend, scale(way, twist))));
        let e = self.material.e;
        self.past(e * along / long, e * bent * h / (2.0 * long), e / 2.0 * (1.5 * across + twist.abs() * h / 2f64.sqrt()) / long)
    }

    /** Whether a beam pulled, bent and slid so, Pa, is past what the material bears, as mechanics has it. */
    fn past(&self, pull: f64, bent: f64, slid: f64) -> bool {
        let m = self.material;
        ((pull + bent) / m.tension).max((bent - pull) / m.compression).max(slid / m.shear) > 1.0
    }

    /**
     * This level's beams that are past their strength as the step ends:
     * those across faces, each with its two sites, and the voxels of
     * those across edges and corners. Only a beam across a face at rest:
     * a voxel's own matter, though several sites have it, never breaks.
     */
    #[allow(clippy::type_complexity)]
    fn strained(&self, part: &Part, v: &[V3], w: &[V3], carry: &[f64]) -> (Vec<(Seen, Seen, usize, V3)>, Vec<([i64; 3], [i64; 3])>) {
        let h = self.unit;
        let mut faces = Vec::new();
        for (f, spring) in part.faces.iter().zip(&part.springs) {
            let (s, t) = (self.seen(f.at[0]).expect("a site"), self.seen(f.at[1]).expect("a site"));
            if s.site.own == t.site.own {
                continue;
            }
            let (speed, spin) = rate(spring.at, spring.arm, v, w);
            let carry = carry[spring.moves()];
            let (gap, bend) = (add(spring.gap, scale(speed, carry)), add(spring.bend, scale(spin, carry)));
            let (b, c) = ((f.axis + 1) % 3, (f.axis + 2) % 3);
            let reach = |k: usize| (3.0 * f.second[k][k] / f.share).sqrt();
            let e = self.material.e;
            let pull = e * gap[f.axis] / h;
            let bent = e * (bend[b].abs() * reach(b) + bend[c].abs() * reach(c));
            let slid = e / 2.0 * (1.5 * gap[b].hypot(gap[c]) / h + bend[f.axis].abs() * reach(b).hypot(reach(c)));
            if self.past(pull, bent, slid) {
                faces.push((s, t, f.axis, f.arm));
            }
        }
        let mut joints = Vec::new();
        for (&(i, j), spring) in part.joints.iter().zip(&part.springs[part.faces.len()..]) {
            let way = sub(part.moving[j].middle, part.moving[i].middle);
            if self.parted(h, h, spring, scale(way, 1.0 / len(way)), v, w, carry) {
                joints.push((part.moving[i].voxel, part.moving[j].voxel));
            }
        }
        (faces, joints)
    }

    /**
     * The step, of this level and those `below` it, taken apart from it:
     * all their sites are balanced together, at the pace of the finest
     * that has any. Whether anything woke, or is stepped finer from here.
     */
    fn stepped(&mut self, below: &mut [Field]) -> bool {
        let mut parts = vec![self.gather(0)];
        for field in below.iter_mut() {
            let base = parts.last().map(|part| part.base + part.keys.len()).expect("a level");
            parts.push(field.gather(base));
        }
        let n = parts.iter().map(|part| part.keys.len()).sum::<usize>();
        if n == 0 {
            return false;
        }
        let (dt, least) = (self.dt_of(below), below.last().map_or(self.unit, |finest| finest.unit));
        // All the levels' sites as one list: each as it is, its matter, its middle, how far across it is, and its corner in the finest level's sites.
        let (mut site, mut mass, mut x, mut size, mut cells) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let (v, w, carry, bodies, tied) = {
            let levels: Vec<&Field> = std::iter::once(&*self).chain(below.iter()).collect();
            for (field, part) in levels.iter().zip(&parts) {
                let (h, wide) = (field.unit, (field.unit / least).round() as i64);
                for s in &part.keys {
                    site.push(field.sites[s]);
                    mass.push(field.material.rho * h.powi(3) * part.shares[s].max(1e-6));
                    x.push(scale(mid(*s), h));
                    size.push(h);
                    cells.push(s.map(|c| c * wide));
                }
            }
            let tied = self.tied(&levels, &parts, &site);
            let springs: Vec<Spring> = parts.iter().flat_map(|part| &part.springs).chain(tied.iter().map(|tie| &tie.1)).copied().collect();
            let meets = Field::met(&levels, &parts, dt);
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
            let (v, w, rounds) = self.balance(&cells, &x, &mass, &size, &site, &springs, &meets, &carry, dt, least);
            (v, w, carry, bodies, (rounds, tied))
        };
        self.rounds = tied.0;
        // What is past its strength breaks, at the finest level; above it, its voxels are stepped as their eights from here.
        let mut strained: Vec<FastSet<[i64; 3]>> = Vec::new();
        let levels = below.len();
        for (k, part) in parts.iter().enumerate() {
            let field = if k == 0 { &mut *self } else { &mut below[k - 1] };
            let (faces, joints) = field.strained(part, &v, &w, &carry);
            if k < levels {
                let own = faces.iter().flat_map(|(s, t, ..)| [s.site.own, t.site.own]);
                strained.push(own.chain(joints.iter().flat_map(|&(u, t)| [u, t])).collect());
                continue;
            }
            for (u, t) in joints {
                field.part(u, t);
                field.broke += 1;
            }
            for (s, t, axis, arm) in faces {
                field.crack(&s, &t, axis, arm);
            }
        }
        let mut broken = Vec::new();
        for (tie, spring, way, long) in &tied.1 {
            if self.parted(least, *long, spring, *way, &v, &w, &carry) {
                let (a, b) = self.ties[*tie];
                below.last_mut().expect("levels").part(a, b);
                self.broke += 1;
                broken.push(*tie);
            }
        }
        for tie in broken.into_iter().rev() {
            self.ties.remove(tie);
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
                let (r, own) = (sub(x[i], middle), mass[i] * size[i] * size[i] / 6.0);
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
                moved[i] = (scale(at, 1.0 / size[i]), now);
            }
        }
        // What is asleep by a voxel that has left its site may have rested on it: it wakes. It is of the finest level.
        let mut left = Vec::new();
        for (k, part) in parts.iter().enumerate() {
            let field = if k == 0 { &mut *self } else { &mut below[k - 1] };
            field.flow(&part.keys, &part.shares, &moved[part.base..part.base + part.keys.len()]);
            let mut eight: Vec<[i64; 3]> =
                part.moving.iter().filter(|u| sub(u.middle, mid(u.voxel)).iter().any(|d| d.abs() > 0.5)).map(|u| u.voxel).collect();
            for finer in &below[k..] {
                let within = |u: &[i64; 3]| (0..8).map(|i| plus(u.map(|x| 2 * x), [i & 1, i >> 1 & 1, i >> 2 & 1])).collect::<Vec<_>>();
                eight = eight.iter().flat_map(within).filter(|t| finer.rest.contains_key(t)).collect();
            }
            left.extend(eight);
        }
        let finest = below.last_mut().map_or(&mut *self, |finest| finest);
        let awake = finest.sites.len();
        for u in left {
            for face in VOXEL_FACES {
                finest.rouse(plus(u, face.map(i64::from)));
            }
        }
        let woke = finest.sites.len() != awake;
        let mut split = false;
        for (k, strained) in strained.iter().enumerate().filter(|(_, strained)| !strained.is_empty()) {
            let (above, finer) = below.split_at_mut(k);
            above.last_mut().map_or(&mut *self, |field| field).split(&mut finer[0], strained);
            split = true;
        }
        woke || split
    }

    /** Seconds a step of this level and those `below` it is. */
    fn dt_of(&self, below: &[Field]) -> f64 {
        let stepping = std::iter::once(self).chain(below.iter()).filter(|field| !field.sites.is_empty());
        stepping.map(|field| field.unit).fold(self.unit, f64::min) / MOST_SPEED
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
     */
    #[allow(clippy::too_many_arguments)]
    fn balance(
        &self,
        cells: &[[i64; 3]],
        x: &[V3],
        mass: &[f64],
        size: &[f64],
        site: &[Site],
        springs: &[Spring],
        meets: &[Meet],
        carry: &[f64],
        dt: f64,
        least: f64,
    ) -> (Vec<V3>, Vec<V3>, usize) {
        let n = cells.len();
        let held = |s: &Spring| (dt + DAMPING) * carry[s.moves()] / dt;
        // The speed that, held a step, strains a beam of the least site TOLERANCE of the least it bears.
        let (m, widest) = (self.material, size.iter().copied().fold(0.0, f64::max));
        let narrowest = size.iter().copied().fold(widest, f64::min);
        let enough = TOLERANCE * m.tension.min(m.compression).min(m.shear) / m.e * narrowest / (dt + DAMPING);
        // A contact is as stiff as half a site of the material, of the finest level, where it is found.
        let stiff = self.material.e * least / 2.0;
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
                        let (arm, own) = (sub(x[i], middle), mass[i] * size[i] * size[i] / 6.0);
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
                    most = most.max(len(dv)).max(len(dw) * widest);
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
