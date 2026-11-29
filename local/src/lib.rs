//! Mechanics by local rules, on the lattice, with `mechanics/`'s interface
//! (docs/mechanics.md, "By local rules"). Every site holding matter is a
//! cell, a rigid cube; between two cells is a spring, a bond if they hold on
//! to each other, a contact if not, either acting half way between them.
//!
//! A step is implicit: where the cells are at its end is where their
//! springs, as the cells are then, leave nothing unbalanced on them. The
//! cells are grouped as the octree has them, at each level those of one cube
//! that bonds join, till a group is all that is joined. First each group,
//! coarse to fine, carries its cells as one rigid body, exactly, as nothing
//! held it (`carried`). Then that end is found in rounds, of two phases:
//! each spring works out what it does from its cells as they would be; then
//! each group of a level moves, as one rigid body, by what is unbalanced on
//! it (`Round::settle`). A round for each level, coarse to fine, so what is
//! large moves at once, and again till little is unbalanced.

// Small matrices and vectors by index read as the algebra does.
#![allow(clippy::needless_range_loop)]

use std::sync::atomic::{AtomicU64, Ordering};

use crew::Shared;
use lattice::{FastMap, FastSet};
pub use mechanics::{Cell, Lattice, Material, WOOD, about, faces};

pub type V3 = [f64; 3];
type Q = [f64; 4];
type V6 = [f64; 6];
type M6 = [[f64; 6]; 6];

/** Up is +y, as the hosts keep it. */
const GRAVITY: V3 = [0.0, -9.81, 0.0];
/** Of every material: its Poisson's ratio. */
const NU: f64 = 0.3;
const FRICTION: f64 = 0.6;
/** Seconds a step is, at most: what is told of, cells asleep and hops, are as of a step. */
const FRAME: f64 = 1.0 / 120.0;
/**
 * A step goes over the levels till what that finds unbalanced on each
 * group is less than TOLERANCE of what its cells bear across a face, lest
 * a bond break by what the rounds left unsettled; MOST times at most.
 */
const TOLERANCE: f64 = 0.05;
const MOST: usize = 12;
/** Of a cell, the most anything moves a step: what a cell may meet is looked for as far, each way, and no farther. */
const REACH: f64 = 0.1;
/** Of what bends, how long its motion takes to die away, s: a bond holds against straining as against strain DAMPING s of it. */
const DAMPING: f64 = 0.3;
const SLOW: f64 = 0.005;
const REST: f64 = 0.5;
/** A cell asleep wakes where what bears on it uses more than WAKE of its strength. */
const WAKE: f64 = 0.5;
const HOP: f64 = 0.6;
const ID: Q = [1.0, 0.0, 0.0, 0.0];
/** Springs a thread works, at least: fewer, and it waits at the barriers longer than it works. */
const SPRINGS_A_THREAD: usize = 256;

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

fn qmul(a: Q, b: Q) -> Q {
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
    let n = q.iter().map(|v| v * v).sum::<f64>().sqrt();
    q.map(|v| v / n)
}
/** The turn by `w`, about it by as many radians as it is long. */
fn exp(w: V3) -> Q {
    let a = len(w);
    let s = if a > 1e-12 { (a / 2.0).sin() / a } else { 0.5 };
    [(a / 2.0).cos(), w[0] * s, w[1] * s, w[2] * s]
}
/** A unit quaternion as a matrix. */
fn matrix([w, x, y, z]: Q) -> [V3; 3] {
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - w * z), 2.0 * (x * z + w * y)],
        [2.0 * (x * y + w * z), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - w * x)],
        [2.0 * (x * z - w * y), 2.0 * (y * z + w * x), 1.0 - 2.0 * (x * x + y * y)],
    ]
}
fn times(m: &[V3; 3], v: V3) -> V3 {
    [dot(m[0], v), dot(m[1], v), dot(m[2], v)]
}
/** `v` turned by `q`. */
fn rot(q: Q, v: V3) -> V3 {
    times(&matrix(q), v)
}

fn times_t(m: &[V3; 3], v: V3) -> V3 {
    std::array::from_fn(|c| m[0][c] * v[0] + m[1][c] * v[1] + m[2][c] * v[2])
}

/** A cell's matter: where it is, how it is turned, as a quaternion and as a matrix, and how it moves. */
#[derive(Clone, Copy, Debug)]
struct Body {
    x: V3,
    q: Q,
    turn: [V3; 3],
    v: V3,
    w: V3,
}

impl Body {
    fn at(x: V3, q: Q) -> Body {
        Body { x, q, turn: matrix(q), v: [0.0; 3], w: [0.0; 3] }
    }
}

/** A cell: awake, by its index, or asleep, by its site. */
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Site {
    Awake(u32),
    Asleep([i64; 3]),
}

/** Where a spring holds a cell and the spring's frame at rest, both in the cell's own frame. */
#[derive(Clone, Copy, Debug)]
struct Anchor {
    a: V3,
    c: Q,
}

/**
 * Two cells held on to each other across a face, by a beam through it:
 * its anchors, which at rest are at one point with one frame; the way from
 * the first to the second in that frame; the material where they meet; how
 * much of the face holds on.
 */
#[derive(Clone, Debug)]
struct Bond {
    at: [Site; 2],
    anchors: [Anchor; 2],
    n: V3,
    material: Material,
    area: f64,
}

/** A bond's stiffness, along, across, in bending and in torsion; its section's side, a square of its area. */
#[derive(Clone, Copy)]
struct Stiff {
    k: [f64; 4],
    side: f64,
}

/** A contact's stiffness, and what it bears: pushed past WAKE of that, a cell asleep wakes. */
#[derive(Clone, Copy)]
struct Touch {
    k: f64,
    strength: f64,
}

/** What a spring is, for a step: bond `b` as stiff as it is, or a contact. */
#[derive(Clone, Copy)]
enum Law {
    Bond(u32, Stiff),
    Touch(Touch),
}

/**
 * What a spring does, its cells as they would be as the step ends: the
 * force on its first cell at `p`, and the moment on it; on its second, the
 * opposite of both. How it holds a cell against moving there: how much a
 * unit of speed changes them, along its axis `n`, across it, in bending
 * and in torsion. The share of its strength it uses. And of a contact,
 * how far apart its cells are, less than nothing where they overlap:
 * apart, it does nothing, and all this is as if it held them from where
 * they meet.
 */
#[derive(Clone, Copy, Default)]
struct Pull {
    f: V3,
    m: V3,
    p: V3,
    n: V3,
    k: [f64; 4],
    gap: f64,
    used: f64,
}

/**
 * A spring between the cells at two slots, by its law; the levels, from
 * the finest, at which its cells are of two groups, where it pulls a group
 * and not within one; and what it does, as of the round.
 */
#[derive(Clone, Copy)]
struct Spring {
    at: [u32; 2],
    law: Law,
    across: u8,
    pull: Pull,
}

/**
 * What a step's rounds read and move. The cells, by slot: those awake, then
 * those asleep that a spring reaches, as heavy as the world. The springs,
 * in the order of the lower slot of their two, so a thread's are of its
 * cells mostly; and each cell awake's springs, by which end it is of each.
 * The groups, by level, the finest first, where each is a cell: a level's
 * are the cells that bonds join within one cube of the octree, a cube
 * twice as wide a level up, till a group is all that is joined. The cells
 * awake are in the order of that tree, by a Z-order curve within it: so a
 * group at any level is a range of slots, `from[g]..from[g + 1]`, and a
 * thread's part of them is near each other.
 */
struct Frame {
    body: Vec<Body>,
    mass: Vec<f64>,
    /** What each cell awake bears across a face. */
    bears: Vec<f64>,
    /** Of each slot awake, its cell; of each slot asleep, from the first after them, its site. */
    order: Vec<u32>,
    asleep: Vec<[i64; 3]>,
    springs: Vec<Spring>,
    start: Vec<usize>,
    ends: Vec<(u32, usize)>,
    levels: Vec<Vec<usize>>,
}

fn face_to(a: [i64; 3], b: [i64; 3]) -> Option<usize> {
    faces(a).position(|s| s == b)
}

pub struct Matter<T> {
    pub level: u32,
    h: f64,
    pub cells: Vec<Cell<T>>,
    body: Vec<Body>,
    at: FastMap<[i64; 3], u32>,
    bonds: Vec<Bond>,
    slow: Vec<f64>,
    /** Where the matter of cells that fell asleep lies, while any of it is awake: elsewhere a cell asleep lies at its site's middle. */
    still: FastMap<[i64; 3], Body>,
    waking: FastSet<[i64; 3]>,
    pub time: f64,
    /** Steps taken, each a round of every cell; bonds broken. */
    pub rounds: usize,
    pub broke: usize,
    /** Threads a step's rounds are worked on, at most. */
    pub threads: usize,
}

impl<T> Matter<T> {
    pub fn new(level: u32, unit: f64) -> Matter<T> {
        Matter {
            level,
            h: unit * f64::from(1u32 << level),
            cells: Vec::new(),
            body: Vec::new(),
            at: FastMap::default(),
            bonds: Vec::new(),
            slow: Vec::new(),
            still: FastMap::default(),
            waking: FastSet::default(),
            time: 0.0,
            rounds: 0,
            broke: 0,
            threads: crew::cores(),
        }
    }

    pub fn awake(&self) -> bool {
        !self.cells.is_empty()
    }

    pub fn at(&self, site: [i64; 3]) -> Option<usize> {
        self.at.get(&site).map(|&i| i as usize)
    }

    pub fn welds(&self) -> usize {
        self.bonds.len()
    }

    fn site_middle(&self, s: [i64; 3]) -> V3 {
        s.map(|v| (v as f64 + 0.5) * self.h)
    }

    /** Where cell `i`'s matter is, metres. */
    pub fn middle(&self, i: usize) -> V3 {
        self.body[i].x
    }

    /** Where the matter of the cell asleep at `site` lies, still. */
    fn still(&self, site: [i64; 3]) -> Body {
        self.still.get(&site).copied().unwrap_or_else(|| Body::at(self.site_middle(site), ID))
    }

    fn body_of(&self, s: Site) -> Body {
        match s {
            Site::Awake(i) => self.body[i as usize],
            Site::Asleep(s) => self.still(s),
        }
    }

    fn site_of(&self, s: Site) -> [i64; 3] {
        match s {
            Site::Awake(i) => self.cells[i as usize].site,
            Site::Asleep(s) => s,
        }
    }

    /**
     * Wakes `cells`, asleep till now, at rest where their matter lies: held
     * on where the lattice says, to each other and to cells asleep; what
     * held on to them asleep holds on to them awake.
     */
    pub fn wake(&mut self, cells: Vec<Cell<T>>, lattice: &mut dyn Lattice) {
        let first = self.cells.len();
        for c in cells {
            assert!(self.at.insert(c.site, self.cells.len() as u32).is_none(), "{:?} awake already", c.site);
            self.body.push(self.still(c.site));
            self.slow.push(0.0);
            self.cells.push(c);
        }
        for b in &mut self.bonds {
            for s in &mut b.at {
                if let Site::Asleep(site) = *s
                    && let Some(&i) = self.at.get(&site)
                {
                    *s = Site::Awake(i);
                }
            }
        }
        for i in first..self.cells.len() {
            let site = self.cells[i].site;
            for (f, s) in faces(site).enumerate() {
                let (other, material) = match self.at.get(&s) {
                    Some(&j) if j as usize > i => (Site::Awake(j), self.cells[j as usize].material),
                    Some(_) => continue,
                    None => match lattice.asleep(s) {
                        Some(m) => (Site::Asleep(s), m),
                        None => continue,
                    },
                };
                let area = lattice.joined(site, f);
                if area > 0.0 {
                    let bond = self.bond([Site::Awake(i as u32), other], self.cells[i].material.meet(material), area);
                    self.bonds.push(bond);
                }
            }
        }
        let at = &self.at;
        self.waking.retain(|s| !at.contains_key(s));
        self.hold_on();
    }

    /** A bond between two cells at rest as they lie: anchored half way between them, in the frame half way between theirs. */
    fn bond(&self, at: [Site; 2], material: Material, area: f64) -> Bond {
        let p = at.map(|s| self.body_of(s));
        let point = scale(add(p[0].x, p[1].x), 0.5);
        let frame = normal(add4(p[0].q, aligned(p[1].q, p[0].q)));
        let anchors = p.map(|p| Anchor { a: rot(conj(p.q), sub(point, p.x)), c: qmul(conj(p.q), frame) });
        let d = rot(conj(frame), sub(p[1].x, p[0].x));
        Bond { at, anchors, n: scale(d, 1.0 / len(d)), material, area }
    }

    /** As `mechanics::Matter::changed`: cells holding nothing that bears fall asleep; bonds at `sites` hold as the lattice says now. */
    pub fn changed(&mut self, sites: &FastSet<[i64; 3]>, lattice: &mut dyn Lattice) -> Vec<Cell<T>> {
        let gone: Vec<bool> = self.cells.iter().map(|c| c.fill == 0.0).collect();
        let gone = if gone.contains(&true) { self.remove(&gone) } else { Vec::new() };
        for k in 0..self.bonds.len() {
            let [a, c] = self.bonds[k].at.map(|s| self.site_of(s));
            // A bond not across a face of its cells' sites, as they have moved, holds as it did.
            if (sites.contains(&a) || sites.contains(&c))
                && let Some(f) = face_to(a, c)
            {
                self.bonds[k].area = lattice.joined(a, f);
            }
        }
        self.bonds.retain(|b| b.area > 0.0);
        self.hold_on();
        gone
    }

    /** Puts the cells `gone` says to sleep where their matter lies: what held on to them holds on to them asleep. */
    fn remove(&mut self, gone: &[bool]) -> Vec<Cell<T>> {
        let mut index = vec![u32::MAX; self.cells.len()];
        let mut kept = 0;
        for i in 0..self.cells.len() {
            if !gone[i] {
                index[i] = kept;
                kept += 1;
            }
        }
        let cells = &self.cells;
        let asleep = |s: Site| match s {
            Site::Awake(i) if gone[i as usize] => Site::Asleep(cells[i as usize].site),
            Site::Awake(i) => Site::Awake(index[i as usize]),
            s => s,
        };
        for b in &mut self.bonds {
            b.at = b.at.map(asleep);
        }
        self.bonds.retain(|b| b.at.iter().any(|s| matches!(s, Site::Awake(_))));
        let mut taken = Vec::new();
        let all = std::mem::take(&mut self.cells).into_iter().zip(std::mem::take(&mut self.body)).zip(std::mem::take(&mut self.slow));
        for (i, ((c, b), s)) in all.enumerate() {
            if gone[i] {
                self.still.insert(c.site, Body::at(b.x, b.q));
                taken.push(c);
            } else {
                self.cells.push(c);
                self.body.push(b);
                self.slow.push(s);
            }
        }
        if self.cells.is_empty() {
            self.still.clear();
        }
        self.at = self.cells.iter().enumerate().map(|(i, c)| (c.site, i as u32)).collect();
        self.hold_on();
        taken
    }

    pub fn sleep(&mut self) -> Vec<Cell<T>> {
        let gone = vec![true; self.cells.len()];
        self.remove(&gone)
    }

    pub fn waking(&mut self) -> Vec<[i64; 3]> {
        self.waking.drain().collect()
    }

    /** Each cell awake holding on across the faces its bonds lie across now. */
    fn hold_on(&mut self) {
        let mut holds = vec![0; self.cells.len()];
        for b in &self.bonds {
            let x = b.at.map(|s| self.body_of(s).x);
            for (k, s) in b.at.iter().enumerate() {
                if let Site::Awake(i) = *s {
                    let d = sub(x[1 - k], x[k]);
                    let axis = (0..3).max_by(|&a, &c| d[a].abs().total_cmp(&d[c].abs())).expect("an axis");
                    holds[i as usize] |= 1 << (2 * axis + usize::from(d[axis] > 0.0));
                }
            }
        }
        for (c, h) in self.cells.iter_mut().zip(holds) {
            c.holds = h;
        }
    }

    /** A bond's stiffness, as a beam of its material a cell long. */
    fn stiffness(&self, b: &Bond) -> Stiff {
        let e = b.material.e;
        let g = e / (2.0 * (1.0 + NU));
        let side = b.area.sqrt() * self.h;
        let a = side * side;
        // A square's second moment, and its torsion constant, 0.141 of its side to the fourth.
        let (i, j) = (a * a / 12.0, 0.141 * a * a);
        Stiff { k: [e * a, g * a, e * i, g * j].map(|v| v / self.h), side }
    }

    /** A contact of `material`: as stiff as a bond along; it bears what a face does in compression or, held against sliding, in shear. */
    fn touch(&self, material: Material) -> Touch {
        Touch { k: material.e * self.h, strength: material.compression.min(material.shear / FRICTION) * self.h * self.h }
    }

    /**
     * Bond `b`, its cells as `body` has them at `at`: what it does to them
     * after a step of `dt`, at the point half way between its anchors, and
     * the share of its strength it uses. The gap between its anchors and
     * the turn between their frames, each in the frame half way between,
     * are as small as matter bears, so taken to first order.
     */
    fn strained(b: &Bond, s: &Stiff, at: [u32; 2], body: &[Body], dt: f64) -> Pull {
        let p = at.map(|k| &body[k as usize]);
        let arm: [V3; 2] = std::array::from_fn(|k| times(&p[k].turn, b.anchors[k].a));
        let f: [Q; 2] = std::array::from_fn(|k| qmul(p[k].q, b.anchors[k].c));
        let f1 = aligned(f[1], f[0]);
        let turn = qmul(conj(f[0]), f1);
        let to = matrix(normal(add4(f[0], f1)));
        let theta = scale([turn[1], turn[2], turn[3]], 2.0);
        let velocity = |k: usize| add(p[k].v, cross(p[k].w, arm[k]));
        let ends = [add(p[0].x, arm[0]), add(p[1].x, arm[1])];
        let gap = times_t(&to, sub(ends[1], ends[0]));
        let speed = times_t(&to, sub(velocity(1), velocity(0)));
        let spin = times_t(&to, sub(p[1].w, p[0].w));
        let n = b.n;
        let split = |v: V3| {
            let along = dot(v, n);
            (along, sub(v, scale(n, along)))
        };
        let ((along, slide), (along_v, slide_v)) = (split(gap), split(speed));
        let ((twist, bend), (twist_w, bend_w)) = (split(theta), split(spin));
        let k = &s.k;
        let spring = |x: V3, rate: V3, k: f64| scale(add(x, scale(rate, DAMPING)), k);
        let force = times(&to, add(spring(scale(n, along), scale(n, along_v), k[0]), spring(slide, slide_v, k[1])));
        let moment = times(&to, add(spring(scale(n, twist), scale(n, twist_w), k[3]), spring(bend, bend_w, k[2])));
        // Its stresses, as beam theory has them at the face: pulled or pushed and bent, at its edge; slid and twisted, at the middle of a side.
        let mat = &b.material;
        let (side, a) = (s.side, s.side * s.side);
        let bent = k[2] * len(bend) * (side / 2.0) / (a * a / 12.0);
        let pull = k[0] * along / a;
        let shear = 1.5 * k[1] * len(slide) / a + k[3] * twist.abs() / (0.208 * side * a);
        let used = ((pull + bent) / mat.tension).max((bent - pull) / mat.compression).max(shear / mat.shear);
        Pull {
            f: force,
            m: moment,
            p: scale(add(ends[0], ends[1]), 0.5),
            n: times(&to, n),
            k: k.map(|k| k * (dt + DAMPING)),
            gap: 0.0,
            used,
        }
    }

    /**
     * Two cells as `body` has them after a step of `dt`, as balls a cell
     * across, at the point half way between them: how far apart they are,
     * less than nothing where they overlap; the force on the first there,
     * as their overlap pushes it apart, or, apart, as they would pull were
     * they held from where they meet; held against sliding in the step as
     * far as friction lets it; and the share of what it bears that the
     * push is.
     */
    fn touched(h: f64, t: &Touch, at: [u32; 2], body: &[Body], dt: f64) -> Pull {
        let [p, o] = at.map(|k| &body[k as usize]);
        let d = sub(p.x, o.x);
        let l = len(d).max(1e-12);
        let (n, arm, deep) = (scale(d, 1.0 / l), scale(d, -0.5), h - l);
        // Held against sliding as a spring holds what slid in the step, as far as friction lets it;
        // past that it slides, and is held, to a round, as by the softer spring that would hold it as hard.
        let rel = sub(add(p.v, cross(p.w, arm)), add(o.v, cross(o.w, scale(arm, -1.0))));
        let slid = sub(rel, scale(n, dot(rel, n)));
        let hold = (t.k * dt).min(FRICTION * t.k * deep.max(0.0) / len(slid).max(1e-300));
        let f = sub(scale(n, t.k * deep), scale(slid, hold));
        Pull { f, m: [0.0; 3], p: add(p.x, arm), n, k: [t.k * dt, hold, 0.0, 0.0], gap: -deep, used: t.k * deep / t.strength }
    }

    /**
     * What a step's rounds read, as the cells are now: the cells by slot;
     * their groups; the springs, each bond's and those of the cells not
     * held on to each other near enough to touch while nothing moves more
     * than `reach`.
     */
    fn frame_of(&self, lattice: &mut dyn Lattice, reach: f64) -> Frame {
        let (n, h) = (self.cells.len(), self.h);
        let z: Vec<u64> = self.cells.iter().map(|c| z_order(c.site)).collect();
        // Each cell's group, level by level: a bond joins its cells' groups at the level a cube first holds both.
        let mut joins: Vec<(u32, [u32; 2])> = Vec::new();
        for b in &self.bonds {
            if let [Site::Awake(i), Site::Awake(j)] = b.at {
                joins.push(((64 - (z[i as usize] ^ z[j as usize]).leading_zeros()).div_ceil(3), [i, j]));
            }
        }
        joins.sort_by_key(|&(level, _)| level);
        let mut group: Vec<u32> = (0..n as u32).collect();
        let mut of = vec![group.clone()];
        for joined in joins.chunk_by(|a, b| a.0 == b.0) {
            let mut fewer = false;
            for &(_, [i, j]) in joined {
                let (a, b) = (found(&mut group, i), found(&mut group, j));
                group[a.max(b) as usize] = a.min(b);
                fewer |= a != b;
            }
            if fewer {
                of.push((0..n as u32).map(|i| found(&mut group, i)).collect());
            }
        }
        let mut order: Vec<u32> = (0..n as u32).collect();
        let (z, of) = (&z, &of);
        let coarse_first = |i: u32| of.iter().rev().map(move |of| z[of[i as usize] as usize]);
        order.sort_by(|&i, &j| coarse_first(i).cmp(coarse_first(j)));
        let mut rank = vec![0; n];
        for (s, &i) in order.iter().enumerate() {
            rank[i as usize] = s as u32;
        }
        let levels: Vec<Vec<usize>> = of
            .iter()
            .map(|of| (0..=n).filter(|&s| s == 0 || s == n || of[order[s] as usize] != of[order[s - 1] as usize]).collect())
            .collect();
        let across = |[a, b]: [u32; 2]| {
            of.iter().filter(|of| a.max(b) as usize >= n || of[order[a as usize] as usize] != of[order[b as usize] as usize]).count() as u8
        };
        let mut body: Vec<Body> = order.iter().map(|&i| self.body[i as usize]).collect();
        let mut mass: Vec<f64> = order.iter().map(|&i| self.cells[i as usize].mass).collect();
        let bears = |i: &u32| self.cells[*i as usize].material;
        let bears = order.iter().map(bears).map(|m| m.tension.min(m.compression).min(m.shear) * h * h).collect();
        let (mut asleep, mut slot_of) = (Vec::new(), FastMap::default());
        let mut slot = |s: Site| match s {
            Site::Awake(i) => rank[i as usize],
            Site::Asleep(site) => *slot_of.entry(site).or_insert_with(|| {
                body.push(self.still(site));
                mass.push(f64::INFINITY);
                asleep.push(site);
                (body.len() - 1) as u32
            }),
        };
        // The springs' cells and their laws: each bond's, then each pair of cells not held on to each other that may touch.
        let mut pairs: Vec<([u32; 2], Option<Material>)> = Vec::new();
        for b in &self.bonds {
            pairs.push((b.at.map(&mut slot), None));
        }
        let bonded: FastSet<[u32; 2]> = pairs.iter().map(|&([a, b], _)| [a.min(b), a.max(b)]).collect();
        // Cells awake by the box two cells across their middle is in: two that may touch are in boxes side by side.
        let in_box = |x: V3| x.map(|v| (v / (2.0 * h)).floor() as i64);
        let mut boxes: FastMap<[i64; 3], Vec<u32>> = FastMap::default();
        for (i, b) in self.body.iter().enumerate() {
            boxes.entry(in_box(b.x)).or_default().push(i as u32);
        }
        for (i, b) in self.body.iter().enumerate() {
            let near = |o: &Body| len(sub(o.x, b.x)) < h + 2.0 * reach;
            let mut others: Vec<(Site, Material)> = Vec::new();
            let in_boxes = std::iter::once(in_box(b.x)).chain(about(in_box(b.x))).flat_map(|b| boxes.get(&b)).flatten();
            others.extend(
                in_boxes
                    .filter(|&&j| j > i as u32 && near(&self.body[j as usize]))
                    .map(|&j| (Site::Awake(j), self.cells[j as usize].material)),
            );
            // Cells asleep lie at their sites, so those that may touch are a site away.
            let here = b.x.map(|v| (v / h).floor() as i64);
            for site in std::iter::once(here).chain(about(here)) {
                if !self.at.contains_key(&site)
                    && let Some(m) = lattice.asleep(site)
                    && near(&self.still(site))
                {
                    others.push((Site::Asleep(site), m));
                }
            }
            for (other, material) in others {
                let at = [rank[i], slot(other)];
                if !bonded.contains(&[at[0].min(at[1]), at[0].max(at[1])]) {
                    pairs.push((at, Some(self.cells[i].material.meet(material))));
                }
            }
        }
        let mut springs: Vec<Spring> = pairs
            .into_iter()
            .enumerate()
            .map(|(k, (at, touching))| {
                let law = match touching {
                    None => Law::Bond(k as u32, self.stiffness(&self.bonds[k])),
                    Some(m) => Law::Touch(self.touch(m)),
                };
                Spring { at, law, across: across(at), pull: Pull::default() }
            })
            .collect();
        springs.sort_by_key(|s| s.at[0].min(s.at[1]));
        // Each cell awake's springs, and which end of each it is.
        let mut start = vec![0; n + 1];
        for &i in springs.iter().flat_map(|s| &s.at).filter(|&&i| (i as usize) < n) {
            start[i as usize + 1] += 1;
        }
        for i in 0..n {
            start[i + 1] += start[i];
        }
        let mut ends = vec![(0, 0); start[n]];
        let mut next = start.clone();
        for (k, s) in springs.iter().enumerate() {
            for (end, &i) in s.at.iter().enumerate().filter(|&(_, &i)| (i as usize) < n) {
                ends[next[i as usize]] = (k as u32, end);
                next[i as usize] += 1;
            }
        }
        Frame { body, mass, bears, order, asleep, springs, start, ends, levels }
    }

    /**
     * A step of time, FRAME at most and as long as moves nothing more than
     * REACH of a cell: the cells carried, then the rounds, worked on
     * threads, as the head of this file has them. Bonds past their
     * strength as the step ends break. Then matter moves to the next
     * site, and what is at rest falls asleep, and is given back.
     */
    pub fn step(&mut self, lattice: &mut dyn Lattice) -> Vec<Cell<T>> {
        if self.cells.is_empty() {
            return Vec::new();
        }
        let fastest = self.body.iter().map(|b| len(b.v) + len(b.w) * self.h).fold(0.0, f64::max);
        let dt = FRAME.min(REACH * self.h / fastest.max(1e-9));
        let mut frame = self.frame_of(lattice, REACH * self.h);
        let (n, h, bonds, levels) = (self.cells.len(), self.h, &self.bonds, &frame.levels);
        let carried = carried(&frame.body, &frame.mass, levels, h, dt);
        let (mut body, mut springs) = (carried.clone(), std::mem::take(&mut frame.springs));
        let round = Round { frame: &frame, carried: &carried, h, dt };
        let count = springs.len();
        let threads = self.threads.min(count / SPRINGS_A_THREAD).max(1);
        let (cells, pulls) = (Shared::new(&mut body), Shared::new(&mut springs));
        let unsettled: Vec<AtomicU64> = (0..threads).map(|_| AtomicU64::new(0)).collect();
        // Every thread goes over the levels as often: till none found much unbalanced.
        let cycles = crew::together(threads, |t, barrier| {
            // Each spring across the groups of `level`, from its cells as they would be: one within a group moves none of that level.
            let pull = |level: usize| {
                // SAFETY: in this phase the cells are only read, and each thread writes its own springs.
                let (body, springs) = unsafe { (cells.all(), pulls.part(crew::part(count, t, threads))) };
                for s in springs.iter_mut().filter(|s| usize::from(s.across) > level) {
                    s.pull = match s.law {
                        Law::Bond(b, stiff) => Self::strained(&bonds[b as usize], &stiff, s.at, body, dt),
                        Law::Touch(touch) => Self::touched(h, &touch, s.at, body, dt),
                    };
                }
            };
            let mut cycle = 0;
            loop {
                let mut worst = 0.0;
                for (level, from) in levels.iter().enumerate().rev() {
                    pull(level);
                    barrier.wait();
                    let groups = crew::part(from.len() - 1, t, threads);
                    let first = from[groups.start];
                    // SAFETY: in this phase the springs are only read, and each thread writes its own groups' cells.
                    let (springs, body) = unsafe { (pulls.all(), cells.part(first..from[groups.end])) };
                    for g in groups {
                        worst = f64::max(worst, round.settle(level, from[g], &mut body[from[g] - first..from[g + 1] - first], springs));
                    }
                    barrier.wait();
                }
                unsettled[t].store(worst.to_bits(), Ordering::Release);
                barrier.wait();
                cycle += 1;
                if cycle == MOST || unsettled.iter().all(|u| f64::from_bits(u.load(Ordering::Acquire)) < TOLERANCE) {
                    // Every spring, as the step ends.
                    pull(0);
                    break cycle;
                }
            }
        })[0];
        for s in &springs {
            if let Law::Bond(b, _) = s.law
                && s.pull.used > 1.0
            {
                self.bonds[b as usize].area = 0.0;
                self.broke += 1;
            }
            self.waking.extend(s.at.into_iter().filter(|&i| i as usize >= n && s.pull.used > WAKE).map(|i| frame.asleep[i as usize - n]));
        }
        self.bonds.retain(|b| b.area > 0.0);
        for (&i, b) in frame.order.iter().zip(&body) {
            self.body[i as usize] = *b;
        }
        self.rounds += cycles * levels.len() + 1;
        self.time += dt;
        for i in 0..n {
            let b = &self.body[i];
            let speed = len(b.v) + len(b.w) * self.h / 2.0;
            self.slow[i] = if speed < SLOW { self.slow[i] + dt } else { 0.0 };
        }
        self.hops(lattice);
        self.hold_on();
        let rested = |i: usize| self.slow[i] >= REST;
        let gone: Vec<bool> =
            (0..n).map(|i| rested(i) && about(self.cells[i].site).all(|s| self.at.get(&s).is_none_or(|&j| rested(j as usize)))).collect();
        if gone.contains(&true) { self.remove(&gone) } else { Vec::new() }
    }

    /** A cell more than HOP of a cell off its site moves across the face it is past, to a site that holds nothing. */
    fn hops(&mut self, lattice: &mut dyn Lattice) {
        let mut hopped = true;
        while hopped {
            hopped = false;
            for i in 0..self.cells.len() {
                for a in 0..3 {
                    let from = self.cells[i].site;
                    let off = self.body[i].x[a] - self.site_middle(from)[a];
                    if off.abs() <= self.h * HOP {
                        continue;
                    }
                    let mut to = from;
                    to[a] += off.signum() as i64;
                    if self.at.contains_key(&to) || lattice.asleep(to).is_some() {
                        continue;
                    }
                    self.at.remove(&from);
                    self.at.insert(to, i as u32);
                    self.cells[i].site = to;
                    hopped = true;
                }
            }
        }
    }
}

/** Where site `s` is along a Z-order curve: sites near each other on it are near in space. */
fn z_order(s: [i64; 3]) -> u64 {
    let mut z = 0;
    for b in 0..21 {
        for (a, &v) in s.iter().enumerate() {
            z |= ((v.wrapping_add(1 << 20) as u64 >> b) & 1) << (3 * b + a);
        }
    }
    z
}

/** What a step's rounds read of it: the frame, its springs aside; the cells as carried; a cell's size, the step's length. */
struct Round<'a> {
    frame: &'a Frame,
    carried: &'a [Body],
    h: f64,
    dt: f64,
}

impl Round<'_> {
    /**
     * A round of one group of `level`, the cells `body` from slot `first`
     * on: it moves as one rigid body, about its middle, by what its
     * weight and the springs out of it leave unbalanced on it, held by its
     * mass and by those springs. It takes no spring softer than it is
     * over the move: then, were springs straight lines, it would stop
     * short of where it balances, never past it, and what the rounds
     * leave unsettled would move as if heavier, never faster. So a spring
     * to a cell awake is twice as stiff: that cell's group moves in the
     * round too, and is taken to come as far. And a contact apart that
     * the move would close holds, and the move is found again; one that
     * the move would open holds for the round. Gives what was unbalanced
     * on the group, of what its cells bear.
     */
    fn settle(&self, level: usize, first: usize, body: &mut [Body], springs: &[Spring]) -> f64 {
        let Round { frame: Frame { mass, bears, start, ends, order, .. }, carried, dt, h } = *self;
        let middle = middle(body, &mass[first..]);
        let (mut a, mut r, mut j): (M6, V6, [V3; 3]) = ([[0.0; 6]; 6], [0.0; 6], [[0.0; 3]; 3]);
        let (mut apart, mut borne) = (Vec::new(), 0.0);
        for (k, b) in body.iter().enumerate() {
            let i = first + k;
            let (m, arm) = (mass[i], sub(b.x, middle));
            let own = m * h * h / 6.0;
            let dv = scale(sub(carried[i].v, b.v), m);
            let dw = add(scale(sub(carried[i].w, b.w), own), cross(arm, dv));
            for c in 0..3 {
                r[c] += dv[c] + dt * m * GRAVITY[c];
                r[3 + c] += dw[c];
                a[c][c] += m;
            }
            turning(&mut j, arm, m, own);
            borne += bears[i];
            // Its springs out of the group: each pulls its first cell as it says, its second the opposite way.
            for &(s, end) in &ends[start[i]..start[i + 1]] {
                let s = &springs[s as usize];
                if usize::from(s.across) > level {
                    let (arm, by) = (sub(s.pull.p, middle), if end == 0 { dt } else { -dt });
                    let both = if (s.at[1 - end] as usize) < order.len() { 2.0 } else { 1.0 };
                    if s.pull.gap > 0.0 {
                        apart.push((&s.pull, arm, by, both));
                    } else {
                        pulled(&mut a, &mut r, &s.pull, arm, by, both);
                    }
                }
            }
        }
        for c in 0..3 {
            for d in 0..3 {
                a[3 + c][3 + d] += j[c][d];
            }
        }
        let unbalanced = len([r[0], r[1], r[2]]).max(len([r[3], r[4], r[5]]) / h) / dt;
        let moved = loop {
            let d = solve(a, r);
            let (dv, dw) = ([d[0], d[1], d[2]], [d[3], d[4], d[5]]);
            // Contacts apart that the move would close: they hold too, and it is found again.
            let before = apart.len();
            apart.retain(|&(pull, arm, by, both): &(&Pull, V3, f64, f64)| {
                let closed = pull.gap < -by * both * dot(pull.n, add(dv, cross(dw, arm)));
                if closed {
                    pulled(&mut a, &mut r, pull, arm, by, both);
                }
                !closed
            });
            if apart.len() == before {
                break (dv, dw);
            }
        };
        for (k, b) in body.iter_mut().enumerate() {
            let at = &carried[first + k];
            b.v = add(b.v, add(moved.0, cross(moved.1, sub(b.x, middle))));
            b.w = add(b.w, moved.1);
            b.x = add(at.x, scale(sub(b.v, at.v), dt));
            b.q = normal(qmul(exp(scale(sub(b.w, at.w), dt)), at.q));
            b.turn = matrix(b.q);
        }
        unbalanced / borne
    }
}

/** The group `i` is of, in `group`, where each is of itself or of one of a lower number. */
fn found(group: &mut [u32], mut i: u32) -> u32 {
    while group[i as usize] != i {
        group[i as usize] = group[group[i as usize] as usize];
        i = group[i as usize];
    }
    i
}

/**
 * Adds to `a` how a spring resists the motion of a body it holds at `arm`
 * from its middle: stiff along `n` and across it, in bending and in
 * torsion, as `k` has them.
 */
fn resist(a: &mut M6, arm: V3, n: V3, [along, across, bend, twist]: [f64; 4]) {
    let turn = cross(arm, n);
    let both = [n[0], n[1], n[2], turn[0], turn[1], turn[2]];
    let skew = [[0.0, -arm[2], arm[1]], [arm[2], 0.0, -arm[0]], [-arm[1], arm[0], 0.0]];
    for i in 0..6 {
        for j in 0..6 {
            a[i][j] += (along - across) * both[i] * both[j];
        }
    }
    for i in 0..3 {
        a[i][i] += across;
        a[3 + i][3 + i] += across * dot(arm, arm) + bend;
        for j in 0..3 {
            a[i][3 + j] -= across * skew[i][j];
            a[3 + i][j] += across * skew[i][j];
            a[3 + i][3 + j] += (twist - bend) * n[i] * n[j] - across * arm[i] * arm[j];
        }
    }
}

/**
 * Adds to `r` what `pull` does in a step to a body it holds at `arm` from
 * its middle, `by` the step, or less that for its second cell; and to `a`
 * how it holds the body against moving, `both` times over.
 */
fn pulled(a: &mut M6, r: &mut V6, pull: &Pull, arm: V3, by: f64, both: f64) {
    let f = scale(pull.f, by);
    let t = add(cross(arm, f), scale(pull.m, by));
    for c in 0..3 {
        r[c] += f[c];
        r[3 + c] += t[c];
    }
    resist(a, arm, pull.n, pull.k.map(|k| k * by.abs() * both));
}

/** The middle of `cells`, by their masses. */
fn middle(cells: &[Body], mass: &[f64]) -> V3 {
    let (at, all) = cells.iter().zip(mass).fold(([0.0; 3], 0.0), |(at, all), (b, m)| (add(at, scale(b.x, *m)), all + m));
    scale(at, 1.0 / all)
}

/** Adds to `j` how a mass `m` at `arm` from a body's middle, itself `own` hard to turn, holds the body against turning. */
fn turning(j: &mut [V3; 3], arm: V3, m: f64, own: f64) {
    for c in 0..3 {
        j[c][c] += own + m * dot(arm, arm);
        for d in 0..3 {
            j[c][d] -= m * arm[c] * arm[d];
        }
    }
}

/**
 * The cells as they would be `dt` on, were nothing to hold them but their
 * groups: each group, coarse to fine, moves as one rigid body by the
 * momentum its cells have left, and turns by their angular momentum,
 * keeping both, exactly; what is left then is its finer groups', the
 * last of them the cells themselves. So what turns as a whole is carried
 * round whole, and not each cell along a line of its own, which would
 * strain it by its turn squared, each step.
 */
fn carried(body: &[Body], mass: &[f64], levels: &[Vec<usize>], h: f64, dt: f64) -> Vec<Body> {
    let mut to = body.to_vec();
    let mut left: Vec<[V3; 2]> = levels[0].windows(2).map(|g| [body[g[0]].v, body[g[0]].w]).collect();
    for b in &mut to[..left.len()] {
        (b.v, b.w) = ([0.0; 3], [0.0; 3]);
    }
    for from in levels.iter().rev() {
        for g in from.windows(2) {
            let middle = middle(&to[g[0]..g[1]], &mass[g[0]..]);
            let (mut p, mut l, mut j) = ([0.0; 3], [0.0; 3], [[0.0; 3]; 3]);
            for i in g[0]..g[1] {
                let (arm, own) = (sub(to[i].x, middle), mass[i] * h * h / 6.0);
                let moving = scale(left[i][0], mass[i]);
                p = add(p, moving);
                l = add(l, add(cross(arm, moving), scale(left[i][1], own)));
                turning(&mut j, arm, mass[i], own);
            }
            let (v, w) = (scale(p, 1.0 / mass[g[0]..g[1]].iter().sum::<f64>()), solve(j, l));
            let turn = exp(scale(w, dt));
            let by = matrix(turn);
            // As hard to turn as it was, turned: how fast it turns with the angular momentum it had.
            let after = times(&by, solve(j, times_t(&by, l)));
            for i in g[0]..g[1] {
                let arm = sub(to[i].x, middle);
                let turned = times(&by, arm);
                left[i] = [times(&by, sub(sub(left[i][0], v), cross(w, arm))), times(&by, sub(left[i][1], w))];
                let b = &mut to[i];
                b.x = add(add(middle, scale(v, dt)), turned);
                b.q = normal(qmul(turn, b.q));
                b.turn = matrix(b.q);
                b.v = add(b.v, add(v, cross(after, turned)));
                b.w = add(b.w, after);
            }
        }
    }
    to
}

/** `x` of `a x = b`, `a` symmetric and positive definite, by its Cholesky factor. */
fn solve<const N: usize>(mut a: [[f64; N]; N], mut b: [f64; N]) -> [f64; N] {
    for i in 0..N {
        for j in 0..=i {
            let rest = a[i][j] - (0..j).map(|k| a[i][k] * a[j][k]).sum::<f64>();
            a[i][j] = if i == j { rest.sqrt() } else { rest / a[j][j] };
        }
    }
    for i in 0..N {
        b[i] = (b[i] - (0..i).map(|k| a[i][k] * b[k]).sum::<f64>()) / a[i][i];
    }
    for i in (0..N).rev() {
        b[i] = (b[i] - (i + 1..N).map(|k| a[k][i] * b[k]).sum::<f64>()) / a[i][i];
    }
    b
}

fn add4(a: Q, b: Q) -> Q {
    std::array::from_fn(|k| a[k] + b[k])
}

/** `q`, or its negative, the same turn: whichever is nearer `to`. */
fn aligned(q: Q, to: Q) -> Q {
    if (0..4).map(|k| q[k] * to[k]).sum::<f64>() < 0.0 { q.map(|v| -v) } else { q }
}

mod crew;
#[cfg(test)]
mod tests;
