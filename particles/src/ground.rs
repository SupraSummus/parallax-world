//! The ground and the water on it, from a plan: a land says how high it
//! would like its ground anywhere, what lies on top, and how deep water
//! stands on it. Each is a layer of columns of a quadtree: the ground's
//! from the bottom up to the land's height, the water's from there up as
//! deep as it stands, each column as the land would like it on average
//! (weighing makes parts add up: generator.rs). Under a column taller than
//! wide lies a box of its layer through, out of sight, halved as it nears.

use std::sync::Arc;

use crate::generator::{Box3, Matter, NOTHING, Piece};
use crate::{FINEST, Material, ROOT, size};

/** How deep the soil goes. */
const SOIL: f64 = 3.0;

/** A plan of the ground: what a generator would like it to be. */
pub trait Land: Send + Sync {
    /** How high the ground would be at (x, z). */
    fn height(&self, x: f64, z: f64) -> f64;
    /** What its top is of. */
    fn surface(&self, _x: f64, _z: f64) -> Material {
        Material::Grass
    }
    /** How deep water stands on it. */
    fn water(&self, _x: f64, _z: f64) -> f64 {
        0.0
    }
    /** About how much water stands in the square [x0, z0, x1, z1), m³: by 8 by 8 samples, as banks are sharp. */
    fn water_in(&self, s: [f64; 4]) -> f64 {
        sampled(s, 8, |x, z| self.water(x, z))
    }
}

/** `f` over the square `s`, integrated by `n` by `n` samples. */
pub fn sampled(s: [f64; 4], n: usize, f: impl Fn(f64, f64) -> f64) -> f64 {
    let [x0, z0, x1, z1] = s;
    let (dx, dz) = ((x1 - x0) / n as f64, (z1 - z0) / n as f64);
    let points = (0..n).flat_map(|a| (0..n).map(move |b| (a, b)));
    points.map(|(a, b)| f(x0 + (a as f64 + 0.5) * dx, z0 + (b as f64 + 0.5) * dz)).sum::<f64>() * dx * dz
}

/** The square of the quadtree (i, k) at `level`, size(level) wide: [x0, z0, x1, z1]. */
pub fn square(level: u8, i: i64, k: i64) -> [f64; 4] {
    let w = size(level);
    [i as f64 * w, k as f64 * w, (i + 1) as f64 * w, (k + 1) as f64 * w]
}

fn area(s: [f64; 4]) -> f64 {
    (s[2] - s[0]) * (s[3] - s[1])
}

/** How high `land` would like its ground over the square `s` on average, about: by samples a couple of metres apart, or as many as 8 by 8. */
fn mean_height(land: &dyn Land, s: [f64; 4]) -> f64 {
    let n = ((s[2] - s[0]) / 2.0).clamp(1.0, 8.0) as usize;
    sampled(s, n, |x, z| land.height(x, z)) / area(s)
}

/** How high the finest column at (x, z) is. */
pub fn height(land: &dyn Land, x: f64, z: f64) -> f64 {
    let (i, k) = ((x / FINEST).floor() as i64, (z / FINEST).floor() as i64);
    mean_height(land, square(0, i, k))
}

/** The layers of a land. */
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Layer {
    Ground,
    Water,
}

impl Layer {
    /** Where the layer lies over the square `s`, about: from, to; if at all. The ground lies from below. */
    fn span(self, land: &dyn Land, s: [f64; 4]) -> Option<(f64, f64)> {
        let ground = mean_height(land, s);
        match self {
            Layer::Ground => Some((f64::MIN, ground)),
            Layer::Water => {
                let depth = land.water_in(s) / area(s);
                (depth > 0.0).then_some((ground, ground + depth))
            }
        }
    }

    /** What it is of `depth` under its top at (x, z). */
    fn material(self, land: &dyn Land, x: f64, z: f64, depth: f64) -> Material {
        match self {
            Layer::Water => Material::Water,
            Layer::Ground if depth <= 0.0 => land.surface(x, z),
            Layer::Ground if depth < SOIL => Material::Soil,
            Layer::Ground => Material::Rock,
        }
    }
}

/** The `layer` of `land`, all of it: the world square's. */
pub fn layer(land: Arc<dyn Land>, layer: Layer) -> Option<Arc<dyn Piece>> {
    let (from, top) = layer.span(&*land, square(ROOT, 0, 0))?;
    Some(Arc::new(Column { land, layer, level: ROOT, i: 0, k: 0, floor: 0.0, bottom: from.max(0.0), top }))
}

/** A column of a layer: a square of the quadtree, from `bottom` up to `top`; what was under `floor` parted off. */
pub struct Column {
    land: Arc<dyn Land>,
    layer: Layer,
    level: u8,
    i: i64,
    k: i64,
    floor: f64,
    bottom: f64,
    top: f64,
}

impl Column {
    fn width(&self) -> f64 {
        size(self.level)
    }

    fn tall(&self) -> bool {
        self.top - self.bottom > 1.5 * self.width()
    }
}

impl Piece for Column {
    fn matter(&self) -> Matter {
        let [x0, z0, x1, z1] = square(self.level, self.i, self.k);
        let volume = self.width() * self.width() * (self.top - self.bottom);
        let (x, z) = ((x0 + x1) / 2.0, (z0 + z1) / 2.0);
        let material = self.layer.material(&*self.land, x, z, 0.0);
        let centre = [x, (self.bottom + self.top) / 2.0, z];
        Matter { mass: volume * density(material), volume, centre, material, thing: NOTHING }
    }

    fn bounds(&self) -> Box3 {
        let [x0, z0, x1, z1] = square(self.level, self.i, self.k);
        Box3 { min: [x0, self.bottom, z0], max: [x1, self.top, z1] }
    }

    fn sides(&self) -> [f64; 3] {
        self.bounds().sides()
    }

    fn divisible(&self) -> bool {
        self.level > 0 || self.tall()
    }

    /** Taller than wide, what is under it through parts off as a box, deeper than finer columns go; else its children, those its layer is in. */
    fn split(&self) -> Vec<Arc<dyn Piece>> {
        let [x0, z0, x1, z1] = square(self.level, self.i, self.k);
        if self.tall() {
            let under = self.top - self.width();
            let fill = Fill { land: self.land.clone(), layer: self.layer, min: [x0, self.bottom, z0], max: [x1, under, z1], top: self.top };
            let column = Column { land: self.land.clone(), floor: under, bottom: under, ..*self };
            return vec![Arc::new(fill), Arc::new(column)];
        }
        let (level, i, k) = (self.level - 1, self.i * 2, self.k * 2);
        let child = |a: i64, b: i64| -> Option<Arc<dyn Piece>> {
            let (from, top) = self.layer.span(&*self.land, square(level, i + a, k + b))?;
            let (land, layer, floor, bottom) = (self.land.clone(), self.layer, self.floor, from.max(self.floor));
            (top > bottom).then(|| Arc::new(Column { land, layer, level, i: i + a, k: k + b, floor, bottom, top }) as Arc<dyn Piece>)
        };
        [child(0, 0), child(1, 0), child(0, 1), child(1, 1)].into_iter().flatten().collect()
    }
}

fn density(m: Material) -> f64 {
    f64::from(m.props().density)
}

/** A box of a layer through, under its `top`: out of sight, halved across its longest side as it nears. */
pub struct Fill {
    land: Arc<dyn Land>,
    layer: Layer,
    min: [f64; 3],
    max: [f64; 3],
    top: f64,
}

impl Piece for Fill {
    fn matter(&self) -> Matter {
        let b = self.bounds();
        let volume = (0..3).map(|i| b.max[i] - b.min[i]).product::<f64>();
        let c = b.centre();
        let material = self.layer.material(&*self.land, c[0], c[2], self.top - self.max[1]);
        Matter { mass: volume * density(material), volume, centre: c, material, thing: NOTHING }
    }

    fn bounds(&self) -> Box3 {
        Box3 { min: self.min, max: self.max }
    }

    fn sides(&self) -> [f64; 3] {
        self.bounds().sides()
    }

    fn divisible(&self) -> bool {
        self.bounds().size() > 1.5 * FINEST
    }

    fn split(&self) -> Vec<Arc<dyn Piece>> {
        let axis = (0..3).max_by(|&a, &c| (self.max[a] - self.min[a]).total_cmp(&(self.max[c] - self.min[c]))).expect("an axis");
        let middle = (self.min[axis] + self.max[axis]) / 2.0;
        let (mut low, mut high) = (self.min, self.max);
        (low[axis], high[axis]) = (middle, middle);
        let fill = |min, max| Arc::new(Fill { land: self.land.clone(), layer: self.layer, min, max, top: self.top }) as Arc<dyn Piece>;
        vec![fill(self.min, high), fill(low, self.max)]
    }

    fn hidden(&self) -> bool {
        self.max[1] < self.top
    }
}
