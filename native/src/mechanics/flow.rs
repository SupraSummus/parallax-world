//! Flow in the world (flow/; docs/todo.md, "Matter that flows through the
//! sites"), in mechanics/' place when asked (`--flow`).
//!
//! What a cut wakes is what mechanics/ would have woken (`View::region`),
//! each site a voxel of flow's finest level, holding on as the world says.
//! Of the world that stands still flow is told as what moves comes near:
//! block by block, and only what has a face to meet (`near`). Flow keeps
//! matter and nothing of what it looks like: each voxel's look is kept
//! here, and the loose matter that goes with it (`looks`, `loose`), and
//! both follow the voxel as flow draws its world anew (`drawn`). A site
//! shows the voxel flow says is at its middle (`show`).

use ::flow::{Drawn, M3, Rest};
use ::mechanics::{Lattice, about, faces};
use lattice::{FastMap, FastSet, Holds};
use web_time::Instant;
use worldgen::grid::Held;
use worldgen::units::UNIT_SIZE;

use super::{Around, EVERY, Kind, LONGEST, MATTER, Moves, Told, View, kind};

/** Levels above the finest at which what is whole is stepped. */
const LEVELS: usize = 2;
/** Sites along a block of the world: flow is told of the world block by block. */
const BLOCK: i64 = 8;

/** Loose matter that goes with a voxel: the way to it from the voxel, as that is turned at rest; what it is, holding on across which faces. */
type Loose = ([i64; 3], Held, Holds);

/** The world's lattice, and the part of it flow steps. */
pub struct Flow {
    view: View,
    field: ::flow::Field,
    /** Of each voxel of flow's that may move: what it is; and the loose matter that goes with it. */
    looks: FastMap<[i64; 3], Held>,
    loose: FastMap<[i64; 3], Vec<Loose>>,
    /** What it has the world show: each site, what it holds; and of the loose matter shown, whose it is. */
    showing: FastMap<[i64; 3], (Held, Holds)>,
    leaves: FastMap<[i64; 3], ([i64; 3], [i64; 3])>,
    /** Blocks of the world flow was told of. */
    asked: FastSet<[i64; 3]>,
    /** Changes not told yet; when they were told last; when a cut last woke anything. */
    untold: FastMap<[i64; 3], (Held, Holds)>,
    told: f64,
    woke: f64,
    /** When the world last showed it. */
    shown: f64,
    /** Since all was asleep last: cuts, voxels woken, sites changed; when it started. */
    cuts: usize,
    woken: usize,
    changed: usize,
    started: Instant,
}

/** A field with nothing in it: the world is told to it as it is cut. */
fn field() -> ::flow::Field {
    let finest = ::flow::Field::new(UNIT_SIZE, MATTER, Rest::default());
    (0..LEVELS).fold(finest, |finer, _| ::flow::Field::over(finer))
}

/** The way `way` from a voxel at rest, as the voxel is turned by `turn`, in whole sites. */
fn turned(turn: &M3, way: [i64; 3]) -> [i64; 3] {
    turn.map(|row| (0..3).map(|k| row[k] * way[k] as f64).sum::<f64>().round() as i64)
}

fn plus(s: [i64; 3], d: [i64; 3]) -> [i64; 3] {
    [s[0] + d[0], s[1] + d[1], s[2] + d[2]]
}

impl Flow {
    pub fn new(world: std::sync::Arc<worldgen::World>) -> Flow {
        let edits = world.edits.sites();
        Flow {
            view: View::new(&world, &edits),
            field: field(),
            looks: FastMap::default(),
            loose: FastMap::default(),
            showing: FastMap::default(),
            leaves: FastMap::default(),
            asked: FastSet::default(),
            untold: FastMap::default(),
            told: 0.0,
            woke: 0.0,
            shown: 0.0,
            cuts: 0,
            woken: 0,
            changed: 0,
            started: Instant::now(),
        }
    }

    /** Across which faces what bears at `site` holds on to what bears, as the world has it. */
    fn joined(&mut self, site: [i64; 3]) -> Holds {
        (0..6).filter(|&f| self.view.joined(site, f)).map(|f| 1 << f).sum()
    }

    /** Flow is told of those of `sites` that bear and stand still, as what never moves. */
    fn stand(&mut self, sites: impl IntoIterator<Item = [i64; 3]>) {
        let stands: Vec<[i64; 3]> = sites.into_iter().filter(|&s| self.view.asleep(s).is_some()).collect();
        let told: Vec<([i64; 3], Holds, bool)> = stands.into_iter().map(|s| (s, self.joined(s), true)).collect();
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
        let levels = self.field.levels();
        let mut blocks: FastSet<[i64; 3]> = FastSet::default();
        for (k, level) in levels.iter().enumerate() {
            let wide = 1i64 << (levels.len() - 1 - k);
            let far = 2 * wide + 2;
            for s in level.sites.keys() {
                let (lo, hi) = (s.map(|x| (x * wide - far).div_euclid(BLOCK)), s.map(|x| ((x + 1) * wide + far - 1).div_euclid(BLOCK)));
                let within = (lo[0]..=hi[0]).flat_map(|x| (lo[1]..=hi[1]).flat_map(move |y| (lo[2]..=hi[2]).map(move |z| [x, y, z])));
                blocks.extend(within.filter(|b| !self.asked.contains(b)));
            }
        }
        let mut stands = Vec::new();
        for b in blocks {
            self.asked.insert(b);
            for site in (0..BLOCK.pow(3)).map(|i| plus(b.map(|x| x * BLOCK), [i % BLOCK, i / BLOCK % BLOCK, i / (BLOCK * BLOCK)])) {
                if self.view.asleep(site).is_some() && faces(site).any(|next| self.view.asleep(next).is_none()) {
                    stands.push(site);
                }
            }
        }
        self.stand(stands);
    }

    /** Wakes what `cut` sets moving, as mechanics would: each site a voxel, with what it is and the loose matter that goes with it. */
    fn wake_about(&mut self, cut: &FastSet<[i64; 3]>) {
        let Some(around) = Around::of(cut) else { return };
        let region = self.view.region(&around);
        if region.is_empty() {
            return;
        }
        let index: FastMap<[i64; 3], u32> = region.iter().enumerate().map(|(i, &s)| (s, i as u32)).collect();
        // What stands about them, for them to hold on to; then they, asleep, to wake.
        let by: FastSet<[i64; 3]> = region.iter().flat_map(|&s| about(s)).filter(|s| !index.contains_key(s)).collect();
        self.stand(by);
        let told: Vec<([i64; 3], Holds, bool)> = region.iter().map(|&s| (s, self.joined(s), false)).collect();
        self.field.tell(&told);
        for &s in &region {
            if self.field.levels().last().expect("a level").rest[&s].still {
                self.field.wake(s);
            }
        }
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
            self.view.awake.insert(s);
        }
        self.woken += region.len();
        self.woke = self.field.time;
        // Drawn anew, what is whole of it is stepped a level up.
        self.field.anew();
        self.drawn();
    }

    /** What each voxel is, and the loose matter with it, follow it through the drawings of flow's world since last asked. */
    fn drawn(&mut self) {
        for drawing in self.field.drew() {
            let moved: Vec<(Drawn, Option<Held>, Option<Vec<Loose>>)> =
                drawing.into_iter().map(|d| (d, self.looks.remove(&d.from), self.loose.remove(&d.from))).collect();
            for (d, held, loose) in moved {
                self.looks.extend(held.map(|held| (d.to, held)));
                self.loose.extend(
                    loose.map(|loose| (d.to, loose.into_iter().map(|(way, held, holds)| (turned(&d.turn, way), held, holds)).collect())),
                );
            }
        }
    }

    /**
     * Has the world show what flow has, where it is: of what it steps,
     * each site the voxel at its middle, and of what is asleep, or all
     * once `last`, each voxel where it lies, holding on as it does; the
     * loose matter with each, where nothing that bears is. What it
     * showed and shows no more is emptied, if it is still what it put.
     */
    fn show(&mut self, last: bool) {
        let mut picture: FastMap<[i64; 3], (Held, Holds)> = FastMap::default();
        let mut with: Vec<([i64; 3], [i64; 3], M3)> = Vec::new();
        let id = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let finest = *self.field.levels().last().expect("a level");
        for (&u, voxel) in finest.rest.iter().filter(|(_, v)| !v.fixed && (v.still || last)) {
            picture.extend(self.looks.get(&u).map(|&held| (u, (held, voxel.holds))));
            with.push((u, u, id));
        }
        if !last {
            for (site, voxel, turn) in self.field.shown() {
                let stands = !self.view.awake.contains(&site) && self.view.kind(site) == Kind::Bearing;
                if let Some(&held) = self.looks.get(&voxel).filter(|_| !stands && !picture.contains_key(&site)) {
                    picture.insert(site, (held, 0));
                    with.push((site, voxel, turn));
                }
            }
        }
        let mut leaves = FastMap::default();
        for (site, voxel, turn) in with {
            for &(way, held, holds) in self.loose.get(&voxel).into_iter().flatten() {
                let at = plus(site, turned(&turn, way));
                let bears = picture.get(&at).is_some_and(|(held, _)| kind(held) == Kind::Bearing);
                if !bears && !leaves.contains_key(&at) && (self.view.awake.contains(&at) || self.view.kind(at) != Kind::Bearing) {
                    picture.insert(at, (held, holds));
                    leaves.insert(at, (voxel, way));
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
        self.view.awake = picture.iter().filter(|(_, (held, _))| kind(held) == Kind::Bearing).map(|(&s, _)| s).collect();
        self.view.carried = leaves.keys().copied().collect();
        self.view.change(changes.iter().map(|(&s, &now)| (s, now)));
        self.untold.extend(changes);
        (self.showing, self.leaves) = (picture, leaves);
    }
}

impl Moves for Flow {
    fn cut(&mut self, cut: Vec<[i64; 3]>, tell: &mut dyn FnMut(Told)) {
        let cut: FastSet<[i64; 3]> = cut.into_iter().collect();
        if self.cuts == 0 {
            self.started = Instant::now();
            tell(Told::Start);
        }
        self.cuts += 1;
        // What moves is drawn where it is, and shown so: the cut is taken from it there.
        if self.field.awake() {
            self.field.anew();
            self.drawn();
            self.show(false);
        }
        self.view.change(cut.iter().map(|&s| (s, (Held::default(), 0))));
        for s in &cut {
            self.showing.remove(s);
            self.view.awake.remove(s);
            self.view.carried.remove(s);
            if let Some((voxel, way)) = self.leaves.remove(s) {
                self.loose.entry(voxel).or_default().retain(|(other, ..)| *other != way);
            }
        }
        let finest = *self.field.levels().last().expect("a level");
        let voxels: Vec<[i64; 3]> = cut.iter().filter(|s| finest.rest.contains_key(*s)).copied().collect();
        for u in &voxels {
            self.looks.remove(u);
            // The loose matter that went with it stays where it is, the world's.
            for (way, ..) in self.loose.remove(u).unwrap_or_default() {
                self.showing.remove(&plus(*u, way));
                self.leaves.remove(&plus(*u, way));
                self.view.carried.remove(&plus(*u, way));
            }
        }
        self.field.cut(&voxels);
        self.drawn();
        // What the cut bared of the world that stands.
        self.stand(cut.iter().flat_map(|&s| faces(s)).collect::<Vec<_>>());
        self.wake_about(&cut);
    }

    fn step(&mut self, tell: &mut dyn FnMut(Told)) -> bool {
        let mut awake = self.field.awake();
        if awake {
            self.near();
            self.field.step();
            self.drawn();
            awake = self.field.awake();
            if awake && self.field.time - self.woke > LONGEST {
                self.field.anew();
                self.drawn();
                awake = false;
            }
        }
        if self.cuts > 0 && (!awake || self.field.time - self.shown >= EVERY) {
            self.shown = self.field.time;
            self.show(!awake);
            if !self.untold.is_empty() {
                self.told = self.field.time;
                self.changed += self.untold.len();
                tell(Told::Frame(self.field.time, std::mem::take(&mut self.untold).into_iter().collect()));
            }
        }
        if !awake && self.cuts > 0 {
            let found = format!(
                "flow: {} voxels woken, {} faces broke; {} sites changed in {:.1} s simulated, {:.1} s taken",
                self.woken,
                self.field.broke,
                self.changed,
                self.field.time,
                self.started.elapsed().as_secs_f64(),
            );
            tell(Told::Done(std::mem::take(&mut self.cuts), found));
            // All of it is the world's again, as it lies.
            self.field = field();
            for sites in [&mut self.view.awake, &mut self.view.carried, &mut self.asked] {
                sites.clear();
            }
            (self.looks, self.loose, self.showing, self.leaves) = Default::default();
            (self.woken, self.changed, self.told, self.woke, self.shown) = (0, 0, 0.0, 0.0, 0.0);
        }
        awake
    }
}
