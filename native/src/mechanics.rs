//! Mechanics in the world (matter/, docs/mechanics.md), on a thread of its
//! own, which the thread that draws never waits for (threads.rs), and
//! shown as it moves.
//!
//! The world is one lattice, a part of it awake (`Field`). Its level-0
//! sites, as generated and edited since, are all there is (`View`). What
//! wakes is what a cut loosens: what bears about it, and what hangs on
//! that, held by what it still holds on to (`View::loosened`); and what is
//! free near what moves: joined, across faces that hold, to few sites and
//! so not to the world (`View::free`, `near`). Matter steps it at a level
//! of its own, the finest that has it in few enough cubes, each cube a
//! voxel of matter's. Of the world that stands still matter is told as
//! what moves comes near: block by block, and only what has a face to
//! meet. Matter keeps nothing of what it looks like: each site's look is
//! kept here, and the loose matter that goes with it (`Kind`,
//! `goes_with`), which bears nothing. A site shows the site woken that
//! matter says is at its middle (`show`), and when all of it has lain still
//! for a while, that is the world's again, and the field is kept no
//! longer.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::Duration;

use lattice::{ALPHA, FastMap, FastSet, HOLDS_ALL, Holds, VOXEL_FACES, opposite};
use matter::{M3, Material, Voxel, WOOD};
use web_time::Instant;
use worldgen::edits::{Sites, holds};
use worldgen::grid::{Held, VoxelGrid};
use worldgen::tiles::{TILE, made_with, sites_as};
use worldgen::units::{UNIT_SIZE, m};

use crate::threads::Post;
use crate::world::World;

/** What bears is all of one material: the worlds give none. */
pub const MATTER: Material = WOOD;
/** What is joined to fewer sites than this is free, and may wake; to more, the world's. */
const BUDGET: usize = 1 << 14;
/** How far about a cut what bears wakes, in sites, with what hangs on it: what a cut leaves no wider is asked to bear it. */
const WIDE: i64 = m(0.5);
/** Matter's voxels a motion begins with at most: what its first cut wakes is stepped at the finest level that has it in so many cubes. */
const SITES: usize = 1024;
/** How far from loose matter what bears, that it goes with, is looked for, lattice units. */
const REACH: i64 = m(2.0);
/** A step's seconds at most, as matter has it; seconds between what is told; how long what a cut woke is followed, at most. */
const STEP: f64 = 1.0 / 60.0;
const EVERY: f64 = 1.0 / 20.0;
const LONGEST: f64 = 10.0;
/** Matter is told of the world block by block, cubes of this level of its voxels; and how far from what moves, in those voxels. */
const BLOCK: u32 = 3;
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

/** The sites within `r` of a site along each axis, itself among them. */
fn around(s: [i64; 3], r: i64) -> impl Iterator<Item = [i64; 3]> {
    (-r..=r).flat_map(move |x| (-r..=r).flat_map(move |y| (-r..=r).map(move |z| plus(s, [x, y, z]))))
}

/** The cube of `level` a site is in; and the sites in a cube. */
fn cube(s: [i64; 3], level: u32) -> [i64; 3] {
    s.map(|v| v >> level)
}

fn sites(c: [i64; 3], level: u32) -> impl Iterator<Item = [i64; 3]> {
    let n = 1 << level;
    (0..n * n * n).map(move |i| plus(c.map(|x| x << level), [i % n, i / n % n, i / (n * n)]))
}

/** Of the faces a site holds on across (`joined`), those out of its cube of `level`. */
fn out(s: [i64; 3], joined: Holds, level: u32) -> Holds {
    let out = |(f, next): &(usize, [i64; 3])| joined >> f & 1 == 1 && cube(*next, level) != cube(s, level);
    faces(s).enumerate().filter(out).map(|(f, _)| 1 << f).sum()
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
    /** Sites found the world's since the last cut: joined to too many to be free (`free`). */
    stands: FastSet<[i64; 3]>,
}

impl View {
    fn new(world: &Arc<worldgen::World>, edits: &Sites) -> View {
        View {
            world: world.clone(),
            edits: edits.clone(),
            tiles: FastMap::default(),
            awake: FastSet::default(),
            carried: FastSet::default(),
            stands: FastSet::default(),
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
     * What is free with `seeds`: all each is joined to, across faces that
     * hold, of what bears and is asleep, where that is fewer than BUDGET
     * sites; it is awake from now on. What is joined to more is the
     * world's, and stands.
     */
    fn free(&mut self, seeds: impl IntoIterator<Item = [i64; 3]>) -> Vec<[i64; 3]> {
        let mut free = Vec::new();
        'seeds: for seed in seeds {
            if self.stands.contains(&seed) || !self.asleep(seed) {
                continue;
            }
            let (mut part, mut seen, mut next) = (vec![seed], FastSet::from_iter([seed]), 0);
            while let Some(&site) = part.get(next) {
                next += 1;
                let joined = self.joined(site);
                for (_, to) in faces(site).enumerate().filter(|(f, _)| joined >> f & 1 == 1) {
                    if self.stands.contains(&to) || part.len() >= BUDGET {
                        self.stands.extend(part);
                        continue 'seeds;
                    }
                    if self.asleep(to) && seen.insert(to) {
                        part.push(to);
                    }
                }
            }
            self.awake.extend(&part);
            free.extend(part);
        }
        free
    }

    /**
     * What a cut of `cut` loosens, to wake: what bears within WIDE of it,
     * and what is free without that. So what hangs on little by a cut
     * wakes, held by that little, and matter asks whether it bears it.
     */
    fn loosened(&mut self, cut: &FastSet<[i64; 3]>) -> Vec<[i64; 3]> {
        let about: FastSet<[i64; 3]> = cut.iter().flat_map(|&s| around(s, WIDE)).collect();
        let mut near: Vec<[i64; 3]> = about.into_iter().filter(|&s| self.asleep(s)).collect();
        self.awake.extend(&near);
        let seeds: Vec<[i64; 3]> = near.iter().chain(cut).flat_map(|&s| faces(s)).collect();
        near.extend(self.free(seeds));
        near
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
        // What each site near is, to wake or of the world, as it is asked again and again.
        let mut near: FastMap<[i64; 3], Near> = cell.iter().map(|(&s, &c)| (s, Near::Wakes(c))).collect();
        let mut is = |view: &mut View, site: [i64; 3]| *near.entry(site).or_insert_with(|| Near::Is(view.kind(site)));
        while let Some(site) = queue.pop_front() {
            for next in around(site, 1) {
                if seen.insert(next)
                    && !self.carried.contains(&next)
                    && is(self, next) == Near::Is(Kind::Loose)
                    && let Some(c) = goes_with(next, |site| is(self, site), REACH)
                {
                    loose.insert(next, c);
                    queue.push_back(next);
                }
            }
        }
        loose
    }
}

/** Sites changed, what each holds now, and across which faces that holds on. */
type Changes = Vec<([i64; 3], (Held, Holds))>;

/**
 * What the simulation tells: what cuts woke starts moving; what changes
 * `t` seconds in, so many cuts taken; all lies still, after so many cuts,
 * and what was found.
 */
pub enum Told {
    Start,
    Frame(f64, usize, Changes),
    Done(usize, String),
}

/** Loose matter that goes with a voxel: the way to it from the voxel, as that is turned at rest; what it is, holding on across which faces. */
type Loose = ([i64; 3], Held, Holds);

/**
 * The world's lattice, and the part of it awake: what matter steps, at a
 * level of its own. A voxel of matter's is a cube of that level, as full
 * as its sites woken, if it holds any, and it moves; else as full as
 * those that stand still, and it stands still.
 */
pub struct Field {
    view: View,
    field: matter::Field,
    /** The threads matter shares a step among, each behind drawing, as this one is. */
    crew: matter::Crew,
    level: u32,
    /** Of each site woken, where it was at rest: what it is, and across which faces it holds on, to what bears. */
    looks: FastMap<[i64; 3], (Held, Holds)>,
    /** The loose matter that goes with each. */
    loose: FastMap<[i64; 3], Vec<Loose>>,
    /** What it has the world show: each site, what it holds; which site woken that is, and how turned; and of the loose matter shown, whose it is. */
    showing: FastMap<[i64; 3], (Held, Holds)>,
    at: FastMap<[i64; 3], ([i64; 3], M3)>,
    leaves: FastMap<[i64; 3], ([i64; 3], [i64; 3])>,
    /** Blocks of the world matter was told of. */
    asked: FastSet<[i64; 3]>,
    /** Changes not told yet; when a cut last woke anything; when anything last moved. */
    untold: FastMap<[i64; 3], (Held, Holds)>,
    woke: f64,
    stirred: f64,
    /** When the world last showed it. */
    shown: f64,
    /** Cuts taken; of the motion now followed, its cuts, sites woken, sites changed; when it started. */
    taken: usize,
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
            field: matter::Field::new(UNIT_SIZE, &[MATTER]),
            crew: matter::Crew::new(crate::threads::cores(), |work| {
                crate::threads::spawn(move || {
                    crate::world::behind_drawing();
                    work()
                })
            }),
            level: 0,
            looks: FastMap::default(),
            loose: FastMap::default(),
            showing: FastMap::default(),
            at: FastMap::default(),
            leaves: FastMap::default(),
            asked: FastSet::default(),
            untold: FastMap::default(),
            woke: 0.0,
            stirred: 0.0,
            shown: 0.0,
            taken: 0,
            cuts: 0,
            woken: 0,
            changed: 0,
            started: Instant::now(),
        }
    }

    /**
     * A cube as matter's voxel, of its sites woken, if it `moves`, or else
     * of those that stand still: across which of its faces it holds on,
     * out of it, where any of them does; and how full it is of them.
     * None if it has no such site.
     */
    fn voxel(&mut self, c: [i64; 3], moves: bool) -> Option<Voxel> {
        let (mut holds, mut count) = (0, 0);
        for v in sites(c, self.level) {
            let joined = if moves { self.looks.get(&v).map(|look| look.1) } else { self.view.asleep(v).then(|| self.view.joined(v)) };
            if let Some(joined) = joined {
                holds |= out(v, joined, self.level);
                count += 1;
            }
        }
        let fill = f64::from(count) / f64::from(1u32 << (3 * self.level));
        (count > 0).then_some(Voxel { still: !moves, holds, fill })
    }

    /** Matter is told of those of `cubes` that hold what stands still, and none of what moves. */
    fn stand(&mut self, cubes: impl IntoIterator<Item = [i64; 3]>) {
        let mut told = Vec::new();
        for c in cubes {
            if !self.field.rest(c).is_some_and(|v| !v.still)
                && let Some(voxel) = self.voxel(c, false)
            {
                told.push((c, voxel));
            }
        }
        if !told.is_empty() {
            self.field.tell(0, &told);
        }
    }

    /**
     * Matter is told of the world near what it steps, as far as a step
     * may bring matter to meet it: block by block, each once, the cubes
     * with a face they hold on across to nothing. What of it is free
     * wakes (`wake`), to be moved by what meets it; the rest stands.
     */
    fn near(&mut self) {
        let mut blocks: FastSet<[i64; 3]> = FastSet::default();
        for s in self.field.moves() {
            let (lo, hi) = (cube(s.map(|x| x - NEAR), BLOCK), cube(s.map(|x| x + NEAR), BLOCK));
            let within = (lo[0]..=hi[0]).flat_map(|x| (lo[1]..=hi[1]).flat_map(move |y| (lo[2]..=hi[2]).map(move |z| [x, y, z])));
            blocks.extend(within.filter(|b| !self.asked.contains(b)));
        }
        let mut bare = Vec::new();
        for b in blocks {
            self.asked.insert(b);
            for c in sites(b, BLOCK) {
                if self.voxel(c, false).is_some_and(|voxel| voxel.holds != HOLDS_ALL) {
                    bare.push(c);
                }
            }
        }
        let free = self.view.free(bare.iter().flat_map(|&c| sites(c, self.level)));
        self.wake(free);
        self.stand(bare);
    }

    /**
     * Wakes `region`, as `View` found it to wake: each site
     * with what it is and the loose matter that goes with it; of matter's,
     * each cube that holds any of them a voxel. A motion begins at the
     * finest level that has what it first wakes in SITES cubes, and
     * keeps to it. What in a cube is joined to what wakes is woken with
     * it; what else it holds stands where it is, and matter knows nothing
     * of it; and where a cube has moved, nothing more wakes.
     */
    fn wake(&mut self, mut region: Vec<[i64; 3]>) {
        if self.woken == 0 && !region.is_empty() {
            let cubes = |level: u32| region.iter().map(|&s| cube(s, level)).collect::<FastSet<_>>().len();
            self.level = (0..).find(|&level| cubes(level) <= SITES).expect("a level");
            self.field = matter::Field::new(UNIT_SIZE * f64::from(1u32 << self.level), &[MATTER]);
            self.field.crew = self.crew.clone();
            self.asked.clear();
        }
        let level = self.level;
        region.retain(|&s| !self.field.rest(cube(s, level)).is_some_and(|v| !v.still));
        if region.is_empty() {
            return;
        }
        // What in its cubes is joined to it, with it.
        let mut next = 0;
        while let Some(&s) = region.get(next) {
            next += 1;
            let joined = self.view.joined(s);
            for (f, to) in faces(s).enumerate() {
                if joined >> f & 1 == 1 && cube(to, level) == cube(s, level) && self.view.asleep(to) {
                    self.view.awake.insert(to);
                    region.push(to);
                }
            }
        }
        let cubes: FastSet<[i64; 3]> = region.iter().map(|&s| cube(s, level)).collect();
        let index: FastMap<[i64; 3], u32> = region.iter().enumerate().map(|(i, &s)| (s, i as u32)).collect();
        for &s in &region {
            let (held, holds) = (self.view.held(s), self.view.holds(s));
            self.looks.insert(s, (held, self.view.joined(s)));
            self.showing.insert(s, (held, holds));
            self.at.insert(s, (s, ID));
        }
        // What stands about them, for them to rest on; then they, to move.
        let by: FastSet<[i64; 3]> = cubes.iter().flat_map(|&c| around(c, 1)).filter(|c| !cubes.contains(c)).collect();
        self.stand(by);
        let told: Vec<([i64; 3], Voxel)> = cubes.iter().map(|&c| (c, self.voxel(c, true).expect("a site woken"))).collect();
        self.field.tell(0, &told);
        for (site, c) in self.view.loose_with(&index) {
            let (owner, held, holds) = (region[c as usize], self.view.held(site), self.view.holds(site));
            let way = [site[0] - owner[0], site[1] - owner[1], site[2] - owner[2]];
            self.loose.entry(owner).or_default().push((way, held, holds));
            self.leaves.insert(site, (owner, way));
            self.showing.insert(site, (held, holds));
            self.view.carried.insert(site);
        }
        self.woken += region.len();
        (self.woke, self.stirred) = (self.field.time, self.field.time);
    }

    /**
     * Whether the sites woken `a` and `b`, a site apart at most, or `b`
     * one that stands still, hold on to each other at rest: across faces
     * that hold, from one to the next between them. A face between two
     * of matter's voxels holds while matter has them whole: there it may break.
     */
    fn joined(&self, a: [i64; 3], b: [i64; 3]) -> bool {
        let within = |v: [i64; 3]| (0..3).all(|k| (a[k].min(b[k])..=a[k].max(b[k])).contains(&v[k]));
        if (0..3).any(|k| (a[k] - b[k]).abs() > 1) {
            return false;
        }
        let (mut reached, mut next) = (vec![a], 0);
        while let Some(&v) = reached.get(next).filter(|_| !reached.contains(&b)) {
            next += 1;
            let Some(&(_, holds)) = self.looks.get(&v) else { continue };
            let c = cube(v, self.level);
            for (f, to) in faces(v).enumerate() {
                let whole = cube(to, self.level) == c || self.field.rest(c).is_some_and(|voxel| voxel.holds >> f & 1 == 1);
                if holds >> f & 1 == 1 && whole && within(to) && !reached.contains(&to) {
                    reached.push(to);
                }
            }
        }
        reached.contains(&b)
    }

    /**
     * Has the world show what matter has, where it is: each site the site
     * woken that matter says is at its middle, holding on to what the next
     * shows, or to what stands still there, where the two hold on to each
     * other at rest, or are one; the loose matter with each, where
     * nothing that bears is. What it showed and shows no more is emptied,
     * if it is still what it put.
     */
    fn show(&mut self) {
        let mut at: FastMap<[i64; 3], ([i64; 3], M3)> = FastMap::default();
        for (site, came, turn) in self.field.shown(1 << self.level, |voxel| self.looks.contains_key(&voxel)) {
            let voxel = came.map(|x| x.floor() as i64);
            if !self.view.asleep(site) {
                at.insert(site, (voxel, turn));
            }
        }
        let mut picture: FastMap<[i64; 3], (Held, Holds)> = FastMap::default();
        for (&site, &(voxel, _)) in &at {
            let mut holds = 0;
            for (f, next) in faces(site).enumerate() {
                let other = at.get(&next).map(|&(other, _)| other).or_else(|| self.view.asleep(next).then_some(next));
                holds |= Holds::from(other.is_some_and(|other| self.joined(voxel, other))) << f;
            }
            picture.insert(site, (self.looks[&voxel].0, holds));
        }
        let mut leaves = FastMap::default();
        for (&site, &(voxel, turn)) in &at {
            for &(way, held, holds) in self.loose.get(&voxel).into_iter().flatten() {
                let to = plus(site, turned(&turn, way));
                let bears = picture.get(&to).is_some_and(|(held, _)| kind(held) == Kind::Bearing);
                if !bears && !leaves.contains_key(&to) && !self.view.asleep(to) {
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

    /** What changed and is not told yet, told. */
    fn tell(&mut self, tell: &mut dyn FnMut(Told)) {
        if !self.untold.is_empty() {
            self.changed += self.untold.len();
            tell(Told::Frame(self.field.time, self.taken, std::mem::take(&mut self.untold).into_iter().collect()));
        }
    }

    /** Takes `cut`'s sites out of the world, and wakes what that sets moving; the world is told at once. */
    pub fn cut(&mut self, cut: Vec<[i64; 3]>, tell: &mut dyn FnMut(Told)) {
        let cut: FastSet<[i64; 3]> = cut.into_iter().collect();
        if self.cuts == 0 {
            self.started = Instant::now();
            tell(Told::Start);
        }
        (self.cuts, self.taken) = (self.cuts + 1, self.taken + 1);
        // What moves is shown where it is: the cut is taken from it there.
        if !self.field.points.is_empty() {
            self.show();
        }
        let stood: Vec<[i64; 3]> = cut.iter().copied().filter(|&s| self.view.asleep(s)).collect();
        self.view.change(cut.iter().map(|&s| (s, (Held::default(), 0))));
        self.untold.extend(cut.iter().map(|&s| (s, (Held::default(), 0))));
        // The cubes of matter's the cut takes of: where what it shows there was at rest, and where what stands is.
        let mut cubes: FastSet<[i64; 3]> = stood.iter().map(|&s| cube(s, self.level)).collect();
        for s in &cut {
            self.showing.remove(s);
            self.view.awake.remove(s);
            self.view.carried.remove(s);
            if let Some((voxel, way)) = self.leaves.remove(s) {
                self.loose.entry(voxel).or_default().retain(|(other, ..)| *other != way);
            }
            // What the cut takes holds on to nothing: of what moves, at rest; of what stands, where it is.
            let taken = self.at.remove(s);
            if taken.is_some() || stood.contains(s) {
                for (f, next) in faces(taken.map_or(*s, |(voxel, _)| voxel)).enumerate() {
                    if let Some(other) = self.looks.get_mut(&next) {
                        other.1 &= !(1 << opposite(f));
                    }
                }
            }
            let Some((voxel, turn)) = taken else { continue };
            self.looks.remove(&voxel);
            cubes.insert(cube(voxel, self.level));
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
        // Of each, what is left: none of it, and matter's voxel is gone; or some, less full, holding on across fewer faces.
        let mut left = Vec::new();
        for c in cubes {
            let Some(voxel) = self.field.rest(c) else { continue };
            left.push((c, self.voxel(c, !voxel.still)));
        }
        self.field.cut(&left);
        // What the cut loosens wakes: what was found the world's may be so no more.
        self.view.stands.clear();
        let loosened = self.view.loosened(&cut);
        self.wake(loosened);
        // What the cut bared of the world that stands.
        let bared: FastSet<[i64; 3]> = cut.iter().flat_map(|&s| faces(s)).map(|s| cube(s, self.level)).collect();
        self.stand(bared);
        self.tell(tell);
    }

    /** A step of what is awake, if anything is, and what it changed told when due. Whether anything is awake. */
    pub fn step(&mut self, tell: &mut dyn FnMut(Told)) -> bool {
        let mut awake = !self.field.points.is_empty();
        if awake {
            self.near();
            self.field.step(STEP);
            if self.field.fastest() > STILL {
                self.stirred = self.field.time;
            }
            awake = self.field.time - self.stirred < RESTS && self.field.time - self.woke < LONGEST;
        }
        if self.cuts > 0 && (!awake || self.field.time - self.shown >= EVERY) {
            self.shown = self.field.time;
            self.show();
            self.tell(tell);
        }
        if !awake && self.cuts > 0 {
            let found = format!(
                "mechanics: {} sites woken, at level {}, {} voxels broke; {} sites changed in {:.1} s simulated, {:.1} s taken",
                self.woken,
                self.level,
                self.field.broke,
                self.changed,
                self.field.time,
                self.started.elapsed().as_secs_f64(),
            );
            tell(Told::Done(std::mem::take(&mut self.cuts), found));
            // All of it is the world's again, as it lies.
            self.field = matter::Field::new(UNIT_SIZE, &[MATTER]);
            for sites in [&mut self.view.awake, &mut self.view.carried, &mut self.view.stands, &mut self.asked] {
                sites.clear();
            }
            (self.looks, self.loose, self.showing, self.at, self.leaves) = Default::default();
            (self.woken, self.changed, self.woke, self.stirred, self.shown, self.level) = (0, 0, 0.0, 0.0, 0.0, 0);
        }
        awake
    }
}

/** A site near loose matter: one to wake, by its place among them; or the world's, of a kind. */
#[derive(Clone, Copy, PartialEq, Eq)]
enum Near {
    Wakes(u32),
    Is(Kind),
}

/**
 * The site loose matter at `site` goes with, of those to wake (as `is`
 * has each site near): the nearest of those in the first cube about it
 * holding any matter that bears (within `reach`), if most of that is to wake.
 */
fn goes_with(site: [i64; 3], mut is: impl FnMut([i64; 3]) -> Near, reach: i64) -> Option<u32> {
    for r in 1..=reach {
        let (mut still, mut moved, mut nearest) = (0, 0, None::<(i64, u32)>);
        shell(r, |d| match is(plus(site, d)) {
            Near::Wakes(c) => {
                moved += 1;
                let this = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2], c);
                nearest = Some(nearest.map_or(this, |n| n.min(this)));
            }
            Near::Is(Kind::Bearing) => still += 1,
            Near::Is(_) => {}
        });
        if moved + still > 0 {
            return nearest.filter(|_| moved > still).map(|(_, c)| c);
        }
    }
    None
}

/** Each way to a site of the shell of the cube `r` out about a site: of the cube's, those `r` out along some axis. */
fn shell(r: i64, mut f: impl FnMut([i64; 3])) {
    for x in -r..=r {
        for y in -r..=r {
            // Inside the shell, only its two faces along z.
            let z = if x.abs() == r || y.abs() == r { 1 } else { 2 * r };
            for z in (-r..=r).step_by(z as usize) {
                f([x, y, z]);
            }
        }
    }
}

/** A cut, as mechanics is asked of it: the sites it took out. */
pub struct Job {
    pub cut: Vec<[i64; 3]>,
}

/**
 * Mechanics on a thread of its own: a cut is posted, and the world is
 * told of it, and of what it sets moving, by mechanics alone, as it is
 * found: so nothing found before a cut shows where it cut. Each change
 * is shown once it is due and the world shows the last (World::editing),
 * so a slow world skips to what is due rather than lags.
 */
pub struct Mechanics {
    post: Post<Job>,
    told: Receiver<Told>,
    /** Cuts posted, not at rest yet. */
    pub waiting: usize,
    /** Since when the motion now told of is shown; what changes, when, so many cuts taken. */
    since: Instant,
    due: VecDeque<(Instant, usize, Changes)>,
    /** Cuts posted; of them, how many the world shows. */
    posted: usize,
    shows: usize,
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
        Mechanics { post, told, waiting: 0, since: Instant::now(), due: VecDeque::new(), posted: 0, shows: 0, found: String::new() }
    }

    pub fn post(&mut self, job: Job) {
        (self.waiting, self.posted) = (self.waiting + 1, self.posted + 1);
        self.post.send(job);
    }

    /** Takes what was told, and has `world` show what is due by now. Whether anything still moves or is to be shown. */
    pub fn moving(&mut self, world: &mut World) -> bool {
        for told in self.told.try_iter() {
            match told {
                Told::Start => self.since = Instant::now().max(self.due.back().map_or(self.since, |d| d.0)),
                Told::Frame(t, taken, changes) => self.due.push_back((self.since + Duration::from_secs_f64(t), taken, changes)),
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
                let (_, taken, due) = self.due.pop_front().expect("due");
                self.shows = taken;
                changes.extend(due);
            }
            world.change(changes);
        }
        self.waiting > 0 || !self.due.is_empty()
    }

    /** Whether the world shows every cut posted. */
    pub fn shows_all(&self) -> bool {
        self.shows == self.posted
    }
}

#[cfg(test)]
pub mod tests;
