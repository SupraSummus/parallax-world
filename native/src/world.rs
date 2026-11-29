//! A generated world's tiles: each level's voxels are tiles fixed in the
//! world, cubes TILE sites of the level a side (worldgen's tile_box), no
//! axis apart from the others: asked for, made and dropped by how far they
//! are from the camera, as the crow flies. Of each, only what may show is
//! generated (worldgen's tiles.rs): none of it above or below the world's
//! heights, nor where its layers say it is empty or buried; on the
//! world's threads, which share the world and what it keeps, a tile with
//! those above and below it if the world has heights (made_with), and
//! indexed there. Lit, a tile's sites are made into the light (Shared::make_tiles),
//! which reads them, or are those it made: once, for both.
//! Which tiles, and in what order, is up to the engine drawing them
//! (Wants): every update hands over what it asks for, most wanted first,
//! replacing the previous list. No other tile is made but with one asked
//! for, so turning asks for what comes into view. Tiles farther from the
//! camera than the engine may ask for (Wants's reach) are dropped, and
//! the light's with them (worldgen's Shared). A tile
//! never changes, so a chunk baked once all the tiles it reads are in
//! stays right whatever comes after (lattice's Tiles), but for an edit
//! (`change`): that replaces the tiles it meets, made again as of it,
//! which the voxels engine reads, the chunks engine not. Given light (worldgen's Shared),
//! the bakers' Lights read its tiles, each site as it is, where
//! they read them. Asked for light, for the voxels engine
//! (voxels.rs), the bricks of tiles made that its rays asked for are lit,
//! their voxels' light found: only what shows,
//! which in a world that is not flat is little of all a ball around the
//! eye holds. Lit anew (relight), the tiles are kept, their light found again;
//! kept settled (settler.rs), a tile is replaced as its bricks' light changes.
//! A coarser tile is made of what the tiles made below it show of it
//! (worldgen's Halves, kept in Below), where they stand for it, and made
//! again when more come (`halved`).

#[cfg(test)]
use std::collections::HashMap;
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, OnceLock};

use lattice::GRID_LEVELS;
pub use lattice::TileId;
use lattice::{ALPHA, BRICK, BRICK_SITES, Blocks, FastMap, FastSet, Grid, Holds, Tiles, alpha_of, medium};
use light::{Light, Shared};
use worldgen::grid::{Box3, Held};
use worldgen::tiles::{Halves, below, halves, made_with, parted, sites_from};

use crate::engine::voxels;
use crate::settler;
use crate::threads::Post;
use crate::view::Vec3;

/** Tiles are worldgen's: 2^TILE_SHIFT sites of their level wide. */
pub const TILE: i64 = worldgen::tiles::TILE;
pub const TILE_SHIFT: u32 = TILE.trailing_zeros();
const _: () = assert!(TILE == 1 << TILE_SHIFT);
/**
 * Sites past an engine's reach that tiles are made within, and how much
 * farther they are dropped: apart, so that a tile dropped is not asked
 * for a step on. Chosen, not derived: the levels no ray reads have no
 * reach, and the light of what is lit reads their tiles, the coarsest's
 * as far off as the world is high (worldgen's `top_steps`); nearer, those were made every frame.
 */
const KEPT: f64 = 256.0;
const DROPPED: f64 = 128.0;

/** Each grid level's heights (World::heights_at). */
pub type Heights = [(i64, i64); GRID_LEVELS];

/** The heights of `world` for each grid level. */
fn heights(world: &worldgen::World) -> Heights {
    std::array::from_fn(|level| world.heights_at(level as u32))
}

/**
 * A generated tile: its voxels, which of its bricks are whole and which
 * hold a medium, and, lit, its bricks' light as the voxels engine takes
 * it, found as it asks for them.
 */
pub struct Tile {
    pub grid: Arc<Grid>,
    /** By place in the grid's bricks, a bit each: whether all its sites are whole voxels; whether any is a medium's. */
    whole: Arc<[u64]>,
    media: Arc<[u64]>,
    /** By where a brick's sites are in the grid's cells (in bricks), voxels::light of it, once found (`relit`, in a tile of its own). */
    lights: Box<[OnceLock<Arc<[u32]>>]>,
}

/**
 * A level's tiles made so far, and their voxels as a walking body reads
 * them: as they were when it was taken. Both are held in blocks (lattice's Blocks),
 * so that the next, some tiles come or gone, costs as those do.
 */
#[derive(Clone)]
pub struct Level {
    pub tiles: Blocks<Arc<Tile>>,
    pub grids: Arc<Tiles>,
}

impl Tile {
    /** Tile `id`, unlit. */
    pub fn new(grid: Arc<Grid>) -> Tile {
        let whole = bricks(&grid, |sites| sites.iter().all(|&look| alpha_of(look) == ALPHA));
        let media = bricks(&grid, |sites| sites.iter().any(|&look| medium(look)));
        Tile { lights: unlit(&grid), grid, whole, media }
    }

    /** Tile `self` with none of its light found. */
    pub fn unlit(&self) -> Tile {
        Tile { lights: unlit(&self.grid), grid: self.grid.clone(), whole: self.whole.clone(), media: self.media.clone() }
    }

    /** The light of the brick whose sites start at `first` in the grid's cells (in bricks), if found. */
    pub fn light(&self, first: usize) -> Option<&Arc<[u32]>> {
        self.lights[first].get()
    }

    /** Finds the light of its brick whose sites start at `corner`, of `level`, by `light`, if it has voxels and not found yet. */
    pub fn lit(&self, level: u32, corner: [i32; 3], light: &mut Light) {
        let Ok(first) = usize::try_from(self.grid.brick(corner[0], corner[1], corner[2])) else { return };
        self.lights[first]
            .get_or_init(|| voxels::light(&self.grid, corner, |at| light.on_seen(level, at).map(|on| (on, light.glow(level, at)))));
    }

    /** Tile `self` with the light of each of `bricks` (where its sites start in the grid's cells, in bricks) as it says, the rest's as it was. */
    pub fn relit(&self, bricks: &[(usize, Arc<[u32]>)]) -> Tile {
        let mut lights: Vec<Option<Arc<[u32]>>> = self.lights.iter().map(|l| l.get().cloned()).collect();
        for (first, light) in bricks {
            lights[*first] = Some(light.clone());
        }
        let lights = lights.into_iter().map(|l| l.map_or_else(OnceLock::new, OnceLock::from)).collect();
        Tile { lights, grid: self.grid.clone(), whole: self.whole.clone(), media: self.media.clone() }
    }
}

/** No light found for any brick of `grid`. */
fn unlit(grid: &Grid) -> Box<[OnceLock<Arc<[u32]>>]> {
    (0..grid.cells.len() / BRICK_SITES).map(|_| OnceLock::new()).collect()
}

/**
 * By place in `grid`'s bricks, a bit each: whether `holds` the looks of
 * its sites. A brick with no voxels holds none; slots past the grid's box
 * neither, so a brick it cuts is not whole.
 */
fn bricks(grid: &Grid, holds: impl Fn(&[u32]) -> bool) -> Arc<[u64]> {
    let mut bits = vec![0; grid.bricks.len().div_ceil(64)];
    for (place, &at) in grid.bricks.iter().enumerate() {
        if let Ok(at) = usize::try_from(at)
            && holds(&grid.cells[at * BRICK_SITES..(at + 1) * BRICK_SITES])
        {
            bits[place / 64] |= 1 << (place % 64);
        }
    }
    bits.into()
}

impl Level {
    pub fn new(tiles: impl IntoIterator<Item = (TileId, Arc<Tile>)>) -> Level {
        let tiles: Blocks<Arc<Tile>> = tiles.into_iter().collect();
        let grids = Arc::new(Tiles::new(TILE_SHIFT, tiles.iter().map(|(id, t)| (id, t.grid.clone()))));
        Level { tiles, grids }
    }

    /** Takes `tile` as its tile `id`: its voxels are others' than those read so far (`grids`). What it held there before, if anything. */
    fn insert(&mut self, id: TileId, tile: Arc<Tile>) -> Option<Arc<Tile>> {
        Arc::make_mut(&mut self.grids).insert(id, tile.grid.clone());
        self.tiles.insert(id, tile)
    }

    /** Lets its tile `id` go, if it has it. */
    fn remove(&mut self, id: TileId) -> Option<Arc<Tile>> {
        let tile = self.tiles.remove(id)?;
        Arc::make_mut(&mut self.grids).remove(id);
        Some(tile)
    }

    /**
     * Whether a voxel of its tiles, or (`see_through`) one of a medium, is
     * in the box of sites from `lo` to `hi`, inclusive: read site by site
     * if it is small, else brick by brick, so it may say yes wrongly of a
     * large one, never no.
     */
    pub fn meets(&self, lo: [i32; 3], hi: [i32; 3], see_through: bool) -> bool {
        if (0..3).map(|d| i64::from(hi[d] - lo[d] + 1)).product::<i64>() <= BRICK_SITES as i64 {
            let kept = |look| if see_through { medium(look) } else { look != 0 };
            return within([lo, hi]).any(|q| self.grids.at(q[0], q[1], q[2]).is_some_and(kept));
        }
        self.bricks(
            lo,
            hi,
            |tile, place| if see_through { tile.media[place / 64] >> (place % 64) & 1 != 0 } else { tile.grid.bricks[place] >= 0 },
        )
        .any(|b| b)
    }

    /**
     * Whether every site from `lo` to `hi`, inclusive, holds a whole voxel:
     * whether all the bricks holding them are whole, all their tiles made.
     * So it may say no wrongly, never yes.
     */
    pub fn buried(&self, lo: [i32; 3], hi: [i32; 3]) -> bool {
        let tile = |v: i32| (v as i64).div_euclid(TILE) as i32;
        within([lo.map(tile), hi.map(tile)]).all(|id| {
            let Some(t) = self.tiles.get(id) else { return false };
            let g = &t.grid;
            let tile_lo = id.map(|v| (v as i64 * TILE) as i32);
            (0..3).all(|d| lo[d].max(tile_lo[d]) >= g.min[d] && hi[d].min(tile_lo[d] + TILE as i32 - 1) < g.min[d] + g.n[d])
        }) && self.bricks(lo, hi, |tile, place| tile.whole[place / 64] >> (place % 64) & 1 != 0).all(|b| b)
    }

    /** What `of` says of each brick of its tiles' grids that the box from `lo` to `hi` meets, given its tile and its place among the grid's bricks. */
    fn bricks<'a>(&'a self, lo: [i32; 3], hi: [i32; 3], of: impl Fn(&Tile, usize) -> bool + 'a) -> impl Iterator<Item = bool> + 'a {
        let tile = |v: i32| (v as i64).div_euclid(TILE) as i32;
        within([lo.map(tile), hi.map(tile)]).flat_map(move |id| {
            let found = self.tiles.get(id).map(|t| {
                let g = &t.grid;
                let count = g.n.map(|v| (v + BRICK - 1) / BRICK);
                let tile_lo = id.map(|v| (v as i64 * TILE) as i32);
                // The box within the grid, in its bricks.
                let from: [i32; 3] = std::array::from_fn(|d| (lo[d].max(tile_lo[d]).max(g.min[d]) - g.min[d]) / BRICK);
                let to: [i32; 3] = std::array::from_fn(|d| {
                    (hi[d].min(tile_lo[d] + TILE as i32 - 1).min(g.min[d] + g.n[d] - 1) - g.min[d]).div_euclid(BRICK)
                });
                within([from, to]).map(|[i, j, k]| of(t, ((k * count[1] + j) * count[0] + i) as usize)).collect::<Vec<_>>()
            });
            found.unwrap_or_default()
        })
    }
}

/** The points from `lo` to `hi`, inclusive: tiles, or cells. */
pub fn within([lo, hi]: [[i32; 3]; 2]) -> impl Iterator<Item = [i32; 3]> {
    (lo[2]..=hi[2]).flat_map(move |k| (lo[1]..=hi[1]).flat_map(move |j| (lo[0]..=hi[0]).map(move |i| [i, j, k])))
}

/** How the tiles are lit: not, by what reads them (the bakers' Lights), or here, the bricks the engine asks for (the voxels'). */
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Lit {
    Not,
    Reading,
    Bricks,
}

/**
 * What an engine reads of the world: each level's tiles as far around the
 * camera as it may ask for them whichever way it looks, `reach`, in the
 * level's sites (none if it reads none; those farther are dropped), lit
 * as `lit` says; and what it asks for, most wanted first: the tiles it
 * lacks for what is in view, and, lit here, the bricks of tiles made to light.
 */
pub struct Wants {
    pub reach: [Option<f64>; GRID_LEVELS],
    pub lit: Lit,
    pub asked: Arc<Vec<(usize, Piece)>>,
}

/** What a worker does, of a level: makes a tile, or lights a brick of one made, where its sites start. */
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Piece {
    Tile(TileId),
    Brick([i32; 3]),
}

/** A piece of a level, and the tile a brick is of. */
type Job = (usize, Piece, Option<Arc<Tile>>);

/** What the thread that draws has the workers do, in turn. */
enum Order {
    /**
     * Make or light `wanted`, most wanted first, in place of what was
     * wanted, but what is under way; into the light if `lit` (Wants's);
     * free what is `gone`, and forget the halves of tiles `unkept`; and
     * forget the light of `level` far from `camera`, past its `keep`.
     */
    Want { wanted: VecDeque<Job>, lit: bool, gone: Vec<Box<dyn Send>>, unkept: Vec<(usize, TileId)>, level: usize, camera: Vec3, keep: f64 },
    /** Light by this, from now on (World::relight). */
    Relight(Shared),
    /**
     * Edit `epoch` changed sites in box `b` (level 0): the light forgets
     * what it made near them (`lit_near`), before any tile is made as of it.
     */
    Edited { epoch: u64, b: Box3 },
}

/** What the workers tell the thread that draws: pieces taken to make or light, and a piece done; and what the settler tells. */
enum Done {
    Took(Vec<(usize, Piece)>),
    Made(Made),
    Settled(settler::Told),
}

/**
 * The light kept settled on a thread of its own (settler.rs), lighting
 * the bricks asked for in place of the workers: the orders it was given,
 * how many it said it read, once it had nothing left to do, and the
 * bricks it is to light, not lit yet.
 */
struct Settler {
    orders: Post<settler::Order>,
    sent: usize,
    read: usize,
    pending: FastSet<(usize, [i32; 3])>,
}

impl Settler {
    /** A settler of `world` lit by `shared`, working with `threads` threads more, telling the world by `send`. */
    fn spawn(world: Arc<worldgen::World>, shared: Shared, threads: usize, send: Sender<Done>) -> Settler {
        let settle = move |orders| settler::run(world, shared, threads, orders, move |told| _ = send.send(Done::Settled(told)));
        let orders = Post::spawn(|orders| vec![move || settle(orders)]);
        Settler { orders, sent: 0, read: 0, pending: FastSet::default() }
    }

    fn send(&mut self, order: settler::Order) {
        self.sent += 1;
        self.orders.send(order);
    }
}

/**
 * What the tiles made show of themselves the level up (worldgen's
 * Halves), by level and id, while the world keeps them: what a coarser
 * tile is made of where they stand for it, not generated; and how many
 * were put so far, for a coarser tile made before one was put to be made
 * again (World's `halved`).
 */
#[derive(Default)]
struct Below {
    halves: FastMap<(usize, TileId), Arc<Halves>>,
    put: u64,
}

/**
 * The workers' alone: the orders, and as they say, the pieces to make or
 * light, most wanted first, those being made or lit, the light, how many
 * times it changed, whether tiles are made into it (`lit`), what to free,
 * and where the light is to forget from, if asked since it last did.
 */
struct Queue {
    orders: Receiver<Order>,
    wanted: VecDeque<Job>,
    in_flight: FastSet<(usize, Piece)>,
    shared: Option<Shared>,
    lighting: u32,
    lit: bool,
    gone: Vec<Box<dyn Send>>,
    forget: Option<(usize, Vec3, f64)>,
    /** The last edit read (Order::Edited): a tile made from now on is made as of it. */
    edited: u64,
    /** What the tiles made show the level up, shared with the workers, which lock it alone. */
    below: Arc<Mutex<Below>>,
}

impl Queue {
    /** Takes the orders given since it last did; false once the world is gone. */
    fn read(&mut self) -> bool {
        loop {
            let order = match self.orders.try_recv() {
                Ok(order) => order,
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => return false,
            };
            match order {
                Order::Want { mut wanted, lit, mut gone, unkept, level, camera, keep } => {
                    wanted.retain(|job| !self.in_flight.contains(&(job.0, job.1)));
                    self.gone.append(&mut gone);
                    let mut below = self.below.lock().expect("below");
                    self.gone.extend(unkept.iter().filter_map(|tile| below.halves.remove(tile)).map(|h| Box::new(h) as Box<dyn Send>));
                    (self.wanted, self.lit, self.forget) = (wanted, lit, Some((level, camera, keep)));
                }
                Order::Relight(shared) => {
                    self.shared = Some(shared);
                    self.lighting += 1;
                }
                // Forgotten here, under the queue's lock: no worker takes a tile to make till it is.
                Order::Edited { epoch, b } => {
                    if let Some(shared) = &self.shared {
                        self.gone.extend(shared.edited(|level, key| lit_near(level, b, key.map(|v| v as i32))));
                    }
                    self.edited = epoch;
                }
            }
        }
    }
}

/** A piece done, of a level: a tile made, or a brick lit (its light in its tile). */
struct Made {
    level: usize,
    piece: Piece,
    tile: Option<Arc<Tile>>,
    /** The last edit it was made as of. */
    edited: u64,
    /** A tile's: how many halves were put (Below) when it read them, and the count its own were put as. */
    read: u64,
    put: Option<u64>,
}

/**
 * The world's tiles as the thread that draws has them: it orders its
 * threads to make and light them, and follows what they do from what
 * they tell it (Done), waiting for none of them (threads.rs).
 */
pub struct World {
    /** Per level, the tiles made so far, as engines read them. */
    levels: Vec<Arc<Level>>,
    /** How far out of its rest matter about the camera is, if any sways (sway.rs): engines that can draw it there. */
    pub swayed: Option<Arc<crate::sway::Swayed>>,
    /** The level whose far tiles the next update drops: one each, in turn. */
    sweeping: usize,
    pub heights: Heights,
    /** The threads it makes tiles on, which engines may take as many of. */
    pub threads: usize,
    /** The world its threads make, and the light (if any) it is made into, for Lights of the bakers' own. */
    world: Arc<worldgen::World>,
    shared: Option<Shared>,
    orders: Post<Order>,
    done: Receiver<Done>,
    /** What the workers tell it by, for a settler to tell it by too. */
    send: Sender<Done>,
    /** Lit, the light kept settled (`settle`), lighting the bricks asked for in place of the workers. */
    settler: Option<Settler>,
    /** Received by wait(), not taken yet. */
    early: Vec<Done>,
    /** What it last wanted, but what was taken since; and what was taken, not done yet: as its threads told. */
    wanted: FastSet<(usize, Piece)>,
    in_flight: FastSet<(usize, Piece)>,
    /** Tiles shown as they were before an edit that meets them, by level and id: the edit, which they are made again as of. */
    stale: FastMap<(usize, TileId), u64>,
    /** How many halves were put (Below) when each tile shown read them, by level and id. */
    read: FastMap<(usize, TileId), u64>,
    /** Tiles shown as made before halves of tiles below them were put, by level and id: how many, which they are made again as of. */
    halved: FastMap<(usize, TileId), u64>,
    /** Each worker's clock (own_clock), once it runs. */
    #[cfg(target_os = "linux")]
    clocks: Arc<[OnceLock<libc::clockid_t>]>,
}

/** How far tile `id` of `level` is from the camera (lattice units), in the level's sites. */
fn distance(level: usize, camera: Vec3, id: TileId) -> f64 {
    let n = (1u64 << level) as f64;
    let off = |d: usize| {
        let (lo, hi) = ((id[d] as i64 * TILE) as f64, ((id[d] as i64 + 1) * TILE) as f64);
        (lo - camera[d] / n).max(camera[d] / n - hi).max(0.0)
    };
    (0..3).map(|d| off(d).powi(2)).sum::<f64>().sqrt()
}

/** The tiles of `level` within `reach` of the camera (lattice units) in the level's sites, nearest first. */
fn around(level: usize, camera: Vec3, reach: f64) -> Vec<(f64, TileId)> {
    // The first tile whose end is not short of `reach` below each way, and the last whose start is not past it above.
    let at = camera.map(|v| v / (1u64 << level) as f64 / TILE as f64);
    let r = reach / TILE as f64;
    let (lo, hi) = (at.map(|v| (v - r).ceil() as i32 - 1), at.map(|v| (v + r).floor() as i32));
    let mut around: Vec<(f64, TileId)> =
        within([lo, hi]).map(|id| (distance(level, camera, id), id)).filter(|(d, _)| *d <= reach).collect();
    around.sort_by(|a, b| a.0.total_cmp(&b.0));
    around
}

/**
 * Puts the calling thread, a worker, behind the thread that draws, which
 * waits for none: as many workers as cores would else keep it from its own.
 */
pub fn behind_drawing() {
    // SAFETY: setpriority only reads its arguments; on Linux, who 0 is this thread alone.
    #[cfg(target_os = "linux")]
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, 10);
    }
}

/** The clock of the calling thread's time on a core, to read from another (World::worked). */
#[cfg(target_os = "linux")]
fn own_clock() -> libc::clockid_t {
    let mut clock = 0;
    // SAFETY: pthread_getcpuclockid only writes the clock of this thread, which is running.
    unsafe { libc::pthread_getcpuclockid(libc::pthread_self(), &mut clock) };
    clock
}

/** What makes tiles and lights bricks, on a thread of its own: the world all share, and a Light of its own. */
struct Worker {
    world: Arc<worldgen::World>,
    /** Made once there are tiles to light, and again when the light changes. */
    light: Option<(u32, Light)>,
    below: Arc<Mutex<Below>>,
}

/** A job taken off the queue, and what the queue said then: its light, how many times that changed, whether it is read, the last edit. */
type Taken = (Job, Option<Shared>, u32, bool, u64);

impl Worker {
    fn new(world: Arc<worldgen::World>, below: Arc<Mutex<Below>>) -> Worker {
        Worker { world, light: None, below }
    }

    /** The most wanted job, if any, now under way, with the tiles made with its own; and the pieces it took. */
    fn take(&self, q: &mut Queue) -> Option<(Taken, Vec<(usize, Piece)>)> {
        let job = q.wanted.pop_front()?;
        let mut took = vec![(job.0, job.1)];
        // Those wanted that are made with it wait no more.
        if let Piece::Tile(id) = job.1 {
            took.extend(made_with(&self.world, job.0 as u32, id.map(i64::from)).map(|key| (job.0, Piece::Tile(key.map(|v| v as i32)))));
            let with: FastSet<_> = took.iter().copied().collect();
            q.wanted.retain(|job| !with.contains(&(job.0, job.1)));
        }
        q.in_flight.extend(took.iter().copied());
        Some(((job, q.shared.clone(), q.lighting, q.lit, q.edited), took))
    }

    fn make(&mut self, ((level, piece, of), shared, lighting, lit, edited): Taken) -> Vec<Made> {
        match piece {
            Piece::Brick(corner) => {
                self.light.take_if(|(l, _)| *l != lighting);
                let world = &self.world;
                let (_, light) =
                    self.light.get_or_insert_with(|| (lighting, Light::new(world.clone(), shared.expect("light to light tiles with"))));
                // A tile lit anew since (relight) is let go, and this light with it.
                of.expect("the tile of a brick").lit(level as u32, corner, light);
                vec![Made { level, piece, tile: None, edited, read: 0, put: None }]
            }
            Piece::Tile(id) => {
                let (world, key) = (&self.world, id.map(i64::from));
                let tiles: Vec<[i64; 3]> = made_with(world, level as u32, key).collect();
                // What the tiles made below show of these, as kept from now: they are made of that where it stands for them.
                let read = self.below.lock().expect("below").put;
                let known = |level: u32, key: [i64; 3]| {
                    let below = self.below.lock().expect("below");
                    below.halves.get(&(level as usize, key.map(|v| v as i32))).cloned()
                };
                let anew = below(world, level as u32, key).into_iter().any(|k| known(level as u32 - 1, k).is_some());
                let make = || sites_from(world, level as u32, key, &world.edits.sites(), &known);
                // Read by light, its sites are the light's: made once, or anew of what is below.
                let sites = match shared.filter(|_| lit) {
                    Some(shared) => shared.sites(world, level as u32, key, anew, make),
                    None => Arc::new(OnceLock::from(make())),
                };
                let sites = sites.get().expect("made");
                let put = (level + 1 < GRID_LEVELS).then(|| {
                    let halves = Arc::new(halves(world, level as u32, key, sites));
                    let mut below = self.below.lock().expect("below");
                    below.put += 1;
                    for t in &tiles {
                        below.halves.insert((level, t.map(|v| v as i32)), halves.clone());
                    }
                    below.put
                });
                let tile = |(key, grid): ([i64; 3], Grid)| {
                    let (piece, tile) = (Piece::Tile(key.map(|v| v as i32)), Some(Arc::new(Tile::new(Arc::new(grid)))));
                    Made { level, piece, tile, edited, read, put }
                };
                parted(sites, world, level as u32, key).into_iter().map(tile).collect()
            }
        }
    }
}

/**
 * A worker's: the orders as they come, the light's forgetting, the most
 * wanted piece at a time; parked when there is none, till the world is gone.
 */
fn work(worker: &mut Worker, queue: &Mutex<Queue>, send: &Sender<Done>) {
    loop {
        let (gone, forget, taken) = {
            let mut q = queue.lock().expect("queue");
            if !q.read() {
                return;
            }
            (std::mem::take(&mut q.gone), q.forget.take().zip(q.shared.clone()), worker.take(&mut q))
        };
        // What the world let go, and the light forgets, is long to free: here, not where it is drawn.
        drop(gone);
        if let Some(((level, camera, keep), shared)) = forget {
            drop(shared.forget(|l, key| l == level && far(level, camera, keep, key.map(|k| k as i32))));
        }
        let Some((taken, took)) = taken else {
            std::thread::park();
            continue;
        };
        // Taken, then done: so the thread that draws knows of each piece under way till it is done.
        _ = send.send(Done::Took(took.clone()));
        let made = worker.make(taken);
        // Under way no more before it is told done: asked for again once told, it is not taken for under way still.
        let mut q = queue.lock().expect("queue");
        for piece in &took {
            q.in_flight.remove(piece);
        }
        drop(q);
        for made in made {
            _ = send.send(Done::Made(made));
        }
    }
}

impl World {
    /**
     * `world`, generated (into `shared` if given,
     * the light it can be lit by) and indexed on `threads` threads; not lit yet.
     */
    pub fn new(world: worldgen::World, shared: Option<Shared>, threads: usize) -> World {
        assert!(threads > 0, "a world made on no threads");
        let world = Arc::new(world);
        let heights = heights(&world);
        let (send, done) = channel();
        #[cfg(target_os = "linux")]
        let clocks: Arc<[OnceLock<libc::clockid_t>]> = (0..threads).map(|_| OnceLock::new()).collect();
        let orders = Post::spawn(|orders| {
            let queue = Queue {
                orders,
                wanted: VecDeque::new(),
                in_flight: FastSet::default(),
                shared: shared.clone(),
                lighting: 0,
                lit: false,
                gone: Vec::new(),
                forget: None,
                edited: 0,
                below: Arc::default(),
            };
            let below = queue.below.clone();
            let queue = Arc::new(Mutex::new(queue));
            (0..threads)
                .map(|i| {
                    let (world, queue, send, below) = (world.clone(), queue.clone(), send.clone(), below.clone());
                    #[cfg(target_os = "linux")]
                    let clocks = clocks.clone();
                    move || {
                        behind_drawing();
                        #[cfg(target_os = "linux")]
                        clocks[i].set(own_clock()).expect("a clock once");
                        #[cfg(not(target_os = "linux"))]
                        let _ = i;
                        work(&mut Worker::new(world, below), &queue, &send)
                    }
                })
                .collect()
        });
        World {
            levels: (0..GRID_LEVELS).map(|_| Arc::new(Level::new([]))).collect(),
            swayed: None,
            sweeping: 0,
            heights,
            threads,
            world,
            shared,
            orders,
            done,
            send,
            settler: None,
            early: Vec::new(),
            wanted: FastSet::default(),
            in_flight: FastSet::default(),
            stale: FastMap::default(),
            read: FastMap::default(),
            halved: FastMap::default(),
            #[cfg(target_os = "linux")]
            clocks,
        }
    }

    /** The tiles of `level` made so far. */
    pub fn level(&self, level: usize) -> &Arc<Level> {
        &self.levels[level]
    }

    /** A Light of the world for each who asks, if it was given light: it lights what they read from the tiles' light. */
    pub fn light(&self) -> Option<impl Fn() -> Light + Send + Sync + 'static> {
        let world = self.world.clone();
        self.shared.clone().map(|shared| move || Light::new(world.clone(), shared.clone()))
    }

    /**
     * The tiles of `level` within `reach` of the camera, in its sites, not
     * made yet, nearest first: what one who reads all around there lacks,
     * as a body does of the ground it walks on.
     */
    pub fn lacking(&self, level: usize, reach: f64, camera: Vec3) -> Vec<TileId> {
        around(level, camera, reach).into_iter().map(|(_, id)| id).filter(|&id| self.levels[level].tiles.get(id).is_none()).collect()
    }

    /** The light it is lit by, if any. */
    pub fn shared(&self) -> Option<&Shared> {
        self.shared.as_ref()
    }

    /**
     * Lights the world anew by `shared`, its own light under another
     * brightness or tolerance (Shared::under, Shared::settling): the tiles made
     * are kept, their light to find again, and what is being lit lights
     * tiles let go; engines that read its light (Lit) are to be made again,
     * as it returns. Kept settled (`settle`), the light settles anew where
     * it is, shown as it does: nothing is to be made again.
     */
    pub fn relight(&mut self, shared: Shared) -> bool {
        self.shared = Some(shared.clone());
        self.orders.send(Order::Relight(shared.clone()));
        if let Some(settler) = &mut self.settler {
            settler.send(settler::Order::Light(shared));
            return false;
        }
        self.unlight();
        true
    }

    /**
     * Keeps its light settled as it changes (settler.rs), or finds it anew
     * each time, as Light does: the tiles' light found again either way.
     * Returns whether that changed, and engines are to be made again.
     */
    pub fn settle(&mut self, settled: bool) -> bool {
        let Some(shared) = self.shared.clone().filter(|_| settled != self.settler.is_some()) else { return false };
        self.settler = settled.then(|| Settler::spawn(self.world.clone(), shared, self.threads, self.send.clone()));
        self.unlight();
        true
    }

    /** Its tiles kept, their light to find again. */
    fn unlight(&mut self) {
        for level in &mut self.levels {
            *level = Arc::new(Level::new(level.tiles.iter().map(|(id, tile)| (id, Arc::new(tile.unlit())))));
        }
    }

    /** Takes `sites` (level 0) out of the world: `change`, each to hold nothing, holding on to nothing. */
    pub fn take_out(&mut self, sites: impl IntoIterator<Item = [i64; 3]>) -> bool {
        self.change(sites.into_iter().map(|site| (site, (Held::default(), 0))))
    }

    /**
     * Has each of `changes` (level-0 sites) hold what it says, holding on
     * as it says (worldgen's Edits): the tiles they are in, at every
     * level, are made again as of the edit, shown as they were till they
     * are; those near them (`lit_near`) are lit again. Returns whether
     * anything changed.
     */
    pub fn change(&mut self, changes: impl IntoIterator<Item = ([i64; 3], (Held, Holds))>) -> bool {
        let Some((epoch, b)) = self.world.edits.change(changes) else { return false };
        for (level, tiles) in self.levels.iter_mut().enumerate() {
            let [lo, hi] = tiles_of(level, b);
            for id in within([lo.map(|v| v - 1), hi.map(|v| v + 1)]) {
                let Some(tile) = tiles.tiles.get(id).map(|t| Arc::new(t.unlit())) else { continue };
                if meets(level, b, id) {
                    self.stale.insert((level, id), epoch);
                }
                Arc::make_mut(tiles).insert(id, tile);
            }
        }
        self.orders.send(Order::Edited { epoch, b });
        if let Some(settler) = &mut self.settler {
            settler.send(settler::Order::Edited(b));
        }
        true
    }

    /** The world its threads make, with its edits. */
    pub fn world(&self) -> &Arc<worldgen::World> {
        &self.world
    }

    /** Whether it shows a tile as it was before an edit, to make again. */
    pub fn editing(&self) -> bool {
        !self.stale.is_empty()
    }

    /** Tiles being made and bricks lit, or waiting to be; and a settler's, while it has work. */
    pub fn making(&self) -> usize {
        let settling = self.settler.as_ref().map_or(0, |s| s.pending.len() + usize::from(s.read < s.sent));
        self.wanted.len() + self.in_flight.len() + settling
    }

    /** Whether it lacks a tile `wants` asks for, or shows one as it was before an edit, or before what is below it was made. */
    pub fn lacks(&self, wants: &Wants) -> bool {
        !self.stale.is_empty()
            || !self.halved.is_empty()
            || wants.asked.iter().any(|&(level, piece)| matches!(piece, Piece::Tile(id) if self.levels[level].tiles.get(id).is_none()))
    }

    /** What it owes the view, as its threads last told: the tiles to make and the bricks to light, waiting or under way. */
    pub fn owed(&self) -> [usize; 2] {
        let pieces = self.wanted.iter().chain(&self.in_flight).map(|job| job.1);
        pieces.fold([0, 0], |[tiles, bricks], piece| match piece {
            Piece::Tile(_) => [tiles + 1, bricks],
            Piece::Brick(_) => [tiles, bricks + 1],
        })
    }

    /**
     * Seconds each of its threads has had on a core, so far: what its work
     * costs, whatever else the cores were busy with (none, off Linux).
     */
    pub fn worked(&self) -> Vec<f64> {
        #[cfg(target_os = "linux")]
        {
            let time = |&clock: &libc::clockid_t| {
                let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
                // SAFETY: clock_gettime only writes `t`; the clock is of a worker, which never ends.
                unsafe { libc::clock_gettime(clock, &mut t) };
                t.tv_sec as f64 + t.tv_nsec as f64 * 1e-9
            };
            self.clocks.iter().filter_map(OnceLock::get).map(time).collect()
        }
        #[cfg(not(target_os = "linux"))]
        Vec::new()
    }

    /**
     * Waits until its threads tell of a piece taken or done: for those
     * that want all of a view (main.rs's `complete`), never in a frame.
     */
    pub fn wait(&mut self) {
        self.early.extend(self.done.recv());
    }

    /**
     * Takes the tiles made, drops those far from the camera (lattice
     * units), a level's each time, in turn (none comes to be far in a few
     * frames), and has done what `wants` asks for, most wanted first: the
     * tiles it names made, and, lit here, the bricks lit, what shows
     * (rays ask for them), small, and in a world that is not flat, little
     * of the tiles made. No other tile is made but with one it names
     * (made_with). What it lets go, its threads free: that is long.
     * Returns whether any level's tiles changed.
     */
    pub fn update(&mut self, camera: Vec3, wants: &Wants) -> bool {
        let Wants { reach, lit, asked } = wants;
        let lit = *lit;
        assert!(lit == Lit::Not || self.shared.is_some(), "a world lit with no light");
        // Tiles are made no farther from the camera than `keep` (in the level's sites), and dropped once farther still.
        let keep = |level: usize| reach[level].unwrap_or(0.0) + KEPT;
        let mut changed = false;
        let mut made = Vec::new();
        let dones: Vec<Done> = std::mem::take(&mut self.early).into_iter().chain(self.done.try_iter()).collect();
        for done in dones {
            match done {
                Done::Took(took) => {
                    for piece in took {
                        self.wanted.remove(&piece);
                        self.in_flight.insert(piece);
                    }
                }
                Done::Made(piece) => {
                    self.in_flight.remove(&(piece.level, piece.piece));
                    made.push(piece);
                }
                Done::Settled(told) => changed |= self.settled(told),
            }
        }
        let far = |level: usize, id: TileId| far(level, camera, keep(level), id);
        let mut gone: Vec<Box<dyn Send>> = Vec::new();
        let mut unkept: Vec<(usize, TileId)> = Vec::new();
        for Made { level, piece, tile, edited, read, put } in made {
            let (Piece::Tile(id), Some(tile)) = (piece, tile) else { continue };
            // Made with one asked for, a tile may be far, or here already: that one is kept, with its light; but
            // one shown as it was before an edit gives way to one made as of it, and one made before it is made again;
            // and one made before halves below it were put, to one made after, as soon as it is no older.
            let (stale, halved) = (self.stale.get(&(level, id)).copied(), self.halved.get(&(level, id)).copied());
            let replaces = match (stale, halved) {
                (Some(edit), _) if edited < edit => false,
                (None, None) => self.levels[level].tiles.get(id).is_none(),
                _ => true,
            };
            if far(level, id) || !replaces {
                gone.push(Box::new(tile));
                // Its halves put meanwhile go with it, if it is not shown.
                if put.is_some() && self.levels[level].tiles.get(id).is_none() {
                    unkept.push((level, id));
                }
                continue;
            }
            if stale.is_some() {
                self.stale.remove(&(level, id));
            }
            if halved.is_some_and(|halves| read >= halves) {
                self.halved.remove(&(level, id));
            }
            self.read.insert((level, id), read);
            gone.extend(Arc::make_mut(&mut self.levels[level]).insert(id, tile).map(|was| Box::new(was) as Box<dyn Send>));
            changed = true;
            // The coarser tiles over it shown as made before its halves were put are made again.
            if let Some(put) = put.filter(|_| level + 1 < GRID_LEVELS) {
                let over = made_with(&self.world, level as u32 + 1, id.map(|v| i64::from(v.div_euclid(2))));
                for o in over.map(|o| (level + 1, o.map(|v| v as i32))) {
                    if self.levels[o.0].tiles.get(o.1).is_some() && self.read.get(&o).is_none_or(|&read| read < put) {
                        let halves = self.halved.entry(o).or_insert(put);
                        *halves = (*halves).max(put);
                    }
                }
            }
        }
        let level = self.sweeping;
        self.sweeping = (level + 1) % GRID_LEVELS;
        let dropped: Vec<TileId> = self.levels[level].tiles.iter().map(|(id, _)| id).filter(|&id| far(level, id)).collect();
        if !dropped.is_empty() {
            for &id in &dropped {
                self.stale.remove(&(level, id));
                self.halved.remove(&(level, id));
                self.read.remove(&(level, id));
                unkept.push((level, id));
            }
            if let Some(settler) = &mut self.settler {
                settler.pending.retain(|&(l, corner)| l != level || !dropped.contains(&corner.map(|v| v.div_euclid(TILE as i32))));
                settler.send(settler::Order::Forget(level, dropped.clone()));
            }
            let tiles = Arc::make_mut(&mut self.levels[level]);
            gone.extend(dropped.into_iter().filter_map(|id| tiles.remove(id)).map(|tile| Box::new(tile) as Box<dyn Send>));
            changed = true;
        }

        let (mut list, mut listed) = (VecDeque::new(), FastSet::default());
        // Tiles shown as they were before an edit first: what was cut is near, and nothing else asks for them.
        for &(level, id) in self.stale.keys() {
            let piece = (level, Piece::Tile(id));
            if !self.in_flight.contains(&piece) && listed.insert(piece) {
                list.push_back((level, piece.1, None));
            }
        }
        let unlit = |tile: &Tile, [x, y, z]: [i32; 3]| usize::try_from(tile.grid.brick(x, y, z)).is_ok_and(|f| tile.light(f).is_none());
        let mut settle = Vec::new();
        for &(level, piece) in asked.iter() {
            let tiles = &self.levels[level].tiles;
            let job = match piece {
                Piece::Tile(id) => (distance(level, camera, id) <= keep(level) && tiles.get(id).is_none()).then_some(None),
                Piece::Brick(corner) => {
                    let id = corner.map(|v| v.div_euclid(TILE as i32));
                    // Not of a tile shown as it was before an edit: it is to be made again, and lit as it is then.
                    let tile = tiles.get(id).filter(|t| lit == Lit::Bricks && unlit(t, corner) && !self.stale.contains_key(&(level, id)));
                    // Kept settled, a brick is lit by the settler, once.
                    if let (Some(settler), Some(tile)) = (&mut self.settler, tile) {
                        if settler.pending.insert((level, corner)) {
                            settle.push((level, corner, tile.grid.clone()));
                        }
                        continue;
                    }
                    tile.map(|t| Some(t.clone()))
                }
            };
            if let Some(of) = job
                && !self.in_flight.contains(&(level, piece))
                && listed.insert((level, piece))
            {
                list.push_back((level, piece, of));
            }
        }
        if let Some(settler) = &mut self.settler
            && !settle.is_empty()
        {
            settler.send(settler::Order::Bricks(settle));
        }
        // Tiles shown as made before halves below them were put last, as they show what they are, if not all of it;
        // and once no tile below is to be made, so that each is made again once for all of them.
        let waits = |level: usize, id: TileId| {
            let eight = (0..8).map(move |k: i32| (level - 1, [0, 1, 2].map(|a| 2 * id[a] + (k >> a & 1))));
            eight.into_iter().any(|(l, child)| {
                let piece = (l, Piece::Tile(child));
                listed.contains(&piece)
                    || self.in_flight.contains(&piece)
                    || self.stale.contains_key(&(l, child))
                    || self.halved.contains_key(&(l, child))
            })
        };
        let halved: Vec<(usize, TileId)> = self.halved.keys().copied().filter(|&(level, id)| !waits(level, id)).collect();
        for (level, id) in halved {
            let piece = (level, Piece::Tile(id));
            if !self.in_flight.contains(&piece) && listed.insert(piece) {
                list.push_back((level, piece.1, None));
            }
        }
        // One taken and done since what was done was read above may be asked for and made again: the second is dropped.
        self.wanted = listed;
        self.orders.send(Order::Want { wanted: list, lit: lit != Lit::Not, gone, unkept, level, camera, keep: keep(level) });
        changed
    }

    /** Takes what its settler told: bricks lit, put in their tiles if those are as it lit them. Returns whether any tile changed. */
    fn settled(&mut self, told: settler::Told) -> bool {
        let Some(settler) = &mut self.settler else { return false };
        match told {
            settler::Told::Idle(read) => {
                settler.read = read;
                false
            }
            settler::Told::Lit(settler::Lit { level, id, grid, bricks }) => {
                for (corner, _, _) in &bricks {
                    settler.pending.remove(&(level, *corner));
                }
                let Some(tile) = self.levels[level].tiles.get(id).filter(|t| Arc::ptr_eq(&t.grid, &grid)) else { return false };
                let bricks: Vec<_> = bricks.into_iter().map(|(_, first, light)| (first, light)).collect();
                let tile = Arc::new(tile.relit(&bricks));
                Arc::make_mut(&mut self.levels[level]).insert(id, tile);
                true
            }
        }
    }
}

/** The tiles of `level` box `b` of level-0 sites meets, from first to last: those it reads them at. */
fn tiles_of(level: usize, b: Box3) -> [TileId; 2] {
    let tile = |v: i64| v.div_euclid(1 << level).div_euclid(TILE) as i32;
    [b.min.map(tile), b.max.map(|v| tile(v - 1))]
}

/** Whether tile `id` of `level` holds any site of box `b` (level 0). */
fn meets(level: usize, b: Box3, id: TileId) -> bool {
    let [lo, hi] = tiles_of(level, b);
    (0..3).all(|d| (lo[d]..=hi[d]).contains(&id[d]))
}

/**
 * Whether tile `id` of `level` is near box `b` (level 0), a tile or less
 * away: lit anew after an edit there. The light from farther, a shadow
 * cast past it, is as it was, till lit anew (World::relight).
 */
fn lit_near(level: usize, b: Box3, id: TileId) -> bool {
    let [lo, hi] = tiles_of(level, b);
    (0..3).all(|d| (lo[d] - 1..=hi[d] + 1).contains(&id[d]))
}

/** Whether tile `id` of `level` is far enough from the camera (lattice units) to drop, kept within `keep` (World::update). */
fn far(level: usize, camera: Vec3, keep: f64, id: TileId) -> bool {
    distance(level, camera, id) > keep + DROPPED
}

/** For tests: the tiles of `level` of `world`, unlit, that meet the cube reaching `reach` sites each way from `centre`. */
#[cfg(test)]
pub fn tiles_about(world: &worldgen::World, level: u32, centre: [i32; 3], reach: i32) -> HashMap<TileId, Arc<Tile>> {
    let tile = |v: i32| v.div_euclid(TILE as i32);
    let mut tiles = HashMap::new();
    for id in within([centre.map(|v| tile(v - reach)), centre.map(|v| tile(v + reach - 1))]) {
        if !tiles.contains_key(&id) {
            let made =
                worldgen::tiles::make_tiles(world, level, id.map(i64::from)).into_iter().map(|(key, grid)| (key.map(|v| v as i32), grid));
            tiles.extend(made.map(|(id, grid)| (id, Arc::new(Tile::new(Arc::new(grid))))));
        }
    }
    tiles.retain(|id, _| (0..3).all(|d| (tile(centre[d] - reach)..=tile(centre[d] + reach - 1)).contains(&id[d])));
    tiles
}

#[cfg(test)]
mod tests {
    use super::*;

    /** The coarsest level's tiles around the origin, by tile, their bricks' light, each brick of voxels asked for, as the voxels engine asks. */
    fn lit(world: &mut World) -> Vec<(TileId, Vec<Option<Vec<u32>>>)> {
        let coarsest = GRID_LEVELS - 1;
        let reach = std::array::from_fn(|l| (l == coarsest).then_some(TILE as f64));
        let mut wants = Wants { reach, lit: Lit::Bricks, asked: Arc::default() };
        loop {
            world.update([0.0; 3], &wants);
            let lacking = world.lacking(coarsest, TILE as f64, [0.0; 3]).into_iter().map(|id| (coarsest, Piece::Tile(id)));
            let tiles = world.level(coarsest).tiles.iter().map(|(_, t)| t);
            let bricks = tiles.flat_map(|t| corners(&t.grid)).map(|c| (coarsest, Piece::Brick(c)));
            let asked: Vec<_> = lacking.chain(bricks).collect();
            if asked != *wants.asked {
                wants.asked = Arc::new(asked);
            } else if world.making() == 0 {
                break;
            } else {
                world.wait();
            }
        }
        let light =
            |t: &Tile| -> Vec<_> { (0..t.grid.cells.len() / lattice::BRICK_SITES).map(|f| t.light(f).map(|l| l.to_vec())).collect() };
        let mut lights: Vec<_> = world.level(coarsest).tiles.iter().map(|(id, t)| (id, light(t))).collect();
        lights.sort();
        assert!(lights.iter().any(|(_, l)| l.iter().any(Option::is_some)), "some light found");
        lights
    }

    /** Where the sites of each brick of `grid` with voxels start. */
    fn corners(grid: &Grid) -> impl Iterator<Item = [i32; 3]> + '_ {
        let count = grid.n.map(|v| (v + lattice::BRICK - 1) / lattice::BRICK);
        (grid.bricks.iter().enumerate()).filter(|(_, first)| **first >= 0).map(move |(place, _)| {
            let b = place as i32;
            let at = [b % count[0], b / count[0] % count[1], b / count[0] / count[1]];
            std::array::from_fn(|d| grid.min[d] + at[d] * lattice::BRICK)
        })
    }

    #[test]
    fn tiles_are_asked_for_alike_whichever_way_they_lie() {
        // Around a corner of tiles, each tile's turns and mirrors (the cube's 48) are as far, so asked for alike.
        let around = around(2, [0.0; 3], 3.0 * TILE as f64);
        let at: HashMap<TileId, f64> = around.iter().map(|&(d, id)| (id, d)).collect();
        assert!(around.windows(2).all(|w| w[0].0 <= w[1].0), "nearest first");
        assert!(at.contains_key(&[0, 3, 0]) && at.contains_key(&[0, -4, 0]), "above and below as far as along x and z");
        for (&id, &d) in &at {
            for turn in [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
                for mirror in 0..8 {
                    let other: TileId = std::array::from_fn(|a| if mirror >> a & 1 == 1 { -1 - id[turn[a]] } else { id[turn[a]] });
                    assert_eq!(at.get(&other), Some(&d), "{id:?} and {other:?}");
                }
            }
        }
    }

    /** Red ground under y = 0. */
    fn ground() -> worldgen::World {
        use worldgen::generator::{Field, Generator, KindDef, Layer, Op};
        let kinds = vec![KindDef { name: "ground", kind_type: 10, colors: &["#ff0000"], walk_through: false, glows: false, medium: false }];
        let ground = Field::at("ground", 0.0, Op::Fill, |_, y, _| (y < 0).then_some((0, None)));
        let generator = Generator { kinds, seed: 1, layers: vec![Layer::Field(ground)] };
        worldgen::World { generator, spawn: [0; 3], heights: Some((-64, 64)), points: Vec::new(), edits: Default::default() }
    }

    /** Has `world` make the tiles of levels 0 to 2 a tile around the origin, and what it owes. */
    fn made(world: &mut World, lit: Lit) {
        let reach = std::array::from_fn(|l| (l <= 2).then_some(TILE as f64));
        let mut wants = Wants { reach, lit, asked: Arc::default() };
        loop {
            world.update([0.0; 3], &wants);
            let asked: Vec<_> =
                (0..=2).flat_map(|l| world.lacking(l, TILE as f64, [0.0; 3]).into_iter().map(move |id| (l, Piece::Tile(id)))).collect();
            if asked != *wants.asked {
                wants.asked = Arc::new(asked);
            } else if world.making() == 0 {
                break;
            } else {
                world.wait();
            }
        }
    }

    /**
     * Posts a site thick, at every other x and z: level 1, generated, reads
     * its sites at even ones, so is whole; made where level 0 is made, it
     * shows what level 0 does, half along the ground, lit or not.
     */
    #[test]
    fn a_coarser_tile_shows_what_the_tiles_made_under_it_do() {
        use light::Brightness;
        use worldgen::generator::{Field, Generator, KindDef, Layer, Op};
        let posts = || {
            let kinds =
                vec![KindDef { name: "posts", kind_type: 10, colors: &["#806040"], walk_through: false, glows: false, medium: false }];
            let posts =
                Field::at("posts", 0.0, Op::Fill, |x, y, z| (y < 0 && x.rem_euclid(2) == 0 && z.rem_euclid(2) == 0).then_some((0, None)));
            let generator = Generator { kinds, seed: 1, layers: vec![Layer::Field(posts)] };
            worldgen::World { generator, spawn: [0; 3], heights: Some((-64, 64)), points: Vec::new(), edits: Default::default() }
        };
        let site = [3, -3, 3];
        let generated = worldgen::tiles::make_sites(&posts(), 1, [0; 3]).alpha(site[0] as i64, site[1] as i64, site[2] as i64);
        assert_eq!(generated, ALPHA, "whole as generated");
        let day = Brightness { sky: 1.0, sun: 1.0, glow: 0.0 };
        for (shared, lit) in [(None, Lit::Not), (Some(Shared::new(day)), Lit::Bricks)] {
            let mut world = World::new(posts(), shared, 2);
            made(&mut world, lit);
            let alpha = alpha_of(world.level(1).grids.at(site[0], site[1], site[2]).expect("made"));
            assert!((ALPHA / 2 - 1..=ALPHA / 2 + 1).contains(&alpha), "{lit:?}: half, as level 0 shows it: {alpha}");
        }
    }

    /**
     * A pit taken out of the ground, a cube of level 2, is gone from the
     * tiles of every level; a site taken out beside it, from level 0
     * only, as the rows through the site of level 1 holding it are each
     * stopped whole still.
     */
    #[test]
    fn a_pit_taken_out_is_gone_from_the_tiles_of_every_level() {
        use light::Brightness;
        let day = Brightness { sky: 1.0, sun: 1.0, glow: 0.0 };
        for (shared, lit) in [(None, Lit::Not), (Some(Shared::new(day)), Lit::Bricks)] {
            let mut world = World::new(ground(), shared, 2);
            made(&mut world, lit);
            let at = |world: &World, level: usize, [x, y, z]: [i32; 3]| world.level(level).grids.at(x, y, z).expect("made");
            let pit: Vec<[i64; 3]> = (0..64).map(|k| [4 + k % 4, -4 + k / 16, 4 + k / 4 % 4]).collect();
            let site = [9, -2, 9];
            assert!(at(&world, 0, site) != 0 && at(&world, 2, [1, -1, 1]) != 0, "ground");
            assert!(world.take_out(pit.iter().copied().chain([site.map(i64::from)])));
            assert!(!world.take_out([site.map(i64::from)]), "taken out already");
            made(&mut world, lit);
            assert_eq!(at(&world, 0, [5, -3, 5]), 0, "{lit:?}: the pit at level 0");
            assert_eq!(at(&world, 1, [2, -2, 3]), 0, "{lit:?}: the pit at level 1");
            assert_eq!(at(&world, 2, [1, -1, 1]), 0, "{lit:?}: the pit at level 2");
            assert_eq!(at(&world, 0, site), 0, "{lit:?}: the site at level 0");
            assert!(at(&world, 1, [4, -1, 4]) != 0, "{lit:?}: the site's at level 1 stops its rows still");
            assert!(at(&world, 0, [9, -2, 10]) != 0, "{lit:?}: its neighbour kept");
        }
    }

    #[test]
    fn a_world_lit_anew_is_as_one_made_so() {
        use light::Brightness;
        let make = || (worlds::by_name("forest").expect("forest").make)(1);
        let (day, dusk) = (Brightness { sky: 1.0, sun: 1.0, glow: 0.0 }, Brightness { sky: 0.3, sun: 0.1, glow: 1.0 });
        let mut world = World::new(make(), Some(Shared::new(day)), 4);
        let before = lit(&mut world);
        world.relight(world.shared().expect("light").under(dusk).settling(0.05));
        let after = lit(&mut world);
        assert!(after != before, "the light changed");
        assert!(after == lit(&mut World::new(make(), Some(Shared::new(dusk).settling(0.05)), 4)));
    }

    /** How far the light of `a`'s bricks (`lit`) is from `b`'s, at most, of the larger: RGB9E5 read back. */
    fn off(a: &[(TileId, Vec<Option<Vec<u32>>>)], b: &[(TileId, Vec<Option<Vec<u32>>>)]) -> f32 {
        let read = |w: u32| -> [f32; 3] { std::array::from_fn(|c| (w >> (9 * c) & 511) as f32 * ((w >> 27) as f32 - 24.0).exp2()) };
        let words = |l: &[(TileId, Vec<Option<Vec<u32>>>)]| -> Vec<u32> {
            l.iter().flat_map(|(_, b)| b.iter().flatten().flatten().copied()).collect()
        };
        let (a, b) = (words(a), words(b));
        assert_eq!(a.len(), b.len(), "as many sites lit");
        let off = |(x, y): ([f32; 3], [f32; 3])| (0..3).map(|c| (x[c] - y[c]).abs() / (x[c].max(y[c]) + 1e-3)).fold(0.0, f32::max);
        a.into_iter().zip(b).map(|(x, y)| off((read(x), read(y)))).fold(0.0, f32::max)
    }

    #[test]
    fn a_world_kept_settled_settles_under_another_light_as_one_settled_so() {
        use light::Brightness;
        let (day, dusk) = (Brightness { sky: 1.0, sun: 1.0, glow: 0.0 }, Brightness { sky: 0.3, sun: 0.1, glow: 1.0 });
        let settled = |brightness| {
            let mut world = World::new(ground(), Some(Shared::new(brightness)), 2);
            assert!(world.settle(true));
            world
        };
        let mut world = settled(day);
        let before = lit(&mut world);
        assert!(!world.relight(Shared::new(dusk)), "its light settles where it is, no tile lit anew");
        let after = lit(&mut world);
        assert!(off(&before, &after) > 0.5, "the light changed");
        assert!(off(&after, &lit(&mut settled(dusk))) < 0.05, "as one settled under it");
    }

    #[test]
    fn a_world_on_one_thread_is_as_one_on_some() {
        use light::Brightness;
        let make = || (worlds::by_name("forest").expect("forest").make)(1);
        let day = Brightness { sky: 1.0, sun: 1.0, glow: 0.0 };
        assert!(lit(&mut World::new(make(), Some(Shared::new(day)), 1)) == lit(&mut World::new(make(), Some(Shared::new(day)), 4)));
    }
}
