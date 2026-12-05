//! Mechanics on the voxels, by local rules (docs/mechanics.md): matter
//! that moves, bends and breaks, and never leaves the lattice. Every site holding matter is a
//! cell, a rigid cube; between two cells is a spring, a bond if they hold on
//! to each other, a contact if not, either acting half way between them.
//!
//! The cells are grouped as the octree has them, in one tree
//! (`Matter::gathered`): at each level, those of one cube that bonds join,
//! till a group is all that is joined. A group moves as one rigid body. Up
//! to some level a group is not looked into: a piece (`Matter::gather`),
//! rigid from step to step, its mass, middle and inertia its cells' summed;
//! a cell is the least piece. The bonds between two pieces across faces
//! one way are one beam between their middles, its section the flat patch
//! they hold on across (`Section`), a cell's own bond the least of those.
//! Contacts are not summed: a contact only pushes, so each stays its two
//! cells'.
//!
//! A step is implicit: where the pieces are at its end is where their
//! springs, as the pieces are then, leave nothing unbalanced on them. First
//! each group, coarse to fine, carries its pieces as one rigid body, exactly,
//! as nothing held it (`carried`). Then that end is found in rounds, of two
//! phases: each spring works out what it does from its pieces as they would
//! be; then each group of a level moves, as one rigid body, by what is
//! unbalanced on it (`Round::settle`). A round for each level, coarse to
//! fine, so what is large moves at once, and again till little is unbalanced.
//!
//! A step is as long as the world's most speed takes across a cell
//! (`Matter::dt`). Forces change momentum the step long, and momentum
//! carries matter for less of it the faster it is, never as far as a cell
//! (`Matter::carries`). So what cells may meet is kept from step to step
//! (`Meets`).

// Small matrices and vectors by index read as the algebra does.
#![allow(clippy::needless_range_loop)]

use std::sync::atomic::{AtomicU64, Ordering};

use cell::within;
pub use cell::{Cell, Lattice, Material, WOOD, about, faces};
use crew::Shared;
use lattice::{FastMap, FastSet, MOST_SPEED, opposite};

pub type V3 = [f64; 3];
type Q = [f64; 4];
type V6 = [f64; 6];
type M6 = [[f64; 6]; 6];

/** Up is +y, as the hosts keep it. */
const GRAVITY: V3 = [0.0, -9.81, 0.0];
/** Of every material: its Poisson's ratio. */
const NU: f64 = 0.3;
const FRICTION: f64 = 0.6;
/**
 * A step goes over the levels till what that finds unbalanced on each
 * group is less than TOLERANCE of what its cells bear across a face, lest
 * a bond break by what the rounds left unsettled; MOST times at most.
 */
const TOLERANCE: f64 = 0.05;
const MOST: usize = 256;
/** Of a cell, how much farther than a cell is carried what pushes it may move it in a step: what it may meet is looked for as far. */
const SLACK: f64 = 0.1;
/** Steps' moves the list of what cells may meet is made good for (`Meets`). */
const KEPT: f64 = 2.0;
/** Of what bends, how long its motion takes to die away, s: a bond holds against straining as against strain DAMPING s of it. */
const DAMPING: f64 = 0.3;
/** A piece slower than SLOW, m/s, as `moving` has it, for REST s, is at rest. */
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
/** `m j mᵀ`: `j`, of a frame, in the frame `m` turns that to. */
fn turned(m: &[V3; 3], j: &[V3; 3]) -> [V3; 3] {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|a| dot(j[a], m[c]) * m[r][a]).sum()))
}

/** A piece's matter: where its middle is, how it is turned, as a quaternion and as a matrix, and how it moves. */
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

/** Where a cell lies in its piece, and how it is turned, in the piece's own frame. */
#[derive(Clone, Copy, Debug)]
struct Pose {
    x: V3,
    q: Q,
}

/**
 * A piece's mass; how hard it is to turn about its middle, in its own
 * frame; how far from its middle it reaches; what its cells bear across a
 * face.
 */
#[derive(Clone, Copy, Debug)]
struct Solid {
    mass: f64,
    inertia: [V3; 3],
    reach: f64,
    bears: f64,
}

impl Solid {
    /** A cell alone: a cube `h` across, of `material`. */
    fn cube(mass: f64, h: f64, material: &Material) -> Solid {
        let own = mass * h * h / 6.0;
        let bears = material.tension.min(material.compression).min(material.shear) * h * h;
        Solid { mass, inertia: [[own, 0.0, 0.0], [0.0, own, 0.0], [0.0, 0.0, own]], reach: h, bears }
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
 * the first to the second in that frame; the material where they meet;
 * whether it holds still, or has let go.
 */
#[derive(Clone, Debug)]
struct Bond {
    at: [Site; 2],
    anchors: [Anchor; 2],
    n: V3,
    material: Material,
    holds: bool,
}

/**
 * A beam's section, the patch of faces its bonds hold on across, by its
 * moments, as a piece's matter is by its: its area, and its second
 * moments about its middle, in the beam's frame.
 */
#[derive(Clone, Copy, Debug)]
struct Section {
    area: f64,
    second: [V3; 3],
}

impl Section {
    /** A square of side `s` across `n`. */
    fn square(s: f64, n: V3) -> Section {
        let a = s * s;
        Section {
            area: a,
            second: std::array::from_fn(|r| std::array::from_fn(|c| a * a / 12.0 * (f64::from(u8::from(r == c)) - n[r] * n[c]))),
        }
    }

    /** `parts`, each with where its middle is, as one section. */
    fn sum(parts: impl Iterator<Item = (Section, V3)> + Clone) -> Section {
        let area: f64 = parts.clone().map(|(p, _)| p.area).sum();
        let middle = parts.clone().fold([0.0; 3], |m, (p, at)| add(m, scale(at, p.area / area)));
        let mut second = [[0.0; 3]; 3];
        for (p, at) in parts {
            let d = sub(at, middle);
            for r in 0..3 {
                for c in 0..3 {
                    second[r][c] += p.second[r][c] + p.area * d[r] * d[c];
                }
            }
        }
        Section { area, second }
    }
}

/**
 * The bonds between two pieces as one beam from middle to middle: its
 * pieces, one awake by its index, a cell asleep by its site; its
 * anchors, each the mean of its bonds' in that piece's frame: the
 * middle of the patch they hold on across, and their strain as a whole; the way from the first to the second; the
 * weakest of their materials; its length, as far as the middles are
 * apart; how stiff it is along and across, and against turning, in its
 * frame; and how far out along each axis it is strained most, bent: as
 * far as a rectangle of its section's moments reaches.
 */
struct Beam {
    at: [Site; 2],
    anchors: [Anchor; 2],
    n: V3,
    material: Material,
    length: f64,
    k: [f64; 2],
    turn: [V3; 3],
    reach: V3,
}

/** A contact's stiffness, and what it bears: pushed past WAKE of that, a cell asleep wakes. */
#[derive(Clone, Copy)]
struct Touch {
    k: f64,
    strength: f64,
}

/** What a spring is, for a step: a beam, or a contact, of the frame's. */
#[derive(Clone, Copy)]
enum Law {
    Bond(u32),
    Touch(u32),
}

/**
 * What a spring does, its pieces as they would be as the step ends: the
 * force on its first piece at `p`, and the moment on it; on its second, the
 * opposite of both. How it holds a piece against moving there: how much a
 * unit of speed changes them, along its axis `n` and across it, and how
 * much a unit of spin changes the moment (`turn`). The share of its
 * strength it uses. And of a contact,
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
    k: [f64; 2],
    turn: [V3; 3],
    gap: f64,
    used: f64,
}

/**
 * A spring between the pieces at two slots, by its law; the levels, from
 * the finest, at which its pieces are of two groups, where it pulls a group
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
 * What a step's rounds read and move. The pieces, by slot: those awake, then
 * the cells asleep that a spring reaches, as heavy as the world. The springs,
 * in the order of the lower slot of their two, so a thread's are of its
 * pieces mostly; and each piece awake's springs, by which end it is of each.
 */
struct Frame {
    body: Vec<Body>,
    mass: Vec<f64>,
    /** How hard each piece awake is to turn: in its own frame, then, in a step's rounds, as it is carried. */
    inertia: Vec<[V3; 3]>,
    /** What each piece awake's cells bear across a face. */
    bears: Vec<f64>,
    /** Of each slot asleep, from the first after those awake, its site. */
    asleep: Vec<[i64; 3]>,
    springs: Vec<Spring>,
    /** The contacts: each as stiff as it is, and where its two cells lie in their pieces. */
    touches: Vec<(Touch, [V3; 2])>,
    start: Vec<usize>,
    ends: Vec<(u32, usize)>,
}

/**
 * What the cells may meet, kept from step to step: each two cells of two
 * pieces, not held on to each other, the first awake, the second awake
 * or asleep, that may touch before either has moved farther than the list
 * is good for, and how stiff they are touching. Of each cell awake, where
 * it was when the list was made, and how far from there the list is good.
 */
#[derive(Default)]
struct Meets {
    pairs: Vec<(u32, Site, Touch)>,
    was: Vec<V3>,
    far: Vec<f64>,
}

fn face_to(a: [i64; 3], b: [i64; 3]) -> Option<usize> {
    faces(a).position(|s| s == b)
}

/** The face `way` is across, most nearly, of lattice's VOXEL_FACES. */
fn face_across(way: V3) -> usize {
    let axis = (0..3).max_by(|&a, &c| way[a].abs().total_cmp(&way[c].abs())).expect("an axis");
    2 * axis + usize::from(way[axis] > 0.0)
}

pub struct Matter<T> {
    h: f64,
    /** What is so: the cells awake, each by its site, and the bonds between them, and to cells asleep. */
    pub cells: Vec<Cell<T>>,
    at: FastMap<[i64; 3], u32>,
    bonds: Vec<Bond>,
    /**
     * What a step moves, made of that (`gathered`): the tree of groups.
     * Its levels, the finest first: of each, where each of its groups
     * starts among the pieces, and where the last ends; the finest's
     * groups are the pieces, in the order of the tree. Each piece's
     * matter, what it is as a solid, how many steps it has been slow; of each
     * cell, its piece, and where it lies in it; the beams, and of each
     * bond, its beam, none if it is within a piece. The level each site's
     * cells are gathered at; and whether cells or bonds have changed
     * since, so that this is to be made anew.
     */
    levels: Vec<Vec<usize>>,
    body: Vec<Body>,
    solid: Vec<Solid>,
    slow: Vec<u32>,
    of: Vec<u32>,
    pose: Vec<Pose>,
    beams: Vec<Beam>,
    beam_of: Vec<u32>,
    level: Box<dyn Fn([i64; 3]) -> u32 + Send>,
    stale: bool,
    /** What the cells may meet, till it is made anew (`meet`). */
    meets: Meets,
    /** Where the matter of cells that fell asleep lies, while any of it is awake: elsewhere a cell asleep lies at its site's middle. */
    still: FastMap<[i64; 3], Body>,
    waking: FastSet<[i64; 3]>,
    /** Steps taken. */
    pub steps: u64,
    /** Rounds worked; bonds broken. */
    pub rounds: usize,
    pub broke: usize,
    /** Threads a step's rounds are worked on, at most. */
    pub threads: usize,
}

impl<T> Matter<T> {
    pub fn new(unit: f64) -> Matter<T> {
        Matter {
            h: unit,
            cells: Vec::new(),
            at: FastMap::default(),
            bonds: Vec::new(),
            levels: vec![vec![0]],
            body: Vec::new(),
            solid: Vec::new(),
            slow: Vec::new(),
            of: Vec::new(),
            pose: Vec::new(),
            beams: Vec::new(),
            beam_of: Vec::new(),
            level: Box::new(|_| 0),
            stale: false,
            meets: Meets::default(),
            still: FastMap::default(),
            waking: FastSet::default(),
            steps: 0,
            rounds: 0,
            broke: 0,
            threads: crew::cores(),
        }
    }

    /**
     * Seconds a step is: as long as the most speed takes across a cell,
     * so cells twice the size are stepped half as often. What is told
     * of, cells asleep and hops, are as of a step.
     */
    pub fn dt(&self) -> f64 {
        self.h / MOST_SPEED
    }

    /** Seconds stepped. */
    pub fn time(&self) -> f64 {
        self.steps as f64 * self.dt()
    }

    pub fn awake(&self) -> bool {
        !self.cells.is_empty()
    }

    pub fn at(&self, site: [i64; 3]) -> Option<usize> {
        self.at.get(&site).map(|&i| i as usize)
    }

    fn site_middle(&self, s: [i64; 3]) -> V3 {
        s.map(|v| (v as f64 + 0.5) * self.h)
    }

    /** Where cell `i`'s matter is, metres. */
    pub fn middle(&self, i: usize) -> V3 {
        let b = &self.body[self.of[i] as usize];
        add(b.x, times(&b.turn, self.pose[i].x))
    }

    /** Cell `i`'s matter, as its piece has it: where it is, how it is turned, how it moves. */
    fn place(&self, i: usize) -> Body {
        let (b, p) = (&self.body[self.of[i] as usize], &self.pose[i]);
        let (arm, q) = (times(&b.turn, p.x), qmul(b.q, p.q));
        Body { x: add(b.x, arm), q, turn: matrix(q), v: add(b.v, cross(b.w, arm)), w: b.w }
    }

    /** Where the matter of the cell asleep at `site` lies, still. */
    fn still(&self, site: [i64; 3]) -> Body {
        self.still.get(&site).copied().unwrap_or_else(|| Body::at(self.site_middle(site), ID))
    }

    fn body_of(&self, s: Site) -> Body {
        match s {
            Site::Awake(i) => self.place(i as usize),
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
     * Wakes `cells`, asleep till now, at rest where their matter lies,
     * each a piece till they are gathered: held on where the lattice
     * says, to each other and to cells asleep; what held on to them
     * asleep holds on to them awake.
     */
    pub fn wake(&mut self, cells: Vec<Cell<T>>, lattice: &mut dyn Lattice) {
        let first = self.cells.len();
        for c in cells {
            assert!(self.at.insert(c.site, self.cells.len() as u32).is_none(), "{:?} awake already", c.site);
            self.of.push(self.body.len() as u32);
            self.pose.push(Pose { x: [0.0; 3], q: ID });
            self.body.push(self.still(c.site));
            self.solid.push(Solid::cube(c.mass, self.h, &c.material));
            self.slow.push(0);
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
                if lattice.joined(site, f) {
                    let bond = self.bond([Site::Awake(i as u32), other], self.cells[i].material.meet(material));
                    self.bonds.push(bond);
                }
            }
        }
        let at = &self.at;
        self.waking.retain(|s| !at.contains_key(s));
        self.stale = true;
        self.hold_on();
    }

    /** A bond between two cells at rest as they lie: anchored half way between them, in the frame half way between theirs. */
    fn bond(&self, at: [Site; 2], material: Material) -> Bond {
        let p = at.map(|s| self.body_of(s));
        let point = scale(add(p[0].x, p[1].x), 0.5);
        let frame = normal(add4(p[0].q, aligned(p[1].q, p[0].q)));
        let anchors = p.map(|p| Anchor { a: rot(conj(p.q), sub(point, p.x)), c: qmul(conj(p.q), frame) });
        let d = rot(conj(frame), sub(p[1].x, p[0].x));
        Bond { at, anchors, n: scale(d, 1.0 / len(d)), material, holds: true }
    }

    /**
     * Bonds at `sites` hold as the lattice says now; cells that bear
     * no longer fall asleep, and are given back.
     */
    pub fn changed(&mut self, sites: &FastSet<[i64; 3]>, lattice: &mut dyn Lattice) -> Vec<Cell<T>> {
        for k in 0..self.bonds.len() {
            let [a, c] = self.bonds[k].at.map(|s| self.site_of(s));
            // A bond not across a face of its cells' sites, as they have moved, holds as it did.
            if (sites.contains(&a) || sites.contains(&c))
                && let Some(f) = face_to(a, c)
            {
                self.bonds[k].holds = lattice.joined(a, f);
            }
        }
        self.bonds.retain(|b| b.holds);
        let gone: Vec<bool> = self.cells.iter().map(|c| !c.bears).collect();
        self.remove(&gone)
    }

    /** Puts the cells `gone` says to sleep where their matter lies: what held on to them holds on to them asleep. */
    fn remove(&mut self, gone: &[bool]) -> Vec<Cell<T>> {
        let mut index = vec![u32::MAX; self.cells.len()];
        for (kept, i) in (0..self.cells.len()).filter(|&i| !gone[i]).enumerate() {
            index[i] = kept as u32;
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
        let places: Vec<Body> = (0..self.cells.len()).map(|i| self.place(i)).collect();
        let mut taken = Vec::new();
        let all = std::mem::take(&mut self.cells).into_iter().zip(std::mem::take(&mut self.of)).zip(std::mem::take(&mut self.pose));
        for (i, ((c, of), pose)) in all.enumerate() {
            if gone[i] {
                self.still.insert(c.site, Body::at(places[i].x, places[i].q));
                taken.push(c);
            } else {
                self.cells.push(c);
                self.of.push(of);
                self.pose.push(pose);
            }
        }
        if self.cells.is_empty() {
            self.still.clear();
        }
        self.at = self.cells.iter().enumerate().map(|(i, c)| (c.site, i as u32)).collect();
        self.stale = true;
        self.hold_on();
        taken
    }

    /**
     * Has the cells gathered, from now on, at the level `level` gives for
     * their sites: 0, each by itself; coarser, with the others of its
     * group there, a group not looked into.
     */
    pub fn gather(&mut self, level: impl Fn([i64; 3]) -> u32 + Send + 'static) {
        self.level = Box::new(level);
        self.gathered();
    }

    /**
     * What a step moves, anew, of the cells and bonds as they are: the
     * tree of groups. A group of a level is the cells of one cube of the
     * octree there that bonds join, a cube twice as wide a level up, till
     * a group is all that is joined (`level_of`). A piece is the group at
     * the level its cells are gathered at, moving as its matter does now
     * and keeping its shape as its cells lie, strained or not: its mass,
     * its middle, its momentum and its angular momentum are its cells',
     * summed. The pieces are in the order of the tree, by a Z-order curve
     * within it, so a group at any level is a range of them, and a
     * thread's part of them is near each other. And the beams, one for
     * the bonds between each two pieces.
     */
    fn gathered(&mut self) {
        let n = self.cells.len();
        // Each bond between cells awake joins their groups at the level a cube first holds both: within a piece, the first of all.
        let mut joins: Vec<(u32, [u32; 2])> = Vec::new();
        for b in &self.bonds {
            if let [Site::Awake(i), Site::Awake(j)] = b.at {
                let [s, t] = [i, j].map(|i| self.cells[i as usize].site);
                let level = level_of(z_order(s), z_order(t));
                joins.push((if level <= (self.level)(s).min((self.level)(t)) { 0 } else { level }, [i, j]));
            }
        }
        joins.sort_by_key(|&(level, _)| level);
        let within = joins.partition_point(|&(level, _)| level == 0);
        // Of each cell, a cell of its group, level by level, the pieces first.
        let mut class: Vec<u32> = (0..n as u32).collect();
        let mut groups: Vec<Vec<u32>> = Vec::new();
        for joined in std::iter::once(&joins[..within]).chain(joins[within..].chunk_by(|a, b| a.0 == b.0)) {
            let mut fewer = groups.is_empty();
            for &(_, [i, j]) in joined {
                let (a, b) = (found(&mut class, i), found(&mut class, j));
                class[a.max(b) as usize] = a.min(b);
                fewer |= a != b;
            }
            if fewer {
                groups.push((0..n as u32).map(|i| found(&mut class, i)).collect());
            }
        }
        let z: Vec<u64> = self.cells.iter().map(|c| z_order(c.site)).collect();
        let (z, groups) = (&z, &groups);
        let coarse_first = |i: u32| groups.iter().rev().map(move |of| z[of[i as usize] as usize]);
        let mut order: Vec<u32> = (0..n as u32).filter(|&i| groups[0][i as usize] == i).collect();
        order.sort_by(|&i, &j| coarse_first(i).cmp(coarse_first(j)));
        let pieces = order.len();
        self.levels = groups
            .iter()
            .map(|of| (0..=pieces).filter(|&s| s == 0 || s == pieces || of[order[s] as usize] != of[order[s - 1] as usize]).collect())
            .collect();
        let mut rank = vec![0; n];
        for (s, &i) in order.iter().enumerate() {
            rank[i as usize] = s as u32;
        }
        let places: Vec<Body> = (0..n).map(|i| self.place(i)).collect();
        let slow: Vec<u32> = self.of.iter().map(|&p| self.slow[p as usize]).collect();
        let mut members: Vec<Vec<usize>> = vec![Vec::new(); pieces];
        for i in 0..n {
            self.of[i] = rank[groups[0][i] as usize];
            members[self.of[i] as usize].push(i);
        }
        (self.body, self.solid, self.slow) = (Vec::new(), Vec::new(), Vec::new());
        for cells in members {
            self.slow.push(cells.iter().map(|&i| slow[i]).min().expect("a cell"));
            let mass: f64 = cells.iter().map(|&i| self.cells[i].mass).sum();
            let mean =
                |of: &dyn Fn(&Body) -> V3| cells.iter().fold([0.0; 3], |m, &i| add(m, scale(of(&places[i]), self.cells[i].mass / mass)));
            let (x, v) = (mean(&|b| b.x), mean(&|b| b.v));
            let (mut inertia, mut l, mut reach, mut bears) = ([[0.0; 3]; 3], [0.0; 3], 0.0, 0.0);
            for &i in &cells {
                let (m, arm) = (self.cells[i].mass, sub(places[i].x, x));
                let own = Solid::cube(m, self.h, &self.cells[i].material);
                l = add(l, add(cross(arm, scale(places[i].v, m)), times(&own.inertia, places[i].w)));
                turning(&mut inertia, arm, m, &own.inertia);
                reach = f64::max(reach, len(arm) + self.h);
                bears += own.bears;
                self.pose[i] = Pose { x: arm, q: places[i].q };
            }
            self.body.push(Body { v, w: solve(inertia, l), ..Body::at(x, ID) });
            self.solid.push(Solid { mass, inertia, reach, bears });
        }
        self.span();
        self.stale = false;
        self.meets = Meets::default();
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
            let x = b.at.map(|s| match s {
                Site::Awake(i) => self.middle(i as usize),
                Site::Asleep(s) => self.still(s).x,
            });
            for (k, s) in b.at.iter().enumerate() {
                if let Site::Awake(i) = *s {
                    holds[i as usize] |= 1 << face_across(sub(x[1 - k], x[k]));
                }
            }
        }
        for (c, h) in self.cells.iter_mut().zip(holds) {
            c.holds = h;
        }
    }

    /** A contact of `material`: as stiff as a bond along; it bears what a face does in compression or, held against sliding, in shear. */
    fn touch(&self, material: Material) -> Touch {
        Touch { k: material.e * self.h, strength: material.compression.min(material.shear / FRICTION) * self.h * self.h }
    }

    /**
     * The beams: one for the bonds between each two pieces across faces
     * one way, so its section is a flat patch, however the pieces'
     * cells have come to lie.
     */
    fn span(&mut self) {
        let piece = |s: Site| match s {
            Site::Awake(i) => Site::Awake(self.of[i as usize]),
            asleep => asleep,
        };
        let mut between: FastMap<([Site; 2], usize), u32> = FastMap::default();
        let mut ends: Vec<[Site; 2]> = Vec::new();
        let mut bonds: Vec<(u32, usize, bool)> = Vec::new();
        self.beam_of = vec![u32::MAX; self.bonds.len()];
        for (k, b) in self.bonds.iter().enumerate() {
            let (at, face) = (b.at.map(piece), face_across(b.n));
            if at[0] == at[1] {
                continue;
            }
            let (beam, turned) = match between.get(&([at[1], at[0]], opposite(face))) {
                Some(&beam) => (beam, true),
                None => {
                    let beam = *between.entry((at, face)).or_insert_with(|| {
                        ends.push(at);
                        (ends.len() - 1) as u32
                    });
                    (beam, false)
                }
            };
            bonds.push((beam, k, turned));
            self.beam_of[k] = beam;
        }
        bonds.sort_unstable();
        self.beams = bonds.chunk_by(|a, b| a.0 == b.0).map(|b| self.beam(ends[b[0].0 as usize], b)).collect();
    }

    /**
     * The bonds `bonds` (each's beam, itself, and whether its second cell
     * is of the first piece), all there are between the two pieces `at`
     * across faces one way, as one beam: anchored at the mean of their
     * anchors, each a face where it is anchored, as far across its way
     * from there; as long as the pieces' middles are apart along it, a
     * cell at least.
     */
    fn beam(&self, at: [Site; 2], bonds: &[(u32, usize, bool)]) -> Beam {
        // A bond's anchors in its pieces' frames, the first piece's first, and its way.
        let held = |&(_, k, turned): &(u32, usize, bool)| {
            let b = &self.bonds[k];
            let mut anchors: [Anchor; 2] = std::array::from_fn(|e| match b.at[e] {
                Site::Awake(i) => {
                    let p = &self.pose[i as usize];
                    Anchor { a: add(p.x, rot(p.q, b.anchors[e].a)), c: qmul(p.q, b.anchors[e].c) }
                }
                Site::Asleep(_) => b.anchors[e],
            });
            if turned {
                anchors.swap(0, 1);
            }
            (anchors, if turned { scale(b.n, -1.0) } else { b.n })
        };
        let (first, n) = held(&bonds[0]);
        let share = 1.0 / bonds.len() as f64;
        let anchors: [Anchor; 2] = std::array::from_fn(|e| {
            let (a, c) = bonds.iter().map(held).fold(([0.0; 3], [0.0; 4]), |(a, c), (anchors, _)| {
                (add(a, scale(anchors[e].a, share)), add4(c, aligned(anchors[e].c, first[e].c)))
            });
            Anchor { a, c: normal(c) }
        });
        let from = matrix(conj(anchors[0].c));
        let across = |v: V3| sub(v, scale(n, dot(v, n)));
        let squares = bonds.iter().map(held).map(|(a, _)| (Section::square(self.h, n), across(times(&from, sub(a[0].a, anchors[0].a)))));
        let Section { area, second } = Section::sum(squares);
        let [from, to] = anchors.map(|f| rot(conj(f.c), f.a));
        let length = dot(n, sub(from, to)).max(self.h);
        let material = bonds.iter().map(|&(_, k, _)| self.bonds[k].material).reduce(Material::meet).expect("a bond");
        let (e, g) = (material.e, material.e / (2.0 * (1.0 + NU)));
        // Bent about an axis, it is as stiff as its second moment across that axis; twisted, as both across `n`.
        let polar = second[0][0] + second[1][1] + second[2][2];
        let turn = std::array::from_fn(|r| {
            std::array::from_fn(|c| {
                let (same, along) = (f64::from(u8::from(r == c)), n[r] * n[c]);
                (e * (polar * (same - along) - second[r][c]) + g * polar * along) / length
            })
        });
        let reach = std::array::from_fn(|c| (3.0 * second[c][c] / area).sqrt());
        Beam { at, anchors, n, material, length, k: [e, g].map(|k| k * area / length), turn, reach }
    }

    /**
     * Beam `b`, its pieces as `body` has them at `at`, moving `slowed` as
     * fast as their momentum has it: what it does to them after a step of
     * `dt`, at the point half way between its anchors, and the share of
     * its strength it uses. The gap between its anchors and
     * the turn between their frames, each in the frame half way between,
     * are as small as matter bears, so taken to first order.
     */
    fn strained(b: &Beam, at: [u32; 2], body: &[Body], slowed: [f64; 2], dt: f64) -> Pull {
        let p = at.map(|k| &body[k as usize]);
        let arm: [V3; 2] = std::array::from_fn(|k| times(&p[k].turn, b.anchors[k].a));
        let f: [Q; 2] = std::array::from_fn(|k| qmul(p[k].q, b.anchors[k].c));
        let f1 = aligned(f[1], f[0]);
        let turn = qmul(conj(f[0]), f1);
        let to = matrix(normal(add4(f[0], f1)));
        let theta = scale([turn[1], turn[2], turn[3]], 2.0);
        let velocity = |k: usize| scale(add(p[k].v, cross(p[k].w, arm[k])), slowed[k]);
        let ends = [add(p[0].x, arm[0]), add(p[1].x, arm[1])];
        let gap = times_t(&to, sub(ends[1], ends[0]));
        let speed = times_t(&to, sub(velocity(1), velocity(0)));
        let spin = times_t(&to, sub(scale(p[1].w, slowed[1]), scale(p[0].w, slowed[0])));
        let n = b.n;
        let split = |v: V3| {
            let along = dot(v, n);
            (along, sub(v, scale(n, along)))
        };
        let ((along, slide), (along_v, slide_v)) = (split(gap), split(speed));
        let held = |x: V3, rate: V3| add(x, scale(rate, DAMPING));
        let force = times(&to, add(scale(n, b.k[0] * (along + DAMPING * along_v)), scale(held(slide, slide_v), b.k[1])));
        let moment = times(&to, times(&b.turn, held(theta, spin)));
        // Its stresses, as beam theory has them at the face: pulled or pushed, and bent, where its section reaches farthest;
        // slid, at its middle, half as much again as the mean; twisted, as far out.
        let (mat, l) = (&b.material, b.length);
        let (e, g) = (mat.e, mat.e / (2.0 * (1.0 + NU)));
        let bending = cross(n, theta);
        let bent = e / l * (0..3).map(|c| bending[c].abs() * b.reach[c]).sum::<f64>();
        let pull = e * along / l;
        let shear = g / l * (1.5 * len(slide) + dot(theta, n).abs() * len(b.reach));
        let used = ((pull + bent) / mat.tension).max((bent - pull) / mat.compression).max(shear / mat.shear);
        Pull {
            f: force,
            m: moment,
            p: scale(add(ends[0], ends[1]), 0.5),
            n: times(&to, n),
            k: b.k.map(|k| k * (dt + DAMPING)),
            turn: turned(&to, &b.turn).map(|row| scale(row, dt + DAMPING)),
            gap: 0.0,
            used,
        }
    }

    /**
     * Two cells, at `arms` in their pieces as `body` has those after a
     * step of `dt`, moving `slowed` as fast as their momentum has it, as
     * balls a cell across, at the point half way between
     * them: how far apart they are, less than nothing where they overlap;
     * the force on the first there, as their overlap pushes it apart, or,
     * apart, as they would pull were they held from where they meet; held
     * against sliding in the step as far as friction lets it; and the
     * share of what it bears that the push is.
     */
    fn touched(h: f64, (t, arms): &(Touch, [V3; 2]), at: [u32; 2], body: &[Body], slowed: [f64; 2], dt: f64) -> Pull {
        let [p, o] = at.map(|k| &body[k as usize]);
        let d = sub(add(p.x, times(&p.turn, arms[0])), add(o.x, times(&o.turn, arms[1])));
        let l = len(d).max(1e-12);
        let (n, deep) = (scale(d, 1.0 / l), h - l);
        let meet = add(add(o.x, times(&o.turn, arms[1])), scale(d, 0.5));
        // Held against sliding as a spring holds what slid in the step, as far as friction lets it;
        // past that it slides, and is held, to a round, as by the softer spring that would hold it as hard.
        let moving = |b: &Body, slowed: f64| scale(add(b.v, cross(b.w, sub(meet, b.x))), slowed);
        let rel = sub(moving(p, slowed[0]), moving(o, slowed[1]));
        let slid = sub(rel, scale(n, dot(rel, n)));
        let hold = (t.k * dt).min(FRICTION * t.k * deep.max(0.0) / len(slid).max(1e-300));
        let f = sub(scale(n, t.k * deep), scale(slid, hold));
        Pull { f, m: [0.0; 3], p: meet, n, k: [t.k * dt, hold], turn: [[0.0; 3]; 3], gap: -deep, used: t.k * deep / t.strength }
    }

    /** How fast the fastest of piece `p`'s matter is, by its momentum. */
    fn speed(&self, p: usize) -> f64 {
        len(self.body[p].v) + len(self.body[p].w) * self.solid[p].reach
    }

    /** Where each cell's matter is, and how far it may move in a step: as far as its piece is carried for `carry`, less than a cell, and SLACK more. */
    fn reaches(&self, carry: &[f64]) -> (Vec<V3>, Vec<f64>) {
        let moves = |p: usize| self.speed(p) * carry[p] + SLACK * self.h;
        (0..self.cells.len()).map(|i| (self.middle(i), moves(self.of[i] as usize))).unzip()
    }

    /**
     * Makes the list of what the cells may meet anew, unless it is good
     * still: no cell at `places`, moving as far as `moves` has it this
     * step, would be farther from where it was than the list is good for.
     * It is made good for KEPT such moves of each: what is at rest keeps
     * its list, and none is for farther than a few cells, by the law.
     */
    fn meet(&mut self, lattice: &mut dyn Lattice, places: &[V3], moves: &[f64]) {
        let (h, kept) = (self.h, &self.meets);
        if kept.was.len() == places.len() && (0..places.len()).all(|i| len(sub(places[i], kept.was[i])) + moves[i] <= kept.far[i]) {
            return;
        }
        let far: Vec<f64> = moves.iter().map(|m| KEPT * m).collect();
        let bonded: FastSet<[Site; 2]> = self.bonds.iter().flat_map(|b| [b.at, [b.at[1], b.at[0]]]).collect();
        // Cells awake by the box two cells across their middle is in.
        let in_box = |x: V3| x.map(|v| (v / (2.0 * h)).floor() as i64);
        let mut boxes: FastMap<[i64; 3], Vec<u32>> = FastMap::default();
        for (i, b) in places.iter().enumerate() {
            boxes.entry(in_box(*b)).or_default().push(i as u32);
        }
        let mut pairs = Vec::new();
        for (i, b) in places.iter().enumerate() {
            let me = Site::Awake(i as u32);
            let near = |o: V3, moved: f64| len(sub(o, *b)) < h + far[i] + moved;
            // Of two awake, the one the list is good farther for looks for the other, as far as two such may be apart.
            let out = ((h + 2.0 * far[i]) / (2.0 * h)).ceil() as i64;
            for &j in within(in_box(*b), out).flat_map(|b| boxes.get(&b)).flatten() {
                let (k, other) = (j as usize, Site::Awake(j));
                if (far[k], k) < (far[i], i) && self.of[k] != self.of[i] && near(places[k], far[k]) && !bonded.contains(&[me, other]) {
                    pairs.push((i as u32, other, self.touch(self.cells[i].material.meet(self.cells[k].material))));
                }
            }
            // Cells asleep lie at their sites, and hold still.
            let out = (0.5 + far[i] / h).ceil() as i64;
            for site in within(b.map(|v| (v / h).floor() as i64), out) {
                let other = Site::Asleep(site);
                if !self.at.contains_key(&site)
                    && let Some(m) = lattice.asleep(site)
                    && near(self.still(site).x, 0.0)
                    && !bonded.contains(&[me, other])
                {
                    pairs.push((i as u32, other, self.touch(self.cells[i].material.meet(m))));
                }
            }
        }
        self.meets = Meets { pairs, was: places.to_vec(), far };
    }

    /**
     * What a step's rounds read, as the pieces are now: the pieces by slot;
     * the springs, a beam for the bonds between each two pieces, and a
     * contact for each two cells that may meet (`Meets`), near enough to
     * touch in the step, their matter at `places` and each moving as far
     * as `moves` has it; of each spring, at how many levels, from the
     * finest, its pieces are of two groups.
     */
    fn frame_of(&self, places: &[V3], moves: &[f64]) -> Frame {
        let (n, h) = (self.body.len(), self.h);
        let group = |from: &[usize], piece: u32| from.partition_point(|&first| first <= piece as usize);
        let across =
            |[a, b]: [u32; 2]| self.levels.iter().filter(|from| a.max(b) as usize >= n || group(from, a) != group(from, b)).count() as u8;
        let mut body = self.body.clone();
        let mut mass: Vec<f64> = self.solid.iter().map(|s| s.mass).collect();
        let inertia = self.solid.iter().map(|s| s.inertia).collect();
        let bears = self.solid.iter().map(|s| s.bears).collect();
        let (mut asleep, mut slot_of) = (Vec::new(), FastMap::default());
        // A piece's slot, or a cell asleep's.
        let mut slot = |s: Site| match s {
            Site::Awake(i) => i,
            Site::Asleep(site) => *slot_of.entry(site).or_insert_with(|| {
                body.push(self.still(site));
                mass.push(f64::INFINITY);
                asleep.push(site);
                (body.len() - 1) as u32
            }),
        };
        // The springs' pieces and their laws: a beam for the bonds between each two, then a contact for each two cells that may touch.
        let mut pairs: Vec<([u32; 2], Law)> = Vec::new();
        for (k, b) in self.beams.iter().enumerate() {
            pairs.push((b.at.map(&mut slot), Law::Bond(k as u32)));
        }
        let mut touches = Vec::new();
        for &(i, other, touch) in &self.meets.pairs {
            let i = i as usize;
            let (at, moved, arm) = match other {
                Site::Awake(j) => (places[j as usize], moves[j as usize], self.pose[j as usize].x),
                Site::Asleep(site) => (self.still(site).x, 0.0, [0.0; 3]),
            };
            if len(sub(at, places[i])) < h + moves[i] + moved {
                let to = match other {
                    Site::Awake(j) => self.of[j as usize],
                    asleep => slot(asleep),
                };
                pairs.push(([self.of[i], to], Law::Touch(touches.len() as u32)));
                touches.push((touch, [self.pose[i].x, arm]));
            }
        }
        pairs.sort_by_key(|(at, _)| at[0].min(at[1]));
        let springs: Vec<Spring> =
            pairs.into_iter().map(|(at, law)| Spring { at, law, across: across(at), pull: Pull::default() }).collect();
        // Each piece awake's springs, and which end of each it is.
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
        Frame { body, mass, inertia, bears, asleep, springs, touches, start, ends }
    }

    /**
     * A step of time (`dt`), each piece carried as far as the law
     * has it (`carries`): the pieces carried, then the rounds, worked on
     * threads, as the head of this file has them. Beams past their strength as the
     * step ends break. Then matter moves to the next site, and what is at
     * rest falls asleep, and is given back.
     */
    pub fn step(&mut self, lattice: &mut dyn Lattice) -> Vec<Cell<T>> {
        if self.cells.is_empty() {
            return Vec::new();
        }
        if self.stale {
            self.gathered();
        }
        let mut carry = self.carries();
        let (places, moves) = self.reaches(&carry);
        self.meet(lattice, &places, &moves);
        let mut frame = self.frame_of(&places, &moves);
        // What is asleep has no speed to be carried by: any length does.
        carry.resize(frame.body.len(), self.dt());
        let (carry, dt) = (&carry, self.dt());
        let (n, h, beams, touches, levels) = (self.body.len(), self.h, &self.beams, &frame.touches, &self.levels);
        let carried = carried(&frame.body, &frame.mass, &frame.inertia, levels, carry);
        // How hard each piece is to turn, as it is carried.
        frame.inertia.iter_mut().zip(&carried).for_each(|(j, b)| *j = turned(&b.turn, j));
        let (mut body, mut springs) = (carried.clone(), std::mem::take(&mut frame.springs));
        let round = Round { frame: &frame, carried: &carried, h, dt, carry };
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
                    let slowed = s.at.map(|i| carry[i as usize] / dt);
                    s.pull = match s.law {
                        Law::Bond(b) => Self::strained(&beams[b as usize], s.at, body, slowed, dt),
                        Law::Touch(t) => Self::touched(h, &touches[t as usize], s.at, body, slowed, dt),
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
        // A beam past its strength breaks whole: each bond of it.
        let mut broken = vec![false; beams.len()];
        for s in &springs {
            if let Law::Bond(b) = s.law {
                broken[b as usize] = s.pull.used > 1.0;
            }
            self.waking.extend(s.at.into_iter().filter(|&i| i as usize >= n && s.pull.used > WAKE).map(|i| frame.asleep[i as usize - n]));
        }
        for (b, &beam) in self.bonds.iter_mut().zip(&self.beam_of) {
            if beam != u32::MAX && broken[beam as usize] {
                b.holds = false;
                self.broke += 1;
                self.stale = true;
            }
        }
        self.bonds.retain(|b| b.holds);
        self.body.copy_from_slice(&body[..n]);
        self.rounds += cycles * levels.len() + 1;
        self.steps += 1;
        for (i, speed) in moving(&self.body, &self.solid, &self.levels).into_iter().enumerate() {
            self.slow[i] = if speed < SLOW { self.slow[i] + 1 } else { 0 };
        }
        self.hops(lattice);
        self.hold_on();
        let rested = |i: usize| f64::from(self.slow[self.of[i] as usize]) * self.dt() >= REST;
        let gone: Vec<bool> = (0..self.cells.len())
            .map(|i| rested(i) && about(self.cells[i].site).all(|s| self.at.get(&s).is_none_or(|&j| rested(j as usize))))
            .collect();
        if gone.contains(&true) { self.remove(&gone) } else { Vec::new() }
    }

    /**
     * The law: how long each piece's momentum carries it for, of a step.
     * Forces act the step long, alike on what pushes and what is pushed,
     * and speed matter up without end; the faster it is, the shorter it is
     * carried for, as speeds add at right angles, its own and the most
     * there is. So it is carried ever nearer a cell a step, never as far,
     * and what is slow the whole step. All that is joined is carried for
     * as long, as its fastest piece has it: what is rigid moves as one.
     */
    fn carries(&self) -> Vec<f64> {
        let mut carry = vec![self.dt(); self.body.len()];
        for g in self.levels.last().into_iter().flat_map(|from| from.windows(2)) {
            let fastest = (g[0]..g[1]).map(|p| self.speed(p)).fold(0.0, f64::max);
            carry[g[0]..g[1]].fill(self.dt() / (fastest / MOST_SPEED).hypot(1.0));
        }
        carry
    }

    /** A cell more than HOP of a cell off its site moves across the face it is past, to a site that holds nothing. */
    fn hops(&mut self, lattice: &mut dyn Lattice) {
        let mut hopped = true;
        while hopped {
            hopped = false;
            for i in 0..self.cells.len() {
                for a in 0..3 {
                    let from = self.cells[i].site;
                    let off = self.middle(i)[a] - self.site_middle(from)[a];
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

/** The level of the octree at which one cube first holds both the sites at `z` and `w` along the Z-order curve. */
fn level_of(z: u64, w: u64) -> u32 {
    (64 - (z ^ w).leading_zeros()).div_ceil(3)
}

/** What a step's rounds read of it: the frame, its springs aside; the pieces as carried; a cell's size; the step's length, and how long each piece is carried for. */
struct Round<'a> {
    frame: &'a Frame,
    carried: &'a [Body],
    h: f64,
    dt: f64,
    carry: &'a [f64],
}

impl Round<'_> {
    /**
     * A round of one group of `level`, the pieces `body` from slot `first`
     * on: it moves as one rigid body, about its middle, by what its
     * weight and the springs out of it leave unbalanced on it, held by its
     * mass and by those springs. It takes no spring softer than it is
     * over the move: then, were springs straight lines, it would stop
     * short of where it balances, never past it, and what the rounds
     * leave unsettled would move as if heavier, never faster. So a spring
     * to a piece awake is the stiffer: that piece's group moves in the
     * round too, and is taken to come as fast. And a contact apart that
     * the move would close holds, and the move is found again; one that
     * the move would open holds for the round. Gives what was unbalanced
     * on the group, of what its cells bear.
     */
    fn settle(&self, level: usize, first: usize, body: &mut [Body], springs: &[Spring]) -> f64 {
        let Round { frame: Frame { mass, inertia, bears, start, ends, .. }, carried, carry, dt, h } = *self;
        // All of a group is joined, so carried for as long.
        let carried_for = carry[first];
        let awake = start.len() - 1;
        let middle = middle(body, &mass[first..]);
        let (mut a, mut r, mut j): (M6, V6, [V3; 3]) = ([[0.0; 6]; 6], [0.0; 6], [[0.0; 3]; 3]);
        let (mut apart, mut borne) = (Vec::new(), 0.0);
        for (k, b) in body.iter().enumerate() {
            let i = first + k;
            let (m, arm) = (mass[i], sub(b.x, middle));
            let own = &inertia[i];
            let dv = scale(sub(carried[i].v, b.v), m);
            let dw = add(times(own, sub(carried[i].w, b.w)), cross(arm, dv));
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
                    // How far a unit of speed brings the two together, of a step: this group as far as it is carried, the other too.
                    let other = s.at[1 - end] as usize;
                    let both = (carried_for + if other < awake { carry[other] } else { 0.0 }) / dt;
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
            b.x = add(at.x, scale(sub(b.v, at.v), carried_for));
            b.q = normal(qmul(exp(scale(sub(b.w, at.w), carried_for)), at.q));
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
 * Adds to `r` what `pull` does in a step to a body it holds at `arm` from
 * its middle, `by` the step, or less that for its second piece; and to `a`
 * how it holds the body against moving, `both` times over, as far as a
 * unit of speed moves its ends, of a step: stiff along its `n` and across
 * it, and against turning, as it has them.
 */
fn pulled(a: &mut M6, r: &mut V6, pull: &Pull, arm: V3, by: f64, both: f64) {
    let f = scale(pull.f, by);
    let t = add(cross(arm, f), scale(pull.m, by));
    for c in 0..3 {
        r[c] += f[c];
        r[3 + c] += t[c];
    }
    let (n, stiff) = (pull.n, by.abs() * both);
    let [along, across] = pull.k.map(|k| k * stiff);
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
        a[3 + i][3 + i] += across * dot(arm, arm);
        for j in 0..3 {
            a[i][3 + j] -= across * skew[i][j];
            a[3 + i][j] += across * skew[i][j];
            a[3 + i][3 + j] += pull.turn[i][j] * stiff - across * arm[i] * arm[j];
        }
    }
}

/** The middle of the pieces `cells`, by their masses. */
fn middle(cells: &[Body], mass: &[f64]) -> V3 {
    let (at, all) = cells.iter().zip(mass).fold(([0.0; 3], 0.0), |(at, all), (b, m)| (add(at, scale(b.x, *m)), all + m));
    scale(at, 1.0 / all)
}

/**
 * How fast each piece moves: as the fastest group it is in, at any level,
 * itself the least, each as one rigid body with its pieces' momentum and
 * angular momentum, half way out to where it reaches. So what turns about
 * where it is held is not slow there, though its matter is.
 */
fn moving(body: &[Body], solid: &[Solid], levels: &[Vec<usize>]) -> Vec<f64> {
    let mass: Vec<f64> = solid.iter().map(|s| s.mass).collect();
    let own: Vec<[V3; 3]> = body.iter().zip(solid).map(|(b, s)| turned(&b.turn, &s.inertia)).collect();
    let mut fastest = vec![0.0; body.len()];
    for from in levels {
        for g in from.windows(2) {
            let middle = middle(&body[g[0]..g[1]], &mass[g[0]..]);
            let (mut p, mut l, mut j, mut reach) = ([0.0; 3], [0.0; 3], [[0.0; 3]; 3], 0.0);
            for i in g[0]..g[1] {
                let (arm, moving) = (sub(body[i].x, middle), scale(body[i].v, mass[i]));
                p = add(p, moving);
                l = add(l, add(cross(arm, moving), times(&own[i], body[i].w)));
                turning(&mut j, arm, mass[i], &own[i]);
                reach = f64::max(reach, len(arm) + solid[i].reach);
            }
            let speed = len(p) / mass[g[0]..g[1]].iter().sum::<f64>() + len(solve(j, l)) * reach / 2.0;
            for f in &mut fastest[g[0]..g[1]] {
                *f = f64::max(*f, speed);
            }
        }
    }
    fastest
}

/** Adds to `j` how a mass `m` at `arm` from a body's middle, itself `own` hard to turn, holds the body against turning. */
fn turning(j: &mut [V3; 3], arm: V3, m: f64, own: &[V3; 3]) {
    for c in 0..3 {
        j[c][c] += m * dot(arm, arm);
        for d in 0..3 {
            j[c][d] += own[c][d] - m * arm[c] * arm[d];
        }
    }
}

/**
 * The pieces as they would be a step on, each carried for `carry`, were nothing to hold them but their
 * groups: each group, coarse to fine, moves as one rigid body by the
 * momentum its pieces have left, and turns by their angular momentum,
 * keeping both, exactly; what is left then is its finer groups', the
 * last of them the pieces themselves. So what turns as a whole is carried
 * round whole, and not each piece along a line of its own, which would
 * strain it by its turn squared, each step.
 */
fn carried(body: &[Body], mass: &[f64], inertia: &[[V3; 3]], levels: &[Vec<usize>], carry: &[f64]) -> Vec<Body> {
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
                let (arm, own) = (sub(to[i].x, middle), turned(&to[i].turn, &inertia[i]));
                let moving = scale(left[i][0], mass[i]);
                p = add(p, moving);
                l = add(l, add(cross(arm, moving), times(&own, left[i][1])));
                turning(&mut j, arm, mass[i], &own);
            }
            let (v, w) = (scale(p, 1.0 / mass[g[0]..g[1]].iter().sum::<f64>()), solve(j, l));
            let dt = carry[g[0]];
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

mod cell;
mod crew;
#[cfg(test)]
mod tests;
