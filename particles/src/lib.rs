//! Particles, an experiment (docs/particles.md): a world of particles
//! alone, no voxels. Each particle a portion of matter, its place in
//! fixed point; bonds between them, that break; one solver (XPBD).
//! The world is one tree of matter: its root one particle as heavy as the
//! world, split near the eye into the pieces its generator says, merged
//! far from it (lod.rs, generator.rs); what one sees is main.rs's. Matter
//! rests asleep, as it was generated, till woken (sim.rs).

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::Arc;

pub mod buildings;
pub mod forest;
pub mod generator;
pub mod ground;
mod lod;
pub mod noise;
mod sim;
#[cfg(test)]
mod tests;
pub mod thing;
pub mod valley;

use generator::{Matter, Piece};

/** Fixed point: units in a metre. A world's places are exact, and as fine everywhere. */
pub const UNIT: f64 = (1u64 << 24) as f64;

/** A place in the world, in UNITs. */
pub type Pos = [i64; 3];

pub fn fixed(m: [f64; 3]) -> Pos {
    m.map(|m| (m * UNIT).round() as i64)
}

pub fn metres(p: Pos) -> [f64; 3] {
    p.map(|p| p as f64 / UNIT)
}

/** `a - b`, in metres: what the physics sees, always small between neighbours. */
pub fn delta(a: Pos, b: Pos) -> [f32; 3] {
    [0, 1, 2].map(|i| ((a[i] - b[i]) as f64 / UNIT) as f32)
}

/** How far a point `d` from a box's centre, the box `half` wide, is outside it, m: 0 within. */
pub fn outside(d: [f32; 3], half: [f32; 3]) -> f32 {
    let out = [0, 1, 2].map(|i| (d[i].abs() - half[i]).max(0.0));
    (out[0] * out[0] + out[1] * out[1] + out[2] * out[2]).sqrt()
}

/** `p` moved by `d` metres. */
pub fn moved(p: Pos, d: [f32; 3]) -> Pos {
    [0, 1, 2].map(|i| p[i] + (d[i] as f64 * UNIT).round() as i64)
}

/** The size of the finest cells of the grids particles are found by, m. */
pub const FINEST: f64 = 0.25;
/** The coarsest: the world square is 2048 m wide. */
pub const ROOT: u8 = 13;

/** The size of the cells of class `level`: they find particles up to half as wide. */
pub fn size(level: u8) -> f64 {
    FINEST * (1u64 << level) as f64
}

/** The class of a particle reaching `reach` from its centre along an axis at most: the finest whose cells are as wide as it. */
fn class(reach: f32) -> u8 {
    (0..ROOT).find(|&l| size(l) >= 2.0 * f64::from(reach)).unwrap_or(ROOT)
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Material {
    Rock,
    Soil,
    Grass,
    Sand,
    Gravel,
    Snow,
    /** Fields': wheat and pasture. */
    Wheat,
    Pasture,
    Water,
    Wood,
    Leaves,
    Hay,
    /** Buildings': walls and roofs. */
    Stone,
    Plaster,
    Tile,
    /** The walker's. */
    Flesh,
}

/**
 * What a material is like: kg/m³, its colour (sRGB), its friction; how
 * stiff it is (Young's modulus, Pa) and how strong pulled (Pa). Whether it
 * holds to another its generator says, how much its material does.
 *
 * As stiff as the world's, about, but stronger: matter settling once woken
 * stretches its bonds farther than real stone or wood would bear, as a
 * correction crosses a bond an iteration.
 */
pub struct Props {
    pub density: f32,
    pub color: [u8; 3],
    pub friction: f32,
    pub stiffness: f32,
    pub strength: f32,
}

impl Material {
    /** Whether it is the ground's: what roots hold to. */
    pub fn earth(self) -> bool {
        use Material::*;
        matches!(self, Rock | Soil | Grass | Sand | Gravel | Snow | Wheat | Pasture)
    }

    pub fn props(self) -> Props {
        let p = |density, color, friction, (stiffness, strength)| Props { density, color, friction, stiffness, strength };
        // The ground holds roots; water and flesh hold nothing.
        let (ground, wood, soft, stony, loose) = ((2e8, 8e6), (1e10, 4e8), (4e6, 1.2e6), (2e10, 4e8), (2e9, 0.0));
        match self {
            Material::Rock => p(1500.0, [120, 118, 112], 0.8, ground),
            Material::Soil => p(1500.0, [110, 80, 52], 0.8, ground),
            Material::Grass => p(1500.0, [84, 128, 46], 0.8, ground),
            Material::Sand => p(1500.0, [196, 178, 128], 0.7, ground),
            Material::Gravel => p(1500.0, [150, 140, 122], 0.8, ground),
            Material::Snow => p(1500.0, [236, 240, 244], 0.3, ground),
            Material::Wheat => p(1500.0, [204, 172, 84], 0.8, ground),
            Material::Pasture => p(1500.0, [118, 156, 64], 0.8, ground),
            Material::Water => p(1000.0, [46, 92, 130], 0.0, loose),
            Material::Wood => p(700.0, [104, 74, 50], 0.6, wood),
            Material::Leaves => p(30.0, [56, 104, 38], 0.6, soft),
            Material::Hay => p(100.0, [214, 188, 104], 0.7, soft),
            Material::Stone => p(2200.0, [164, 158, 146], 0.8, stony),
            Material::Plaster => p(1800.0, [226, 218, 198], 0.8, stony),
            Material::Tile => p(1800.0, [160, 70, 48], 0.7, stony),
            // A walker's body as large as a sphere 0.4 m wide.
            Material::Flesh => p(300.0, [220, 180, 150], 0.0, loose),
        }
    }
}

pub struct Particle {
    pub pos: Pos,
    pub vel: [f32; 3],
    /**
     * Its box, half of each side: of its piece's proportions, as large as
     * its matter, along the world's axes. It meets others, is struck by
     * rays, is drawn and casts shadow as it is: what one sees of it is what
     * there is.
     */
    pub half: [f32; 3],
    /** How much its box is rounded by: the walker's is a ball, to roll up what it walks into. */
    pub round: f32,
    pub mass: f32,
    pub material: Material,
    /** The class of grid cells it is found in. */
    pub level: u8,
    /** A shade of its material, by where it was born. */
    pub shade: u8,
    pub awake: bool,
    /** Ever woken: then it is the world's own, no longer the generator's, and its node stays split (pinned). */
    pub woken: bool,
    /** How long it has been still, in s: within STILL of `anchor`. */
    pub calm: f32,
    pub anchor: Pos,
    /** The node of the tree of matter it is of. */
    pub node: u32,
    pub bonds: Vec<u32>,
}

impl Particle {
    /** How far it reaches from its centre along an axis at most. */
    pub fn reach(&self) -> f32 {
        self.half.iter().fold(0.0f32, |a, &b| a.max(b)) + self.round
    }
}

pub struct Bond {
    pub a: u32,
    pub b: u32,
    pub rest: f32,
    pub compliance: f32,
    pub strain: f32,
}

/** A node of the tree of matter: a piece, as weighed, its parts once split, else its particle. */
pub struct Node {
    pub piece: Arc<dyn Piece>,
    /** What its piece is, its mass and volume made to add up with its siblings' to its parent's. */
    pub matter: Matter,
    pub children: Option<Vec<u32>>,
    pub particle: Option<u32>,
    /** It, or a node under it, holds matter woken or taken away: kept split. */
    pub pinned: bool,
    pub parent: u32,
    /** Its way down from the root, hashed: what it is is a function of it. */
    pub path: u64,
}

/** Keys of cells. */
pub type Cell = (u8, [i64; 3]);

/** A fast hash for cells (FxHash's). */
#[derive(Default)]
pub struct Fx(u64);

impl Fx {
    fn add(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(5) ^ n).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
}

impl Hasher for Fx {
    fn write(&mut self, bytes: &[u8]) {
        bytes.iter().for_each(|b| self.add(u64::from(*b)));
    }
    fn write_u8(&mut self, n: u8) {
        self.add(u64::from(n));
    }
    fn write_u32(&mut self, n: u32) {
        self.add(u64::from(n));
    }
    fn write_u64(&mut self, n: u64) {
        self.add(n);
    }
    fn write_i64(&mut self, n: i64) {
        self.add(n as u64);
    }
    fn write_usize(&mut self, n: usize) {
        self.add(n as u64);
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

pub type Map<K, V> = HashMap<K, V, BuildHasherDefault<Fx>>;

/** The world: its particles and bonds, the tree they are the cut through, the walker. */
pub struct World {
    pub particles: Vec<Option<Particle>>,
    free: Vec<u32>,
    pub bonds: Vec<Option<Bond>>,
    free_bonds: Vec<u32>,
    pub awake: Vec<u32>,
    /** Particles asleep, by class and the cell their centre is in. */
    still: Map<Cell, Vec<u32>>,
    /** How many asleep in each class. */
    still_count: [usize; ROOT as usize + 1],
    pub nodes: Vec<Node>,
    free_nodes: Vec<u32>,
    /** The walker: a particle too, awake always. */
    pub player: u32,
    /** The walker flies: no weight, through everything. */
    pub flying: bool,
    /** The walker stood on something in the last step. */
    pub grounded: bool,
    /** How many threads contacts are found and particles moved on. */
    pub threads: usize,
    /** Particles moving matter struck, to wake. */
    pub struck: Vec<u32>,
}

const NONE: u32 = u32::MAX;

impl World {
    /** A world of the piece `root`, the walker at `at` (metres), not yet split anywhere: World::refine. */
    pub fn new(root: Arc<dyn Piece>, at: [f64; 3]) -> World {
        let mut world = World {
            particles: Vec::new(),
            free: Vec::new(),
            bonds: Vec::new(),
            free_bonds: Vec::new(),
            awake: Vec::new(),
            still: Map::default(),
            still_count: [0; ROOT as usize + 1],
            nodes: Vec::new(),
            free_nodes: Vec::new(),
            player: NONE,
            flying: false,
            grounded: false,
            threads: std::thread::available_parallelism().map_or(1, |n| n.get()),
            struck: Vec::new(),
        };
        let (mass, density) = (80.0, Material::Flesh.props().density);
        let round = generator::radius(f64::from(mass / density)) as f32;
        let walker = Particle {
            pos: fixed(at),
            vel: [0.0; 3],
            half: [0.0; 3],
            round,
            mass,
            material: Material::Flesh,
            level: class(round),
            shade: 0,
            awake: true,
            woken: true,
            calm: 0.0,
            anchor: fixed(at),
            node: NONE,
            bonds: Vec::new(),
        };
        world.player = world.add(walker);
        world.awake.push(world.player);
        let matter = root.matter();
        let root = world.node(root, matter, NONE, 0);
        world.birth(root);
        world
    }

    pub fn particle(&self, p: u32) -> &Particle {
        self.particles[p as usize].as_ref().expect("a particle")
    }

    pub fn particle_mut(&mut self, p: u32) -> &mut Particle {
        self.particles[p as usize].as_mut().expect("a particle")
    }

    pub fn count(&self) -> usize {
        self.particles.len() - self.free.len()
    }

    pub fn bond_count(&self) -> usize {
        self.bonds.len() - self.free_bonds.len()
    }

    fn add(&mut self, p: Particle) -> u32 {
        match self.free.pop() {
            Some(i) => {
                self.particles[i as usize] = Some(p);
                i
            }
            None => {
                self.particles.push(Some(p));
                (self.particles.len() - 1) as u32
            }
        }
    }

    /** The cell of class `level` that `pos` is in. */
    pub fn cell(pos: Pos, level: u8) -> [i64; 3] {
        let s = (size(level) * UNIT) as i64;
        pos.map(|p| p.div_euclid(s))
    }

    fn rest(&mut self, p: u32) {
        let (pos, level) = (self.particle(p).pos, self.particle(p).level);
        self.still.entry((level, World::cell(pos, level))).or_default().push(p);
        self.still_count[level as usize] += 1;
    }

    fn unrest(&mut self, p: u32) {
        let (pos, level) = (self.particle(p).pos, self.particle(p).level);
        let key = (level, World::cell(pos, level));
        if let Some(list) = self.still.get_mut(&key) {
            if let Some(i) = list.iter().position(|&q| q == p) {
                list.swap_remove(i);
                self.still_count[level as usize] -= 1;
            }
            if list.is_empty() {
                self.still.remove(&key);
            }
        }
    }

    /** Takes `p` out of the world, and its bonds. */
    pub fn remove(&mut self, p: u32) {
        let (awake, node) = (self.particle(p).awake, self.particle(p).node);
        if awake {
            self.awake.retain(|&q| q != p);
        } else {
            self.unrest(p);
        }
        for b in std::mem::take(&mut self.particle_mut(p).bonds) {
            self.unbond(b);
        }
        if let Some(n) = self.nodes.get_mut(node as usize)
            && n.particle == Some(p)
        {
            n.particle = None;
        }
        self.particles[p as usize] = None;
        self.free.push(p);
    }

    /**
     * Bonds `a` and `b`: a rod as long as they are apart, as wide as the
     * narrower of their boxes across it, half of it of each one's material;
     * as strong as the weaker. So matter is as stiff and as strong in coarse
     * pieces as in fine ones.
     */
    fn bond(&mut self, a: u32, b: u32) {
        let (pa, pb) = (self.particle(a), self.particle(b));
        let d = delta(pa.pos, pb.pos);
        let rest = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        // Where one is the other is (roots in the ground) a rod has no way to hold along.
        if rest < 1e-6 {
            return;
        }
        let n = d.map(|x| x / rest);
        let across = |p: &Particle| {
            let [x, y, z] = p.half;
            4.0 * (n[0].abs() * y * z + n[1].abs() * z * x + n[2].abs() * x * y)
        };
        let (ma, mb) = (pa.material.props(), pb.material.props());
        // How much it gives, a pascal pulling it, a metre long and a square metre wide.
        let give = (1.0 / ma.stiffness + 1.0 / mb.stiffness) / 2.0;
        let compliance = rest / across(pa).min(across(pb)) * give;
        let strain = ma.strength.min(mb.strength) * give;
        let bond = Bond { a, b, rest, compliance, strain };
        let id = match self.free_bonds.pop() {
            Some(i) => {
                self.bonds[i as usize] = Some(bond);
                i
            }
            None => {
                self.bonds.push(Some(bond));
                (self.bonds.len() - 1) as u32
            }
        };
        self.particle_mut(a).bonds.push(id);
        self.particle_mut(b).bonds.push(id);
    }

    fn unbond(&mut self, id: u32) {
        let Some(bond) = self.bonds[id as usize].take() else { return };
        for p in [bond.a, bond.b] {
            if let Some(Some(particle)) = self.particles.get_mut(p as usize) {
                particle.bonds.retain(|&b| b != id);
            }
        }
        self.free_bonds.push(id);
    }

    /**
     * Whether `p` and `q` hold together, as each one's piece says: held by
     * either, they are bonded; by both, they are of one piece of matter,
     * and move together. Roots hold to the ground, the ground to nothing:
     * a tree is anchored, and the ground is not of it.
     * Judged as generated: a leaf hanging from its clump is of its tree still.
     */
    fn holding(&self, p: u32, q: u32) -> [bool; 2] {
        let node = |p: u32| self.nodes.get(self.particle(p).node as usize);
        let (Some(a), Some(b)) = (node(p), node(q)) else { return [false; 2] };
        let d = [0, 1, 2].map(|i| (a.matter.centre[i] - b.matter.centre[i]) as f32);
        let half = [0, 1, 2].map(|i| self.particle(p).half[i] + self.particle(q).half[i]);
        let gap = f64::from(outside(d, half));
        [a.piece.holds(&a.matter, &b.matter, gap), b.piece.holds(&b.matter, &a.matter, gap)]
    }

    /** Those never woken that hold to `p` or it to them, as generated: near where it was born, touching or within its piece's reach. */
    fn holders(&self, p: u32) -> Vec<u32> {
        let node = &self.nodes[self.particle(p).node as usize];
        let reach = self.particle(p).reach() + node.piece.reach() as f32 + 0.01;
        let mut near = Vec::new();
        self.near(fixed(node.matter.centre), reach, |q| near.push(q));
        near.retain(|&q| q != p && !self.particle(q).woken && self.holding(p, q).contains(&true));
        near
    }

    /**
     * Wakes `p` and what is of one piece of matter with it, through and
     * through, awake or not: all that moves with it, split to its finest
     * first. What of it slept on would be fixed, and hold the rest.
     */
    pub fn wake(&mut self, p: u32) {
        let (mut found, mut seen, mut stack) = (Vec::new(), std::collections::HashSet::new(), vec![p]);
        while let Some(p) = stack.pop() {
            let Some(Some(particle)) = self.particles.get(p as usize) else { continue };
            let n = particle.node;
            if self.nodes.get(n as usize).is_some_and(|node| node.piece.divisible()) {
                self.split(n);
                let parts: Vec<u32> =
                    self.nodes[n as usize].children.iter().flatten().filter_map(|&c| self.nodes[c as usize].particle).collect();
                stack.extend(parts);
                continue;
            }
            if !seen.insert(p) {
                continue;
            }
            found.push(p);
            // Woken, it was bonded then with all it holds to; never woken, its piece says.
            let with = if self.particle(p).woken {
                let bonds = self.particle(p).bonds.iter().filter_map(|&b| self.bonds[b as usize].as_ref());
                bonds.map(|b| if b.a == p { b.b } else { b.a }).collect()
            } else {
                self.holders(p)
            };
            stack.extend(with.into_iter().filter(|&q| self.holding(p, q) == [true; 2]).collect::<Vec<_>>());
        }
        for p in found {
            self.rouse(p);
        }
    }

    /**
     * Wakes `p` alone: it moves from now on. Woken the first time, it is
     * bonded with those near it never woken that hold to it (those woken
     * before were bonded with it then, if they hold together still); and
     * it and they are the world's for good: their nodes pinned.
     */
    fn rouse(&mut self, p: u32) {
        if self.particle(p).awake {
            return;
        }
        self.unrest(p);
        let particle = self.particle_mut(p);
        particle.awake = true;
        particle.calm = 0.0;
        particle.anchor = particle.pos;
        self.awake.push(p);
        if self.particle(p).woken {
            return;
        }
        self.particle_mut(p).woken = true;
        self.pin(self.particle(p).node);
        for q in self.holders(p) {
            self.bond(p, q);
            self.pin(self.particle(q).node);
        }
    }

    /** Puts `p` to sleep where it is. */
    fn sleep(&mut self, p: u32) {
        let particle = self.particle_mut(p);
        particle.awake = false;
        particle.vel = [0.0; 3];
        self.rest(p);
    }
}
