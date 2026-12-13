//! The moor: rolling heath of heather and grass, a stream and pools in
//! its hollows, mist pooled in them, scattered boulders, and steadings: a
//! stone hut with a thatched roof, a ring of standing stones, and a path
//! of cairns between them. Written from the engine's public API alone
//! (docs/generators.md).
//!
//! A part of worlds, like the forest (`Moor`): its layers lie on ground
//! decided outside it, where it owns the land, and what it places,
//! steadings and pools, only where it surely will (`Moorland`). The valley (valley.rs)
//! has it on its uplands and along stretches of its floor (`Uplands`);
//! `moor` is the moor alone, all of its land, with its own stream; `fog`
//! the same in fog, mist over all of it.

use std::sync::Arc;

use ground::column::Column;
use ground::land::{Columns, Lie, Pull, eased, of_columns};
use ground::plan::{Claims, Plan, Sloped};
use ground::{FieldAbout, PopulationOn, standing};
use worldgen::build::thick;
use worldgen::frame::{Frame, Part, facing, walls};
use worldgen::generator::{ANY_SIZE, Child, Far, Field, Generator, Kind, Layer, Meets, Node, Op, Population, SOIL, STONE, Shape, Span};
use worldgen::js;
use worldgen::kinds;
use worldgen::land::owns;
use worldgen::noise::{Fbm, Fx, Rng, Scope, ValueNoise, fx, hash64, smoothstep};
use worldgen::points::Points;
use worldgen::scalar::Scalar;
use worldgen::units::{Units, m};
use worldgen::{Entry, World};

use super::landmarks::{self, Landmarks};
use super::mountains::{self, K as A};
use super::railway::Railway;
use super::town::K as T;
use crate::forest::K as F;
use crate::path::Path;
use crate::valley::{self, Terrain};

// After the valley's kinds, the moor's own; the rest are the forest's stone, soil and path,
// the town's thatch, timber and water, the mountains' grass.
kinds! {
    base: landmarks::BASE + landmarks::KINDS.len() as u8;
    heather: 5, ["#6b3a5e", "#7a4569", "#84506f"] of SOIL;
    bog: 1, ["#5a7a3a", "#4f6e33"] of SOIL;
    lichen: 3, ["#9a9a7a", "#a6a682"] of STONE;
    drystone: 3, ["#6f6a62", "#7a756c"] of STONE;
    // What stands on the heath and the grass, in their colours: walked through, the ground not.
    heatherSprigs: 5, ["#6b3a5e", "#7a4569", "#84506f"], walk_through;
    grassBlades: 1, ["#8fa052", "#9aab5c"], walk_through;
    // Nearly white: a medium's colour is what it sends on of the light it stops, each time (docs/light.md).
    mist: 8, ["#f7f9fa", "#f6f8f9", "#f9fafb"], walk_through, medium;
}

/** The heights the moor alone has anything at (lattice units). */
const HEIGHTS: (i64, i64) = (m(-24.0), m(32.0));

/** Water stands in the moor alone's hollows up to this height. */
const WATER: Units = Units::m(-4.5);
/** Bog this high above water too. */
const BOG: Units = Units::m(0.25);
/** Plan scales: the stream's bends, its banks, the ground's bumps. */
const STREAM_SCALE: i64 = m(32.0);
const BANK_SCALE: i64 = m(1.0);
const GROUND_SCALE: i64 = 8;
/** The most the moor's ground rises or falls from a column to the next, in units (Sloped): rolling heath, levelled under huts. */
const SLOPE: i64 = 2;
/**
 * Steadings' rings stand at least APART, claimed (Claims) from spots one
 * in each square CLAIM wide on average; a steading reaches NEAR from its
 * ring at most (its hut, the ground it levels, its path), so a column is
 * near one at most.
 */
const CLAIM: i64 = m(128.0);
const APART: i64 = m(112.0);
pub const NEAR: i64 = m(56.0);
/** Pools' centres stand at least POOLS_APART, claimed from spots one in each square POOL_CLAIM wide on average. */
const POOL_CLAIM: i64 = m(64.0);
const POOLS_APART: i64 = m(32.0);
/** A steading's cell, and how far its things reach past it. */
const STEADING_CELL: i64 = m(32.0);
/** Hut from ring, at most; ring radius, at most; hut's half diagonal, at most. */
const HUT_FROM_RING: i64 = m(30.0);
const RING_RADIUS: i64 = m(10.0);
const HUT_HALF: i64 = m(5.0);
/** How far a steading reaches past its cell across: to the hut's far corner, or the ring's far stone. */
const REACH_ACROSS: i64 = if HUT_FROM_RING + HUT_HALF > RING_RADIUS { HUT_FROM_RING + HUT_HALF + m(2.0) } else { RING_RADIUS + m(2.0) };
/** How far a steading reaches up and down from its level: its hut's ridge, the tallest of its things. */
const RIDGE: i64 = m(7.0);
/**
 * A steading's yard, all within YARD of the line from its ring's centre
 * to its hut's, is level, and all of it stands on it.
 * Where the ground under it rises more than RISE, there is none.
 */
const YARD: i64 = RING_RADIUS;
const RISE: Units = Units::m(6.0);
/** How far the ground eases from a yard's level back to the heath's. */
const TERRACE: Units = Units::m(12.0);
// The furthest a steading levels is its yard's end and TERRACE past it.
const _: () = assert!(HUT_FROM_RING + YARD + TERRACE.0 <= NEAR && 2 * NEAR <= APART);
/** A pool's radius at most: pools stand at least two apart, so a column is in one at most. */
const POOL_RADIUS: i64 = m(14.0);
const _: () = assert!(2 * POOL_RADIUS <= POOLS_APART);
/** How far the moor's bid leads the rest where it has room for a steading or a pool: the land's width and some. */
const SURE: Fx = fx(0.2);
/**
 * Mist fills a hollow up to 1 m under the mean of the ground on a
 * square MIST_RING round it, and lies up to 3 m higher in patches.
 * So little of it lies thin on slopes, where it would be thickened far
 * away ("Thickened media spread", generators.md). As thick as some 15 m
 * of it hide what is behind (Koschmieder: 3.9 over the distance seen).
 * Its top is made every MIST_RING, so the ring's points are samples'
 * too: the ground is made once for each.
 */
const MIST_RING: i64 = m(24.0);
const IN_HOLLOWS: Mist = Mist { under: Units::m(1.0), over: Units::m(3.0), extinction: 3.9 / m(15.0) as f64 };
/** Fog: mist lying 8 m over the mean of the ground round it, 6 m more in patches, some 60 m seen through. */
const OVER_ALL: Mist = Mist { under: Units::m(-8.0), over: Units::m(6.0), extinction: 3.9 / m(60.0) as f64 };
const WALL: i64 = 3;

/** How mist lies: its top under the mean of the ground round it, how much higher in patches, and how thick it is per unit. */
#[derive(Clone, Copy)]
struct Mist {
    under: Units,
    over: Units,
    extinction: f64,
}

/** A quantity of column (x, z) from position alone, with its fraction: the ground's height, a bid's lead. */
type ByColumn = Arc<dyn Fn(i64, i64) -> Fx + Send + Sync>;

/** A steading: a ring of stones, a hut facing it (its front wall towards the ring), a path between. */
#[derive(Clone, Copy, Default)]
struct Steading {
    ring: [i64; 2],
    radius: i64,
    stones: i64,
    /** The hut's footprint centre (x, z), footprint and quarter turns. */
    centre: [i64; 2],
    /** Its yard's level: what all of it stands on. */
    level: Units,
    length: i64,
    depth: i64,
    turns: i64,
    seed: u64,
}

impl Steading {
    fn frame(&self) -> Frame {
        Frame::centred([self.centre[0], self.level.0 + 1, self.centre[1]], [self.length, 0, self.depth], self.turns)
    }

    /** Where the path starts and ends: outside the hut's door, and at the ring's edge. */
    fn path(&self) -> ([f64; 2], [f64; 2]) {
        let [x, _, z] = self.frame().site([self.length / 2, 0, -m(1.0)]);
        let (dx, dz) = ((self.ring[0] - x) as f64, (self.ring[1] - z) as f64);
        let d = js::hypot(&[dx, dz]);
        let end = (d - self.radius as f64 + m(1.5) as f64).max(0.0) / d;
        ([x as f64, z as f64], [x as f64 + dx * end, z as f64 + dz * end])
    }

    /** How it shapes the ground at (x, z) (Pull::pull): level under its yard, easing back over TERRACE. */
    fn pull(&self, x: i64, z: i64) -> Option<(Fx, Fx)> {
        let [ring, centre] = [self.ring, self.centre].map(|c| c.map(|v| v as f64));
        eased(self.level.to_fx(), TERRACE, Units(to_segment(x as f64, z as f64, ring, centre) as i64 - YARD))
    }
}

/** A pool in a hollow, dug `dig` deeper at its centre: water up to `level` where the ground is under it, within `radius` of its centre. */
#[derive(Clone, Copy, Default)]
struct Pool {
    centre: [i64; 2],
    radius: i64,
    level: Units,
    dig: Units,
}

impl Pool {
    /** How far column (x, z) is inside it, a fraction: none at its rim and beyond, all at its centre. */
    fn inside(&self, x: i64, z: i64) -> Fx {
        let [cx, cz] = self.centre;
        let d2 = (x - cx).pow(2) + (z - cz).pow(2);
        if d2 >= self.radius.pow(2) { Fx::ZERO } else { Fx::ONE - Units(d2).to_fx() / Units(self.radius.pow(2)) }
    }

    /** How it shapes `ground` at (x, z) (Pull::pull): hollowed, deepest at the centre, easing to nothing at the rim. */
    fn pull(&self, x: i64, z: i64, ground: Fx) -> Option<(Fx, Fx)> {
        let inside = self.inside(x, z);
        (inside > Fx::ZERO).then(|| (ground - inside * inside * self.dig, Fx::ONE))
    }
}

/** Distance from (x, z) to the segment from a to b. */
fn to_segment(x: f64, z: f64, a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dz * dz;
    let t = if l2 == 0.0 { 0.0 } else { (((x - a[0]) * dx + (z - a[1]) * dz) / l2).clamp(0.0, 1.0) };
    js::hypot(&[x - a[0] - t * dx, z - a[1] - t * dz])
}

/** How much of a column the heath covers: all of it, or its surface alone. */
#[derive(Clone, Copy, PartialEq, Eq)]
enum Cover {
    All,
    Surface,
}

/** What a column is by the stream: in its bed, on its boggy banks a metre either side, or neither. */
#[derive(Clone, Copy, Default, PartialEq)]
enum Streamside {
    #[default]
    Off,
    Bank,
    Bed,
}

/** The moor alone's stream: its centre line by z, and where its bed and banks are, dithered far away, so it shows as often as it is. */
struct Stream {
    line: Arc<Plan<Fx>>,
    side: Plan<Streamside>,
}

/** Where water stands: in every hollow up to a level, or in pools in hollows where the moor has room for them. */
enum Water {
    Level(Units),
    Pools(Claims<Pool>),
}

/** How far column (x, z) is from the centre line of `stream`; and the stream's half width there. */
fn stream_distance(stream: &Plan<Fx>, x: i64, z: i64) -> (Units, Units) {
    ((Units(x).to_fx() - stream.at(0, z)).abs().floor_units(), Units::m(1.0) + Units::m(0.6) * z.rem_euclid(97) / 97)
}

/**
 * The moor's decisions from position alone, coarser than any column:
 * its patches of heather, its stream, if it has one, its steadings and
 * its water. A host whose ground they stand on levels it under the huts
 * and hollows it under the pools (`Moor`'s `shape`).
 */
pub struct Moorland {
    /** Its boulders' seed: their points' and their own. */
    boulders: u64,
    patches: Fbm<{ m(30.0) }, 2>,
    /** Where mist lies deeper, and how it lies. */
    mist: ValueNoise<{ m(48.0) }>,
    lies: Mist,
    stream: Option<Stream>,
    steadings: Arc<Claims<Steading>>,
    water: Water,
}

impl Moorland {
    /**
     * The moorland of `seed` on ground `height` high (before it levels
     * it), with steadings and pools where `lead`, by how much its bid
     * leads every other bid at least, is SURE: their columns are its.
     * Steadings claimed from spots by `chance`; a stream along `line`, if
     * any; water in every hollow up to `level`, or without one, in pools;
     * mist as `lies` says.
     */
    fn new(
        scope: &Scope,
        height: ByColumn,
        lead: ByColumn,
        chance: Fx,
        line: Option<Arc<dyn Fn(i64) -> Fx + Send + Sync>>,
        level: Option<Units>,
        lies: Mist,
    ) -> Moorland {
        let brook = line.clone().map(|line| {
            let line = Arc::new(Plan::new("stream", STREAM_SCALE, move |_, z| line(z)));
            let side = {
                let line = line.clone();
                Plan::dithered("streamside", BANK_SCALE, move |x, z| {
                    let (d, half) = stream_distance(&line, x, z);
                    if d < half {
                        Streamside::Bed
                    } else if d < half + Units::m(1.0) {
                        Streamside::Bank
                    } else {
                        Streamside::Off
                    }
                })
            };
            Stream { line, side }
        });
        let steadings = {
            let (height, lead) = (height.clone(), lead.clone());
            let s = scope.seed("steadings");
            Arc::new(Claims::new("steadings", s, CLAIM, APART, move |ring, random| {
                // The stream's plan is finer than the steadings': its line is read here.
                let off_stream = |c: [i64; 2]| line.as_ref().is_none_or(|l| (Units(c[0]).to_fx() - l(c[1])).abs() > Units::m(14.0).to_fx());
                // No room where the moor doesn't lead (`around`, below): asked before the ground is measured.
                if lead(ring[0], ring[1]) < SURE {
                    return None;
                }
                if !random.chance(chance) {
                    return None;
                }
                let steading = steading_at(ring, random, &*height)?;
                let low = level.is_some_and(|w| steading.level <= w + Units::m(1.0));
                // Room all round the hut and the ring.
                let around = |c: [i64; 2]| (-1..=1).all(|a| (-1..=1).all(|b| lead(c[0] + a * m(20.0), c[1] + b * m(20.0)) >= SURE));
                (!low && off_stream(steading.centre) && off_stream(steading.ring) && around(steading.centre) && around(steading.ring))
                    .then_some((ring, steading))
            }))
        };
        let water = match level {
            Some(level) => Water::Level(level),
            None => {
                let steadings = steadings.clone();
                Water::Pools(Claims::new("pools", scope.seed("pools"), POOL_CLAIM, POOLS_APART, move |spot, random| {
                    // Where the moor leads, which few spots pass: asked before the ground is measured.
                    if !random.chance(fx(0.35)) || lead(spot[0], spot[1]) < SURE {
                        return None;
                    }
                    let ground = |x, z| terraced(&steadings, x, z, height(x, z));
                    let pool = pool_at(spot, &ground, random)?;
                    let [x, z] = pool.centre;
                    // Its centre and eight points 4 m past its rim: every column of it is within 7.4 m of one, and the lead
                    // keeps 8 m off the landmarks and the railway.
                    let r = Units(pool.radius + m(4.0));
                    let ring = (0..8).map(|k| Fx::turn(k, 8).map(|v| (v * r).round_units().0));
                    let room = ring.chain([[0, 0]]).all(|[a, b]| lead(x + a, z + b) >= SURE);
                    // Off all the steadings reach: theirs is levelled ground, and their huts and paths dry.
                    let off = steadings.near(x, z, pool.radius + m(4.0) + NEAR).is_none();
                    (room && off).then_some((pool.centre, pool))
                }))
            }
        };
        Moorland {
            boulders: scope.seed("boulders"),
            patches: Fbm::new(scope.seed("patches")),
            mist: ValueNoise::new(scope.seed("mist")),
            lies,
            stream: brook,
            steadings,
            water,
        }
    }

    /** How it shapes `ground` at (x, z) (Pull::pull): level under the hut of a steading there, hollowed under a pool. */
    fn pull(&self, x: i64, z: i64, ground: Fx) -> Option<(Fx, Fx)> {
        self.pool(x, z).and_then(|pool| pool.pull(x, z, ground)).or_else(|| self.steadings.near(x, z, NEAR)?.1.pull(x, z))
    }

    /** The pool column (x, z) may be in, if any. */
    fn pool(&self, x: i64, z: i64) -> Option<Pool> {
        let Water::Pools(pools) = &self.water else { return None };
        pools.near(x, z, POOL_RADIUS).map(|(_, pool)| pool)
    }

    /** The steading whose ring is nearest column (x, z), within 16 km. */
    fn nearest(&self, x: i64, z: i64) -> Option<Steading> {
        self.steadings.nearest(x, z, m(16_000.0), |_| true).map(|(_, s)| s)
    }

    /** Where the steading nearest column (x, z) is, within 16 km: between its hut and its ring, at the hut's floor. */
    pub fn steading_nearest(&self, x: i64, z: i64) -> Option<[i64; 3]> {
        let s = self.nearest(x, z)?;
        Some([(s.centre[0] + s.ring[0]).div_euclid(2), s.level.0, (s.centre[1] + s.ring[1]).div_euclid(2)])
    }

    /** Where the pool nearest column (x, z) is, within 16 km, if its water is in pools: its centre, at its water's level. */
    pub fn pool_nearest(&self, x: i64, z: i64) -> Option<[i64; 3]> {
        let Water::Pools(pools) = &self.water else { return None };
        let (_, pool) = pools.nearest(x, z, m(16_000.0), |_| true)?;
        Some([pool.centre[0], pool.level.0, pool.centre[1]])
    }

    /** The steading reaching column (x, z), if any: its ring within NEAR. */
    fn steading(&self, x: i64, z: i64) -> Option<Steading> {
        self.steadings.near(x, z, NEAR).map(|(_, s)| s)
    }

    fn streamside(&self, x: i64, z: i64) -> Streamside {
        self.stream.as_ref().map_or(Streamside::Off, |s| s.side.at(x, z))
    }

    /** Whether column (x, z) is on the path of the steading reaching it. */
    fn on_path(&self, x: i64, z: i64) -> bool {
        self.steading(x, z).is_some_and(|s| {
            let (a, b) = s.path();
            to_segment(x as f64, z as f64, a, b) < m(0.7) as f64
        })
    }

    /** The level water stands to in column (x, z), where it is under it. */
    fn water(&self, x: i64, z: i64) -> Option<Units> {
        match &self.water {
            Water::Level(level) => Some(*level),
            Water::Pools(_) => self.pool(x, z).and_then(|pool| (pool.inside(x, z) > Fx::ZERO).then_some(pool.level)),
        }
    }

    /** The highest `water` in columns `min` to `max` (x, z), inclusive, if any. */
    fn highest_water(&self, min: [i64; 2], max: [i64; 2]) -> Option<Units> {
        match &self.water {
            Water::Level(level) => Some(*level),
            Water::Pools(pools) => {
                pools.within(min.map(|v| v - POOL_RADIUS), max.map(|v| v + POOL_RADIUS)).into_iter().map(|(_, pool)| pool.level).max()
            }
        }
    }
}

/** `ground` at (x, z), levelled under the yard of the steading reaching it in `steadings`. */
fn terraced(steadings: &Claims<Steading>, x: i64, z: i64, ground: Fx) -> Fx {
    steadings.near(x, z, NEAR).and_then(|(_, s)| s.pull(x, z)).map_or(ground, |(to, how_hard)| ground + (to - ground) * how_hard)
}

/** The steading whose ring is at `ring`, its hut 22 to 30 m off it, if the ground `height` high is even enough to level its yard on. */
fn steading_at(ring: [i64; 2], random: &mut Rng, height: &dyn Fn(i64, i64) -> Fx) -> Option<Steading> {
    let angle = random.next() * 2.0 * std::f64::consts::PI;
    let from = m(22.0) as f64 + random.next() * m(8.0) as f64;
    let centre = [ring[0] + (from * js::cos(angle)) as i64, ring[1] + (from * js::sin(angle)) as i64];
    let (length, depth) = (m(5.0) + random.below(m(1.5) as u32) as i64, m(4.0) + random.below(m(1.0) as u32) as i64);
    // Its front faces the ring.
    let turns = facing(ring[0] - centre[0], ring[1] - centre[1]);
    let radius = m(7.0) + random.below((RING_RADIUS - m(7.0)) as u32) as i64;
    let stones = 9 + random.below(5) as i64;
    let under = yard(ring, centre, height);
    let (lo, hi) = (under.iter().min().expect("nine"), under.iter().max().expect("nine"));
    let level = Fx::mean(under).round_units();
    (*hi - *lo <= RISE.to_fx()).then_some(Steading { ring, radius, stones, centre, level, length, depth, turns, seed: random.next_u64() })
}

/** The ground `height` high under a steading's yard: at its ring's centre, midway and its hut's, on the line between and YARD either side. */
fn yard(ring: [i64; 2], centre: [i64; 2], height: &dyn Fn(i64, i64) -> Fx) -> [Fx; 9] {
    let [rx, rz] = ring.map(|v| v as f64);
    let (dx, dz) = (centre[0] as f64 - rx, centre[1] as f64 - rz);
    let across = YARD as f64 / js::hypot(&[dx, dz]);
    std::array::from_fn(|n| {
        let (along, side) = ((n % 3) as f64 / 2.0, (n / 3) as f64 - 1.0);
        height((rx + along * dx - side * across * dz) as i64, (rz + along * dz + side * across * dx) as i64)
    })
}

/**
 * The pool claimed from `spot`, if the ground lets it: in the lowest of a
 * few points within 16 m of it, as wide as the ground round it is level
 * enough, up to POOL_RADIUS; water up to half a metre under the lowest of
 * that ground, so it and its boggy shore stay inside it, the hollow dug
 * deeper where it is shallow.
 */
fn pool_at(spot: [i64; 2], ground: &dyn Fn(i64, i64) -> Fx, random: &mut Rng) -> Option<Pool> {
    let points = (-2..=2).flat_map(|a| (-2..=2).map(move |b| [spot[0] + a * m(8.0), spot[1] + b * m(8.0)]));
    let centre = points.min_by_key(|[x, z]| ground(*x, *z))?;
    let bottom = ground(centre[0], centre[1]);
    let smallest = m(4.0) + random.below(m(4.0) as u32) as i64;
    (0..4).map(|n| POOL_RADIUS - n * (POOL_RADIUS - smallest) / 3).find_map(|radius| {
        // Its rim's 32 points, read only while they keep within 1.5 m: most rims don't.
        let mut rim = (0..32).map(|a| {
            let [u, w] = Fx::turn(a, 32).map(|v| (v * Units(radius)).round_units().0);
            ground(centre[0] + u, centre[1] + w)
        });
        let first = rim.next()?;
        let (low, _) = rim.try_fold((first, first), |(low, high), h| {
            let (low, high) = (low.min(h), high.max(h));
            (high - low < Fx::m(1.5)).then_some((low, high))
        })?;
        let level = (low - Fx::m(0.5)).floor_units();
        let dig = (bottom - (level - Units::m(0.8)).to_fx()).max(Fx::ZERO).round_units();
        (dig < Units::m(1.5)).then_some(Pool { centre, radius, level, dig })
    })
}

/**
 * The moor's bid for the valley's land (valley.rs), from position alone:
 * on the uplands under the treeline, and over stretches of the valley a
 * kilometre or so long and kilometres apart; patchy, so copses of the
 * forest stand in it and heath in the forest, its edges ragged. None
 * on the towns' farmland. Steadings and pools keep off the towns, the landmarks, the
 * path and the railway (`lead`).
 */
pub struct Uplands {
    terrain: Arc<Terrain>,
    landmarks: Arc<Landmarks>,
    railway: Arc<Railway>,
    stretches: ValueNoise<{ m(1600.0) }>,
    patches: Fbm<{ m(160.0) }, 2>,
}

impl Uplands {
    pub fn new(scope: &Scope, terrain: Arc<Terrain>, landmarks: Arc<Landmarks>, railway: Arc<Railway>) -> Uplands {
        Uplands {
            terrain,
            landmarks,
            railway,
            stretches: ValueNoise::new(scope.seed("stretches")),
            patches: Fbm::new(scope.seed("patches")),
        }
    }

    /** Its bid for column (x, z), from position alone. */
    pub fn bid(&self, x: i64, z: i64) -> Fx {
        let h = self.terrain.ground(x, z).round_units().0;
        let ranges = &self.terrain.ranges;
        // From 65 m under the treeline, rising over 30 m; giving way to the mountains' meadows round the treeline, none above.
        let uplands = Fx::ONE - ranges.below_treeline(x, z, h + m(35.0));
        let below = ranges.below_treeline(x, z, h - m(10.0)) * mountains::dry(h - m(1.0));
        // Stretches across the whole valley: their noise four times as long across it.
        let patches = self.patches.at(x, z) - Fx::HALF;
        let stretch = smoothstep(fx(0.76), fx(0.84), self.stretches.at(x / 4, z) + patches / 2);
        let moorish = uplands.max(stretch) * below;
        // The towns' farmland reaches 90 to 150 m out of them (fields.rs).
        let farmland = Fx::ONE - smoothstep(Fx::m(90.0), Fx::m(150.0), self.town_distance(x, z));
        (moorish - Fx::HALF) * 4 / 5 + patches * 6 / 5 - (farmland + Fx::ONE - below) * 2
    }

    /** How far column (x, z) is from the nearest town, up to 300 m. */
    fn town_distance(&self, x: i64, z: i64) -> Fx {
        self.terrain.towns.distance(x, z).min(Units::m(300.0)).to_fx()
    }

    /**
     * By how much its bid leads every other bid at least: off the
     * towns and their fields the others bid nothing (the forest); less by
     * the path, the railway and the landmarks, which steadings and pools
     * keep off.
     */
    fn lead(&self, x: i64, z: i64) -> Fx {
        let from_path = self.terrain.path.across(x, z).abs();
        let towns = Fx::ONE - smoothstep(Fx::m(200.0), Fx::m(300.0), self.town_distance(x, z));
        let landmark = if self.landmarks.reaches(x, z, m(8.0)) { Fx::ONE } else { Fx::ZERO };
        let railway = if self.railway.reaches(x, z, m(8.0)) { Fx::ONE } else { Fx::ZERO };
        self.bid(x, z) - (Fx::ONE - smoothstep(Fx::m(25.0), Fx::m(40.0), from_path) + towns + landmark + railway) * 2
    }

    /** The moorland on them: steadings, fewer than on the moor alone, and pools where it leads; no stream. */
    pub fn moorland(self: &Arc<Self>, scope: &Scope) -> Moorland {
        let (terrain, lead) = (self.terrain.clone(), self.clone());
        Moorland::new(
            scope,
            Arc::new(move |x, z| terrain.ground(x, z)),
            Arc::new(move |x, z| lead.lead(x, z)),
            fx(0.225),
            None,
            None,
            IN_HOLLOWS,
        )
    }
}

/**
 * The moor: its moorland, which shapes the ground; bidding for
 * the valley's land as its `uplands` do, if it shares any (its boulders
 * as many as its share); a path through it that others draw, if any; and
 * whether nothing is under it: its peat is the ground, down without end.
 */
pub struct Moor {
    moorland: Arc<Moorland>,
    uplands: Option<Arc<Uplands>>,
    path: Option<Arc<Path>>,
    under: bool,
}

impl Moor {
    /** On the valley's `uplands`, along its `path`. */
    pub fn on(uplands: Arc<Uplands>, moorland: Arc<Moorland>, path: Arc<Path>) -> Moor {
        Moor { moorland, uplands: Some(uplands), path: Some(path), under: false }
    }
}

impl Moor {
    /** Its bid for the land, a scalar of columns (`bid_at`, unbounded). */
    pub fn bid(self: &Arc<Self>) -> Scalar {
        let at = self.clone();
        of_columns(move |x, z| at.bid_at(x, z), |_, _| (Fx::MIN, Fx::MAX))
    }

    fn bid_at(&self, x: i64, z: i64) -> Fx {
        self.uplands.as_ref().map_or(Fx::ZERO, |u| u.bid(x, z))
    }

    /**
     * Drawn where it owns the land, `hold`; its heath over the landmarks on
     * it and its mist over them and the railway, by `alone`, its share of
     * the land as it would be without them (`Alone`). Its kinds are KINDS,
     * after the valley's.
     */
    pub fn layers(self: Arc<Self>, ground: &Arc<Sloped>, hold: Scalar, alone: Scalar) -> Vec<Layer> {
        let alone = self.uplands.clone().map(|uplands| Alone {
            landmarks: uplands.landmarks.clone(),
            railway: uplands.railway.clone(),
            share: alone,
        });
        let on = Ground { ground: ground.clone(), hold, path: self.path.clone(), under: self.under, alone };
        layers(self.moorland.clone(), on)
    }
}

impl Pull for Moor {
    fn pull(&self, x: i64, z: i64, ground: Fx) -> Option<(Fx, Fx)> {
        self.moorland.pull(x, z, ground)
    }
}

/**
 * What the moor's layers lie on: the ground, its hold on the land, the
 * path through it if any, whether its peat is all the ground, and, on
 * the valley's land, the landmarks it stands round.
 */
struct Ground {
    ground: Arc<Sloped>,
    hold: Scalar,
    path: Option<Arc<Path>>,
    under: bool,
    alone: Option<Alone>,
}

/**
 * The landmarks and the railway on the moor's land, and the share of
 * each column it would have without them: a landmark
 * keeps trees and steadings off its clearing, not the heath or the mist;
 * the railway keeps nothing off the mist.
 */
struct Alone {
    landmarks: Arc<Landmarks>,
    railway: Arc<Railway>,
    share: Scalar,
}

/** The moor's layers' state: its moorland, and what it lies on. */
struct Heath {
    moorland: Arc<Moorland>,
    ground: Ground,
}

impl Heath {
    fn height(&self, x: i64, z: i64) -> i64 {
        self.ground.ground.at(x, z)
    }

    fn owns(&self, x: i64, z: i64) -> bool {
        owns(self.ground.hold.column(x, z))
    }

    fn share(&self, x: i64, z: i64) -> Fx {
        self.ground.hold.column(x, z)
    }

    /** Its share of column (x, z)'s air: of the land, or where a landmark or the railway reaches, as without them (asked only there: costly). */
    fn air(&self, x: i64, z: i64) -> Fx {
        match &self.ground.alone {
            Some(a) if a.landmarks.site(x, z).is_some() || a.railway.reaches(x, z, 0) => a.share.column(x, z),
            _ => self.share(x, z),
        }
    }

    /**
     * How its heath covers column (x, z): all of it where it owns the
     * land; on a landmark's grass it would own but for the landmark, all
     * of it too, but only the surface inside the footprint, where the
     * landmark builds.
     */
    fn covers(&self, x: i64, z: i64) -> Option<Cover> {
        if self.owns(x, z) {
            return Some(Cover::All);
        }
        let a = self.ground.alone.as_ref()?;
        let outside = a.landmarks.lawn(x, z).filter(|_| owns(a.share.column(x, z)))?;
        Some(if outside > Units(0) { Cover::All } else { Cover::Surface })
    }

    /** Whether column (x, z) is within `distance` of the path through it, if any. */
    fn by_path(&self, x: i64, z: i64, distance: Fx) -> bool {
        self.ground.path.as_ref().is_some_and(|p| p.by(x, z, distance))
    }
}

/** The moor, checked to level 5. */
pub const MOOR: Entry = Entry { name: "moor", make: moor, levels: 5, accuracy: &[], known: &[] };

/** The moor in fog, mist over all of it (OVER_ALL): where see-through voxels cost a host most. */
pub const FOG: Entry = Entry { name: "fog", make: fog, levels: 5, accuracy: &[], known: &[] };

/** The moor of `seed`, all of it; the camera starts 30 m short along z of the steading nearest the origin, looking at it. */
pub fn moor(seed: u64) -> World {
    moor_in(seed, IN_HOLLOWS)
}

/** The moor of `seed` in fog (OVER_ALL): mist over all of it, as thick as the moor's is in its hollows. */
pub fn fog(seed: u64) -> World {
    moor_in(seed, OVER_ALL)
}

/** The moor of `seed`, its mist lying as `lies` says. */
fn moor_in(seed: u64, lies: Mist) -> World {
    let world = Scope::new(seed);
    let (heath, moorland) = heath_and_moorland(&world, lies);
    let moor = Arc::new(Moor { moorland: moorland.clone(), uplands: None, path: None, under: true });
    // The heath, levelled under each hut.
    let ground = Lie::new(move |x, z| heath(x, z)).shaped(vec![moor.clone()]).ground(GROUND_SCALE, SLOPE);
    let spawn = {
        // Between the hut and its ring, 30 m back; over the origin if there is no steading.
        let [x, z] = moorland.nearest(0, 0).map_or([0; 2], |s| [(s.centre[0] + s.ring[0]) / 2, (s.centre[1] + s.ring[1]) / 2 - m(30.0)]);
        let y = Units(ground.at(x, z)).max(WATER).0 + m(2.0);
        [x, y, z]
    };
    let all = Scalar::constant(Fx::ONE);
    let layers = moor.layers(&ground, all.clone(), all);
    // The valley's kinds, its own last.
    World {
        generator: Generator { kinds: valley::kinds(), seed: world.seed("layers"), layers },
        spawn,
        heights: Some(HEIGHTS),
        points: Vec::new(),
        edits: Default::default(),
    }
}

/** The moor alone's heath, and its moorland on all of it, with its own stream, its mist lying as `lies` says. */
fn heath_and_moorland(world: &Scope, lies: Mist) -> (ByColumn, Arc<Moorland>) {
    let relief = world.of("heath");
    let hills = Fbm::<{ m(240.0) }, 4>::new(relief.seed("hills"));
    let bumps = ValueNoise::<{ m(10.0) }>::new(relief.seed("bumps"));
    let heath: ByColumn = Arc::new(move |x, z| (hills.at(x, z) - Fx::HALF) * Units::m(28.0) + (bumps.at(x, z) - Fx::HALF) * Units::m(0.8));
    // Winding along z west of the origin.
    let phase = (hash64(relief.seed("stream"), 0, 0, 0) % 1000) as f64 / 100.0;
    let line: Arc<dyn Fn(i64) -> Fx + Send + Sync> = Arc::new(move |z| {
        let zm = z as f64 / m(1.0) as f64;
        fx(m(-40.0) as f64 + m(1.0) as f64 * (12.0 * js::sin(zm / 37.0 + phase) + 4.0 * js::sin(zm / 11.0 + 2.0 * phase)))
    });
    let moorland = Moorland::new(&world.of("moor"), heath.clone(), Arc::new(|_, _| Fx::ONE), fx(0.65), Some(line), Some(WATER), lies);
    (heath, Arc::new(moorland))
}

/** The moor's layers on `ground`, of `moorland`: drawn where it owns the land. */
fn layers(moorland: Arc<Moorland>, ground: Ground) -> Vec<Layer> {
    let f = Arc::new(Heath { moorland, ground });
    let mut layers = vec![Layer::Field(heath(f.clone()))];
    if f.moorland.stream.is_some() {
        layers.push(Layer::Field(stream_bed(f.clone())));
    }
    layers.extend([
        Layer::Field(water(f.clone())),
        Layer::Population(boulders(f.clone())),
        Layer::Population(steadings_population(f.clone())),
        Layer::Field(mist(f)),
    ]);
    layers
}

/**
 * Mist: cold air pooled in the hollows, its top level over each, and in
 * patches over the rest; as deep as the moor's share of the air, so it
 * thins out where the moor gives way. Drawn after all else, into what is
 * empty, so it stands among the heather, round the huts, over the water,
 * the landmarks and the railway's track, and takes nothing's place.
 */
fn mist(f: Arc<Heath>) -> Field {
    let lid = {
        let ground = f.ground.ground.clone();
        Plan::sampled("mist", MIST_RING, MIST_RING, move |x, z| {
            let r = MIST_RING;
            let ring = [(r, 0), (-r, 0), (0, r), (0, -r), (r, r), (r, -r), (-r, r), (-r, -r)];
            Fx::mean(ring.map(|(dx, dz)| Units(ground.at(x + dx, z + dz)).to_fx()))
        })
    };
    let (ground, lies) = (f.ground.ground.clone(), f.moorland.lies);
    ground::columns("mist", 5.0, Op::Fill, move |x, z| {
        let share = f.air(x, z);
        if share == Fx::ZERO {
            return Vec::new();
        }
        let h = f.height(x, z);
        let lies = f.moorland.lies;
        let top = lid.at(x, z) - lies.under.to_fx() + smoothstep(fx(0.35), fx(0.75), f.moorland.mist.at(x, z)) * lies.over;
        let depth = ((top - Units(h).to_fx()) * share).round_units().0;
        if depth <= 0 {
            return Vec::new();
        }
        vec![Span::medium(h + 1, depth, K::mist, lies.extinction)]
    })
    // Its top under the most the ground is a lid's samples away, two rings.
    .meets(move |b, _| {
        let r = 2 * MIST_RING;
        let Some((_, high)) = ground.range([b.min[0] - r, b.min[2] - r], [b.max[0] - 1 + r, b.max[2] - 1 + r]) else { return Meets::Any };
        ground::under(high + 1 + (lies.over - lies.under).0.max(0), b)
    })
}

/** The heath: heather, grass or bog over peat, a gravel path to each ring; heather and grass standing on it as media. */
fn heath(f: Arc<Heath>) -> Field {
    // Half a metre of its surface and of peat, heather on it; or peat down without end.
    let (of, under) = (f.ground.ground.clone(), f.ground.under);
    let field = ground::columns("heath", 0.7, Op::Paint, move |x, z| {
        let Some(cover) = f.covers(x, z).filter(|_| !f.by_path(x, z, Fx::m(1.6))) else { return Vec::new() };
        let h = f.height(x, z);
        let wet = f.moorland.water(x, z).is_some_and(|level| Units(h) <= level + BOG) || f.moorland.streamside(x, z) != Streamside::Off;
        let surface: Kind = if wet {
            K::bog.into()
        } else if f.moorland.on_path(x, z) {
            F::path.into()
        } else if f.moorland.patches.at(x, z) > fx(0.47) {
            K::heather.into()
        } else {
            A::alpine.into()
        };
        let column = Column::new(h).surface(surface, m(0.5));
        let column = if f.ground.under { column.under(F::soil) } else { column.surface(F::soil, m(0.5)) };
        if wet || cover == Cover::Surface {
            column
        } else if surface == K::heather.into() {
            column.medium(K::heatherSprigs, m(0.4), 0.5)
        } else if surface == A::alpine.into() {
            column.medium(K::grassBlades, 2, 0.25)
        } else {
            column
        }
        .spans()
    });
    if under { field.ground(of, m(1.0), m(0.4), F::soil) } else { field.about(of, m(1.0), m(0.4)) }
}

/** The bottom of the stream's bed under ground `h` high: a metre deep, `thick`. */
fn bed_bottom(h: i64) -> i64 {
    h - thick(m(1.0))
}

/**
 * The stream's bed: the ground carved out down to where `water`, drawn
 * after, fills it from; on the faces they share, they keep the same sites.
 */
fn stream_bed(f: Arc<Heath>) -> Field {
    let f_ground = f.ground.ground.clone();
    ground::columns("stream bed", 1.0, Op::Carve, move |x, z| {
        if f.moorland.streamside(x, z) != Streamside::Bed {
            return Vec::new();
        }
        let h = f.height(x, z);
        vec![Span::solid(bed_bottom(h), h + 1, 0)]
    })
    .about(f_ground, m(1.0), 1)
}

/**
 * Water: in the stream's bed, a few units under its banks, and in the
 * hollows. Painted, so at coarse levels, where the ground's surface is
 * two sites thick, its top site is water, not lost under it.
 */
fn water(f: Arc<Heath>) -> Field {
    let (moorland, ground) = (f.moorland.clone(), f.ground.ground.clone());
    ground::columns("water", 2.0, Op::Paint, move |x, z| {
        let h = f.height(x, z);
        if f.moorland.streamside(x, z) == Streamside::Bed {
            return vec![Span::solid(bed_bottom(h), h - 1, T::water)];
        }
        match f.moorland.water(x, z) {
            Some(level) if f.owns(x, z) => Column::new(h).fill_to(T::water, level.0).spans(),
            _ => Vec::new(),
        }
    })
    // Under the highest water's level or, the stream's, the ground; none, nothing. Nothing said where its lines are
    // further apart than the stretches pools are kept by: finding them all would cost more than the lines.
    .meets(move |b, s| {
        let (min, max) = ([b.min[0], b.min[2]], [b.max[0] - 1, b.max[2] - 1]);
        let Some((_, high)) = ground.range(min, max).filter(|_| s < POOLS_APART / 2) else { return Meets::Any };
        let water = moorland.highest_water(min, max).map(|level| level.0 + 1);
        match water.max(moorland.stream.as_ref().map(|_| high)) {
            Some(top) => ground::under(top, b),
            None => Meets::Nothing,
        }
    })
}

/** Boulders half sunk in the heath, granite or lichened, off the water and the paths; as many as the moor's share. */
fn boulders(f: Arc<Heath>) -> Population {
    // Two in 45 squares 8 m wide, as the moor's share of the land.
    let (chance, share) = (fx(2.0 / 45.0), f.clone());
    let points = Points::new("moor boulders", f.moorland.boulders, &[0, 2], m(8.0), m(8.0), 1, move |[x, _, z]| {
        [chance * share.share(x, z), Fx::ZERO, Fx::ZERO, Fx::ZERO]
    });
    let ground = f.clone();
    Population::new("moor boulders", 3.0, m(4.0)).reach(m(2.5)).on(f.ground.ground.clone()).at(
        move |b| standing(&points, b, |x, z| ground.height(x, z)),
        move |_, anchor| {
            let [x, y, z] = anchor.at;
            let (xi, zi) = (x as i64, z as i64);
            let wet = f.moorland.water(xi, zi).is_some_and(|level| y <= level.0 as f64 + 2.0);
            let by_stream = f.moorland.stream.as_ref().is_some_and(|s| stream_distance(&s.line, xi, zi).0 < Units::m(4.0));
            if wet || by_stream || f.moorland.on_path(xi, zi) || f.by_path(xi, zi, Fx::m(3.0)) {
                return None;
            }
            let mut random = anchor.random(f.moorland.boulders);
            let r = m(0.4) as f64 + random.next() * m(0.8) as f64;
            let radii = [r * (1.0 + random.next() * 0.6), r * 0.7, r * (1.0 + random.next() * 0.6)];
            let kind: Kind = if random.chance(fx(1.0 / 3.0)) { K::lichen.into() } else { F::stone.into() };
            Some(Node::of(vec![Shape::ellipsoid([x, y + r * 0.25, z], radii, kind)]))
        },
    )
}

/** The steadings: each anchored at its ring's centre, on its level. */
fn steadings_population(f: Arc<Heath>) -> Population {
    Population::new("steadings", 4.0, STEADING_CELL).reach([REACH_ACROSS, RIDGE, REACH_ACROSS]).at(
        move |b| {
            let steadings = f.moorland.steadings.over(b).into_iter();
            steadings.map(|(_, s)| ([s.ring[0] as f64, s.level.0 as f64, s.ring[1] as f64], s)).collect()
        },
        |s, _| Some(steading(s)),
    )
}

/** A steading's node: the hut, the ring of stones and the cairns, each a child, all on its yard's level. */
fn steading(s: &Steading) -> Node {
    let mut random = Rng::new(s.seed);
    let hut = hut(s, &mut random);
    let ring = ring(s, &mut random);
    let cairns = cairns(s, &mut random);
    Node::group(vec![Child::new("hut", ANY_SIZE, hut), Child::new("ring", ANY_SIZE, ring), Child::new("cairns", m(2.0), cairns)])
}

/**
 * The hut, in its frame: u along its front, v up from its floor, w back
 * from the front. Drystone walls, a doorway and a window cut through
 * them, a thatched gable roof, a hearth. Its doorway and eaves are high
 * enough, and the doorway wide enough, for a walking body (lattice's walk.rs)
 * to go in and stand, though it collides with coarser voxels.
 */
fn hut(s: &Steading, random: &mut Rng) -> Node {
    let (length, depth) = (s.length, s.depth);
    let (top, door) = (m(2.75), m(2.4));
    let mut shapes = Vec::new();
    let mut part = Part::new(s.frame(), &mut shapes);
    part.add([-1, -m(1.5), -1], [length + 1, 0, depth + 1], F::stone);
    part.add([0, 0, 0], [length, top, depth], K::drystone);
    part.cut([WALL, 0, WALL], [length - WALL, top, depth - WALL]);
    let [(front, _), _, (back, back_length), _] = walls(length, depth);
    part.within(front).cut([length / 2 - 6, 0, 0], [length / 2 + 6, door, WALL]);
    part.within(back).cut([back_length / 2 - 2, 7, 0], [back_length / 2 + 2, 11, WALL]);
    // A lintel over the door, a hearth on the floor.
    part.within(front).add([length / 2 - 8, door, -1], [length / 2 + 8, door + 2, 0], T::timber);
    part.ball([(length / 2) as f64, 0.5, (depth * 2 / 3) as f64], 2.5, F::stone, Op::Fill);
    // A thatched roof, one solid, overhanging all round: a skin of thatch over a stone gable
    // would be thinner than coarse sites, and they would show the stone. So inside, its eaves are the ceiling.
    let rise = (depth as f64 / 2.0 + 3.0) * (0.9 + random.next() * 0.3);
    part.gable([-2.0, (top - 2) as f64, -3.0], [(length + 2) as f64, top as f64 + rise, (depth + 3) as f64], 0, T::thatch, Op::Fill);
    // From afar, its outline. Measured (Far::measured), the roof's thatch is lost from above at levels 2 and 3
    // and what rays hit differs ~0.03 more at levels 2 and 3 in the contract.
    let mut far = Vec::new();
    let mut outline = Part::new(s.frame(), &mut far);
    outline.add([-1, -m(1.5), -1], [length + 1, top, depth + 1], K::drystone);
    outline.gable([-2.0, (top - 2) as f64, -3.0], [(length + 2) as f64, top as f64 + rise, (depth + 3) as f64], 0, T::thatch, Op::Fill);
    Node::of(shapes).with_far(Far::of(fx(2.0), far))
}

/** A ring of standing stones round its centre, each a child; one of them fallen. */
fn ring(s: &Steading, random: &mut Rng) -> Node {
    let mut children = Vec::new();
    let fallen = random.below(s.stones as u32) as i64;
    let g = s.level.0 as f64;
    for i in 0..s.stones {
        let a = (i as f64 + random.next() * 0.3) * 2.0 * std::f64::consts::PI / s.stones as f64;
        let (x, z) = (s.ring[0] as f64 + s.radius as f64 * js::cos(a), s.ring[1] as f64 + s.radius as f64 * js::sin(a));
        let (tall, wide) = (m(1.6) as f64 + random.next() * m(1.6) as f64, 2.5 + random.next() * 1.5);
        let kind: Kind = if random.chance(Fx::HALF) { K::lichen.into() } else { F::stone.into() };
        let shape = if i == fallen {
            let (dx, dz) = (js::cos(a + 1.3) * tall, js::sin(a + 1.3) * tall);
            Shape::capsule([x, g + wide, z], [x + dx, g + wide, z + dz], wide, kind)
        } else {
            Shape::lathe([x, g - m(0.5) as f64, z], [x, g + tall, z], move |t| wide * (1.0 - 0.4 * t * t), kind)
        };
        children.push(Child::new(format!("stone {i}"), ANY_SIZE, Node::of(vec![shape])));
    }
    Node::group(children)
}

/** Cairns every 5 m along the path, on either side by turns: three stones stacked. */
fn cairns(s: &Steading, random: &mut Rng) -> Node {
    let (a, b) = s.path();
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    let length = js::hypot(&[dx, dz]);
    let (nx, nz) = (-dz / length, dx / length);
    let mut shapes = Vec::new();
    let g = s.level.0 as f64;
    let mut t = m(3.0) as f64;
    let mut side = 1.0;
    while t < length - m(2.0) as f64 {
        let off = side * m(1.3) as f64;
        let (x, z) = (a[0] + dx * t / length + nx * off, a[1] + dz * t / length + nz * off);
        let r = 2.5 + random.next();
        shapes.push(Shape::ball([x, g + r * 0.6, z], r, F::stone));
        shapes.push(Shape::ball([x, g + r * 1.6, z], r * 0.75, K::lichen));
        shapes.push(Shape::ball([x, g + r * 2.3, z], r * 0.5, F::stone));
        t += m(5.0) as f64;
        side = -side;
    }
    Node::of(shapes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lattice::walk::{COLLISION_LEVEL, Ground, WalkInput, Walker};
    use worldgen::generator::generate;
    use worldgen::grid::Box3;

    /** Steadings keep within their population's reach, its things as random as they come: drawing checks only the few it makes. */
    #[test]
    fn steadings_keep_within_their_reach() {
        let reach = [REACH_ACROSS, RIDGE, REACH_ACROSS];
        let steadings = heath_and_moorland(&Scope::new(1), IN_HOLLOWS).1.steadings.within([-m(4000.0); 2], [m(4000.0); 2]);
        assert!(steadings.len() > 500, "{} steadings", steadings.len());
        for (_, s) in steadings {
            let anchor = [s.ring[0], s.level.0, s.ring[1]];
            let within = Box3 { min: [0, 1, 2].map(|a| anchor[a] - reach[a]), max: [0, 1, 2].map(|a| anchor[a] + reach[a] + 1) };
            assert!(steading(&s).bounds().inside(&within), "the steading at {anchor:?} reaches {:?}", steading(&s).bounds());
        }
    }

    #[test]
    fn a_body_walks_into_a_hut_and_stands_in_it() {
        for seed in [1, 7, 42] {
            let s = heath_and_moorland(&Scope::new(seed), IN_HOLLOWS).1.nearest(0, 0).expect("a steading");
            let world = moor(seed);
            let level = COLLISION_LEVEL;
            let [cx, cz] = s.centre;
            let (min_y, max_y) = world.heights_at(level);
            let [x0, z0, x1, z1] = [cx - m(8.0), cz - m(8.0), cx + m(8.0), cz + m(8.0)].map(|v| v >> level);
            let area = Box3 { min: [x0, min_y, z0], max: [x1, max_y, z1] };
            let tiles = lattice::Tiles::one(generate(&world.generator, &area, level).to_grid());
            let ground = Ground { tiles: &tiles };
            // Outside its doorway, facing in.
            let [x, _, z] = s.frame().site([s.length / 2, 0, -m(2.0)]);
            let mut body = Walker::at([x as f64, (s.level.0 + m(2.0)) as f64, z as f64]);
            let yaw = ((cx - x) as f64).atan2((cz - z) as f64).to_degrees();
            let forward = WalkInput { forward: 1.0, yaw, ..WalkInput::default() };
            // A second: past its doorway, short of its hearth.
            for _ in 0..60 {
                body = body.walk(forward, 1.0 / 60.0, &ground);
            }
            // Inside its walls, standing on its floor.
            let [ex, ey, ez] = body.eye();
            let inside = (ex - cx as f64).hypot(ez - cz as f64) < (s.depth / 2 - WALL) as f64;
            let standing = (m(1.6) as f64..m(2.0) as f64).contains(&(ey - s.level.0 as f64));
            assert!(inside && standing, "seed {seed}: eye at {:?}, the hut's floor at {cx} {} {cz}", body.eye(), s.level.0);
        }
    }
}
