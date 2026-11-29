//! What is built, as things (thing.rs): houses, a church, a bridge,
//! haystacks; and boulders, a piece each, never split. Each on a lattice
//! of its own, turned as it stands. Their parts hold together where they
//! touch, as if mortared, and by long bonds; nothing built holds to the
//! ground: it stands on it.

use std::sync::{Arc, OnceLock};

use crate::generator::{Box3, Matter, Piece};
use crate::thing::{Frame, Shape, Thing, counted, long, touching};
use crate::{FINEST, Material};

/** How thick walls are. */
const WALL: f64 = 0.5;

/** Whether a building's parts hold to each other: of it, touching, or by a long bond. */
fn mortar(mine: &Matter, other: &Matter, gap: f64) -> bool {
    other.thing == mine.thing && (touching(gap) || long(mine, other, gap))
}

/** A house: walls round a footprint `w` by `d`, `wall` high, a gable roof along its length; a church with a tower. */
pub struct House {
    pub frame: Frame,
    pub w: f64,
    pub d: f64,
    pub wall: f64,
    /** Which face its door is in: +1 or -1 along z, where along x. */
    pub door: (f64, f64),
    /** A tower at its +x end, so wide and high: a church's. */
    pub tower: Option<(f64, f64)>,
    pub id: u32,
    /** Its sites counted, once. */
    pub counted: OnceLock<Matter>,
}

/** How steep roofs are, rise over run. */
const PITCH: f64 = 0.8;
const EAVES: f64 = 0.5;

impl House {
    /** What stands at `p`, metres along its frame from its middle at ground. */
    fn what(&self, [x, y, z]: [f64; 3]) -> Option<Material> {
        let (hw, hd) = (self.w / 2.0, self.d / 2.0);
        let church = self.tower.is_some();
        let walls = if church { Material::Stone } else { Material::Plaster };
        if y < -WALL {
            return None;
        }
        if let Some((tw, th)) = self.tower {
            let (cx, half) = (hw - tw / 2.0, tw / 2.0);
            let (u, v) = ((x - cx).abs(), z.abs());
            if u <= half && v <= half {
                let edge = u > half - WALL || v > half - WALL;
                if y < th {
                    // Openings for bells near its top, one a side.
                    let belfry = y > th - 2.5 && y < th - 0.8 && u.min(v) < 0.6;
                    return (edge && !belfry).then_some(Material::Stone);
                }
            }
            let spire = th + (half + 0.3 - u.max(v)) * 1.8;
            if u <= half + 0.3 && v <= half + 0.3 && y >= th && y < spire && y >= spire - 0.6 {
                return Some(Material::Tile);
            }
        }
        let roof = self.wall + (hd + EAVES - z.abs()) * PITCH;
        let inside = x.abs() <= hw && z.abs() <= hd;
        if inside && y < self.wall && (x.abs() > hw - WALL || z.abs() > hd - WALL) {
            // A door in its front, windows round it, a floor upstairs.
            let (side, at) = self.door;
            let front = z * side > hd - WALL;
            if front && (x - at).abs() < 0.6 && (0.0..2.2).contains(&y) {
                return None;
            }
            let along = if z.abs() > hd - WALL { x } else { z };
            let length = if z.abs() > hd - WALL { hw } else { hd };
            let storey = y.rem_euclid(3.0);
            let window = (along - (along / 2.5).round() * 2.5).abs() < 0.5
                && along.abs() < length - 1.0
                && (1.0..2.0).contains(&storey)
                && y < self.wall - 0.5
                && !(front && (x - at).abs() < 1.6);
            if window {
                return None;
            }
            let quoin = x.abs() > hw - WALL && z.abs() > hd - WALL;
            return Some(if y < 0.5 || quoin { Material::Stone } else { walls });
        }
        if inside && self.wall > 5.0 && (2.5..3.0).contains(&y) {
            return Some(Material::Wood);
        }
        // The gables, under the roof.
        if inside && x.abs() > hw - WALL && y >= self.wall && y < roof - 0.25 {
            return Some(walls);
        }
        if x.abs() <= hw + EAVES && z.abs() <= hd + EAVES && y >= self.wall - 0.25 && y < roof && y >= roof - 0.6 {
            return Some(Material::Tile);
        }
        // A chimney through the roof.
        let (cx, cz) = (hw - 1.5, hd * 0.3);
        if (x - cx).abs() < 0.375 && (z - cz).abs() < 0.375 && y >= self.wall && y < self.wall + hd * PITCH + 1.0 && !church {
            return Some(Material::Stone);
        }
        None
    }

    pub fn piece(self) -> Arc<dyn Piece> {
        Arc::new(Thing(Arc::new(self)))
    }
}

impl Shape for House {
    fn frame(&self) -> Frame {
        self.frame
    }

    fn extent(&self) -> ([i64; 3], [i64; 3]) {
        let top = self.tower.map_or(0.0, |(tw, th)| th + tw * 0.9 + 1.0).max(self.wall + (self.d / 2.0 + EAVES) * PITCH + 1.5);
        let (hw, hd) = (self.w / 2.0 + EAVES, self.d / 2.0 + EAVES);
        let cell = |m: f64| (m / FINEST).floor() as i64;
        ([cell(-hw), cell(-WALL), cell(-hd)], [cell(hw) + 1, cell(top) + 1, cell(hd) + 1])
    }

    fn at(&self, s: [i64; 3]) -> Option<Material> {
        self.what(s.map(|c| (c as f64 + 0.5) * FINEST))
    }

    fn thing(&self) -> u32 {
        self.id
    }

    fn matter(&self) -> Matter {
        *self.counted.get_or_init(|| counted(self))
    }

    fn holds(&self, mine: &Matter, other: &Matter, gap: f64) -> bool {
        mortar(mine, other, gap)
    }
}

/** A stone bridge along its frame's x, its deck's top at the frame's origin: an arch `span` wide, `rise` under the deck, abutments into the banks. */
pub struct Bridge {
    pub frame: Frame,
    pub span: f64,
    /** How far below the deck's top the arch springs. */
    pub spring: f64,
    pub id: u32,
    /** Its sites counted, once. */
    pub counted: OnceLock<Matter>,
}

const DECK: f64 = 0.75;
const BRIDGE_WIDTH: f64 = 4.5;

impl Bridge {
    fn length(&self) -> f64 {
        self.span + 6.0
    }
}

impl Shape for Bridge {
    fn frame(&self) -> Frame {
        self.frame
    }

    fn extent(&self) -> ([i64; 3], [i64; 3]) {
        let cell = |m: f64| (m / FINEST).floor() as i64;
        let (hl, hw) = (self.length() / 2.0, BRIDGE_WIDTH / 2.0);
        ([cell(-hl), cell(-self.spring - 1.5), cell(-hw)], [cell(hl) + 1, cell(0.8) + 1, cell(hw) + 1])
    }

    fn at(&self, s: [i64; 3]) -> Option<Material> {
        let [x, y, z] = s.map(|c| (c as f64 + 0.5) * FINEST);
        if z.abs() > BRIDGE_WIDTH / 2.0 || x.abs() > self.length() / 2.0 {
            return None;
        }
        if y >= 0.0 {
            return (y < 0.8 && z.abs() > BRIDGE_WIDTH / 2.0 - 0.5).then_some(Material::Stone);
        }
        let half = self.span / 2.0;
        // The arch's underside: a half ellipse; past it, abutments down into the banks.
        let under = if x.abs() < half {
            -self.spring + (self.spring - DECK - 0.35) * (1.0 - (x / half).powi(2)).sqrt()
        } else {
            -self.spring - 1.5
        };
        (y >= under).then_some(Material::Stone)
    }

    fn thing(&self) -> u32 {
        self.id
    }

    fn matter(&self) -> Matter {
        *self.counted.get_or_init(|| counted(self))
    }

    fn holds(&self, mine: &Matter, other: &Matter, gap: f64) -> bool {
        mortar(mine, other, gap)
    }
}

/** A haystack: a stack of hay `r` wide, its top a cone. */
pub struct Haystack {
    pub base: [f64; 3],
    pub r: f64,
    pub id: u32,
}

impl Shape for Haystack {
    fn frame(&self) -> Frame {
        Frame { origin: self.base, yaw: 0.0 }
    }

    fn extent(&self) -> ([i64; 3], [i64; 3]) {
        let n = (self.r / FINEST).ceil() as i64;
        ([-n, -1, -n], [n, ((self.r * 2.2) / FINEST).ceil() as i64, n])
    }

    fn at(&self, s: [i64; 3]) -> Option<Material> {
        let [x, y, z] = s.map(|c| (c as f64 + 0.5) * FINEST);
        let d = x.hypot(z);
        (d < self.r && y < self.r * 1.1 + (self.r - d) * 0.9).then_some(Material::Hay)
    }

    fn thing(&self) -> u32 {
        self.id
    }

    fn holds(&self, mine: &Matter, other: &Matter, gap: f64) -> bool {
        mortar(mine, other, gap)
    }
}

/** A boulder: one piece of rock, never split, holding to nothing. */
pub struct Boulder {
    pub centre: [f64; 3],
    pub r: f64,
    pub id: u32,
}

impl Piece for Boulder {
    fn matter(&self) -> Matter {
        let volume = 4.0 / 3.0 * std::f64::consts::PI * self.r.powi(3);
        Matter { mass: volume * 2600.0, volume, centre: self.centre, material: Material::Rock, thing: self.id }
    }

    fn bounds(&self) -> Box3 {
        Box3 { min: self.centre.map(|c| c - self.r), max: self.centre.map(|c| c + self.r) }
    }

    fn divisible(&self) -> bool {
        false
    }

    fn split(&self) -> Vec<Arc<dyn Piece>> {
        Vec::new()
    }
}
