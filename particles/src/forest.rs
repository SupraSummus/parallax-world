//! Trees, and the forest world: rolling ground, trees on it. A tree is a
//! thing (thing.rs): a trunk from its roots up through a porous crown of
//! leaves, on a lattice of its own. It holds together where its sites
//! touch, and its wood to the ground it touches, by its roots. A forest
//! stands its trees on a land where the land says woods grow.

use std::sync::Arc;

use crate::generator::{Matter, Piece};
use crate::ground::{self, Land, Layer};
use crate::noise::{hash, mix, unit, value};
use crate::thing::{Frame, Many, Region, Scatter, Shape, Thing, density, long, touching};
use crate::{FINEST, Material};

/** Where the world's ground lies, about the middle of the root. */
pub const BASE: f64 = 1024.0;
/** Trees stand on a grid of cells this wide, one in some. */
const SPACING: f64 = 7.0;
const TALLEST: f64 = 15.0;
const WIDEST: f64 = 3.2;
/** How deep roots go. */
const ROOTS: f64 = 1.5;
/** How much of a crown is leaves. */
const LEAFY: f64 = 0.45;

/** A tree: a trunk from its roots up, through a crown of leaves, the crown porous. */
#[derive(Clone, Debug)]
pub struct Tree {
    pub id: u32,
    pub base: [f64; 3],
    pub height: f64,
    pub trunk: f64,
    pub crown: [f64; 3],
    pub crown_radius: f64,
    pub seed: u64,
}

impl Tree {
    /** A tree standing at `base`, its crown `crown_radius` wide (0 none). */
    pub fn new(id: u32, base: [f64; 3], height: f64, trunk: f64, crown_radius: f64, seed: u64) -> Tree {
        let crown = [base[0], base[1] + height - crown_radius * 0.7, base[2]];
        Tree { id, base, height, trunk, crown, crown_radius, seed }
    }

    pub fn piece(self) -> Arc<dyn Piece> {
        Arc::new(Thing(Arc::new(self)))
    }
}

impl Shape for Tree {
    /** Its lattice, from its roots. */
    fn frame(&self) -> Frame {
        Frame { origin: [self.base[0], self.base[1] - ROOTS, self.base[2]], yaw: 0.0 }
    }

    fn extent(&self) -> ([i64; 3], [i64; 3]) {
        let r = self.crown_radius.max(self.trunk);
        let top = (self.height + ROOTS).max(self.crown[1] - self.base[1] + ROOTS + self.crown_radius);
        let cell = |m: f64| (m / FINEST).floor() as i64;
        ([cell(-r), 0, cell(-r)], [cell(r) + 1, cell(top) + 1, cell(r) + 1])
    }

    fn thing(&self) -> u32 {
        self.id
    }

    fn at(&self, s: [i64; 3]) -> Option<Material> {
        let p = self.frame().site(s);
        let (dx, dz) = (p[0] - self.base[0], p[2] - self.base[2]);
        if p[1] <= self.base[1] + self.height && dx * dx + dz * dz <= self.trunk * self.trunk {
            return Some(Material::Wood);
        }
        let d = [0, 1, 2].map(|i| p[i] - self.crown[i]);
        // Leaves in clumps of two by two by two: one alone would swing on its bonds.
        let c = s.map(|c| c.div_euclid(2));
        let leafy = unit(mix(hash(self.seed, c[0], c[2]) ^ c[1] as u64)) < LEAFY;
        (d[0] * d[0] + d[1] * d[1] + d[2] * d[2] <= self.crown_radius * self.crown_radius && leafy).then_some(Material::Leaves)
    }

    /** Its trunk as its lattice holds it, a slice of sites times its layers; its crown about. */
    fn matter(&self) -> Matter {
        let n = (self.trunk / FINEST).ceil() as i64;
        let slice = (-n..n).flat_map(|i| (-n..n).map(move |k| (i, k)));
        let disc = slice.filter(|&(i, k)| (i as f64 + 0.5).hypot(k as f64 + 0.5) * FINEST <= self.trunk).count();
        let layers = ((self.height + ROOTS) / FINEST - 0.5).floor() + 1.0;
        let wood = disc as f64 * layers * FINEST.powi(3);
        let leaves = LEAFY * 4.0 / 3.0 * std::f64::consts::PI * self.crown_radius.powi(3);
        let (mw, ml) = (wood * density(Material::Wood), leaves * density(Material::Leaves));
        let trunk = [self.base[0], self.base[1] + (self.height - ROOTS) / 2.0, self.base[2]];
        let centre = [0, 1, 2].map(|i| (trunk[i] * mw + self.crown[i] * ml) / (mw + ml));
        let material = if leaves > 0.0 { Material::Leaves } else { Material::Wood };
        Matter { mass: mw + ml, volume: wood + leaves, centre, material, thing: self.id }
    }

    /** Wood holds to some wood of its trunk farther off too. */
    fn holds(&self, mine: &Matter, other: &Matter, gap: f64) -> bool {
        match (mine.material, other.material, other.thing == mine.thing) {
            (Material::Wood, Material::Wood, true) => touching(gap) || long(mine, other, gap),
            (_, _, true) => touching(gap),
            (Material::Wood, m, false) => m.earth() && touching(gap),
            _ => false,
        }
    }
}

/** Where a forest's trees come from. */
pub enum Trees {
    /** One in some cells of a grid, by a seed, where the land is wooded. */
    Scattered(u64),
    Listed(Vec<Tree>),
}

/** Woods: how likely a cell of the trees' grid is to hold one, at (x, z). */
pub trait Woods: Land {
    fn wooded(&self, _x: f64, _z: f64) -> f64 {
        0.45
    }
}

/** A forest: its trees on a land. */
pub struct Forest {
    pub land: Arc<dyn Woods>,
    pub trees: Trees,
}

impl Forest {
    /** The tree of the cell `(i, k)`, if it has one. */
    fn tree(&self, seed: u64, i: i64, k: i64) -> Option<Tree> {
        let h = hash(seed, i, k);
        let u = |n: u64| unit(mix(h ^ n));
        let (x, z) = ((i as f64 + 0.2 + 0.6 * u(1)) * SPACING, (k as f64 + 0.2 + 0.6 * u(2)) * SPACING);
        if u(0) >= self.land.wooded(x, z) {
            return None;
        }
        let (height, crown, trunk) = (8.0 + (TALLEST - 8.0) * u(3), 2.0 + (WIDEST - 2.0) * u(4), 0.3 + 0.2 * u(5));
        Some(Tree::new((h as u32) | 1, [x, self.land.height(x, z), z], height, trunk, crown, h))
    }

    /** Its trees standing in the square [x0, x1) × [z0, z1). */
    fn trees_in(&self, [x0, z0, x1, z1]: [f64; 4]) -> Vec<Tree> {
        let inside = |t: &Tree| t.base[0] >= x0 && t.base[0] < x1 && t.base[2] >= z0 && t.base[2] < z1;
        match &self.trees {
            Trees::Listed(trees) => trees.iter().filter(|t| inside(t)).cloned().collect(),
            Trees::Scattered(seed) => {
                let cells = |a: f64, b: f64| (a / SPACING).floor() as i64..(b / SPACING).ceil() as i64;
                let trees = cells(x0, x1).flat_map(|i| cells(z0, z1).map(move |k| (i, k)));
                trees.filter_map(|(i, k)| self.tree(*seed, i, k)).filter(inside).collect()
            }
        }
    }

    /** The tree nearest to `(x, z)`, if one is within a few cells. */
    pub fn nearest(&self, x: f64, z: f64) -> Option<Tree> {
        let r = 3.0 * SPACING;
        self.trees_in([x - r, z - r, x + r, z + r]).into_iter().min_by(|a, b| {
            let d = |t: &Tree| (t.base[0] - x).hypot(t.base[2] - z);
            d(a).total_cmp(&d(b))
        })
    }
}

impl Scatter for Forest {
    fn things(&self, square: [f64; 4]) -> Vec<Arc<dyn Piece>> {
        self.trees_in(square).into_iter().map(Tree::piece).collect()
    }

    fn finest(&self) -> f64 {
        2.0 * SPACING
    }
}

/** Rolling ground: features of every size, each as rough as about a thirtieth of how wide. */
pub struct Rolling {
    seed: u64,
    /** How rough: 0 flat. */
    rough: f64,
}

impl Rolling {
    pub fn new(seed: u64, rough: f64) -> Rolling {
        Rolling { seed, rough }
    }
}

impl Land for Rolling {
    fn height(&self, x: f64, z: f64) -> f64 {
        let mut h = BASE;
        let mut l: f64 = 1024.0;
        while l >= 1.0 && self.rough > 0.0 {
            h += self.rough * (0.015 * l).min(3.0) * value(mix(self.seed ^ l.to_bits()), x, z, l);
            l /= 2.0;
        }
        h
    }
}

impl Woods for Rolling {}

/** A world of `land` with the trees of `trees`, its root. */
pub fn whole(land: Arc<dyn Woods>, trees: Trees) -> Arc<dyn Piece> {
    let forest = Forest { land: land.clone(), trees };
    let ground = ground::layer(land, Layer::Ground);
    Arc::new(Many(ground.into_iter().chain(Region::root(Arc::new(forest))).collect()))
}

/** The forest world's forest. */
pub fn forest(seed: u64) -> Forest {
    Forest { land: Arc::new(Rolling::new(seed, 1.0)), trees: Trees::Scattered(mix(seed ^ 0xf0)) }
}

/** The forest world, its root, and where to stand in it. */
pub fn world(seed: u64) -> (Arc<dyn Piece>, [f64; 3]) {
    let forest = forest(seed);
    let (x, z) = (BASE + 3.0, BASE + 3.0);
    let at = [x, ground::height(&*forest.land, x, z) + 1.0, z];
    (whole(forest.land.clone(), forest.trees), at)
}
