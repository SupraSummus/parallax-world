//! The light kept settled on a thread of its own (light's relax.rs), for
//! the voxels engine, on as many more as the world is made on (Finders),
//! which it works with. A brick is lit when asked for and again when its
//! light changes, once its voxels' light was found, at most every AGAIN
//! but when all is settled; those of tiles the world lets go, it lets go.
//! The world puts what it lights in their tiles (World::update), so what
//! is shown settles as the light does.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use lattice::{BRICK, FastMap, FastSet, Grid};
use light::Shared;
use light::relax::{Finder, Settling, Work, in_parts};
use web_time::{Duration, Instant};
use worldgen::grid::Box3;

use crate::engine::voxels;
use crate::threads;
use crate::world::{TILE, TileId, behind_drawing};

/** Sites whose light is found again between looks at the orders: a few milliseconds' worth. */
const BUDGET: usize = 4096;
/** How often bricks are lit, at most, but when all has settled: each lit, its tile is replaced, and the engine uploads the light that changed. */
const AGAIN: Duration = Duration::from_millis(200);

/** What the world has it do. */
pub enum Order {
    /** Light these bricks: by level, where their sites start, and the grid of the tile they are of. */
    Bricks(Vec<(usize, [i32; 3], Arc<Grid>)>),
    /** Light by this from now on. */
    Light(Shared),
    /** The world was edited within this box (level-0 sites). */
    Edited(Box3),
    /** The world let go of these tiles of this level: their bricks are no longer to light. */
    Forget(usize, Vec<TileId>),
}

/** What it tells the world. */
pub enum Told {
    /** Bricks lit, of one tile. */
    Lit(Lit),
    /** Nothing left to do, once it read so many orders. */
    Idle(usize),
}

/** Bricks lit, of one tile: its level, id and grid, and each brick by where its sites start, and in the grid's cells (in bricks), with its light (voxels::light). */
pub struct Lit {
    pub level: usize,
    pub id: TileId,
    pub grid: Arc<Grid>,
    pub bricks: Vec<([i32; 3], usize, Arc<[u32]>)>,
}

/** A brick, by level and where its sites start. */
type Brick = (usize, [i32; 3]);

/** Lights what `orders` say of `world`, lit as `shared` says, with `threads` threads more, telling what it does by `tell`, till the orders are gone. */
pub fn run(world: Arc<worldgen::World>, shared: Shared, threads: usize, orders: Receiver<Order>, tell: impl Fn(Told)) {
    behind_drawing();
    let mut settling = Settling::new(world.clone(), shared);
    let mut finders = Finders::spawn(threads, &settling);
    // The bricks asked for, each with its tile's grid, those to light, and those whose voxels are to be asked for, once the orders are read.
    let (mut shown, mut due, mut asking): (FastMap<Brick, Arc<Grid>>, FastSet<Brick>, FastSet<Brick>) = Default::default();
    let (mut read, mut lit_at) = (0, Instant::now());
    loop {
        loop {
            match orders.try_recv() {
                Ok(order) => {
                    read += 1;
                    match order {
                        Order::Bricks(bricks) => {
                            for (level, corner, grid) in bricks {
                                // A tile made again: its voxels as they were are let go, and asked for as they are.
                                if let Some(was) = shown.insert((level, corner), grid) {
                                    voxels_of(&was, corner).for_each(|site| settling.forget(level as u32, site));
                                }
                                asking.insert((level, corner));
                                due.insert((level, corner));
                            }
                        }
                        Order::Light(shared) if shared.tolerance() == settling.tolerance() => {
                            settling.under(shared.brightness());
                        }
                        // Its lines are others: all found anew, and shown as they are.
                        Order::Light(shared) => {
                            settling = Settling::new(world.clone(), shared);
                            finders.lend(&settling);
                            asking.extend(shown.keys());
                            due.extend(shown.keys());
                        }
                        Order::Edited(b) => settling.edited(b),
                        Order::Forget(level, tiles) => {
                            let tiles: FastSet<TileId> = tiles.into_iter().collect();
                            shown.retain(|&(l, corner), grid| {
                                let kept = l != level || !tiles.contains(&corner.map(|v| v.div_euclid(TILE as i32)));
                                if !kept {
                                    due.remove(&(l, corner));
                                    voxels_of(grid, corner).for_each(|site| settling.forget(level as u32, site));
                                }
                                kept
                            });
                        }
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
        let asked = asking.drain().filter_map(|brick| Some((brick, shown.get(&brick)?)));
        let sites: Vec<_> =
            asked.flat_map(|((level, corner), grid)| voxels_of(grid, corner).map(move |site| (level as u32, site))).collect();
        settling.ask(&sites, |parts, work| finders.spread(parts, work));
        let found = settling.settle(BUDGET, |parts, work| finders.spread(parts, work));
        for (level, site) in settling.changed() {
            let brick = (level as usize, site.map(|v| v as i32 & !(BRICK - 1)));
            if shown.contains_key(&brick) {
                due.insert(brick);
            }
        }
        if !due.is_empty() && (lit_at.elapsed() >= AGAIN || settling.settled()) {
            lit_at = Instant::now();
            for lit in light_bricks(&settling, &mut finders, &shown, &mut due) {
                tell(Told::Lit(lit));
            }
        }
        if found == 0 && due.is_empty() {
            tell(Told::Idle(read));
            std::thread::park();
        }
    }
}

/**
 * Threads that work with the settler's, each with a Finder of the
 * Settling it was last lent (`lend`), as the settler's has (`own`);
 * dropped, they end. Each says when it is done with work (`done`).
 */
struct Finders {
    jobs: Vec<Sender<Job>>,
    done: Receiver<()>,
    own: Finder,
}

enum Job {
    Lend(Box<Finder>),
    /** Work for `spread`, which waits for it. */
    Help(&'static (dyn Fn(&mut Finder) + Sync)),
}

/** Aborts the process if dropped, unwinding: from under threads that borrow what would be freed, or that wait for a thread that panicked. */
struct Abort;

impl Drop for Abort {
    fn drop(&mut self) {
        std::process::abort();
    }
}

impl Finders {
    /** As many threads, for the settler's life (a browser's do not end), lent `settling`. */
    fn spawn(threads: usize, settling: &Settling) -> Finders {
        let (said, done) = channel();
        let jobs = (0..threads)
            .map(|_| {
                let ((jobs, taken), said) = (channel(), said.clone());
                threads::spawn(move || {
                    behind_drawing();
                    let mut finder = None;
                    for job in taken {
                        match job {
                            Job::Lend(lent) => finder = Some(*lent),
                            Job::Help(help) => {
                                let abort = Abort;
                                help(finder.as_mut().expect("a Finder lent"));
                                std::mem::forget(abort);
                                if said.send(()).is_err() {
                                    return;
                                }
                            }
                        }
                    }
                });
                jobs
            })
            .collect();
        let mut finders = Finders { jobs, done, own: settling.finder() };
        finders.lend(settling);
        finders
    }

    /** Has its threads, and the settler's, work with `settling` from now on. */
    fn lend(&mut self, settling: &Settling) {
        self.jobs.iter().for_each(|jobs| jobs.send(Job::Lend(Box::new(settling.finder()))).expect("finders"));
        self.own = settling.finder();
    }

    /**
     * Has `work` done for each of `parts` once, on its threads and this
     * one, each taking the next part not taken; returns once all are, and
     * no thread holds `work` (Settling::settle's `spread`).
     */
    fn spread(&mut self, parts: usize, work: &Work) {
        let next = AtomicUsize::new(0);
        let help = |finder: &mut Finder| {
            loop {
                let part = next.fetch_add(1, Ordering::Relaxed);
                if part >= parts {
                    return;
                }
                work(part, finder);
            }
        };
        let help: &(dyn Fn(&mut Finder) + Sync) = &help;
        // Should this thread, or one handed `help`, unwind before all said they are done, the process aborts.
        let abort = Abort;
        // SAFETY: `help` is borrowed till this returns, and it returns only once every thread it was handed to
        // has said it is done with it.
        let lent = unsafe { std::mem::transmute::<&(dyn Fn(&mut Finder) + Sync), &'static (dyn Fn(&mut Finder) + Sync)>(help) };
        let helpers = self.jobs.len().min(parts.saturating_sub(1));
        self.jobs[..helpers].iter().for_each(|jobs| jobs.send(Job::Help(lent)).expect("finders"));
        help(&mut self.own);
        (0..helpers).for_each(|_| self.done.recv().expect("finders"));
        std::mem::forget(abort);
    }
}

/** Bricks lit at a time by a thread: about as long as a part of what Settling::settle does. */
const BRICKS: usize = 4;

/** Lights the bricks `due` whose voxels' light was found, with `finders`, by tile (and its grid: a tile made again is another), and lets them go. */
fn light_bricks(settling: &Settling, finders: &mut Finders, shown: &FastMap<Brick, Arc<Grid>>, due: &mut FastSet<Brick>) -> Vec<Lit> {
    let bricks: Vec<Brick> = due.iter().copied().collect();
    let lit = in_parts(
        &bricks,
        BRICKS,
        |parts, work| finders.spread(parts, work),
        |&(level, corner), finder| {
            let (grid, level) = (&shown[&(level, corner)], level as u32);
            voxels_of(grid, corner)
                .all(|site| settling.found_at(level, site))
                .then(|| voxels::light(grid, corner, |at| finder.on_seen(settling, level, at)))
        },
    );
    let mut tiles: FastMap<(usize, TileId, usize), Lit> = FastMap::default();
    for (&(level, corner), light) in bricks.iter().zip(lit) {
        let Some(light) = light else { continue };
        due.remove(&(level, corner));
        let grid = shown[&(level, corner)].clone();
        let Ok(first) = usize::try_from(grid.brick(corner[0], corner[1], corner[2])) else { continue };
        let id = corner.map(|v| v.div_euclid(TILE as i32));
        let key = (level, id, Arc::as_ptr(&grid) as usize);
        tiles.entry(key).or_insert_with(|| Lit { level, id, grid, bricks: Vec::new() }).bricks.push((corner, first, light));
    }
    tiles.into_values().collect()
}

/** The sites of the brick of `grid` whose sites start at `corner` that hold a voxel. */
fn voxels_of(grid: &Grid, corner: [i32; 3]) -> impl Iterator<Item = [i64; 3]> + '_ {
    (0..BRICK * BRICK * BRICK).filter_map(move |r| {
        let site: [i32; 3] = std::array::from_fn(|d| corner[d] + [r % BRICK, r / BRICK % BRICK, r / BRICK / BRICK][d]);
        (grid.get(site[0], site[1], site[2]) != 0).then(|| site.map(i64::from))
    })
}
