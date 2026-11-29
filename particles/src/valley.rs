//! The valley: a river winding down it into a lake, between mountain
//! ranges, rock and snow on their tops; a road along it, over the river
//! by a stone bridge; towns along the road, a church in one, fields round
//! them, haystacks in some; woods wherever nothing else is, boulders on
//! the slopes. A plan of functions of position, read by the ground, the
//! water and what stands, each told down the quadtree on its own: what
//! one claims the others leave (woods no road, ground levelled under a
//! house), as each reads the plan, never another's pieces.

use std::sync::{Arc, OnceLock};

use crate::Material;
use crate::buildings::{Boulder, Bridge, Haystack, House};
use crate::forest::{BASE, Forest, Trees, Woods};
use crate::generator::Piece;
use crate::ground::{self, Land, Layer, sampled};
use crate::noise::{fbm, hash, mix, ridged, smoothstep, unit, value};
use crate::thing::{Frame, Many, Region, Scatter, Thing};

const TAU: f64 = std::f64::consts::TAU;
/** How wide the river is, each side of its middle, and how deep there. */
const RIVER: f64 = 5.0;
const DEPTH: f64 = 1.6;
/** Where the lake lies down the valley, and how wide each way. */
const LAKE_Z: f64 = 150.0;
const LAKE: [f64; 2] = [230.0, 140.0];
const LAKE_DEPTH: f64 = 7.0;
/** Where the road starts, by the lake, and how wide it is each side. */
const ROAD_Z: f64 = 330.0;
const ROAD: f64 = 2.5;
/** How far from the river the road runs. */
const ROAD_OFF: f64 = 18.0;
/** Between where the road crosses the river, and over how long it changes sides. */
const CROSSINGS: [f64; 2] = [1000.0, 1600.0];
const SWING: f64 = 15.0;
/** How far the deck is over the water. */
const DECK: f64 = 3.0;
/** The towns, by where along the valley, and how long each is either way. */
const TOWNS: [f64; 3] = [470.0, 880.0, 1690.0];
const TOWN: f64 = 75.0;
/** How far from a town fields go, along the valley and across it. */
const FIELDS: [f64; 2] = [280.0, 140.0];
/** Fields' sizes, across the valley and along. */
const FIELD: [f64; 2] = [45.0, 55.0];

/** A house's plot, levelled: where it is, turned, how wide each way, at what height. */
struct Plot {
    frame: Frame,
    half: [f64; 2],
}

impl Plot {
    /** How far `(x, z)` is inside its plot, at least: its edge 0. */
    fn inside(&self, x: f64, z: f64) -> f64 {
        let (dx, dz) = (x - self.frame.origin[0], z - self.frame.origin[2]);
        let (s, c) = self.frame.yaw.sin_cos();
        let (u, v) = (dx * c + dz * s, -dx * s + dz * c);
        (self.half[0] - u.abs()).min(self.half[1] - v.abs())
    }
}

/** Where the river runs, the lake lies and the road goes: the lie of the valley, what all else is laid out by. */
pub struct Course {
    seed: u64,
    /** Where the road crosses the river: where it runs straight up the valley, so the road crosses it squarely. */
    crossing: f64,
}

impl Course {
    fn new(seed: u64) -> Course {
        let mut course = Course { seed, crossing: 0.0 };
        let straightest = (CROSSINGS[0] as i64..CROSSINGS[1] as i64).step_by(5).map(|z| z as f64);
        course.crossing =
            straightest.min_by(|&a, &b| course.course_slope(a).abs().total_cmp(&course.course_slope(b).abs())).expect("a crossing");
        course
    }

    /** Where the river runs at `z` along the valley: x. */
    pub fn course(&self, z: f64) -> f64 {
        let p = unit(mix(self.seed)) * TAU;
        1024.0 + 150.0 * (TAU * z / 1600.0 + p).sin() + 45.0 * (TAU * z / 580.0 + 2.0 * p).sin()
    }

    pub fn course_slope(&self, z: f64) -> f64 {
        (self.course(z + 0.5) - self.course(z - 0.5)) / 1.0
    }

    /** The valley's floor at `z`: rising up it, flat round the lake. */
    pub fn floor(z: f64) -> f64 {
        BASE + 6.0 + 0.012 * (z - 300.0).max(0.0)
    }

    /** Where water stands in the river at `z`, and in the lake. */
    fn level(z: f64) -> f64 {
        Course::floor(z) - 0.5
    }

    /** How far into the lake (x, z) is: under 1 in it. */
    pub fn lake(&self, x: f64, z: f64) -> f64 {
        let cx = self.course(LAKE_Z);
        (((x - cx) / LAKE[0]).powi(2) + ((z - LAKE_Z) / LAKE[1]).powi(2)).sqrt()
    }

    /** How far the road's middle is from the river's at `z`, across the valley: it changes sides at the crossing. */
    pub fn road_off(&self, z: f64) -> f64 {
        ROAD_OFF * (1.0 - 2.0 * smoothstep(self.crossing - SWING, self.crossing + SWING, z))
    }

    /** The road's middle at `z`, and which way it goes there (x per z). */
    pub fn road(&self, z: f64) -> (f64, f64) {
        let x = |z: f64| self.course(z) + self.road_off(z);
        (x(z), (x(z + 0.5) - x(z - 0.5)) / 1.0)
    }

    /** The bridge where the road crosses the river, along the road. */
    fn bridge(&self) -> Bridge {
        let (x, t) = self.road(self.crossing);
        let river = self.course_slope(self.crossing);
        // How far along the road the river and its banks are.
        let angle = ((1.0 + t * river) / ((1.0 + t * t).sqrt() * (1.0 + river * river).sqrt())).acos();
        let span = 2.0 * (RIVER + 1.5) / angle.sin().max(0.3);
        let top = Course::level(self.crossing) + DECK;
        let frame = Frame { origin: [x, top, self.crossing], yaw: 1.0f64.atan2(t) };
        Bridge { frame, span, spring: DECK + 0.5, id: (mix(self.seed ^ 0xb1) as u32) | 1, counted: OnceLock::new() }
    }
}

pub struct Valley {
    seed: u64,
    lie: Course,
    pub houses: Vec<Arc<House>>,
    plots: Vec<Plot>,
    /** Plots by cells of PLOTS: the ones near a place. */
    by_cell: crate::Map<(i64, i64), Vec<u32>>,
    pub bridge: Arc<Bridge>,
}

const PLOTS: f64 = 32.0;

impl Valley {
    pub fn new(seed: u64) -> Valley {
        let course = Course::new(seed);
        let bridge = Arc::new(course.bridge());
        let mut valley = Valley { seed, lie: course, houses: Vec::new(), plots: Vec::new(), by_cell: crate::Map::default(), bridge };
        valley.build();
        valley
    }

    /** How high the road is at (x, z): the floor's, rising onto the bridge. */
    fn road_height(&self, x: f64, z: f64) -> f64 {
        let b = self.bridge.frame.origin;
        let from = (x - b[0]).hypot(z - b[2]) - self.bridge.span / 2.0 - 3.0;
        (Course::floor(z) + 0.15).max(b[1] - 0.12 * from.max(0.0))
    }

    /** The towns' houses, along the road on its side away from the river, in two rows; a church in the middle one. */
    fn build(&mut self) {
        for (t, &centre) in TOWNS.iter().enumerate() {
            let side = self.lie.road_off(centre).signum();
            for row in 0..2 {
                let mut z = centre - TOWN;
                let mut n = 0u64;
                while z < centre + TOWN {
                    n += 1;
                    let h = hash(self.seed ^ 0x70, (t * 2 + row) as i64, n as i64);
                    let u = |k: u64| unit(mix(h ^ k));
                    let church = t == 1 && row == 0 && (z - centre).abs() < 8.0 && !self.houses.iter().any(|h| h.tower.is_some());
                    let (w, d, wall) =
                        if church { (16.0, 9.0, 6.5) } else { (7.0 + 4.0 * u(1), 6.0 + 2.5 * u(2), if u(3) < 0.4 { 5.5 } else { 3.25 }) };
                    let (x, t) = self.lie.road(z);
                    let len = (1.0 + t * t).sqrt();
                    let out = [side / len, -side * t / len];
                    let off = ROAD + 3.0 + row as f64 * 13.0 + d / 2.0;
                    let at = [x + out[0] * off, z + out[1] * off];
                    let skip = row == 1 && ((z - centre).abs() > 50.0 || u(4) < 0.25);
                    if !skip {
                        let y = self.road_height(at[0], at[1]);
                        let frame = Frame { origin: [at[0], y, at[1]], yaw: 1.0f64.atan2(t) };
                        // The house's z points at the road or away: its door faces the road.
                        let (s, c) = frame.yaw.sin_cos();
                        let towards = -(-s * out[0] + c * out[1]).signum();
                        let door = (towards, (u(5) - 0.5) * (w - 3.0));
                        let tower = church.then_some((4.5, 17.0));
                        let id = (h as u32) | 1;
                        self.plots.push(Plot { frame, half: [w / 2.0 + 1.5, d / 2.0 + 1.5] });
                        self.houses.push(Arc::new(House { frame, w, d, wall, door, tower, id, counted: OnceLock::new() }));
                    }
                    z += (w + 2.0 + 4.0 * u(6)) / len;
                }
            }
        }
        for (i, plot) in self.plots.iter().enumerate() {
            let r = plot.half[0].hypot(plot.half[1]) + 2.0;
            let [x, _, z] = plot.frame.origin;
            let cells = |a: f64| ((a - r) / PLOTS).floor() as i64..=((a + r) / PLOTS).floor() as i64;
            for ci in cells(x) {
                for ck in cells(z) {
                    self.by_cell.entry((ci, ck)).or_default().push(i as u32);
                }
            }
        }
    }

    /** The plot (x, z) is in or by, how far inside (its edge 0, outside below), and its height. */
    fn plot(&self, x: f64, z: f64) -> Option<(f64, f64)> {
        let cell = ((x / PLOTS).floor() as i64, (z / PLOTS).floor() as i64);
        let plots = self.by_cell.get(&cell)?.iter().map(|&i| &self.plots[i as usize]);
        plots.map(|p| (p.inside(x, z), p.frame.origin[1])).max_by(|a, b| a.0.total_cmp(&b.0))
    }

    /** Whether (x, z) is in a town: along it, and on its side of the road. */
    fn town(&self, x: f64, z: f64) -> bool {
        TOWNS.iter().any(|&c| {
            let off = x - self.lie.road(z).0;
            (z - c).abs() < TOWN + 8.0 && off * self.lie.road_off(c).signum() > -ROAD && off.abs() < 40.0
        })
    }

    /** How the land lies before the river, the road and the houses: the floor, rough away from the river, rising into mountains. */
    fn natural(&self, x: f64, z: f64) -> (f64, f64) {
        let a = (x - self.lie.course(z)).abs();
        let rise = smoothstep(70.0, 420.0, a);
        let rough = fbm(self.seed ^ 1, x, z, 90.0, 4) * 1.5 * smoothstep(10.0, 40.0, a) + value(self.seed ^ 2, x, z, 9.0) * 0.2;
        let mountains = if rise > 0.0 { rise * (110.0 + 150.0 * ridged(self.seed ^ 3, x, z, 380.0, 5)) + rise * rise * 60.0 } else { 0.0 };
        (Course::floor(z) + rough + mountains, rise)
    }

    /** Which field (x, z) is in, if any: its crop, and how far inside its margin. */
    fn field(&self, x: f64, z: f64) -> Option<(Material, f64)> {
        let d = x - self.lie.course(z);
        let town = TOWNS.iter().map(|&c| (z - c).abs()).fold(f64::MAX, f64::min);
        if town > FIELDS[0] || d.abs() > FIELDS[1] || d.abs() < 30.0 || self.lie.lake(x, z) < 1.2 {
            return None;
        }
        let (fi, fk) = ((d / FIELD[0]).floor(), (z / FIELD[1]).floor());
        let h = hash(self.seed ^ 0xf1, fi as i64, fk as i64);
        let u = |k: u64| unit(mix(h ^ k));
        if u(0) > 0.8 {
            return None;
        }
        let crop = match u(1) {
            c if c < 0.45 => Material::Wheat,
            c if c < 0.8 => Material::Pasture,
            _ => Material::Soil,
        };
        let margin = (d - fi * FIELD[0]).min((fi + 1.0) * FIELD[0] - d).min(z - fk * FIELD[1]).min((fk + 1.0) * FIELD[1] - z) - 1.5;
        Some((crop, margin))
    }

    /** Whether (x, z) is on the road or its verge. */
    fn on_road(&self, x: f64, z: f64) -> f64 {
        if z < ROAD_Z {
            return f64::MAX;
        }
        (x - self.lie.road(z).0).abs()
    }
}

impl Land for Valley {
    fn height(&self, x: f64, z: f64) -> f64 {
        let (mut h, _) = self.natural(x, z);
        // Levelled for the road, and under each house and round it.
        let road = self.on_road(x, z);
        if road < ROAD + 3.0 {
            h += (self.road_height(x, z) - h) * (1.0 - smoothstep(ROAD, ROAD + 3.0, road));
        }
        if let Some((inside, level)) = self.plot(x, z) {
            h += (level - h) * smoothstep(-2.0, 0.0, inside);
        }
        // The river's bed and banks, cut down into whatever is there; the lake's.
        let a = (x - self.lie.course(z)).abs();
        let level = Course::level(z);
        let river = if a < RIVER { level - DEPTH * (1.0 - (a / RIVER).powi(2)) } else { level + (a - RIVER) * 0.3 };
        let r = self.lie.lake(x, z);
        let lake = if r < 1.0 { level - LAKE_DEPTH * (1.0 - r * r) } else { level + (r - 1.0) * 30.0 };
        h.min(river).min(lake)
    }

    fn surface(&self, x: f64, z: f64) -> Material {
        let a = (x - self.lie.course(z)).abs();
        let r = self.lie.lake(x, z);
        if r < 1.06 {
            return Material::Sand;
        }
        if a < RIVER + 1.0 {
            return Material::Gravel;
        }
        if self.on_road(x, z) < ROAD {
            return Material::Gravel;
        }
        if let Some((crop, margin)) = self.field(x, z)
            && margin > 0.0
        {
            return crop;
        }
        let (h, rise) = self.natural(x, z);
        if rise > 0.1 {
            let above = h - Course::floor(z);
            let n = value(self.seed ^ 4, x, z, 40.0);
            // How steep, about.
            let (hx, hz) = (self.natural(x + 2.0, z).0, self.natural(x, z + 2.0).0);
            let steep = ((hx - h) / 2.0).hypot((hz - h) / 2.0);
            if above > 235.0 + 20.0 * n {
                return Material::Snow;
            }
            if above > 165.0 + 25.0 * n || steep > 0.9 {
                return Material::Rock;
            }
        }
        Material::Grass
    }

    fn water(&self, x: f64, z: f64) -> f64 {
        let near = (x - self.lie.course(z)).abs() < RIVER + 3.0 || self.lie.lake(x, z) < 1.1;
        if near { (Course::level(z) - self.height(x, z)).max(0.0) } else { 0.0 }
    }

    /** Wide squares by the river's length in them and the lake sampled where it is; narrow ones sampled, at least every two metres. */
    fn water_in(&self, s: [f64; 4]) -> f64 {
        let [x0, z0, x1, z1] = s;
        if x1 - x0 <= 64.0 {
            return sampled(s, ((x1 - x0) / 2.0).max(8.0) as usize, |x, z| self.water(x, z));
        }
        // The river: its cross-section along it.
        let section = DEPTH * 2.0 * RIVER * 2.0 / 3.0;
        let dz = ((z1 - z0) / 256.0).min(2.0);
        let mut river = 0.0;
        let mut z = z0 + dz / 2.0;
        while z < z1 {
            let x = self.lie.course(z);
            if x >= x0 && x < x1 && self.lie.lake(x, z) >= 1.0 {
                river += dz * (1.0 + self.lie.course_slope(z).powi(2)).sqrt() * section;
            }
            z += dz;
        }
        // The lake, where its box meets the square.
        let cx = self.lie.course(LAKE_Z);
        let b = [x0.max(cx - LAKE[0]), z0.max(LAKE_Z - LAKE[1]), x1.min(cx + LAKE[0]), z1.min(LAKE_Z + LAKE[1])];
        let lake = if b[0] < b[2] && b[1] < b[3] { sampled(b, 16, |x, z| self.water(x, z)) } else { 0.0 };
        river + lake
    }
}

impl Woods for Valley {
    /** Woods on the slopes, thinning to the tree line; trees scattered on the floor, in copses, along fields' margins; none where anything else is. */
    fn wooded(&self, x: f64, z: f64) -> f64 {
        let a = (x - self.lie.course(z)).abs();
        if a < RIVER + 3.0 || self.lie.lake(x, z) < 1.15 || self.on_road(x, z) < ROAD + 3.5 || self.town(x, z) {
            return 0.0;
        }
        if self.plot(x, z).is_some_and(|(inside, _)| inside > -4.0) {
            return 0.0;
        }
        if let Some((_, margin)) = self.field(x, z) {
            return if margin < 0.0 { 0.25 } else { 0.0 };
        }
        let (h, rise) = self.natural(x, z);
        let above = h - Course::floor(z);
        let line = 1.0 - smoothstep(120.0, 170.0, above);
        let copse = if fbm(self.seed ^ 5, x, z, 160.0, 3) > 0.25 { 0.5 } else { 0.08 };
        (copse + (0.55 - copse) * smoothstep(0.05, 0.25, rise)) * line
    }
}

/** What stands in the valley: its woods, the towns' houses, the bridge, boulders on its slopes, haystacks in its fields. */
pub struct Standing {
    valley: Arc<Valley>,
    pub forest: Forest,
}

/** Boulders lie on a grid this wide, one in some, on the slopes. */
const BOULDERS: f64 = 12.0;

impl Standing {
    fn boulders(&self, [x0, z0, x1, z1]: [f64; 4]) -> Vec<Arc<dyn Piece>> {
        let v = &self.valley;
        let cells = |a: f64, b: f64| (a / BOULDERS).floor() as i64..(b / BOULDERS).ceil() as i64;
        let mut out: Vec<Arc<dyn Piece>> = Vec::new();
        for i in cells(x0, x1) {
            for k in cells(z0, z1) {
                let h = hash(v.seed ^ 0xb0, i, k);
                let u = |n: u64| unit(mix(h ^ n));
                let (x, z) = ((i as f64 + u(1)) * BOULDERS, (k as f64 + u(2)) * BOULDERS);
                if x < x0 || x >= x1 || z < z0 || z >= z1 {
                    continue;
                }
                let rise = smoothstep(70.0, 420.0, (x - v.lie.course(z)).abs());
                if u(0) > 0.15 * rise {
                    continue;
                }
                let r = 0.4 + 1.0 * u(3);
                let y = v.height(x, z) + 0.4 * r;
                out.push(Arc::new(Boulder { centre: [x, y, z], r, id: (h as u32) | 1 }));
            }
        }
        out
    }

    /** A haystack in some wheat and pasture fields, by their middle. */
    fn haystacks(&self, [x0, z0, x1, z1]: [f64; 4]) -> Vec<Arc<dyn Piece>> {
        let v = &self.valley;
        let mut out: Vec<Arc<dyn Piece>> = Vec::new();
        let cells = |a: f64, b: f64, w: f64| (a / w).floor() as i64 - 1..(b / w).ceil() as i64 + 1;
        // Fields are laid out across the valley from the river: look a little wider.
        let (lo, hi) = (x0 - v.lie.course(z0).max(v.lie.course(z1)), x1 - v.lie.course(z0).min(v.lie.course(z1)));
        for fk in cells(z0, z1, FIELD[1]) {
            for fi in cells(lo - 200.0, hi + 200.0, FIELD[0]) {
                let h = hash(v.seed ^ 0x5a, fi, fk);
                if unit(h) > 0.4 {
                    continue;
                }
                let z = (fk as f64 + 0.3 + 0.4 * unit(mix(h ^ 1))) * FIELD[1];
                let x = v.lie.course(z) + (fi as f64 + 0.3 + 0.4 * unit(mix(h ^ 2))) * FIELD[0];
                if x < x0 || x >= x1 || z < z0 || z >= z1 {
                    continue;
                }
                if !matches!(v.field(x, z), Some((Material::Wheat | Material::Pasture, m)) if m > 3.0) {
                    continue;
                }
                let stack = Haystack { base: [x, v.height(x, z), z], r: 1.2 + 0.4 * unit(mix(h ^ 3)), id: (h as u32) | 1 };
                out.push(Arc::new(Thing(Arc::new(stack))));
            }
        }
        out
    }
}

impl Scatter for Standing {
    fn things(&self, s: [f64; 4]) -> Vec<Arc<dyn Piece>> {
        let [x0, z0, x1, z1] = s;
        let inside = |p: [f64; 3]| p[0] >= x0 && p[0] < x1 && p[2] >= z0 && p[2] < z1;
        let mut out = self.forest.things(s);
        out.extend(self.boulders(s));
        out.extend(self.haystacks(s));
        for house in &self.valley.houses {
            if inside(house.frame.origin) {
                out.push(Arc::new(Thing(house.clone())));
            }
        }
        if inside(self.valley.bridge.frame.origin) {
            out.push(Arc::new(Thing(self.valley.bridge.clone())));
        }
        out
    }

    fn finest(&self) -> f64 {
        self.forest.finest()
    }
}

/** The valley's world: its root, where to stand in it, and its woods to fell trees in. */
pub fn world(seed: u64) -> (Arc<dyn Piece>, [f64; 3], Forest) {
    let valley = Arc::new(Valley::new(seed));
    let woods = || Forest { land: valley.clone(), trees: Trees::Scattered(mix(seed ^ 0xf0)) };
    let standing = Standing { valley: valley.clone(), forest: woods() };
    let layers = [Layer::Ground, Layer::Water].map(|l| ground::layer(valley.clone(), l));
    let things = Region::root(Arc::new(standing));
    let root: Arc<dyn Piece> = Arc::new(Many(layers.into_iter().flatten().chain(things).collect()));
    let z = TOWNS[1] + 12.0;
    let (x, _) = valley.lie.road(z);
    let at = [x, ground::height(&*valley, x, z) + 1.0, z];
    (root, at, woods())
}
