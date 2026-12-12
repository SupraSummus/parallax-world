//! Mechanics in the world (matter/, docs/mechanics.md), on a thread of its
//! own, which the thread that draws never waits for (threads.rs), and
//! shown as it moves.
//!
//! The world at rest is its level-0 sites as generated, less what was cut
//! and what woke (`View`). A site that wakes is matter's from then on
//! (`Site`): what it is, and how it lay as it last came to rest. The
//! lattice is told what to show of it (`show`), and never read for it.
//! What bears holds on to what bears next to it in its rest space
//! (`joined`): the world is one, each body that came off it one of its own.
//!
//! What wakes is what a stroke loosens (`loosened`): what bears about it,
//! and what hangs on that (`strike`); what is free near what moves (`near`, `free`); and matter
//! that sleeps near either, all of its body (`Body`). Matter steps what is
//! awake at a level of its own, each cube of it a voxel of matter's, and
//! is told of the world that stands still as what moves comes near. When all of it is balanced it sleeps (`sleep`): each site
//! keeps how it lies, and the field is kept no longer.
//!
//! Matter keeps nothing of what it looks like: each site's look is kept
//! here, and the loose matter that goes with it (`Kind`, `goes_with`),
//! which bears nothing.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::Duration;

use lattice::{ALPHA, FastMap, FastSet, VOXEL_FACES};
use matter::{HOLDS_ALL, Holds, Lies, M3, Material, Q, V3, Voxel, WOOD};
use web_time::Instant;
use worldgen::edits::Sites;
use worldgen::grid::Held;
use worldgen::tiles::Reader;
use worldgen::units::{UNIT_SIZE, m};

use crate::threads::Post;
use crate::world::World;

/** What bears is all of one material: the worlds give none. */
pub const MATTER: Material = WOOD;
/** What is joined to fewer sites than this is free, and may wake; to more, the world's. */
const BUDGET: usize = 1 << 14;
/** How far about a cut what bears wakes, in sites, with what hangs on it: what a cut leaves no wider is asked to bear it. */
const WIDE: i64 = m(0.5);
/** Matter's voxels a motion begins with at most: what its first stroke wakes is stepped at the finest level that has it in so many cubes. */
const SITES: usize = 1024;
/** How far from loose matter what bears, that it goes with, is looked for, lattice units. */
const REACH: i64 = m(2.0);
/** A step's seconds at most, as matter has it; seconds between what is told; how long what a stroke woke is followed, at most. */
const STEP: f64 = 1.0 / 60.0;
const EVERY: f64 = 1.0 / 20.0;
const LONGEST: f64 = 10.0;
/** Matter is told of the world block by block, cubes of this level of its voxels; and how far from what moves, in those voxels. */
const BLOCK: u32 = 3;
const NEAR: i64 = 4;

const ID: M3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
const NONE: Q = [1.0, 0.0, 0.0, 0.0];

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

/**
 * The world at rest: its level-0 sites as generated, and as this thread
 * found them edited, but where `rest` has them otherwise: nothing where a
 * site was cut or woke. And what the world was last told each site shows
 * (`shows`).
 */
struct View {
    made: Reader,
    rest: Sites,
    shows: Sites,
    /** Sites found the world's since the last stroke: joined to too many to be free (`Field::free`). */
    stands: FastSet<[i64; 3]>,
}

impl View {
    fn new(world: &Arc<worldgen::World>, edits: &Sites) -> View {
        let made = Reader::new(world.clone(), 0, Arc::default());
        View { made, rest: edits.clone(), shows: edits.clone(), stands: FastSet::default() }
    }

    /** What the world holds at a site, at rest. */
    fn held(&mut self, site: [i64; 3]) -> Held {
        match self.rest.get(&site) {
            Some(&held) => held,
            None => self.made.held(site),
        }
    }

    /** What the world shows at a site, as it was last told. */
    fn shown(&mut self, site: [i64; 3]) -> Held {
        match self.shows.get(&site) {
            Some(&held) => held,
            None => self.made.held(site),
        }
    }

    fn kind(&mut self, site: [i64; 3]) -> Kind {
        kind(&self.held(site))
    }

    /** Whether the world bears at a site, at rest: where it was cut or woke, it does not. */
    fn bears(&mut self, site: [i64; 3]) -> bool {
        self.kind(site) == Kind::Bearing
    }
}

/** Sites changed, and what each shows now. */
type Changes = Vec<([i64; 3], Held)>;

/**
 * What the simulation tells: what strokes woke starts moving; what
 * changes `t` seconds in, so many strokes taken; all lies still, after so
 * many strokes, and what was found.
 */
pub enum Told {
    Start,
    Frame(f64, usize, Changes),
    Done(usize, String),
}

/** Loose matter that goes with a site: the way to it from the site, at rest, and what it is. */
type Loose = ([i64; 3], Held);

/**
 * A site of matter's, by where it was at rest: what it is; the body it
 * sleeps in, or slept in last; the rest space it is of (`label`): the
 * world's, 0, while it may hold on to the world, else its body's own;
 * and how it lay as it last came to rest, if it has moved.
 */
#[derive(Clone, Copy)]
struct Site {
    held: Held,
    body: u32,
    space: u32,
    lies: Option<Lies>,
}

/**
 * Matter that sleeps, and wakes whole: a piece of it, or a broken voxel
 * of matter's alone. Its sites; and the sites that showed them and their
 * loose matter as it came to rest.
 */
struct Body {
    sites: Vec<[i64; 3]>,
    drawn: Vec<[i64; 3]>,
}

/** What is drawn at a site, for the world to show: what it holds, of the site of matter's `of`: that site, or the loose matter the way `leaf` from it at rest. */
#[derive(Clone, Copy)]
struct Drawn {
    held: Held,
    of: [i64; 3],
    leaf: Option<[i64; 3]>,
}

/** How far apart along x two rest spaces are, as a power of two of sites: farther than a world is looked at across, and room for as many as bodies are numbered. */
const ROOM: u32 = 32;

/**
 * A site of the rest space `space`, among them all: each body's that
 * holds on to the world no more is set apart from the world's along x.
 * So two things that stood in one cube of matter's and lie apart are two
 * voxels of it, and no two bodies' voxels are neighbours.
 */
fn label(site: [i64; 3], space: u32) -> [i64; 3] {
    [site[0] + (i64::from(space) << ROOM), site[1], site[2]]
}

/** The site a `label` is of, and its rest space. */
fn unlabel(l: [i64; 3]) -> ([i64; 3], u32) {
    let space = (l[0] + (1 << (ROOM - 1))) >> ROOM;
    ([l[0] - (space << ROOM), l[1], l[2]], space as u32)
}

/** Where the middle of the cube of `level` whose least site is `s` is at rest, m. */
fn middle(s: [i64; 3], level: u32) -> V3 {
    s.map(|v| (v as f64 + 0.5 * f64::from(1u32 << level)) * UNIT_SIZE)
}

/** How what is `way` from it at rest lies, m, carried with what lies as `lies`: a site in its voxel, a voxel about its site. */
fn carried(lies: &Lies, way: V3) -> Lies {
    let x = std::array::from_fn(|r| lies.x[r] + (0..3).map(|k| lies.f[r][k] * way[k]).sum::<f64>());
    Lies { x, ..*lies }
}

/**
 * The world's lattice, and what of it is matter's: the part awake matter
 * steps, at a level of its own. A voxel of matter's is a cube of that
 * level of a rest space, as full as its sites awake, if it holds any,
 * and it moves; else as full as those that stand still, and it stands
 * still.
 */
pub struct Field {
    view: View,
    field: matter::Field,
    /** The threads matter shares a step among, each behind drawing, as this one is. */
    crew: matter::Crew,
    level: u32,
    /** Matter's sites, each by where it was at rest; those awake; the bodies that sleep, by number, and how many there were. */
    sites: FastMap<[i64; 3], Site>,
    awake: FastSet<[i64; 3]>,
    bodies: FastMap<u32, Body>,
    slept: u32,
    /** The loose matter that goes with each. */
    loose: FastMap<[i64; 3], Vec<Loose>>,
    /** What is drawn of matter, site by site, for the world to show; and the sites where what is awake is drawn. */
    picture: FastMap<[i64; 3], Drawn>,
    drawn: Vec<[i64; 3]>,
    /** Blocks of the world matter was told of. */
    asked: FastSet<[i64; 3]>,
    /** Changes not told yet; when a stroke last woke anything. */
    untold: FastMap<[i64; 3], Held>,
    woke: f64,
    /** When the world last showed it. */
    shown: f64,
    /** Strokes taken; of the motion now followed, its strokes, sites woken, sites changed; when it started. */
    taken: usize,
    strokes: usize,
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
            sites: FastMap::default(),
            awake: FastSet::default(),
            bodies: FastMap::default(),
            slept: 0,
            loose: FastMap::default(),
            picture: FastMap::default(),
            drawn: Vec::new(),
            asked: FastSet::default(),
            untold: FastMap::default(),
            woke: 0.0,
            shown: 0.0,
            taken: 0,
            strokes: 0,
            woken: 0,
            changed: 0,
            started: Instant::now(),
        }
    }

    /** The rest space of what bears at the rest site `s`: matter's, its own; the world's, of what the world bears there; none where nothing bears. */
    fn space(&mut self, s: [i64; 3]) -> Option<u32> {
        match self.sites.get(&s) {
            Some(site) => Some(site.space),
            None => self.view.bears(s).then_some(0),
        }
    }

    /**
     * Across which faces what bears at the rest site `s` holds on: to
     * what bears next to it at rest, of its rest space. So what a cut
     * took holds nothing, and what left the world's rest space holds on
     * to the world no more.
     */
    fn joined(&mut self, s: [i64; 3]) -> Holds {
        let Some(space) = self.space(s) else { return 0 };
        faces(s).enumerate().filter(|&(_, to)| self.space(to) == Some(space)).map(|(f, _)| 1 << f).sum()
    }

    /** Whether the rest site `s` holds what lies still, of the world's rest space: the world's, standing, or matter's asleep that may hold on to it. */
    fn rests(&mut self, s: [i64; 3]) -> bool {
        self.space(s) == Some(0) && !self.awake.contains(&s)
    }

    /** The voxel of matter's the rest site `s` is of, were matter's voxels cubes of `level`: of its own rest space, if it is matter's. */
    fn voxel_of(&self, s: [i64; 3], level: u32) -> [i64; 3] {
        cube(label(s, self.sites.get(&s).map_or(0, |site| site.space)), level)
    }

    /** Whether the voxel of matter's `c` moves. */
    fn moving(&self, c: [i64; 3]) -> bool {
        self.field.rest(c).is_some_and(|voxel| !voxel.still)
    }

    /**
     * What is free with `seeds`, none of it of `but`: all each is joined
     * to, across faces that hold, of what lies still (`rests`), where that
     * is fewer than BUDGET sites. What is joined to more is the world's,
     * and stands.
     */
    fn free(&mut self, seeds: impl IntoIterator<Item = [i64; 3]>, but: &FastSet<[i64; 3]>) -> Vec<[i64; 3]> {
        let mut free: Vec<[i64; 3]> = Vec::new();
        let mut found: FastSet<[i64; 3]> = FastSet::default();
        'seeds: for seed in seeds {
            if self.view.stands.contains(&seed) || found.contains(&seed) || but.contains(&seed) || !self.rests(seed) {
                continue;
            }
            let (mut part, mut seen, mut next) = (vec![seed], FastSet::from_iter([seed]), 0);
            while let Some(&site) = part.get(next) {
                next += 1;
                let joined = self.joined(site);
                for (_, to) in faces(site).enumerate().filter(|(f, _)| joined >> f & 1 == 1) {
                    if self.view.stands.contains(&to) || part.len() >= BUDGET {
                        self.view.stands.extend(part);
                        continue 'seeds;
                    }
                    if !but.contains(&to) && !self.awake.contains(&to) && seen.insert(to) {
                        part.push(to);
                    }
                }
            }
            found.extend(&part);
            free.extend(part);
        }
        free
    }

    /**
     * What a stroke that cuts `cut` loosens, to wake: what lies still
     * `about` it, of the world's rest space; what is free without that;
     * and matter that sleeps and shows there. So what hangs on little by a
     * cut wakes, held by that little, and matter asks whether it bears it;
     * and what the cut takes of matter that sleeps wakes to be cut.
     */
    fn loosened(&mut self, about: FastSet<[i64; 3]>, cut: &FastSet<[i64; 3]>) -> Vec<[i64; 3]> {
        let near: FastSet<[i64; 3]> = about.iter().copied().filter(|&s| self.rests(s)).collect();
        let sleeps: Vec<[i64; 3]> =
            about.iter().filter_map(|s| self.picture.get(s)).filter(|drawn| drawn.leaf.is_none()).map(|drawn| drawn.of).collect();
        let seeds: Vec<[i64; 3]> = near.iter().chain(cut).flat_map(|&s| faces(s)).collect();
        let free = self.free(seeds, &near);
        near.into_iter().chain(free).chain(sleeps).collect()
    }

    /**
     * The loose matter that goes with the sites to wake (`cell`, each
     * with its place in their list): the world's, joined to them across
     * faces, edges or corners, each with its site (`goes_with`).
     */
    fn loose_with(&mut self, cell: &FastMap<[i64; 3], u32>) -> FastMap<[i64; 3], u32> {
        let mut loose = FastMap::default();
        let mut seen: FastSet<[i64; 3]> = cell.keys().copied().collect();
        let mut queue: VecDeque<[i64; 3]> = cell.keys().copied().collect();
        // What each site near is, to wake or of the world, as it is asked again and again.
        let mut near: FastMap<[i64; 3], Near> = cell.iter().map(|(&s, &c)| (s, Near::Wakes(c))).collect();
        let view = &mut self.view;
        let mut is = |site: [i64; 3]| *near.entry(site).or_insert_with(|| Near::Is(view.kind(site)));
        while let Some(site) = queue.pop_front() {
            for next in around(site, 1) {
                if seen.insert(next)
                    && is(next) == Near::Is(Kind::Loose)
                    && let Some(c) = goes_with(next, &mut is, REACH)
                {
                    loose.insert(next, c);
                    queue.push_back(next);
                }
            }
        }
        loose
    }

    /**
     * A cube as matter's voxel, of its sites awake, if it `moves`, or else
     * of the world's that stand still: across which of its faces it holds
     * on, out of it, where any of them does; how full it is of them; and
     * how it lies, as they do (`lies`). None if it has no such site.
     */
    fn voxel(&mut self, c: [i64; 3], moves: bool) -> Option<Voxel> {
        let level = self.level;
        let (least, space) = unlabel(c.map(|v| v << level));
        let mut its = Vec::new();
        for s in sites(cube(least, level), level) {
            let is = if moves { self.awake.contains(&s) && self.sites[&s].space == space } else { self.view.bears(s) };
            if is {
                its.push(s);
            }
        }
        let holds = its.iter().fold(0, |holds, &s| holds | out(s, self.joined(s), level));
        let fill = its.len() as f64 / f64::from(1u32 << (3 * level));
        let lies = if moves { self.lies(&its, middle(least, level)) } else { None };
        (!its.is_empty()).then_some(Voxel { still: !moves, holds, fill, lies })
    }

    /**
     * How `sites` of matter's lie, carried as one about `at`, where that
     * is at rest: as each has it lie, on average; turned as the first;
     * broken if most are. None if none of them has moved.
     */
    fn lies(&self, sites: &[[i64; 3]], at: V3) -> Option<Lies> {
        let lain = |s: &[i64; 3]| {
            let rest = middle(*s, 0);
            let lies = self.sites[s].lies.unwrap_or(Lies { x: rest, f: ID, turn: NONE, broken: false });
            carried(&lies, [at[0] - rest[0], at[1] - rest[1], at[2] - rest[2]])
        };
        if sites.iter().all(|s| self.sites[s].lies.is_none()) {
            return None;
        }
        let each: Vec<Lies> = sites.iter().map(lain).collect();
        let mean = |of: &dyn Fn(&Lies) -> f64| each.iter().map(of).sum::<f64>() / each.len() as f64;
        Some(Lies {
            x: std::array::from_fn(|a| mean(&|lies| lies.x[a])),
            f: std::array::from_fn(|r| std::array::from_fn(|k| mean(&|lies| lies.f[r][k]))),
            turn: each[0].turn,
            broken: 2 * each.iter().filter(|lies| lies.broken).count() >= each.len(),
        })
    }

    /** Matter is told of those of `cubes` that hold what stands still, and none of what moves. */
    fn stand(&mut self, cubes: impl IntoIterator<Item = [i64; 3]>) {
        let mut told = Vec::new();
        for c in cubes {
            if !self.moving(c)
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
     * wakes (`wake`), to be moved by what meets it, and matter that
     * sleeps and shows there; the rest stands.
     */
    fn near(&mut self) {
        let mut blocks: FastSet<[i64; 3]> = FastSet::default();
        for s in self.field.moves() {
            let (lo, hi) = (cube(s.map(|x| x - NEAR), BLOCK), cube(s.map(|x| x + NEAR), BLOCK));
            let within = (lo[0]..=hi[0]).flat_map(|x| (lo[1]..=hi[1]).flat_map(move |y| (lo[2]..=hi[2]).map(move |z| [x, y, z])));
            blocks.extend(within.filter(|b| !self.asked.contains(b)));
        }
        let level = self.level;
        let (mut bare, mut sleeps) = (Vec::new(), Vec::new());
        for b in blocks {
            self.asked.insert(b);
            for c in sites(b, BLOCK) {
                if self.voxel(c, false).is_some_and(|voxel| voxel.holds != HOLDS_ALL) {
                    bare.push(c);
                }
                let drawn = sites(c, level).filter_map(|s| self.picture.get(&s)).filter(|drawn| drawn.leaf.is_none());
                sleeps.extend(drawn.map(|drawn| drawn.of));
            }
        }
        let mut wakes = self.free(bare.iter().flat_map(|&c| sites(c, level)), &FastSet::default());
        wakes.extend(sleeps);
        self.wake(wakes);
        self.stand(bare);
    }

    /**
     * With what is to wake (`region`, all of it `seen`), what wakes with
     * it: of matter that sleeps, all of its body, a body no more; matter
     * that sleeps, where what wakes holds on to it; and, `in_cubes`, what
     * stands in a site's cube of matter's, where the site holds on to it,
     * if the cube does not move yet.
     */
    fn with(&mut self, region: &mut Vec<[i64; 3]>, seen: &mut FastSet<[i64; 3]>, in_cubes: bool) {
        let mut next = 0;
        while let Some(&s) = region.get(next) {
            next += 1;
            let mut more: Vec<[i64; 3]> = Vec::new();
            if let Some(id) = self.sites.get(&s).map(|site| site.body)
                && let Some(body) = self.bodies.remove(&id)
            {
                // What showed it, and its loose matter, shows what is awake, but where another's shows since.
                let its =
                    |at: &[i64; 3]| self.picture.get(at).and_then(|drawn| self.sites.get(&drawn.of)).is_some_and(|site| site.body == id);
                let drawn: Vec<[i64; 3]> = body.drawn.into_iter().filter(its).collect();
                self.drawn.extend(drawn);
                more = body.sites;
            }
            let joined = self.joined(s);
            for (_, to) in faces(s).enumerate().filter(|(f, _)| joined >> f & 1 == 1) {
                let wakes = match self.sites.contains_key(&to) {
                    true => !self.awake.contains(&to),
                    false => in_cubes && cube(to, self.level) == cube(s, self.level) && !self.moving(cube(to, self.level)),
                };
                if wakes {
                    more.push(to);
                }
            }
            region.extend(more.into_iter().filter(|&to| seen.insert(to)));
        }
    }

    /**
     * Wakes `region`: sites of the world that stand, each from now on
     * matter's, with what it is and the loose matter that goes with it;
     * and matter that sleeps, lying as it was left. Of matter's, each
     * cube that holds any of them a voxel. A motion begins at the finest
     * level that has what it first wakes in SITES cubes, and keeps to it.
     * What in a cube is joined to what wakes is woken with it; what else
     * of the world it holds stands where it is, and matter knows nothing
     * of it; and where a cube has moved, nothing more of the world wakes.
     */
    fn wake(&mut self, region: Vec<[i64; 3]>) {
        let mut seen: FastSet<[i64; 3]> = FastSet::default();
        let mut region: Vec<[i64; 3]> = region.into_iter().filter(|&s| !self.awake.contains(&s) && seen.insert(s)).collect();
        // Bodies whole first, for the level to be chosen by all that wakes; then, at that level, what shares their cubes.
        self.with(&mut region, &mut seen, false);
        if self.awake.is_empty() && !region.is_empty() {
            let cubes = |level: u32| region.iter().map(|&s| self.voxel_of(s, level)).collect::<FastSet<_>>().len();
            self.level = (0..).find(|&level| cubes(level) <= SITES).expect("a level");
            self.field = matter::Field::new(UNIT_SIZE * f64::from(1u32 << self.level), &[MATTER]);
            self.field.crew = self.crew.clone();
            self.asked.clear();
        }
        let level = self.level;
        region.retain(|&s| self.sites.contains_key(&s) || !self.moving(cube(s, level)));
        self.with(&mut region, &mut seen, true);
        if region.is_empty() {
            return;
        }
        // Of the world's that wake, each with what it is: they are matter's then, and the world shows them as it did.
        let fresh: Vec<[i64; 3]> = region.iter().copied().filter(|s| !self.sites.contains_key(s)).collect();
        for &s in &fresh {
            let held = self.view.held(s);
            self.sites.insert(s, Site { held, body: 0, space: 0, lies: None });
            self.view.rest.insert(s, Held::default());
            self.draw(s, Drawn { held, of: s, leaf: None });
        }
        self.awake.extend(&region);
        // What stands about those of the world's rest space, for them to hold on to and rest on; then they, to move.
        let voxels: FastSet<[i64; 3]> = region.iter().map(|&s| self.voxel_of(s, level)).collect();
        let worlds: FastSet<[i64; 3]> = region.iter().filter(|s| self.sites[*s].space == 0).map(|&s| cube(s, level)).collect();
        let by: FastSet<[i64; 3]> = worlds.iter().flat_map(|&c| around(c, 1)).filter(|c| !voxels.contains(c)).collect();
        self.stand(by);
        let told: Vec<([i64; 3], Voxel)> = voxels.iter().map(|&c| (c, self.voxel(c, true).expect("a site woken"))).collect();
        self.field.tell(0, &told);
        let index: FastMap<[i64; 3], u32> = fresh.iter().enumerate().map(|(i, &s)| (s, i as u32)).collect();
        for (site, c) in self.loose_with(&index) {
            let (of, held) = (fresh[c as usize], self.view.held(site));
            let way = [site[0] - of[0], site[1] - of[1], site[2] - of[2]];
            self.loose.entry(of).or_default().push((way, held));
            self.view.rest.insert(site, Held::default());
            self.draw(site, Drawn { held, of, leaf: Some(way) });
        }
        self.woken += region.len();
        self.woke = self.field.time;
    }

    /** Has the world show at `site` what is there now: matter's, where any shows; else its own, at rest. */
    fn shows(&mut self, site: [i64; 3]) {
        let held = match self.picture.get(&site) {
            Some(drawn) => drawn.held,
            None => self.view.held(site),
        };
        if self.view.shown(site) != held {
            self.view.shows.insert(site, held);
            self.untold.insert(site, held);
        }
    }

    /** Draws `drawn` at `site`, of what is awake, where the world does not stand and nothing of matter's is drawn yet. Whether it does. */
    fn draw(&mut self, site: [i64; 3], drawn: Drawn) -> bool {
        let free = !self.view.bears(site) && !self.picture.contains_key(&site);
        if free {
            self.picture.insert(site, drawn);
            self.drawn.push(site);
        }
        free
    }

    /**
     * Has the world show what is awake, where it is: each site the site
     * of matter's that matter says is at its middle, then the loose
     * matter that goes with each, as it is turned (`draw`). What it
     * showed and shows no more is the world's as it is at rest.
     */
    fn show(&mut self) {
        let mut changed = std::mem::take(&mut self.drawn);
        for s in &changed {
            self.picture.remove(s);
        }
        let awake = |v: [i64; 3]| {
            let (s, space) = unlabel(v);
            self.awake.contains(&s) && self.sites[&s].space == space
        };
        let mut leaves = Vec::new();
        for (site, came, turn) in self.field.shown(1 << self.level, awake) {
            let of = unlabel(came).0;
            if self.draw(site, Drawn { held: self.sites[&of].held, of, leaf: None }) {
                let loose = self.loose.get(&of).into_iter().flatten();
                leaves.extend(loose.map(|&(way, held)| (plus(site, turned(&turn, way)), Drawn { held, of, leaf: Some(way) })));
            }
        }
        for (site, drawn) in leaves {
            self.draw(site, drawn);
        }
        changed.extend(&self.drawn);
        for s in changed {
            self.shows(s);
        }
    }

    /**
     * All of it sleeps, as it lies and as the world shows it: each site
     * of matter's keeps how it lies, carried with its voxel, and each
     * piece of matter's is a body, each broken voxel one alone. A body
     * that holds on to the world's that stands is of the world's rest
     * space still; one that does not is of a rest space of its own. The
     * field is kept no longer.
     */
    fn sleep(&mut self) {
        let level = self.level;
        let mut of: FastMap<[i64; 3], Vec<[i64; 3]>> = FastMap::default();
        for &s in &self.awake {
            of.entry(self.voxel_of(s, level)).or_default().push(s);
        }
        // By piece, and of what is broken by voxel, in the order of their numbers.
        let mut bodies: BTreeMap<(u32, usize), Vec<[i64; 3]>> = BTreeMap::new();
        for (i, piece) in self.field.pieces().into_iter().enumerate() {
            let c = self.field.points[i].voxel;
            let (Some(sites), Some(lies)) = (of.remove(&c), self.field.rest(c).and_then(|voxel| voxel.lies)) else { continue };
            let at = middle(unlabel(c.map(|v| v << level)).0, level);
            for s in &sites {
                let rest = middle(*s, 0);
                self.sites.get_mut(s).expect("a site awake").lies =
                    Some(carried(&lies, [rest[0] - at[0], rest[1] - at[1], rest[2] - at[2]]));
            }
            bodies.entry((piece, if piece == 0 { i } else { 0 })).or_default().extend(sites);
        }
        debug_assert!(of.is_empty(), "sites awake of no voxel of matter's");
        for ((piece, _), sites) in bodies {
            let holds_on = piece != 0 && sites.iter().any(|&s| self.sites[&s].space == 0 && faces(s).any(|to| self.view.bears(to)));
            self.slept += 1;
            for s in &sites {
                let site = self.sites.get_mut(s).expect("a site awake");
                (site.body, site.space) = (self.slept, if holds_on { 0 } else { self.slept });
            }
            self.bodies.insert(self.slept, Body { sites, drawn: Vec::new() });
        }
        // What shows each body is its to show till it wakes.
        for at in std::mem::take(&mut self.drawn) {
            let body = self.sites[&self.picture[&at].of].body;
            self.bodies.get_mut(&body).expect("the body of a site that slept").drawn.push(at);
        }
        self.awake.clear();
        self.field = matter::Field::new(UNIT_SIZE, &[MATTER]);
        self.view.stands.clear();
        self.asked.clear();
        (self.woken, self.changed, self.woke, self.shown, self.level) = (0, 0, 0.0, 0.0, 0);
    }

    /** What changed and is not told yet, told. */
    fn tell(&mut self, tell: &mut dyn FnMut(Told)) {
        if !self.untold.is_empty() {
            self.changed += self.untold.len();
            tell(Told::Frame(self.field.time, self.taken, std::mem::take(&mut self.untold).into_iter().collect()));
        }
    }

    /**
     * A stroke (`Job`), and what it sets moving. A cut takes its sites
     * out of the world, as it shows: of the world's own, what is there; of
     * matter's, the site that shows there, and the loose matter that goes
     * with it; or loose matter alone. A blast takes nothing, and lets its
     * energy go at its site: matter about it is thrown out of it
     * (`matter::Field::blast`). What that loosens wakes: about a cut,
     * within WIDE of it; about a blast, about as far as it could break
     * anything (`breaks_within`). What it takes of matter is taken awake, and what
     * happens then is the law's. The world is told at once.
     */
    pub fn strike(&mut self, job: Job, tell: &mut dyn FnMut(Told)) {
        if self.strokes == 0 {
            self.started = Instant::now();
            tell(Told::Start);
        }
        (self.strokes, self.taken) = (self.strokes + 1, self.taken + 1);
        let (cut, about): (FastSet<[i64; 3]>, FastSet<[i64; 3]>) = match &job {
            Job::Cut(sites) => (sites.iter().copied().collect(), sites.iter().flat_map(|&s| around(s, WIDE)).collect()),
            Job::Blast(at, energy) => {
                let r = breaks_within(*energy);
                (FastSet::default(), around(*at, r).filter(|s| (0..3).map(|a| (s[a] - at[a]).pow(2)).sum::<i64>() <= r * r).collect())
            }
        };
        let mut taken: FastSet<[i64; 3]> = FastSet::default();
        for &s in &cut {
            match self.picture.get(&s) {
                Some(&Drawn { of, leaf: Some(way), .. }) => self.loose.entry(of).or_default().retain(|(other, _)| *other != way),
                Some(&Drawn { of, .. }) => _ = taken.insert(of),
                None => {}
            }
            self.view.rest.insert(s, Held::default());
        }
        // What the stroke loosens wakes, and with it what it takes of matter that sleeps: what was found the world's may be so no more.
        self.view.stands.clear();
        let loosened = self.loosened(about, &cut);
        self.wake(loosened);
        // Of each voxel of matter's it takes of, what is left: none of it, and the voxel is gone; or some, less full, holding on across fewer faces.
        let mut voxels: FastSet<[i64; 3]> = cut.iter().map(|&s| cube(s, self.level)).collect();
        for s in taken {
            voxels.insert(self.voxel_of(s, self.level));
            self.sites.remove(&s);
            self.awake.remove(&s);
            self.loose.remove(&s);
        }
        let mut left = Vec::new();
        for c in voxels {
            let Some(voxel) = self.field.rest(c) else { continue };
            left.push((c, self.voxel(c, !voxel.still)));
        }
        self.field.cut(&left);
        // What the cut bared of the world that stands.
        let bared: FastSet<[i64; 3]> = cut.iter().flat_map(|&s| faces(s)).map(|s| cube(s, self.level)).collect();
        self.stand(bared);
        // What it took shows no more, there or where else it showed.
        self.drawn.extend(&cut);
        if let Job::Blast(at, energy) = job {
            self.field.blast(middle(at, 0), 0.0, energy);
        }
        self.show();
        self.tell(tell);
    }

    /** A step of what is awake, if anything is, and what it changed told when due. Whether anything is awake. */
    pub fn step(&mut self, tell: &mut dyn FnMut(Told)) -> bool {
        let mut awake = !self.field.points.is_empty();
        if awake {
            self.near();
            self.field.step(STEP);
            awake = !self.field.settled && self.field.time - self.woke < LONGEST;
        }
        if self.strokes > 0 && (!awake || self.field.time - self.shown >= EVERY) {
            self.shown = self.field.time;
            self.show();
            self.tell(tell);
        }
        if !awake && self.strokes > 0 {
            let found = format!(
                "mechanics: {} sites woken, at level {}, {} voxels broke; {} sites changed in {:.1} s simulated, {:.1} s taken",
                self.woken,
                self.level,
                self.field.broke,
                self.changed,
                self.field.time,
                self.started.elapsed().as_secs_f64(),
            );
            self.sleep();
            tell(Told::Done(std::mem::take(&mut self.strokes), found));
        }
        awake
    }
}

/**
 * How far from a blast of `energy`, in sites, it could break MATTER: the
 * ball of as much matter as would take all of it, strained till it breaks
 * (σ²/2E a cubic metre). Farther, only what is free wakes, as what moves
 * comes near it (`near`).
 */
fn breaks_within(energy: f64) -> i64 {
    let breaks = MATTER.strength * MATTER.strength / (2.0 * MATTER.e);
    ((3.0 * energy / (4.0 * std::f64::consts::PI * breaks)).cbrt() / UNIT_SIZE).ceil() as i64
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

/** A stroke, as mechanics is asked of it: a cut, the sites it takes out; or a blast, the site it is let go at and its energy, J. */
pub enum Job {
    Cut(Vec<[i64; 3]>),
    Blast([i64; 3], f64),
}

/**
 * Mechanics on a thread of its own: a stroke is posted, and the world is
 * told of it, and of what it sets moving, by mechanics alone, as it is
 * found: so nothing found before a cut shows where it cut. Each change
 * is shown once it is due and the world shows the last (World::editing),
 * so a slow world skips to what is due rather than lags.
 */
pub struct Mechanics {
    post: Post<Job>,
    told: Receiver<Told>,
    /** Strokes posted, not at rest yet. */
    pub waiting: usize,
    /** Since when the motion now told of is shown; what changes, when, so many strokes taken. */
    since: Instant,
    due: VecDeque<(Instant, usize, Changes)>,
    /** Strokes posted; of them, how many the world shows. */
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
                            Ok(job) => field.strike(job, &mut tell),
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
                Told::Done(strokes, found) => {
                    self.waiting -= strokes;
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

    /** Whether the world shows every stroke posted. */
    pub fn shows_all(&self) -> bool {
        self.shows == self.posted
    }
}

#[cfg(test)]
pub mod tests;
