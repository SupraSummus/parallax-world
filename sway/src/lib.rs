//! Sway (docs/sway.md): small motion about rest, a field on the lattice.
//! An experiment: wind in branches by a rule, as light is, not by a trick
//! of a shader. Matter stays at its sites, and nothing here falls or
//! breaks: mechanics does that (docs/mechanics.md).
//!
//! Every site holding matter is a cell, and carries how far its matter
//! is from where it was generated, and how fast it moves. As generated it
//! is at rest, whatever it weighs: so there is no weight here. Two cells
//! across a face pull each other towards being as far out, by as much of
//! the face as holds matter on both sides; what bends dies away. That is
//! a wave equation, each of the three directions alone, and one speed
//! (`speed`) is all its stiffness: matter is as stiff as it is heavy.
//! Matter as heavy as the world stays at its rest, and is no cell: what
//! it is joined to, it pulls back there.
//!
//! Level 0 is what is so, and a cell of any level is the cube of level-0
//! sites it is: as heavy as what it holds, joined across a face by what
//! is joined of the face, pulled to its rest by what in it is. A field
//! is its cells at one level, and the coarser levels over them, by the
//! same rule, which move it in a step: a step is implicit, found in
//! rounds, coarse to fine (`step`), so what is large moves at once
//! however fine the cells.

// Cells by index read as the sums over them do.
#![allow(clippy::needless_range_loop)]

use lattice::{FACE_KINDS, FastMap, VOXEL_FACES};

pub type V3 = [f64; 3];

/** Of what bends, how long its motion takes to die away, s: a bond holds against straining as against strain DAMPING s of it. */
const DAMPING: f64 = 0.05;
/** A step's rounds go over the levels till what is unbalanced is TOLERANCE of what moved it; MOST times at most. */
const TOLERANCE: f64 = 0.01;
const MOST: usize = 20;
/** Times a level's cells are gone over in a round, each time the half of them no two of which are neighbours, then the other. */
const SWEEPS: usize = 2;
/** Air, kg/m³. */
const AIR: f64 = 1.2;
const NONE: u32 = u32::MAX;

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

fn across(s: [i64; 3]) -> impl Iterator<Item = [i64; 3]> {
    VOXEL_FACES.into_iter().map(move |d| [s[0] + i64::from(d[0]), s[1] + i64::from(d[1]), s[2] + i64::from(d[2])])
}

/**
 * The cells of a level: their sites; each one's cell a level up; its
 * mass; the cells across its faces (of VOXEL_FACES), and how stiffly it
 * is joined to each, N/m; and how stiffly to what stays at its rest. And
 * of a round: what is unbalanced on each cell, and how its speed changes.
 */
struct Level {
    site: Vec<[i64; 3]>,
    parent: Vec<u32>,
    mass: Vec<f64>,
    to: Vec<[u32; FACE_KINDS]>,
    k: Vec<[f64; FACE_KINDS]>,
    held: Vec<f64>,
    left: Vec<V3>,
    change: Vec<V3>,
}

impl Level {
    /**
     * The cells of `level` of `matter`, in the order of their sites, and
     * which each site's is: each with what `speed` and the cube of
     * level-0 sites it is make it.
     */
    fn of(matter: &Matter, unit: f64, level: u32, speed: f64) -> (Level, FastMap<[i64; 3], u32>) {
        let cube = |s: [i64; 3]| s.map(|v| v >> level);
        let mut site: Vec<[i64; 3]> = matter.iter().filter(|(_, m)| m.is_finite()).map(|(&s, _)| cube(s)).collect();
        site.sort_unstable();
        site.dedup();
        let index: FastMap<[i64; 3], u32> = site.iter().enumerate().map(|(i, &s)| (s, i as u32)).collect();
        let n = site.len();
        let (mut mass, mut to, mut k, mut held) = (vec![0.0; n], vec![[NONE; FACE_KINDS]; n], vec![[0.0; FACE_KINDS]; n], vec![0.0; n]);
        // A level-0 pair is a spring a site long; those of a face side by side, and a cell's length of them end to end.
        // What stays at its rest holds a cell by its pairs as they are: the cell moves as one against them.
        let pair = speed * speed * unit;
        let stiff = pair / f64::from(1u32 << level);
        for (&s, &m) in matter.iter().filter(|(_, m)| m.is_finite()) {
            let i = index[&cube(s)] as usize;
            mass[i] += m * unit.powi(3);
            for (f, other) in across(s).enumerate() {
                match matter.get(&other) {
                    Some(o) if o.is_infinite() => held[i] += pair * m,
                    Some(o) if cube(other) != cube(s) => (to[i][f], k[i][f]) = (index[&cube(other)], k[i][f] + stiff * m.min(*o)),
                    _ => {}
                }
            }
        }
        (Level { site, parent: Vec::new(), mass, to, k, held, left: vec![[0.0; 3]; n], change: vec![[0.0; 3]; n] }, index)
    }

    /**
     * A round: each cell's speed changed to what leaves nothing
     * unbalanced on it, were its neighbours' as they are, `s` s of a
     * bond's stiffness holding against a unit of speed. First the cells
     * of one colour of a chessboard, then the others: a cell's
     * neighbours are all of the other colour.
     */
    fn settle(&mut self, s: f64) {
        for colour in (0..2 * SWEEPS).map(|c| (c & 1) as i64) {
            for i in 0..self.site.len() {
                let [x, y, z] = self.site[i];
                if (x + y + z) & 1 != colour {
                    continue;
                }
                let (mut pull, mut holds) = (self.left[i], self.mass[i] + s * self.held[i]);
                for f in (0..FACE_KINDS).filter(|&f| self.to[i][f] != NONE) {
                    let k = s * self.k[i][f];
                    pull = add(pull, scale(self.change[self.to[i][f] as usize], k));
                    holds += k;
                }
                self.change[i] = scale(pull, 1.0 / holds);
            }
        }
    }
}

/**
 * A field: its cells, at its level, and the levels over them, each half
 * as fine, the last the coarsest; how far each cell's matter is from its
 * rest and how fast it moves; what pushes it, N, till the next step; and
 * how much of each of its faces is open to the air, m².
 */
pub struct Field {
    pub level: u32,
    h: f64,
    levels: Vec<Level>,
    at: FastMap<[i64; 3], u32>,
    u: Vec<V3>,
    v: Vec<V3>,
    push: Vec<V3>,
    open: Vec<[f64; FACE_KINDS]>,
    pub time: f64,
    /** Rounds of every level taken. */
    pub rounds: usize,
}

impl Field {
    /**
     * The field of `matter` (level-0 sites, `unit` m a side) at `level`,
     * at rest: waves cross it at `speed` m/s.
     */
    pub fn new(matter: &Matter, unit: f64, level: u32, speed: f64) -> Field {
        let (first, at) = Level::of(matter, unit, level, speed);
        let n = first.site.len();
        let mut open = vec![[0.0; FACE_KINDS]; n];
        for (&s, _) in matter.iter().filter(|(_, m)| m.is_finite()) {
            for (f, _) in across(s).enumerate().filter(|(_, other)| !matter.contains_key(other)) {
                open[at[&s.map(|v| v >> level)] as usize][f] += unit * unit;
            }
        }
        let mut levels = vec![first];
        // Coarser levels while each has fewer cells: sites either side of a plane through 0 are of one cell at none.
        loop {
            let (coarser, index) = Level::of(matter, unit, level + levels.len() as u32, speed);
            let finer = levels.last_mut().expect("a level");
            if coarser.site.len() >= finer.site.len() {
                break;
            }
            finer.parent = finer.site.iter().map(|s| index[&s.map(|v| v >> 1)]).collect();
            levels.push(coarser);
        }
        let h = unit * f64::from(1u32 << level);
        Field { level, h, levels, at, u: vec![[0.0; 3]; n], v: vec![[0.0; 3]; n], push: vec![[0.0; 3]; n], open, time: 0.0, rounds: 0 }
    }

    /** Its cells, each by its number from 0. */
    pub fn len(&self) -> usize {
        self.u.len()
    }

    pub fn is_empty(&self) -> bool {
        self.u.is_empty()
    }

    pub fn at(&self, site: [i64; 3]) -> Option<usize> {
        self.at.get(&site).map(|&i| i as usize)
    }

    pub fn site(&self, i: usize) -> [i64; 3] {
        self.levels[0].site[i]
    }

    /** Where cell `i`'s middle is at rest, m. */
    pub fn rest(&self, i: usize) -> V3 {
        self.site(i).map(|v| (v as f64 + 0.5) * self.h)
    }

    /** How far cell `i`'s matter is from its rest, m. */
    pub fn out(&self, i: usize) -> V3 {
        self.u[i]
    }

    pub fn speed(&self, i: usize) -> V3 {
        self.v[i]
    }

    /** Has each of its cells that `from`, a field of its level, has too as far out and as fast as it is there. */
    pub fn carry(&mut self, from: &Field) {
        for i in 0..self.len() {
            if let Some(j) = from.at(self.site(i)) {
                (self.u[i], self.v[i]) = (from.u[j], from.v[j]);
            }
        }
    }

    /** Pushes cell `i` by `force`, N, for the next step. */
    pub fn push(&mut self, i: usize, force: V3) {
        self.push[i] = add(self.push[i], force);
    }

    /**
     * Pushes each cell as `wind`, m/s where it is, blows on it for the
     * next step: on each face open to the air and turned against the
     * wind, by the air that meets it, as fast as it passes the cell. So
     * what moves in still air is slowed.
     */
    pub fn blow(&mut self, wind: impl Fn(V3) -> V3) {
        for i in 0..self.len() {
            let passing = sub(wind(self.rest(i)), self.v[i]);
            for (f, n) in VOXEL_FACES.iter().enumerate() {
                let against = -dot(passing, n.map(f64::from));
                if against > 0.0 {
                    self.push[i] = add(self.push[i], scale(passing, 0.5 * AIR * self.open[i][f] * against));
                }
            }
        }
    }

    /**
     * A step of `dt` s, implicit: the speeds at its end are those that
     * leave nothing unbalanced, the cells as far out as they then are.
     * Found in rounds: what the speeds as they are leave unbalanced on
     * each cell is summed up the levels, each coarser cell's its finer
     * ones'; then each level, coarse to fine, starts from the change the
     * coarser found, its cells moving as one, and settles its own
     * (`Level::settle`). Again till little is unbalanced. Gives how
     * often. The longer the step, the more of what bends it damps
     * itself, as DAMPING longer by the step would.
     */
    pub fn step(&mut self, dt: f64) -> usize {
        let s = dt * (dt + DAMPING);
        let n = self.len();
        let mut to = self.v.clone();
        let (mut moved, mut cycles) = (0.0, 0);
        loop {
            let first = &mut self.levels[0];
            let mut unbalanced: f64 = 0.0;
            for i in 0..n {
                // Towards its rest, as towards a neighbour that stays there; towards each neighbour.
                let strain = |out: V3, speed: V3| add(scale(out, dt), scale(speed, s));
                let mut r = add(scale(sub(self.v[i], to[i]), first.mass[i]), scale(self.push[i], dt));
                r = sub(r, scale(strain(self.u[i], to[i]), first.held[i]));
                for f in (0..FACE_KINDS).filter(|&f| first.to[i][f] != NONE) {
                    let j = first.to[i][f] as usize;
                    r = sub(r, scale(strain(sub(self.u[i], self.u[j]), sub(to[i], to[j])), first.k[i][f]));
                }
                first.left[i] = r;
                unbalanced += dot(r, r);
            }
            if cycles == 0 {
                moved = unbalanced;
            }
            if cycles == MOST || unbalanced <= TOLERANCE * TOLERANCE * moved {
                break;
            }
            cycles += 1;
            for l in 1..self.levels.len() {
                let (finer, coarser) = self.levels.split_at_mut(l);
                let (finer, coarser) = (&finer[l - 1], &mut coarser[0]);
                coarser.left.fill([0.0; 3]);
                for (i, &p) in finer.parent.iter().enumerate() {
                    coarser.left[p as usize] = add(coarser.left[p as usize], finer.left[i]);
                }
            }
            for l in (0..self.levels.len()).rev() {
                let (finer, coarser) = self.levels.split_at_mut(l + 1);
                let finer = &mut finer[l];
                for i in 0..finer.site.len() {
                    finer.change[i] = coarser.first().map_or([0.0; 3], |c| c.change[finer.parent[i] as usize]);
                }
                finer.settle(s);
            }
            for i in 0..n {
                to[i] = add(to[i], self.levels[0].change[i]);
            }
        }
        for i in 0..n {
            self.v[i] = to[i];
            self.u[i] = add(self.u[i], scale(to[i], dt));
        }
        self.push.fill([0.0; 3]);
        self.time += dt;
        self.rounds += cycles;
        cycles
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
