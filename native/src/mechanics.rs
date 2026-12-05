//! Mechanics in the world (mechanics/, docs/mechanics.md), on
//! a thread of its own, which the thread that draws never waits for
//! (threads.rs), and shown as it moves.
//!
//! The world is one lattice, a part of it awake (`Field`). Its level-0
//! sites, as generated and edited since, are all there is (`View`), and
//! each that wakes is a cell: mechanics/ gathers them into coarser ones, at
//! LEVEL. A cut wakes what bears over it and near it (`Around`). Loose
//! matter (`Kind`) bears nothing: it goes with what bears nearest it
//! (`goes_with`).
//!
//! Asked to (`--flow`), flow/ simulates in mechanics/' place (flow.rs).

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::Duration;

use ::mechanics::{Cell, Lattice, Material, Matter, WOOD, about, faces};
use lattice::{ALPHA, FastMap, FastSet, Holds, opposite};
use web_time::Instant;
use worldgen::edits::{Sites, holds};
use worldgen::grid::{Held, VoxelGrid};
use worldgen::tiles::{TILE, made_with, sites_as};
use worldgen::units::{UNIT_SIZE, m};

use crate::threads::Post;
use crate::world::World;

/** What bears is all of one material: the worlds give none. */
pub const MATTER: Material = WOOD;
/** How heavy loose matter is, kg/m³: leaves, not wood. */
pub const LIGHT: f64 = 60.0;
/** How far across from a cut matter is woken, each way, and how far over it, lattice units. */
const REGION: i64 = m(10.0);
const ABOVE: i64 = m(30.0);
/** Cells a cut wakes at most; cells awake at most; the level they are gathered at. */
const BUDGET: usize = 6000;
const MOST: usize = 2 * BUDGET;
const LEVEL: u32 = 1;
/** How far from loose matter what bears, that it goes with, is looked for, lattice units. */
const REACH: i64 = m(2.0);
/** Seconds between what is told; how long what a cut woke is followed, at most. */
const EVERY: f64 = 1.0 / 20.0;
const LONGEST: f64 = 10.0;

mod flow;

/** What simulates what cuts set moving: mechanics/ (`Field`), or flow/ in its place (`flow::Flow`). */
pub trait Moves {
    /** Takes `cut`'s sites out of the world, and wakes what that sets moving. */
    fn cut(&mut self, cut: Vec<[i64; 3]>, tell: &mut dyn FnMut(Told));
    /** A step of what is awake, if anything is, and what it changed told when due. Whether anything is awake. */
    fn step(&mut self, tell: &mut dyn FnMut(Told)) -> bool;
}

/** What a site holds, as mechanics sees it, in the order of how much it bears. */
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Kind {
    Empty,
    Loose,
    Bearing,
}

/** What `held` is: what stops a walking body bears; a medium alone is nothing. */
pub fn kind(held: &Held) -> Kind {
    let ((pieces, _), _, solid, ..) = held;
    match () {
        _ if *pieces == 0 => Kind::Empty,
        _ if *solid > ALPHA / 2 => Kind::Bearing,
        _ => Kind::Loose,
    }
}

/** A world's level-0 sites, as generated and as edited (`edits`, as this thread has them). */
struct View {
    world: Arc<worldgen::World>,
    edits: Sites,
    tiles: FastMap<[i64; 3], Arc<VoxelGrid>>,
    /** Sites of cells awake, where each was shown last: no site asleep holds it. */
    awake: FastSet<[i64; 3]>,
    /** Sites of the loose matter they carry, where it was shown last. */
    carried: FastSet<[i64; 3]>,
}

impl View {
    fn new(world: &Arc<worldgen::World>, edits: &Sites) -> View {
        View {
            world: world.clone(),
            edits: edits.clone(),
            tiles: FastMap::default(),
            awake: FastSet::default(),
            carried: FastSet::default(),
        }
    }

    /** What a site holds. */
    fn held(&mut self, site: [i64; 3]) -> Held {
        if let Some(e) = self.edits.get(&site) {
            return e.0;
        }
        let key = site.map(|v| v.div_euclid(TILE));
        if !self.tiles.contains_key(&key) {
            let sites = Arc::new(sites_as(&self.world, 0, key, &Sites::default()));
            self.tiles.extend(made_with(&self.world, 0, key).map(|with| (with, sites.clone())));
        }
        let [x, y, z] = site;
        self.tiles[&key].held(x, y, z)
    }

    /** Across which faces what a site holds holds on. */
    fn holds(&self, site: [i64; 3]) -> Holds {
        holds(&self.edits, site)
    }

    fn kind(&mut self, site: [i64; 3]) -> Kind {
        kind(&self.held(site))
    }

    /** Has each of `changes` hold what it says. */
    fn change(&mut self, changes: impl IntoIterator<Item = ([i64; 3], (Held, Holds))>) {
        self.edits.extend(changes);
    }

    /**
     * What bears touching `around`'s cut across faces, held on or not,
     * and asleep: the sites it holds, the cut's own, nearest it first, as
     * many as BUDGET.
     */
    fn region(&mut self, around: &Around) -> Vec<[i64; 3]> {
        let mut seen = around.cut.clone();
        let mut queue: VecDeque<[i64; 3]> = seen.iter().copied().collect();
        let mut region: Vec<[i64; 3]> = queue.iter().copied().filter(|&c| self.asleep(c).is_some()).collect();
        while let Some(site) = queue.pop_front() {
            for next in faces(site) {
                if region.len() < BUDGET && seen.insert(next) && around.wakes(next) && self.asleep(next).is_some() {
                    region.push(next);
                    queue.push_back(next);
                }
            }
        }
        region
    }

    /**
     * The loose matter that goes with the cells to wake (`cell`, by site):
     * that joined to them across faces, edges or corners, carried by
     * nothing awake, each with its cell (`goes_with`).
     */
    fn loose_with(&mut self, cell: &FastMap<[i64; 3], u32>) -> FastMap<[i64; 3], u32> {
        let mut loose = FastMap::default();
        let mut seen: FastSet<[i64; 3]> = cell.keys().copied().collect();
        let mut queue: VecDeque<[i64; 3]> = cell.keys().copied().collect();
        while let Some(site) = queue.pop_front() {
            for next in about(site) {
                if seen.insert(next)
                    && !self.carried.contains(&next)
                    && self.kind(next) == Kind::Loose
                    && let Some(c) = goes_with(next, cell, self, REACH)
                {
                    loose.insert(next, c);
                    queue.push_back(next);
                }
            }
        }
        loose
    }
}

impl Lattice for View {
    fn asleep(&mut self, site: [i64; 3]) -> Option<Material> {
        (!self.awake.contains(&site) && self.kind(site) == Kind::Bearing).then_some(MATTER)
    }

    /** All of the face, or none: both sites bear, both hold on across it. */
    fn joined(&mut self, site: [i64; 3], f: usize) -> bool {
        let other = faces(site).nth(f).expect("a face");
        let joined = self.holds(site) & 1 << f != 0 && self.holds(other) & 1 << opposite(f) != 0;
        joined && self.kind(site) == Kind::Bearing && self.kind(other) == Kind::Bearing
    }
}

/** What is looked at about a cut: its sites, the lowest's height, its middle across. */
struct Around {
    cut: FastSet<[i64; 3]>,
    lowest: i64,
    middle: [i64; 2],
}

impl Around {
    fn of(cut: &FastSet<[i64; 3]>) -> Option<Around> {
        let lowest = cut.iter().map(|s| s[1]).min()?;
        let n = cut.len() as i64;
        let middle = [0, 2].map(|k| cut.iter().map(|s| s[k]).sum::<i64>() / n);
        Some(Around { cut: cut.clone(), lowest, middle })
    }

    fn across(&self, s: [i64; 3]) -> i64 {
        (s[0] - self.middle[0]).abs().max((s[2] - self.middle[1]).abs())
    }

    /** Over the cut, not at the edge of what is looked at. */
    fn wakes(&self, s: [i64; 3]) -> bool {
        self.across(s) < REGION && (self.lowest..self.lowest + ABOVE).contains(&s[1])
    }
}

/**
 * What a cell carries: sites from its own, the first, what each holds,
 * and across which faces that holds on; of those, the sites of loose
 * matter; where it was told last to be, and holding on across which faces
 * (None till it is told).
 */
#[derive(Clone, Debug)]
struct Carried {
    sites: Vec<([i64; 3], Held, Holds)>,
    loose: Vec<[i64; 3]>,
    shown: Option<([i64; 3], Holds)>,
}

impl Carried {
    /** The sites the loose matter it carries lies at, its cell at `site`. */
    fn loose_at(&self, site: [i64; 3]) -> impl Iterator<Item = [i64; 3]> + '_ {
        self.loose.iter().map(move |d| [site[0] + d[0], site[1] + d[1], site[2] + d[2]])
    }
}

/** Sites changed, what each holds now, and across which faces that holds on. */
type Changes = Vec<([i64; 3], (Held, Holds))>;

/** What the simulation tells: what cuts woke starts moving; what changes `t` seconds in; all is asleep, after so many cuts, and what was found. */
pub enum Told {
    Start,
    Frame(f64, Changes),
    Done(usize, String),
}

/** The world's lattice, and the part of it awake. */
pub struct Field {
    view: View,
    matter: Matter<Carried>,
    /** Changes not told yet; when they were told last; when a cut last woke anything. */
    untold: FastMap<[i64; 3], (Held, Holds)>,
    told: f64,
    woke: f64,
    /** Since all was asleep last: cuts, cells woken, sites changed; when it started. */
    cuts: usize,
    woken: usize,
    changed: usize,
    started: Instant,
}

impl Field {
    pub fn new(world: Arc<worldgen::World>) -> Field {
        let edits = world.edits.sites();
        Field {
            view: View::new(&world, &edits),
            matter: matter(),
            untold: FastMap::default(),
            told: 0.0,
            woke: 0.0,
            cuts: 0,
            woken: 0,
            changed: 0,
            started: Instant::now(),
        }
    }

    /** What is awake that `cut` took from: its sites gone from what carries them, cells holding nothing that bears asleep. */
    fn cut_awake(&mut self, cut: &FastSet<[i64; 3]>) {
        for c in &mut self.matter.cells {
            let (site, before) = (c.site, c.what.sites.len());
            c.what.sites.retain(|(d, ..)| !cut.contains(&[site[0] + d[0], site[1] + d[1], site[2] + d[2]]));
            if c.what.sites.len() < before {
                (c.mass, c.bears) = weigh(&c.what.sites);
            }
        }
        let gone = self.matter.changed(cut, &mut self.view);
        self.fell_asleep(gone);
    }

    /** Wakes what `cut` sets moving: nearest the cut first, as much as BUDGET. */
    fn wake_about(&mut self, cut: &FastSet<[i64; 3]>) {
        let Some(around) = Around::of(cut) else { return };
        let sites = self.view.region(&around);
        self.woke = self.matter.time();
        self.wake(sites);
    }

    /** Wakes `sites`, asleep and bearing, each a cell, and the loose matter that goes with them. */
    fn wake(&mut self, sites: Vec<[i64; 3]>) {
        let index: FastMap<[i64; 3], u32> = sites.iter().enumerate().map(|(i, &c)| (c, i as u32)).collect();
        let loose = self.view.loose_with(&index);
        let mut carried: Vec<Carried> = vec![Carried { sites: Vec::new(), loose: Vec::new(), shown: None }; sites.len()];
        // Each cell's own site first, as `weigh` and `show` take it.
        let own = sites.iter().enumerate().map(|(c, &site)| (site, c as u32));
        for (site, c) in own.chain(loose) {
            let owner = sites[c as usize];
            let d = [site[0] - owner[0], site[1] - owner[1], site[2] - owner[2]];
            carried[c as usize].sites.push((d, self.view.held(site), self.view.holds(site)));
            if site != owner {
                carried[c as usize].loose.push(d);
            }
        }
        let cells = sites
            .iter()
            .zip(carried)
            .map(|(&site, what)| {
                let (mass, bears) = weigh(&what.sites);
                Cell { site, mass, material: MATTER, bears, holds: 0, what }
            })
            .collect();
        self.woken += sites.len();
        self.matter.wake(cells, &mut self.view);
        for c in &mut self.matter.cells {
            if c.what.shown.is_none() {
                c.what.shown = Some((c.site, c.holds));
                self.view.awake.insert(c.site);
                self.view.carried.extend(c.what.loose_at(c.site));
            }
        }
    }

    /** Whether what changed is to be told: EVERY since it was told last. */
    fn due(&self) -> bool {
        self.matter.time() - self.told >= EVERY
    }

    /** What is awake shown as it is now, and `cells` fallen asleep with it: held still by the view from now on. */
    fn fell_asleep(&mut self, mut cells: Vec<Cell<Carried>>) {
        self.show(&mut cells);
        for c in &cells {
            self.view.awake.remove(&c.site);
            for site in c.what.loose_at(c.site) {
                self.view.carried.remove(&site);
            }
        }
    }

    /**
     * What changed of the cells awake and `slept` since each was told:
     * each moved or holding on otherwise is emptied where it was, then put
     * where it is, its own site letting go across the faces it let go
     * across; into the view, and to be told. Each empties only what it put
     * there, and the loose matter it carries is crushed where it would lie
     * on matter that bears.
     */
    fn show(&mut self, slept: &mut [Cell<Carried>]) {
        let at = |site: [i64; 3], d: [i64; 3]| [site[0] + d[0], site[1] + d[1], site[2] + d[2]];
        let moved = |c: &Cell<Carried>| c.what.shown != Some((c.site, c.holds));
        let mut changes: FastMap<[i64; 3], (Held, Holds)> = FastMap::default();
        let cells = self.matter.cells.iter_mut().chain(slept.iter_mut()).filter(|c| moved(c));
        let cells: Vec<&mut Cell<Carried>> = cells.collect();
        for c in &cells {
            let (was, _) = c.what.shown.expect("told");
            self.view.awake.remove(&was);
            for site in c.what.loose_at(was) {
                self.view.carried.remove(&site);
            }
            for (d, held, _) in &c.what.sites {
                if self.view.held(at(was, *d)) == *held {
                    changes.insert(at(was, *d), (Held::default(), 0));
                }
            }
        }
        for c in cells {
            let view = &mut self.view;
            let mut bears = |site: [i64; 3]| kind(&changes.get(&site).map_or_else(|| view.held(site), |h| h.0)) == Kind::Bearing;
            let site = c.site;
            let crushed: Vec<[i64; 3]> = c.what.loose.extract_if(.., |l| bears(at(site, *l))).collect();
            c.what.sites.retain(|(d, ..)| !crushed.contains(d));
            for (d, held, holds) in &mut c.what.sites {
                if *d == [0; 3] {
                    *holds &= c.holds;
                }
                changes.insert(at(c.site, *d), (*held, *holds));
            }
            self.view.awake.insert(c.site);
            self.view.carried.extend(c.what.loose_at(c.site));
            c.what.shown = Some((c.site, c.holds));
        }
        self.view.change(changes.iter().map(|(&k, &v)| (k, v)));
        self.untold.extend(changes);
    }
}

impl Moves for Field {
    fn cut(&mut self, cut: Vec<[i64; 3]>, tell: &mut dyn FnMut(Told)) {
        let cut: FastSet<[i64; 3]> = cut.into_iter().collect();
        self.view.change(cut.iter().map(|&s| (s, (Held::default(), 0))));
        if !self.matter.awake() {
            self.cuts = 0;
            self.started = Instant::now();
            tell(Told::Start);
        }
        self.cuts += 1;
        self.cut_awake(&cut);
        self.wake_about(&cut);
    }

    fn step(&mut self, tell: &mut dyn FnMut(Told)) -> bool {
        if self.matter.awake() {
            let mut slept = self.matter.step(&mut self.view);
            if self.matter.time() - self.woke > LONGEST {
                slept.extend(self.matter.sleep());
            }
            // Shown when it is told, or when any falls asleep: till then the view has right what mechanics asks it,
            // which is of sites not awake, and a cell that hops many times is shown once.
            if !slept.is_empty() || self.due() {
                self.fell_asleep(slept);
            }
            let waking = self.matter.waking().into_iter();
            let waking: Vec<[i64; 3]> = waking.filter(|&w| self.view.asleep(w).is_some()).collect();
            if !waking.is_empty() && self.matter.cells.len() + waking.len() <= MOST {
                self.wake(waking);
            }
        }
        let awake = self.matter.awake();
        if (self.due() || !awake) && !self.untold.is_empty() {
            self.told = self.matter.time();
            self.changed += self.untold.len();
            tell(Told::Frame(self.matter.time(), std::mem::take(&mut self.untold).into_iter().collect()));
        }
        if !awake && self.cuts > 0 {
            let found = format!(
                "mechanics: {} cells woken, {} bonds broke; {} sites changed in {:.1} s simulated, {:.1} s taken, {} rounds",
                self.woken,
                self.matter.broke,
                self.changed,
                self.matter.time(),
                self.started.elapsed().as_secs_f64(),
                self.matter.rounds
            );
            tell(Told::Done(std::mem::take(&mut self.cuts), found));
            (self.woken, self.changed, self.told, self.woke) = (0, 0, 0.0, 0.0);
            self.matter = matter();
        }
        awake
    }
}

/** Matter all asleep, to be gathered at LEVEL. */
fn matter() -> Matter<Carried> {
    let mut matter = Matter::new(UNIT_SIZE);
    matter.gather(|_| LEVEL);
    matter
}

/** A cell's mass, and whether its own site, the first it carries, bears. */
fn weigh(sites: &[([i64; 3], Held, Holds)]) -> (f64, bool) {
    // As much as what it carries fills its sites, what bears as heavy as MATTER, what is loose as LIGHT.
    let weighs = |held: &Held| f64::from(held.0.0) / f64::from(ALPHA) * if kind(held) == Kind::Bearing { MATTER.rho } else { LIGHT };
    let mass = sites.iter().map(|(_, held, _)| weighs(held)).sum::<f64>().max(LIGHT) * UNIT_SIZE.powi(3);
    let bears = sites.first().is_some_and(|(d, held, _)| *d == [0; 3] && kind(held) == Kind::Bearing);
    (mass, bears)
}

/**
 * The cell loose matter at `site` goes with: the nearest of those in the
 * first cube about it holding any matter that bears (within `reach`), if
 * most of that is to wake.
 */
fn goes_with(site: [i64; 3], cell: &FastMap<[i64; 3], u32>, view: &mut View, reach: i64) -> Option<u32> {
    for r in 1..=reach {
        let (mut still, mut moved, mut nearest) = (0, 0, None::<(i64, u32)>);
        let cube = (-r..=r).flat_map(|dx| (-r..=r).flat_map(move |dy| (-r..=r).map(move |dz| [dx, dy, dz])));
        for d in cube.filter(|d| d.iter().any(|v| v.abs() == r)) {
            let near = [site[0] + d[0], site[1] + d[1], site[2] + d[2]];
            match cell.get(&near) {
                Some(&c) => {
                    moved += 1;
                    let this = (d.iter().map(|v| v * v).sum::<i64>(), c);
                    nearest = Some(nearest.map_or(this, |n| n.min(this)));
                }
                None if view.kind(near) == Kind::Bearing => still += 1,
                None => {}
            }
        }
        if moved + still > 0 {
            return nearest.filter(|_| moved > still).map(|(_, c)| c);
        }
    }
    None
}

/** A cut, as mechanics is asked of it: the sites it took out. */
pub struct Job {
    pub cut: Vec<[i64; 3]>,
}

/**
 * Mechanics on a thread of its own: a cut is posted, what it sets moving
 * comes back as it is found, and is shown as it moves, each change once
 * it is due and the world shows the last (World::editing), so a slow
 * world skips to what is due rather than lags.
 */
pub struct Mechanics {
    post: Post<Job>,
    told: Receiver<Told>,
    /** Cuts posted, not at rest yet. */
    pub waiting: usize,
    /** Since when the motion now told of is shown; what changes, when. */
    since: Instant,
    due: VecDeque<(Instant, Changes)>,
    /** What the last at rest found. */
    pub found: String,
}

impl Mechanics {
    /** `flow`: by flow/, not mechanics/. */
    pub fn new(world: Arc<worldgen::World>, flow: bool) -> Mechanics {
        let (send, told): (Sender<Told>, _) = channel();
        let post = Post::spawn(move |jobs: Receiver<Job>| {
            vec![move || {
                crate::world::behind_drawing();
                let mut field: Box<dyn Moves> = if flow { Box::new(flow::Flow::new(world)) } else { Box::new(Field::new(world)) };
                let mut tell = |t| _ = send.send(t);
                loop {
                    loop {
                        match jobs.try_recv() {
                            Ok(job) => field.cut(job.cut, &mut tell),
                            Err(TryRecvError::Empty) => break,
                            Err(TryRecvError::Disconnected) => return,
                        }
                    }
                    if !field.step(&mut tell) {
                        std::thread::park();
                    }
                }
            }]
        });
        Mechanics { post, told, waiting: 0, since: Instant::now(), due: VecDeque::new(), found: String::new() }
    }

    pub fn post(&mut self, job: Job) {
        self.waiting += 1;
        self.post.send(job);
    }

    /** Takes what was told, and has `world` show what is due by now. Whether anything still moves or is to be shown. */
    pub fn moving(&mut self, world: &mut World) -> bool {
        for told in self.told.try_iter() {
            match told {
                Told::Start => self.since = Instant::now().max(self.due.back().map_or(self.since, |d| d.0)),
                Told::Frame(t, changes) => self.due.push_back((self.since + Duration::from_secs_f64(t), changes)),
                Told::Done(cuts, found) => {
                    self.waiting -= cuts;
                    self.found = found;
                }
            }
        }
        if !world.editing() {
            let now = Instant::now();
            let mut changes = Vec::new();
            while self.due.front().is_some_and(|d| d.0 <= now) {
                changes.extend(self.due.pop_front().expect("due").1);
            }
            world.change(changes);
        }
        self.waiting > 0 || !self.due.is_empty()
    }
}

#[cfg(test)]
pub mod tests;
