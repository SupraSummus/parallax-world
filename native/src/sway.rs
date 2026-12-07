//! Sway in the world (sway/, docs/sway.md): wind in what stands about the
//! camera, on a thread of its own, which the thread that draws never
//! waits for (threads.rs). The field is of the world's sites of LEVEL, a
//! cube of them about the camera (`Region`), made again as the camera
//! leaves its middle, what sways carried over. A frame asks, with the
//! time since the last; the thread steps the field by that and tells how
//! far out of its rest each of those sites' matter is (`Swayed`), for an
//! engine to draw it there: the world's tiles stay as they are.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use lattice::FastMap;
use sway::{Field, Matter, gusts};
use worldgen::grid::VoxelGrid;
use worldgen::tiles::{TILE, made_with, sites_as};
use worldgen::units::UNIT_SIZE;

use crate::mechanics::{Kind, MATTER, faces, kind};
use crate::threads::Post;
use crate::view::Vec3;

/** The level its cells are sites of: where a tree's sway is nearly as at level 0, at a fraction of the cost (docs/sway.md). */
const LEVEL: u32 = 3;
/** Cells a side of the cube about the camera that sways. */
pub const SIDE: usize = 32;
/** Cells the camera may be from the cube's middle, each way; past that, another, its corner a multiple of this. */
const OFF: i64 = 4;
/** How heavy loose matter is, kg/m³: leaves, not wood. */
const LIGHT: f64 = 60.0;
/** How stiff matter is, as how fast a push runs along a beam of it, m/s: a tree of the forest sways in two seconds. */
const SPEED: f64 = 400.0;
/** A step, s, at most: asked for more, as by frames far apart, time passes slower. */
const LONGEST: f64 = 1.0 / 15.0;
/** How long the wind is taken to have blown on matter it finds at rest, s: one step, that leaves it leaning. */
const BLOWN: f64 = 5.0;

/**
 * How far out of its rest the matter of a cube of the world is: the
 * cube's least corner, level-0 sites; how many of them a cell of it is a
 * side; and each cell's, in the order z, y, then x, lattice units: the
 * mean of the field's cells there and across its faces, so that between
 * cells' middles is between what is there.
 */
pub struct Swayed {
    pub corner: [i64; 3],
    pub cell: i64,
    pub out: Vec<[f32; 3]>,
}

/** What the thread is asked: where the camera is, level-0 sites; how hard the wind blows, m/s, 0 not at all; how long since it was last asked, s. */
type Ask = (Vec3, f64, f64);

/**
 * The cube of SIDE cells a side whose least is `corner`, and the field of
 * its matter; and per cell of the cube, the field's cells there and
 * across its faces, NONE where there is none.
 */
struct Region {
    corner: [i64; 3],
    field: Field,
    about: Vec<[u32; 7]>,
}

const NONE: u32 = u32::MAX;

/** What each site of LEVEL in the cube from `corner` holds, and a site about it each way. */
fn kinds(world: &Arc<worldgen::World>, corner: [i64; 3]) -> impl Fn([i64; 3]) -> Kind {
    let side = SIDE as i64 + 2;
    let edits = world.edits.sites();
    let mut tiles: FastMap<[i64; 3], Arc<VoxelGrid>> = FastMap::default();
    let mut kinds = Vec::with_capacity((side * side * side) as usize);
    for i in 0..side * side * side {
        let [x, y, z] = [corner[0] - 1 + i % side, corner[1] - 1 + i / side % side, corner[2] - 1 + i / (side * side)];
        let key = [x, y, z].map(|v| v.div_euclid(TILE));
        if !tiles.contains_key(&key) {
            let sites = Arc::new(sites_as(world, LEVEL, key, &edits));
            tiles.extend(made_with(world, LEVEL, key).map(|with| (with, sites.clone())));
        }
        kinds.push(kind(&tiles[&key].held(x, y, z)));
    }
    move |s: [i64; 3]| {
        let [x, y, z] = [0, 1, 2].map(|k| s[k] - corner[k] + 1);
        kinds[((z * side + y) * side + x) as usize]
    }
}

/** The sites of the cube of `side` from `corner`, in the order z, y, then x. */
fn cube(corner: [i64; 3], side: i64) -> impl Iterator<Item = [i64; 3]> {
    (0..side * side * side).map(move |i| [corner[0] + i % side, corner[1] + i / side % side, corner[2] + i / (side * side)])
}

impl Region {
    /**
     * The region at `corner`, as `wind` leaves it leaning. As heavy as
     * the world, so at its rest: what is on the cube's faces, as what is
     * past them is; and what bears amid what bears, the ground under
     * its surface, which is most of what the cube holds.
     */
    fn new(world: &Arc<worldgen::World>, corner: [i64; 3], wind: f64) -> Region {
        let kind = kinds(world, corner);
        let side = SIDE as i64;
        let mut matter = Matter::default();
        for s in cube(corner, side) {
            let density = match kind(s) {
                Kind::Empty => continue,
                Kind::Loose => LIGHT,
                Kind::Bearing => MATTER.rho,
            };
            let rim = (0..3).any(|k| s[k] == corner[k] || s[k] == corner[k] + side - 1);
            let deep = cube(s.map(|v| v - 1), 3).all(|o| kind(o) == Kind::Bearing);
            matter.insert(s, if rim || deep { f64::INFINITY } else { density });
        }
        let mut field = Field::new(&matter, UNIT_SIZE * f64::from(1u32 << LEVEL), 0, SPEED);
        field.blow(|x| gusts(wind, x, 0.0));
        field.step(BLOWN);
        let cell = |s: [i64; 3]| field.at(s).map_or(NONE, |i| i as u32);
        let about = cube(corner, side).map(|s| {
            let mut about = std::iter::once(s).chain(faces(s)).map(cell);
            std::array::from_fn(|_| about.next().expect("seven"))
        });
        Region { corner, about: about.collect(), field }
    }

    fn swayed(&self) -> Swayed {
        let out = self.about.iter().map(|about| {
            let cells = about.iter().filter(|&&i| i != NONE);
            let sum = cells.clone().fold([0.0; 3], |sum, &i| std::array::from_fn(|k| sum[k] + self.field.out(i as usize)[k]));
            // Metres to lattice units.
            sum.map(|v| (v / (cells.clone().count().max(1) as f64 * UNIT_SIZE)) as f32)
        });
        Swayed { corner: self.corner.map(|v| v << LEVEL), cell: 1 << LEVEL, out: out.collect() }
    }
}

/** The corner, cells, of the region for a camera at `camera`: `now`'s while the camera is near its middle. */
fn corner_for(camera: Vec3, now: Option<[i64; 3]>) -> [i64; 3] {
    let at = camera.map(|v| (v / f64::from(1u32 << LEVEL)).floor() as i64);
    let half = SIDE as i64 / 2;
    match now {
        Some(corner) if (0..3).all(|k| (at[k] - corner[k] - half).abs() <= OFF) => corner,
        _ => at.map(|v| (v - half + OFF / 2).div_euclid(OFF) * OFF),
    }
}

/**
 * Sway on a thread of its own: each frame asks, and what the thread
 * tells, it tells of the last ask it found, the time of those before it
 * passed too.
 */
pub struct Sway {
    post: Post<Ask>,
    told: Receiver<Option<Arc<Swayed>>>,
    /** Whether a frame waits for what it asked: headless, a picture is of the wind as long as its frames say. */
    waits: bool,
    /** The wind, m/s, as the options and the panel say. */
    pub wind: f64,
}

impl Sway {
    pub fn new(world: Arc<worldgen::World>, waits: bool) -> Sway {
        let (send, told) = channel();
        let post = Post::spawn(|asks: Receiver<Ask>| {
            vec![move || {
                crate::world::behind_drawing();
                let mut region: Option<Region> = None;
                loop {
                    // The last of what was asked since it last looked, and all their time; nothing, it parks till asked.
                    let (mut last, mut dt) = (None, 0.0);
                    loop {
                        match asks.try_recv() {
                            Ok(ask) => (last, dt) = (Some(ask), dt + ask.2),
                            Err(TryRecvError::Empty) => break,
                            Err(TryRecvError::Disconnected) => return,
                        }
                    }
                    let Some((camera, wind, _)) = last else {
                        std::thread::park();
                        continue;
                    };
                    if wind <= 0.0 {
                        region = None;
                    } else {
                        let corner = corner_for(camera, region.as_ref().map(|r| r.corner));
                        if region.as_ref().is_none_or(|r| r.corner != corner) {
                            let mut new = Region::new(&world, corner, wind);
                            if let Some(old) = &region {
                                new.field.carry(&old.field);
                                new.field.time = old.field.time;
                            }
                            region = Some(new);
                        }
                        let field = &mut region.as_mut().expect("a region").field;
                        let time = field.time;
                        field.blow(|x| gusts(wind, x, time));
                        field.step(dt.min(LONGEST));
                    }
                    _ = send.send(region.as_ref().map(|r| Arc::new(r.swayed())));
                }
            }]
        });
        Sway { post, told, waits, wind: 0.0 }
    }

    /**
     * A frame, `dt` s after the last, the camera at `camera`: what sways
     * (None, nothing), as last told, if anything was told since.
     */
    pub fn frame(&mut self, camera: Vec3, dt: f64) -> Option<Option<Arc<Swayed>>> {
        self.post.send((camera, self.wind, dt));
        if self.waits { self.told.recv().ok() } else { self.told.try_iter().last() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /** In mechanics' grove, posts on the ground, the wind bends a post over, the more the higher up it; the ground under it stays. */
    #[test]
    fn a_post_in_the_wind_is_out_of_its_rest_downwind_and_the_ground_is_not() {
        let mut sway = Sway::new(Arc::new(crate::mechanics::tests::grove()), true);
        assert!(sway.frame([0.0; 3], 1.0 / 60.0).expect("an answer").is_none(), "no wind, nothing sways");
        sway.wind = 10.0;
        // The cell of the cube that level-0 site `s` is in: how far out along x, lattice units.
        let out = |swayed: &Swayed, s: [i64; 3]| {
            let [x, y, z] = [0, 1, 2].map(|k| ((s[k] - swayed.corner[k]) / swayed.cell) as usize);
            swayed.out[(z * SIDE + y) * SIDE + x][0]
        };
        // Over a few gusts: it sways back past its rest between them.
        let (mut low, mut high, mut under) = (0.0, 0.0, 0.0);
        for _ in 0..240 {
            let swayed = sway.frame([0.0; 3], 1.0 / 60.0).expect("an answer").expect("what sways");
            (low, high, under) = (low + out(&swayed, [1, 8, 1]), high + out(&swayed, [1, 44, 1]), under + out(&swayed, [1, -24, 1]).abs());
        }
        assert!(high > low && low > 0.0 && high > 1.0, "{low} low on the post, {high} high");
        assert_eq!(under, 0.0, "the ground");
    }
}
