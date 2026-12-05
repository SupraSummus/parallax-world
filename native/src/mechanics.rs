//! Mechanics in the world (flow/, docs/mechanics.md), on a thread of its
//! own, which the thread that draws never waits for (threads.rs), and
//! shown as it moves.
//!
//! The world is one lattice, a part of it awake (`Field`). Its level-0
//! sites, as generated and edited since, are all there is (`View`). A cut
//! wakes what bears over it and near it (`Around`), each site a voxel of
//! flow's, holding on as the world says. Of the world that stands still
//! flow is told as what moves comes near: block by block, and only what
//! has a face to meet (`near`). Flow keeps matter and nothing of what it
//! looks like: each voxel's look is kept here, and the loose matter that
//! goes with it (`Kind`, `goes_with`), which bears nothing. A site shows
//! the voxel flow says is at its middle (`show`), and when all of it has
//! lain still for a while, that is the world's again, and the field is
//! kept no longer.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::Duration;

use flow::{M3, Material, Rest, WOOD};
use lattice::{ALPHA, FastMap, FastSet, Holds, VOXEL_FACES, opposite};
use web_time::Instant;
use worldgen::edits::{Sites, holds};
use worldgen::grid::{Held, VoxelGrid};
use worldgen::tiles::{TILE, made_with, sites_as};
use worldgen::units::{UNIT_SIZE, m};

use crate::threads::Post;
use crate::world::World;

/** What bears is all of one material: the worlds give none. */
pub const MATTER: Material = WOOD;
/** How far across from a cut matter is woken, each way, and how far over it, lattice units. */
const REGION: i64 = m(10.0);
const ABOVE: i64 = m(30.0);
/** Sites a cut wakes at most. */
const BUDGET: usize = 6000;
/** How far from loose matter what bears, that it goes with, is looked for, lattice units. */
const REACH: i64 = m(2.0);
/** Seconds between what is told; how long what a cut woke is followed, at most. */
const EVERY: f64 = 1.0 / 20.0;
const LONGEST: f64 = 10.0;
/** Sites along a block of the world: flow is told of the world block by block; how far from what moves, in sites. */
const BLOCK: i64 = 8;
const NEAR: i64 = 4;
/** Matter no faster than STILL, m/s, for RESTS seconds lies still: it is the world's again. */
const STILL: f64 = 0.005;
const RESTS: f64 = 0.5;

const ID: M3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

fn plus(s: [i64; 3], d: [i64; 3]) -> [i64; 3] {
    [s[0] + d[0], s[1] + d[1], s[2] + d[2]]
}

/** The sites across a site's faces, in the order of VOXEL_FACES: what it holds on to. */
pub fn faces(s: [i64; 3]) -> impl Iterator<Item = [i64; 3]> {
    VOXEL_FACES.into_iter().map(move |f| plus(s, f.map(i64::from)))
}

/** The sites about a site, across its faces, edges and corners: what it may meet. */
fn about(s: [i64; 3]) -> impl Iterator<Item = [i64; 3]> {
    (0..27).map(move |d| plus(s, [d % 3 - 1, d / 3 % 3 - 1, d / 9 - 1])).filter(move |&t| t != s)
}

/** The way `way` from a voxel at rest, as the voxel is turned by `turn`, in whole sites. */
fn turned(turn: &M3, way: [i64; 3]) -> [i64; 3] {
    turn.map(|row| (0..3).map(|k| row[k] * way[k] as f64).sum::<f64>().round() as i64)
}

/** What a site holds, in the order of how much it bears. */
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
    /** Sites that show matter awake that bears: none of them stands still. */
    awake: FastSet<[i64; 3]>,
    /** Sites that show the loose matter it carries. */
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

    /** Whether a site bears and stands still: nothing awake is shown there. */
    fn asleep(&mut self, site: [i64; 3]) -> bool {
        !self.awake.contains(&site) && self.kind(site) == Kind::Bearing
    }

    /** Across which faces what bears at `site` holds on to what bears: all of a face, or none, both sites holding on across it. */
    fn joined(&mut self, site: [i64; 3]) -> Holds {
        let joined = |view: &mut View, f: &usize| {
            let other = faces(site).nth(*f).expect("a face");
            view.holds(site) & 1 << f != 0 && view.holds(other) & 1 << opposite(*f) != 0 && view.kind(other) == Kind::Bearing
        };
        if self.kind(site) != Kind::Bearing {
            return 0;
        }
        (0..6).filter(|f| joined(self, f)).map(|f| 1 << f).sum()
    }

    /**
     * What bears touching `around`'s cut across faces, held on or not,
     * and asleep: the sites it holds, the cut's own, nearest it first, as
     * many as BUDGET.
     */
    fn region(&mut self, around: &Around) -> Vec<[i64; 3]> {
        let mut seen = around.cut.clone();
        let mut queue: VecDeque<[i64; 3]> = seen.iter().copied().collect();
        let mut region: Vec<[i64; 3]> = queue.iter().copied().filter(|&c| self.asleep(c)).collect();
        while let Some(site) = queue.pop_front() {
            for next in faces(site) {
                if region.len() < BUDGET && seen.insert(next) && around.wakes(next) && self.asleep(next) {
                    region.push(next);
                    queue.push_back(next);
                }
            }
        }
        region
    }

    /**
     * The loose matter that goes with the sites to wake (`cell`, each
     * with its place in their list): that joined to them across faces,
     * edges or corners, carried by nothing awake, each with its site
     * (`goes_with`).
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

/** Sites changed, what each holds now, and across which faces that holds on. */
type Changes = Vec<([i64; 3], (Held, Holds))>;

/** What the simulation tells: what cuts woke starts moving; what changes `t` seconds in; all lies still, after so many cuts, and what was found. */
pub enum Told {
    Start,
    Frame(f64, Changes),
    Done(usize, String),
}

/** Loose matter that goes with a voxel: the way to it from the voxel, as that is turned at rest; what it is, holding on across which faces. */
type Loose = ([i64; 3], Held, Holds);

/** The world's lattice, and the part of it awake: what flow steps. */
pub struct Field {
    view: View,
    field: flow::Field,
    /** Of each voxel of flow's that may move: what it is; and the loose matter that goes with it. */
    looks: FastMap<[i64; 3], Held>,
    loose: FastMap<[i64; 3], Vec<Loose>>,
    /** What it has the world show: each site, what it holds; which voxel of flow's that is, and how turned; and of the loose matter shown, whose it is. */
    showing: FastMap<[i64; 3], (Held, Holds)>,
    at: FastMap<[i64; 3], ([i64; 3], M3)>,
    leaves: FastMap<[i64; 3], ([i64; 3], [i64; 3])>,
    /** Blocks of the world flow was told of. */
    asked: FastSet<[i64; 3]>,
    /** Changes not told yet; when they were told last; when a cut last woke anything; when anything last moved. */
    untold: FastMap<[i64; 3], (Held, Holds)>,
    told: f64,
    woke: f64,
    stirred: f64,
    /** When the world last showed it. */
    shown: f64,
    /** Since all was asleep last: cuts, voxels woken, sites changed; when it started. */
    cuts: usize,
    woken: usize,
    changed: usize,
    started: Instant,
}

impl Field {
    pub fn new(world: std::sync::Arc<worldgen::World>) -> Field {
        let edits = world.edits.sites();
        Field {
            view: View::new(&world, &edits),
            field: flow::Field::new(UNIT_SIZE, MATTER, Rest::default()),
            looks: FastMap::default(),
            loose: FastMap::default(),
            showing: FastMap::default(),
            at: FastMap::default(),
            leaves: FastMap::default(),
            asked: FastSet::default(),
            untold: FastMap::default(),
            told: 0.0,
            woke: 0.0,
            stirred: 0.0,
            shown: 0.0,
            cuts: 0,
            woken: 0,
            changed: 0,
            started: Instant::now(),
        }
    }

    /** Flow is told of those of `sites` that bear and stand still. */
    fn stand(&mut self, sites: impl IntoIterator<Item = [i64; 3]>) {
        let stands: Vec<[i64; 3]> = sites.into_iter().filter(|&s| self.view.asleep(s)).collect();
        let told: Vec<([i64; 3], Holds, bool)> = stands.into_iter().map(|s| (s, self.view.joined(s), false)).collect();
        if !told.is_empty() {
            self.field.tell(&told);
        }
    }

    /**
     * Flow is told of the world that stands still near what it steps,
     * as far as a step may bring matter to meet it: block by block, each
     * once, the sites that bear and have a face nothing bears across.
     */
    fn near(&mut self) {
        let mut blocks: FastSet<[i64; 3]> = FastSet::default();
        for s in self.field.sites.keys() {
            let (lo, hi) = (s.map(|x| (x - NEAR).div_euclid(BLOCK)), s.map(|x| (x + NEAR).div_euclid(BLOCK)));
            let within = (lo[0]..=hi[0]).flat_map(|x| (lo[1]..=hi[1]).flat_map(move |y| (lo[2]..=hi[2]).map(move |z| [x, y, z])));
            blocks.extend(within.filter(|b| !self.asked.contains(b)));
        }
        let mut stands = Vec::new();
        for b in blocks {
            self.asked.insert(b);
            for site in (0..BLOCK.pow(3)).map(|i| plus(b.map(|x| x * BLOCK), [i % BLOCK, i / BLOCK % BLOCK, i / (BLOCK * BLOCK)])) {
                if self.view.asleep(site) && faces(site).any(|next| !self.view.asleep(next)) {
                    stands.push(site);
                }
            }
        }
        self.stand(stands);
    }

    /** Wakes what `cut` sets moving (`View::region`): each site a voxel, with what it is and the loose matter that goes with it. */
    fn wake_about(&mut self, cut: &FastSet<[i64; 3]>) {
        let Some(around) = Around::of(cut) else { return };
        let region = self.view.region(&around);
        if region.is_empty() {
            return;
        }
        let index: FastMap<[i64; 3], u32> = region.iter().enumerate().map(|(i, &s)| (s, i as u32)).collect();
        // What stands about them, for them to hold on to; then they, to move.
        let by: FastSet<[i64; 3]> = region.iter().flat_map(|&s| about(s)).filter(|s| !index.contains_key(s)).collect();
        self.stand(by);
        let told: Vec<([i64; 3], Holds, bool)> = region.iter().map(|&s| (s, self.view.joined(s), true)).collect();
        self.field.tell(&told);
        for (site, c) in self.view.loose_with(&index) {
            let (owner, held, holds) = (region[c as usize], self.view.held(site), self.view.holds(site));
            let way = [site[0] - owner[0], site[1] - owner[1], site[2] - owner[2]];
            self.loose.entry(owner).or_default().push((way, held, holds));
            self.leaves.insert(site, (owner, way));
            self.showing.insert(site, (held, holds));
            self.view.carried.insert(site);
        }
        for &s in &region {
            let (held, holds) = (self.view.held(s), self.view.holds(s));
            self.looks.insert(s, held);
            self.showing.insert(s, (held, holds));
            self.at.insert(s, (s, ID));
            self.view.awake.insert(s);
        }
        self.woken += region.len();
        (self.woke, self.stirred) = (self.field.time, self.field.time);
    }

    /**
     * Has the world show what flow has, where it is: each site the
     * voxel at its middle, holding on as that does; the loose matter
     * with each, where nothing that bears is. What it showed and shows
     * no more is emptied, if it is still what it put.
     */
    fn show(&mut self) {
        let mut picture: FastMap<[i64; 3], (Held, Holds)> = FastMap::default();
        let mut at: FastMap<[i64; 3], ([i64; 3], M3)> = FastMap::default();
        for (site, voxel, turn, holds) in self.field.shown() {
            let stands = !self.view.awake.contains(&site) && self.view.kind(site) == Kind::Bearing;
            if let Some(&held) = self.looks.get(&voxel).filter(|_| !stands) {
                picture.insert(site, (held, holds));
                at.insert(site, (voxel, turn));
            }
        }
        let mut leaves = FastMap::default();
        for (&site, &(voxel, turn)) in &at {
            for &(way, held, holds) in self.loose.get(&voxel).into_iter().flatten() {
                let to = plus(site, turned(&turn, way));
                let bears = picture.get(&to).is_some_and(|(held, _)| kind(held) == Kind::Bearing);
                if !bears && !leaves.contains_key(&to) && (self.view.awake.contains(&to) || self.view.kind(to) != Kind::Bearing) {
                    picture.insert(to, (held, holds));
                    leaves.insert(to, (voxel, way));
                }
            }
        }
        let mut changes: FastMap<[i64; 3], (Held, Holds)> = FastMap::default();
        for (&s, &(held, _)) in &self.showing {
            if !picture.contains_key(&s) && self.view.held(s) == held {
                changes.insert(s, (Held::default(), 0));
            }
        }
        changes.extend(picture.iter().filter(|(s, now)| self.showing.get(*s) != Some(*now)).map(|(&s, &now)| (s, now)));
        self.view.awake = at.keys().copied().collect();
        self.view.carried = leaves.keys().copied().collect();
        self.view.change(changes.iter().map(|(&s, &now)| (s, now)));
        self.untold.extend(changes);
        (self.showing, self.at, self.leaves) = (picture, at, leaves);
    }
}

impl Field {
    /** Takes `cut`'s sites out of the world, and wakes what that sets moving. */
    pub fn cut(&mut self, cut: Vec<[i64; 3]>, tell: &mut dyn FnMut(Told)) {
        let cut: FastSet<[i64; 3]> = cut.into_iter().collect();
        if self.cuts == 0 {
            self.started = Instant::now();
            tell(Told::Start);
        }
        self.cuts += 1;
        // What moves is shown where it is: the cut is taken from it there.
        if !self.field.sites.is_empty() {
            self.show();
        }
        self.view.change(cut.iter().map(|&s| (s, (Held::default(), 0))));
        // The voxels of flow's the cut takes: those it shows there, and what stands there.
        let mut voxels = Vec::new();
        for s in &cut {
            self.showing.remove(s);
            self.view.awake.remove(s);
            self.view.carried.remove(s);
            if let Some((voxel, way)) = self.leaves.remove(s) {
                self.loose.entry(voxel).or_default().retain(|(other, ..)| *other != way);
            }
            let Some((voxel, turn)) = self.at.remove(s).or_else(|| self.field.rest.get(s).filter(|v| v.still).map(|_| (*s, ID))) else {
                continue;
            };
            voxels.push(voxel);
            self.looks.remove(&voxel);
            // The loose matter that went with it stays where it is, the world's.
            for (way, ..) in self.loose.remove(&voxel).unwrap_or_default() {
                let to = plus(*s, turned(&turn, way));
                if self.leaves.get(&to) == Some(&(voxel, way)) {
                    self.showing.remove(&to);
                    self.leaves.remove(&to);
                    self.view.carried.remove(&to);
                }
            }
        }
        self.field.cut(&voxels);
        // What the cut bared of the world that stands.
        self.stand(cut.iter().flat_map(|&s| faces(s)).collect::<Vec<_>>());
        self.wake_about(&cut);
    }

    /** A step of what is awake, if anything is, and what it changed told when due. Whether anything is awake. */
    pub fn step(&mut self, tell: &mut dyn FnMut(Told)) -> bool {
        let mut awake = !self.field.sites.is_empty();
        if awake {
            self.near();
            self.field.step();
            if self.field.fastest() > STILL {
                self.stirred = self.field.time;
            }
            awake = self.field.time - self.stirred < RESTS && self.field.time - self.woke < LONGEST;
        }
        if self.cuts > 0 && (!awake || self.field.time - self.shown >= EVERY) {
            self.shown = self.field.time;
            self.show();
            if !self.untold.is_empty() {
                self.told = self.field.time;
                self.changed += self.untold.len();
                tell(Told::Frame(self.field.time, std::mem::take(&mut self.untold).into_iter().collect()));
            }
        }
        if !awake && self.cuts > 0 {
            let found = format!(
                "mechanics: {} voxels woken, {} faces broke; {} sites changed in {:.1} s simulated, {:.1} s taken",
                self.woken,
                self.field.broke,
                self.changed,
                self.field.time,
                self.started.elapsed().as_secs_f64(),
            );
            tell(Told::Done(std::mem::take(&mut self.cuts), found));
            // All of it is the world's again, as it lies.
            self.field = flow::Field::new(UNIT_SIZE, MATTER, Rest::default());
            for sites in [&mut self.view.awake, &mut self.view.carried, &mut self.asked] {
                sites.clear();
            }
            (self.looks, self.loose, self.showing, self.at, self.leaves) = Default::default();
            (self.woken, self.changed, self.told, self.woke, self.stirred, self.shown) = (0, 0, 0.0, 0.0, 0.0, 0.0);
        }
        awake
    }
}

/**
 * The site loose matter at `site` goes with, of those to wake (`cell`):
 * the nearest of those in the first cube about it holding any matter
 * that bears (within `reach`), if most of that is to wake.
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
    pub fn new(world: Arc<worldgen::World>) -> Mechanics {
        let (send, told): (Sender<Told>, _) = channel();
        let post = Post::spawn(move |jobs: Receiver<Job>| {
            vec![move || {
                crate::world::behind_drawing();
                let mut field = Field::new(world);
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
