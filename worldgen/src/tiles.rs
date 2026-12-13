//! A world's tiles, as hosts and light take them: each level's sites in
//! cubes fixed in the world (`tile_box`), a tile made with those it shares
//! most of its cost with (`made_with`), only what may show of them
//! (generate_shown), and parted into the grids hosts draw (`make_tiles`).
//! Where a finer level is known, a coarser one is made of what it shows of
//! it (`Halves`, `sites_from`): where a host made the tiles below, or they
//! hold an edit; generated where it is not. One who reads sites, not
//! tiles, has a `Reader`.

use std::sync::Arc;

use lattice::FastMap;

use crate::World;
use crate::coarser::coarser;
use crate::edits::{Sites, carve};
use crate::generator::generate_edited;
use crate::grid::{BRICK, Box3, Grid, Held, VoxelGrid};
use crate::world::UP;

/**
 * Sites a tile is a side, at each level: small, as rays ask for little of
 * a larger one, and light reads a few sites around what it lights.
 */
pub const TILE: i64 = 32;

/**
 * Tile `key`'s box: a cube TILE sites a side, holding x in
 * [key[0] · TILE, (key[0] + 1) · TILE), y and z likewise, cut along UP to
 * `heights` rounded out to whole bricks, so that every tile's bricks are
 * on one grid; empty (no sites along UP) if it is all above or below them.
 */
pub fn tile_box((low, high): (i64, i64), key: [i64; 3]) -> Box3 {
    let cube = Box3 { min: key.map(|k| k * TILE), max: key.map(|k| (k + 1) * TILE) };
    let low = low.div_euclid(BRICK) * BRICK;
    let high = (high + BRICK - 1).div_euclid(BRICK) * BRICK;
    let (from, to) = (low.clamp(cube.min[UP], cube.max[UP]), high.clamp(cube.min[UP], cube.max[UP]));
    cube.slab(UP, from, to.max(from))
}

/**
 * The tiles of `level` of `world` made with tile `key`, itself among
 * them, bottom up: those above and below it within the world's heights,
 * as a world with heights lies across UP, and what they share (their
 * fields' lines, the things reaching several) costs most of each; alone,
 * if past its heights, empty, or in an endless one, where tiles cost as
 * much together as apart.
 */
pub fn made_with(world: &World, level: u32, key: [i64; 3]) -> impl Iterator<Item = [i64; 3]> + use<> {
    let (low, high) = world.heights_at(level);
    let within = low.div_euclid(TILE)..=(high - 1).div_euclid(TILE);
    let ups = if world.heights.is_some() && within.contains(&key[UP]) { within } else { key[UP]..=key[UP] };
    ups.map(move |up| {
        let mut key = key;
        key[UP] = up;
        key
    })
}

/**
 * The sites of the tiles made with tile `key` of `level` of `world`
 * (`made_with`), as one box, what may show of it (generate_shown), as
 * its edits have them now (World's `edits`).
 */
pub fn make_sites(world: &World, level: u32, key: [i64; 3]) -> VoxelGrid {
    sites_as(world, level, key, &world.edits.sites())
}

/** As `make_sites`, as `edits` have them: as they were at some time. */
pub fn sites_as(world: &World, level: u32, key: [i64; 3], edits: &Sites) -> VoxelGrid {
    sites_from(world, level, key, edits, &|_, _| None)
}

/**
 * The sites of `level` of `world` as `edits` have them (`sites_as`), for
 * one who reads them site by site: each tile made when first read, and
 * kept while this is.
 */
pub struct Reader {
    world: Arc<World>,
    level: u32,
    edits: Arc<Sites>,
    tiles: FastMap<[i64; 3], Arc<VoxelGrid>>,
}

impl Reader {
    pub fn new(world: Arc<World>, level: u32, edits: Arc<Sites>) -> Reader {
        Reader { world, level, edits, tiles: FastMap::default() }
    }

    pub fn world(&self) -> &Arc<World> {
        &self.world
    }

    /** All `site` holds. */
    pub fn held(&mut self, site: [i64; 3]) -> Held {
        let key = site.map(|v| v.div_euclid(TILE));
        if !self.tiles.contains_key(&key) {
            let sites = Arc::new(sites_as(&self.world, self.level, key, &self.edits));
            self.tiles.extend(made_with(&self.world, self.level, key).map(|with| (with, sites.clone())));
        }
        self.tiles[&key].held(site[0], site[1], site[2])
    }
}

/** The box of the tiles made with tile `key` of `level` of `world` (`made_with`). */
fn made_box(world: &World, level: u32, key: [i64; 3]) -> Box3 {
    let heights = world.heights_at(level);
    let boxes = made_with(world, level, key).map(|key| tile_box(heights, key));
    boxes.reduce(|all, b| Box3 { min: all.min, max: b.max }).expect("its own")
}

/**
 * What tiles made together show of themselves the level up: the box of
 * that level's sites they stand for, and those sites (coarser.rs), none
 * past what was made of them, as nothing past it shows.
 */
pub struct Halves {
    pub stands_for: Box3,
    pub sites: VoxelGrid,
}

/** What a host knows of a world: the halves of tile `key` of a level and those made with it, if it made them. */
pub type Known<'a> = &'a dyn Fn(u32, [i64; 3]) -> Option<Arc<Halves>>;

/** What `sites`, those of tile `key` of `level` and those made with it (`make_sites`), show the level up. */
pub fn halves(world: &World, level: u32, key: [i64; 3], sites: &VoxelGrid) -> Halves {
    let all = made_box(world, level, key);
    let stands_for = Box3 { min: all.min.map(|v| v.div_euclid(2)), max: all.max.map(|v| v.div_euclid(2)) };
    let made = sites.clip();
    let b = Box3 { min: made.min.map(|v| v.div_euclid(2)), max: made.max.map(|v| (v + 1).div_euclid(2)) };
    let mut halves = VoxelGrid::new(&b);
    for block in blocks(&b, BRICK / 2) {
        // A brick's worth of sites below holding none, none here.
        if sites.stores_any(&Box3 { min: block.min.map(|v| 2 * v), max: block.max.map(|v| 2 * v) }) {
            for p in sites_of(&block) {
                halves.put(p[0], p[1], p[2], &coarser(|[x, y, z]| sites.held(x, y, z), p));
            }
        }
    }
    halves.bury();
    Halves { stands_for, sites: halves }
}

/**
 * The sites of tile `key` of `level` and those made with it, as `edits`
 * have them. Level 0's are generated, the edits put in. A coarser level's
 * are what the tiles below show of them where those are known: made by a
 * host (`known`), or holding an edit, then made so themselves; generated
 * where none is, and none at all if all are.
 */
pub fn sites_from(world: &World, level: u32, key: [i64; 3], edits: &Sites, known: Known) -> VoxelGrid {
    let all = made_box(world, level, key);
    if level == 0 {
        return generate_edited(&world.generator, &all, 0, UP, |grid| carve(edits, grid));
    }
    let edited = |b: Box3| edits.keys().any(|e| b.holds(e.map(|v| v >> (level - 1))));
    let made = |k: [i64; 3]| Arc::new(halves(world, level - 1, k, &sites_from(world, level - 1, k, edits, known)));
    let halves: Vec<Option<Arc<Halves>>> = below(world, level, key)
        .into_iter()
        .map(|k| known(level - 1, k).or_else(|| edited(made_box(world, level - 1, k)).then(|| made(k))))
        .collect();
    let whole = halves.iter().all(Option::is_some);
    let halves: Vec<Arc<Halves>> = halves.into_iter().flatten().collect();
    if !whole {
        return generate_edited(&world.generator, &all, level, UP, |grid| put_halves(grid, &halves));
    }
    let mut grid = VoxelGrid::new(&all);
    put_halves(&mut grid, &halves);
    grid.bury();
    grid
}

/** The tiles of the level below tile `key` of `level` and those made with it, each by the first made with it: none where the world has no sites. */
pub fn below(world: &World, level: u32, key: [i64; 3]) -> Vec<[i64; 3]> {
    let mut below = Vec::new();
    for tile in made_with(world, level, key).filter(|_| level > 0) {
        for k in 0..8 {
            let child = [0, 1, 2].map(|a| 2 * tile[a] + (k >> a & 1));
            let first = made_with(world, level - 1, child).next().expect("its own");
            let b = made_box(world, level - 1, first);
            if !below.contains(&first) && (0..3).all(|a| b.min[a] < b.max[a]) {
                below.push(first);
            }
        }
    }
    below
}

/** Has each site of `grid` that any of `halves` stands for hold what it shows there. */
fn put_halves(grid: &mut VoxelGrid, halves: &[Arc<Halves>]) {
    let b = grid.clip();
    for h in halves {
        // Nothing where neither holds anything: most of the box.
        for block in blocks(&h.stands_for.intersect(&b), BRICK) {
            if !grid.stores_any(&block) && !h.sites.stores_any(&block) {
                continue;
            }
            for [x, y, z] in sites_of(&block) {
                grid.put(x, y, z, &h.sites.held(x, y, z));
            }
        }
    }
}

/** Box `b` in cubes `n` sites a side on the lattice of them, each cut to it. */
fn blocks(b: &Box3, n: i64) -> impl Iterator<Item = Box3> + use<> {
    let b = *b;
    let cubes = Box3 { min: b.min.map(|v| v.div_euclid(n)), max: b.max.map(|v| (v + n - 1).div_euclid(n)) };
    sites_of(&cubes).map(move |c| Box3 { min: c.map(|v| v * n), max: c.map(|v| (v + 1) * n) }.intersect(&b))
}

/** The sites of box `b`, x fastest. */
fn sites_of(b: &Box3) -> impl Iterator<Item = [i64; 3]> + use<> {
    let (min, n) = (b.min, [0, 1, 2].map(|a| (b.max[a] - b.min[a]).max(0)));
    (0..n[0] * n[1] * n[2]).map(move |k| [min[0] + k % n[0], min[1] + k / n[0] % n[1], min[2] + k / (n[0] * n[1])])
}

/** The tiles `sites` are of (`make_sites`), by key, as hosts draw them, see-through ones too: each its part. */
pub fn parted(sites: &VoxelGrid, world: &World, level: u32, key: [i64; 3]) -> Vec<([i64; 3], Grid)> {
    let (grid, heights) = (sites.to_grid(), world.heights_at(level));
    // What was made may end short of a tile, or before it.
    let (low, high) = (grid.min[UP] as i64, (grid.min[UP] + grid.n[UP]) as i64);
    let part = |key: [i64; 3]| {
        let b = tile_box(heights, key);
        let (from, to) = (b.min[UP].clamp(low, high), b.max[UP].clamp(low, high));
        let (mut min, mut n) = (grid.min, grid.n);
        (min[UP], n[UP]) = (from as i32, (to - from) as i32);
        (key, grid.part(min, n))
    };
    made_with(world, level, key).map(part).collect()
}

/**
 * Tile `key` of `level` of `world` and those made with it (`made_with`),
 * by key, as hosts draw them: generated as one box and parted. Each shows
 * as made alone; what is buried may differ in shade, rock being of one
 * from a box's bottom up. Their sites are not kept: a host that lights
 * them makes them into the light (light's Shared::make_tiles).
 */
pub fn make_tiles(world: &World, level: u32, key: [i64; 3]) -> Vec<([i64; 3], Grid)> {
    parted(&make_sites(world, level, key), world, level, key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generator::Generator;

    #[test]
    fn tiles_are_cubes_cut_to_the_heights_at_bricks() {
        let heights = (-70, 140);
        let cube = |key: [i64; 3]| Box3 { min: key.map(|k| k * TILE), max: key.map(|k| (k + 1) * TILE) };
        assert_eq!(tile_box(heights, [2, 4, -3]), Box3 { max: [3 * TILE, 144, -2 * TILE], ..cube([2, 4, -3]) });
        assert_eq!(tile_box(heights, [0, -3, 0]), Box3 { min: [0, -72, 0], ..cube([0, -3, 0]) });
        assert_eq!(tile_box(heights, [1, 2, 3]), cube([1, 2, 3]), "whole within them");
        for key in [[0, 5, 0], [0, -4, 0]] {
            let b = tile_box(heights, key);
            assert!(b.min[1] == b.max[1], "{key:?}: none of it in the heights");
        }
    }

    /**
     * Ground under y = 0, its top layer of sites taken out over a square
     * 8 sites a side, and a pit 4 deep in it at a corner: level 1 sees the
     * layer as half of each coarse site along the ground, and whole from
     * above; level 2 and 1 nothing where the pit is: each as the level
     * below shows it, not as generated; where nothing was edited, as
     * generated, the ground being whole.
     */
    #[test]
    fn a_coarser_tile_over_an_edit_is_as_the_tiles_below_show_it() {
        use crate::generator::{Field, KindDef, Layer, Op, SOIL};
        use crate::grid::{ALPHA, Held};
        let kinds = vec![KindDef {
            name: "ground",
            kind_type: 10,
            colors: &["#806040"],
            walk_through: false,
            glows: false,
            medium: false,
            material: SOIL,
        }];
        let ground = Field::at("ground", 0.0, Op::Fill, |_, y, _| (y < 0).then_some((0, None)));
        let generator = Generator { kinds, seed: 1, layers: vec![Layer::Field(ground)] };
        let world = World { generator, spawn: [0; 3], heights: Some((-64, 64)), points: Vec::new(), edits: Default::default() };
        let site = |level: u32, p: [i64; 3]| make_sites(&world, level, p.map(|v| v.div_euclid(TILE))).held(p[0], p[1], p[2]);
        let generated = site(1, [1, -1, 1]);
        assert_eq!(generated.0.0, ALPHA, "whole as generated");
        let layer = (0..64).map(|k| [k % 8, -1, k / 8]);
        let pit = (0..64).map(|k| [k % 4, -1 - k / 16, k / 4 % 4]);
        world.edits.change(layer.chain(pit).map(|s| (s, Held::default())));
        let half = site(1, [3, -1, 3]);
        let views = half.4.expect("unlike through its faces");
        assert_eq!(views.get(3).0, ALPHA, "whole from above");
        assert!((ALPHA / 2..=ALPHA / 2 + 1).contains(&views.get(0).0), "half along the ground: {}", views.get(0).0);
        assert_eq!(site(1, [1, -1, 1]), Held::default(), "the pit at level 1");
        assert_eq!(site(2, [0, -1, 0]), Held::default(), "the pit at level 2");
        assert_eq!(site(1, [9, -1, 9]), generated, "whole, away from the edits");
    }

    /**
     * Ground of rows along z, every other x: generated at level 1 whole,
     * as it reads its sites at even x; from the halves of level 0's tiles
     * whole along x, half across. A tile of level 1 made from the halves
     * of one tile below is so where they stand for it, and as generated
     * elsewhere; from those of all four below it, generated nowhere, and
     * so at that one alike.
     */
    #[test]
    fn a_coarser_tile_from_halves_is_as_they_show_it() {
        use crate::generator::{Field, KindDef, Layer, Op, WOOD};
        use crate::grid::ALPHA;
        let kinds = vec![KindDef {
            name: "rows",
            kind_type: 10,
            colors: &["#806040"],
            walk_through: false,
            glows: false,
            medium: false,
            material: WOOD,
        }];
        let rows = Field::at("rows", 0.0, Op::Fill, |x, y, _| (y < 0 && x.rem_euclid(2) == 0).then_some((0, None)));
        let generator = Generator { kinds, seed: 1, layers: vec![Layer::Field(rows)] };
        let world = World { generator, spawn: [0; 3], heights: Some((-64, 64)), points: Vec::new(), edits: Default::default() };
        let half = |key: [i64; 3]| Arc::new(halves(&world, 0, key, &make_sites(&world, 0, key)));
        let one = sites_from(&world, 1, [0, 0, 0], &Sites::default(), &|level, k| (level == 0 && k[0] == 0 && k[2] == 0).then(|| half(k)));
        let (near, far) = ([3, -3, 3], [20, -3, 20]);
        let views = one.held(near[0], near[1], near[2]).4.expect("unlike through its faces");
        assert_eq!(views.get(0).0, ALPHA, "whole along x");
        assert!((ALPHA / 2..=ALPHA / 2 + 1).contains(&views.get(3).0), "half across: {}", views.get(3).0);
        assert_eq!(one.held(far[0], far[1], far[2]), make_sites(&world, 1, [0, 0, 0]).held(far[0], far[1], far[2]), "as generated");
        let all = sites_from(&world, 1, [0, 0, 0], &Sites::default(), &|level, k| (level == 0).then(|| half(k)));
        assert_eq!(all.held(near[0], near[1], near[2]), one.held(near[0], near[1], near[2]));
        assert!(all.held(far[0], far[1], far[2]).4.is_some(), "from below there too");
    }

    /** What takes tiles made together (a host's queue, the light's store) counts on each of them naming the same ones. */
    #[test]
    fn tiles_made_together_each_name_the_same() {
        let world = |heights| World {
            generator: Generator { kinds: Vec::new(), seed: 1, layers: Vec::new() },
            spawn: [0; 3],
            heights,
            points: Vec::new(),
            edits: Default::default(),
        };
        for (heights, level) in [(Some((-70, 140)), 0), (Some((-70, 140)), 2), (None, 0)] {
            let world = world(heights);
            for y in -6..=6 {
                let with: Vec<[i64; 3]> = made_with(&world, level, [3, y, -2]).collect();
                assert!(with.contains(&[3, y, -2]), "{heights:?}, level {level}: tile {y} not with itself in {with:?}");
                for &other in &with {
                    assert_eq!(
                        made_with(&world, level, other).collect::<Vec<_>>(),
                        with,
                        "{heights:?}, level {level}: tiles {y} and {}",
                        other[1]
                    );
                }
            }
        }
    }
}
