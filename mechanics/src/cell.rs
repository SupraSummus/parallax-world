//! What mechanics is told of the world, and tells of it: materials, the
//! lattice asleep, cells.

use lattice::Holds;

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

impl Material {
    /** Where two meet, the weaker of each. */
    pub fn meet(self, o: Material) -> Material {
        let min = |a: f64, b: f64| a.min(b);
        Material {
            rho: min(self.rho, o.rho),
            e: min(self.e, o.e),
            tension: min(self.tension, o.tension),
            compression: min(self.compression, o.compression),
            shear: min(self.shear, o.shear),
        }
    }
}

/**
 * The world as mechanics asks it: a lattice of sites, of which a Matter's
 * cells are awake and the rest asleep. Neither is asked of a site awake.
 */
pub trait Lattice {
    /** The material of a site asleep, if it bears: it holds still. */
    fn asleep(&mut self, site: [i64; 3]) -> Option<Material>;
    /** Whether `site` and the site across its face `f` (of VOXEL_FACES) hold on to each other. */
    fn joined(&mut self, site: [i64; 3], f: usize) -> bool;
}

/**
 * A cell holding matter: its site, its mass, its material, whether it
 * bears still (one that does not falls asleep when told of, `changed`),
 * across which faces it holds on (Matter keeps it), what it is.
 */
#[derive(Clone, Debug)]
pub struct Cell<T> {
    pub site: [i64; 3],
    pub mass: f64,
    pub material: Material,
    pub bears: bool,
    pub holds: Holds,
    pub what: T,
}

/** The sites about a site, across its faces, edges and corners: what it may meet. */
pub fn about(s: [i64; 3]) -> impl Iterator<Item = [i64; 3]> {
    within(s, 1).filter(move |&t| t != s)
}

/** The sites within `far` of a site along every axis, itself one of them. */
pub fn within(s: [i64; 3], far: i64) -> impl Iterator<Item = [i64; 3]> {
    let wide = 2 * far + 1;
    (0..wide * wide * wide).map(move |d| [s[0] + d % wide - far, s[1] + d / wide % wide - far, s[2] + d / (wide * wide) - far])
}

/** The sites across a site's faces: what it holds on to. */
pub fn faces(s: [i64; 3]) -> impl Iterator<Item = [i64; 3]> {
    lattice::VOXEL_FACES.into_iter().map(move |f| [s[0] + i64::from(f[0]), s[1] + i64::from(f[1]), s[2] + i64::from(f[2])])
}
