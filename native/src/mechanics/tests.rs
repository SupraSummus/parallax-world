use super::*;
use lattice::GRID_LEVELS;

/** Ground under y = 0; two posts of wood half a metre square and 6 m high, 5 m apart; leaves about the first's top. */
pub fn grove() -> worldgen::World {
    use worldgen::generator::{Field, Generator, KindDef, Layer, Op};
    let kinds = vec![
        KindDef { name: "ground", kind_type: 10, colors: &["#806040"], walk_through: false, glows: false, medium: false },
        KindDef { name: "wood", kind_type: 4, colors: &["#604020"], walk_through: false, glows: false, medium: false },
        KindDef { name: "leaves", kind_type: 5, colors: &["#40a040"], walk_through: true, glows: false, medium: false },
    ];
    let field = Field::at("grove", 0.0, Op::Fill, |x, y, z| {
        let post = |x0: i64| (x0..x0 + 4).contains(&x) && (0..4).contains(&z) && (0..48).contains(&y);
        let leaves = (x - 2).pow(2) + (y - 52).pow(2) + (z - 2).pow(2) <= 100;
        match () {
            _ if y < 0 => Some((0, None)),
            _ if post(0) || post(40) => Some((1, None)),
            _ if leaves => Some((2, None)),
            _ => None,
        }
    });
    let generator = Generator { kinds, seed: 1, layers: vec![Layer::Field(field)] };
    worldgen::World { generator, spawn: [0; 3], heights: Some((-64, 128)), points: Vec::new(), edits: Default::default() }
}

/**
 * How long what a cut sets moving is followed, s: long enough for a post
 * to settle, and a tree of the forest to fall, not to land, 12 m lower
 * (docs/todo.md, "A tree of the forest stands on what bears nothing").
 */
const SECONDS: f64 = 2.5;

/**
 * Cuts `sites` of `world`, as a stroke does, and simulates what that sets
 * moving till it is asleep, or SECONDS: what each site whose matter
 * changed holds then (not where only what holds on did), and what was
 * found.
 */
fn cut(world: &Arc<worldgen::World>, sites: Vec<[i64; 3]>) -> (FastMap<[i64; 3], Held>, String) {
    world.edits.change(sites.iter().map(|&s| (s, (Held::default(), 0))));
    let mut was = View::new(world, &world.edits.sites());
    let (mut changed, mut found) = (FastMap::default(), String::new());
    let mut tell = |told| match told {
        Told::Frame(_, changes) => changed.extend(changes),
        Told::Done(_, f) => found = f,
        Told::Start => {}
    };
    let mut field = Field::new(world.clone());
    field.cut(sites, &mut tell);
    while field.matter.time() < SECONDS && field.step(&mut tell) {}
    world.edits.change(changed.iter().map(|(&s, &h)| (s, h)));
    (changed.into_iter().filter(|&(s, (held, _))| was.held(s) != held).map(|(s, (held, _))| (s, held)).collect(), found)
}

/**
 * As `cut`, simulated by flow/ in mechanics/' place, for `seconds` at
 * most: flow's matter sleeps a horizon after it lies still, or when the
 * host follows it no longer.
 */
fn flows(world: &Arc<worldgen::World>, sites: Vec<[i64; 3]>, seconds: f64) -> (FastMap<[i64; 3], Held>, String) {
    world.edits.change(sites.iter().map(|&s| (s, (Held::default(), 0))));
    let mut was = View::new(world, &world.edits.sites());
    let (mut changed, mut found, time) = (FastMap::default(), String::new(), std::cell::Cell::new(0.0));
    let mut tell = |told| match told {
        Told::Frame(t, changes) => {
            time.set(t);
            changed.extend(changes);
        }
        Told::Done(_, f) => found = f,
        Told::Start => {}
    };
    let mut field = flow::Flow::new(world.clone());
    field.cut(sites, &mut tell);
    while time.get() < seconds && field.step(&mut tell) {}
    world.edits.change(changed.iter().map(|(&s, &h)| (s, h)));
    (changed.into_iter().filter(|&(s, (held, _))| was.held(s) != held).map(|(s, (held, _))| (s, held)).collect(), found)
}

/** What cuts sites of a world and simulates what that sets moving, as `cut` does. */
type Cuts = dyn Fn(&Arc<worldgen::World>, Vec<[i64; 3]>) -> (FastMap<[i64; 3], Held>, String);

/** Each of the tests named, as mechanics/ simulates it, and as flow/ does in its place, till all is asleep. */
macro_rules! by_both {
    ($($name:ident),*) => {
        mod by_mechanics {
            $(#[test]
            fn $name() {
                super::$name(&super::cut);
            })*
        }
        mod by_flow {
            $(#[test]
            fn $name() {
                super::$name(&|world, sites| super::flows(world, sites, f64::INFINITY));
            })*
        }
    };
}
by_both!(
    a_post_cut_through_drops_down_its_kerf_and_stands_its_leaves_with_it,
    a_post_dropped_onto_its_stump_does_not_hold_on_to_it_when_both_move,
    a_post_cut_twice_drops_both_kerfs,
    a_post_nicked_stands,
    a_cut_while_another_moves_wakes_into_what_is_awake
);

#[test]
fn a_tree_of_the_forest_falls_towards_its_notch_by_mechanics() {
    a_tree_of_the_forest_notched_and_cut_through_falls_towards_the_notch(&cut);
}

#[test]
fn a_tree_of_the_forest_falls_towards_its_notch_by_flow() {
    a_tree_of_the_forest_notched_and_cut_through_falls_towards_the_notch(&|world, sites| flows(world, sites, SECONDS));
}

/** What `world` holds at `site` now, edits and all. */
fn now(world: &Arc<worldgen::World>, site: [i64; 3]) -> Kind {
    View::new(world, &world.edits.sites()).kind(site)
}

/** Whether `world`'s site `[x, y, z]` and the one over it are joined now: each holds on across the face between them, +y and −y. */
fn joined_over(world: &Arc<worldgen::World>, [x, y, z]: [i64; 3]) -> bool {
    let edits = world.edits.sites();
    worldgen::edits::holds(&edits, [x, y, z]) & (1 << 3) != 0 && worldgen::edits::holds(&edits, [x, y + 1, z]) & (1 << 2) != 0
}

fn layer(y: i64) -> impl Iterator<Item = [i64; 3]> {
    (0..16).map(move |i| [i % 4, y, i / 4])
}

fn a_post_cut_through_drops_down_its_kerf_and_stands_its_leaves_with_it(cut: &Cuts) {
    let world = Arc::new(grove());
    let (changed, found) = cut(&world, layer(8).collect());
    let column = |s: &[i64; 3]| (0..4).contains(&s[0]) && (0..4).contains(&s[2]);
    assert!((8..48).all(|y| (y == 47) != (now(&world, [1, y, 1]) == Kind::Bearing)), "a site lower, upright: {found}");
    assert!(changed.keys().any(|s| !column(s) && s[1] > 40), "its leaves moved with it");
    assert!(changed.keys().all(|s| s[0] < 20), "nothing of the other post");
}

/**
 * A post dropped onto its stump only stands on it: cut under them both,
 * they drop down the kerf together, the stump holding on to itself, and
 * not to the post.
 */
fn a_post_dropped_onto_its_stump_does_not_hold_on_to_it_when_both_move(cut: &Cuts) {
    let world = Arc::new(grove());
    cut(&world, layer(8).collect());
    let (_, found) = cut(&world, layer(4).collect());
    assert!((4..46).all(|y| now(&world, [1, y, 1]) == Kind::Bearing), "both a site lower: {found}");
    assert!(joined_over(&world, [1, 5, 1]), "the stump whole: {found}");
    assert!(!joined_over(&world, [1, 6, 1]), "on it, the post apart: {found}");
}

fn a_post_cut_twice_drops_both_kerfs(cut: &Cuts) {
    let world = Arc::new(grove());
    let (_, found) = cut(&world, layer(8).chain(layer(24)).collect());
    assert!((8..48).all(|y| (y >= 46) != (now(&world, [1, y, 1]) == Kind::Bearing)), "{found}");
}

fn a_post_nicked_stands(cut: &Cuts) {
    let world = Arc::new(grove());
    let (changed, found) = cut(&world, vec![[0, 8, 0], [1, 8, 0]]);
    assert!(changed.is_empty(), "{found}");
}

/**
 * Loose matter yields to what bears: a post's crown carried down beside
 * its stump is crushed where it would lie on the stump or the ground,
 * and carried back up leaves them whole.
 */
#[test]
fn leaves_carried_onto_what_bears_are_crushed_and_leave_it_whole() {
    let world = Arc::new(grove());
    let mut field = Field::new(world.clone());
    field.cut(layer(8).collect(), &mut |_| {});
    let crown = (0..field.matter.cells.len()).max_by_key(|&i| field.matter.cells[i].what.loose.len()).expect("cells");
    let (site, leaves) = (field.matter.cells[crown].site, field.matter.cells[crown].what.loose.len());
    let around = (-16..20).flat_map(|x| (-16..20).flat_map(move |z| (-8..64).map(move |y| [x, y, z])));
    let bore: Vec<[i64; 3]> = around.filter(|&s| field.view.kind(s) == Kind::Bearing).collect();
    for to in [[-1, 0, -1], site] {
        field.matter.cells[crown].site = to;
        field.show(&mut []);
    }
    let lost = bore.iter().filter(|&&s| field.view.kind(s) != Kind::Bearing).count();
    assert_eq!(lost, 0, "of {} sites that bore", bore.len());
    assert!(field.matter.cells[crown].what.loose.len() < leaves, "crushed where it lay on what bears");
}

/**
 * A tree of the forest, notched 0.75 m over its foot on the side it
 * leans to, then cut through under the notch, falls towards it, its
 * leaves with it, at every level: none left where it stood. Cut flat
 * through, its weight over its stump, it would stand on it, as a tree does.
 */
fn a_tree_of_the_forest_notched_and_cut_through_falls_towards_the_notch(cut: &Cuts) {
    let world = Arc::new((worlds::by_name("forest").expect("forest").make)(12345));
    let mut voxels = View::new(&world, &world.edits.sites());
    // The nearest trunk to the spawn: bearing 3 m high and more, with none half a metre to its side.
    let [x0, y0, z0] = world.spawn;
    let foot = (0..80)
        .flat_map(|r: i64| (-r..=r).flat_map(move |dx| (-r..=r).map(move |dz| [dx, dz])).filter(move |d| d[0].abs().max(d[1].abs()) == r))
        .find_map(|[dx, dz]| {
            let (x, z) = (x0 + dx, z0 + dz);
            let top = (y0 - 200..y0 + 40).rev().find(|&y| voxels.kind([x, y, z]) == Kind::Bearing)?;
            let foot = (top - 200..=top).rev().find(|&y| voxels.kind([x, y, z]) != Kind::Bearing)? + 1;
            (top - foot > 24 && voxels.kind([x + 6, foot + 10, z]) != Kind::Bearing).then_some([x, foot, z])
        })
        .expect("a tree near the spawn");
    let y = foot[1] + m(0.75);
    let trunk = |y: i64, voxels: &mut View| -> Vec<[i64; 3]> {
        let layer = (-8..=8).flat_map(|dx| (-8..=8).map(move |dz| [foot[0] + dx, y, foot[2] + dz]));
        layer.filter(|&s| voxels.kind(s) == Kind::Bearing).collect()
    };
    let low = trunk(y, &mut voxels);
    let middle = |sites: &[[i64; 3]]| [0, 2].map(|k| sites.iter().map(|s| s[k] as f64).sum::<f64>() / sites.len() as f64);
    let foot_middle = middle(&low);
    // The way it leans: where its trunk is 4 m up.
    let up = middle(&trunk(y + m(4.0), &mut voxels));
    let (dx, dz) = (up[0] - foot_middle[0], up[1] - foot_middle[1]);
    let length = (dx * dx + dz * dz).sqrt().max(1e-9);
    let lean = |s: &[i64; 3]| ((s[0] as f64 - foot_middle[0]) * dx + (s[2] as f64 - foot_middle[1]) * dz) / length;
    let across = low.iter().map(lean).fold(f64::NEG_INFINITY, f64::max) - low.iter().map(lean).fold(f64::INFINITY, f64::min);
    // The notch: two thirds of the trunk on the side it leans to, half a metre high, over the cut.
    let notch: Vec<[i64; 3]> = (y + 1..=y + 4).flat_map(|y| trunk(y, &mut voxels)).filter(|s| lean(s) > -across / 6.0).collect();
    let (changed, found) = cut(&world, notch);
    assert!(changed.is_empty(), "notched, it stands: {found}");
    // Cut through under it, two sites high, as a stroke cuts at least.
    let (changed, found) = cut(&world, low.iter().flat_map(|&[x, y, z]| [[x, y, z], [x, y - 1, z]]).collect());
    // What bore and is gone, and what bears where nothing was: the tree as it stood, and as it lies.
    let (mut left, mut came) = (Vec::new(), Vec::new());
    for (&s, h) in &changed {
        match (voxels.kind(s), kind(h)) {
            (Kind::Bearing, Kind::Empty) => left.push(s),
            (Kind::Empty, Kind::Bearing) => came.push(s),
            _ => {}
        }
    }
    assert!(came.len() > 500, "{found}");
    assert!(changed.iter().any(|(_, h)| kind(h) == Kind::Loose), "its leaves with it: {found}");
    let top = |sites: &[[i64; 3]]| sites.iter().map(|s| s[1]).max();
    assert!(top(&came) < top(&left), "lower than it stood: {found}");
    let mean = |sites: &[[i64; 3]]| sites.iter().map(lean).sum::<f64>() / sites.len() as f64;
    assert!(mean(&came) > mean(&left) + 8.0, "towards the notch: {} to {}; {found}", mean(&left), mean(&came));
    // Every level draws nothing where level 0 holds nothing now: no leaves left in the air where it stood.
    let mut drawn = View::new(&world, &world.edits.sites());
    let mut tiles: FastMap<(u32, [i64; 3]), VoxelGrid> = FastMap::default();
    for level in 1..GRID_LEVELS as u32 {
        let (s, coarse): (i64, FastSet<[i64; 3]>) = (1 << level, changed.keys().map(|z| z.map(|v| v >> level)).collect());
        let mut empty = |p: [i64; 3]| {
            (0..s * s * s).all(|k| drawn.kind([p[0] * s + k % s, p[1] * s + k / s % s, p[2] * s + k / (s * s)]) == Kind::Empty)
        };
        for p in coarse.into_iter().filter(|&p| empty(p)) {
            let key = p.map(|v| v.div_euclid(TILE));
            let tile = tiles.entry((level, key)).or_insert_with(|| sites_as(&world, level, key, &world.edits.sites()));
            assert_eq!(kind(&tile.held(p[0], p[1], p[2])), Kind::Empty, "level {level}, site {p:?}: {found}");
        }
    }
}

/**
 * The world is one lattice, a part of it awake: a cut while what another
 * set moving is still awake wakes into it, and both come to rest as one
 * motion, each post a site lower.
 */
fn a_cut_while_another_moves_wakes_into_what_is_awake(cut: &Cuts) {
    let world = Arc::new(grove());
    let other: Vec<[i64; 3]> = layer(8).map(|[x, y, z]| [x + 40, y, z]).collect();
    world.edits.change(layer(8).chain(other.iter().copied()).map(|s| (s, (Held::default(), 0))));
    // By what `cut` is simulated by: it finds something of its own.
    let by_flow = cut(&Arc::new(grove()), Vec::new()).1.starts_with("flow");
    let mut field: Box<dyn Moves> = if by_flow { Box::new(flow::Flow::new(world.clone())) } else { Box::new(Field::new(world.clone())) };
    let (mut starts, mut cuts, mut changed) = (0, 0, FastMap::default());
    {
        let mut tell = |told| match told {
            Told::Start => starts += 1,
            Told::Frame(_, changes) => changed.extend(changes),
            Told::Done(done, _) => cuts += done,
        };
        field.cut(layer(8).collect(), &mut tell);
        for _ in 0..5 {
            assert!(field.step(&mut tell), "the first still falls");
        }
        field.cut(other, &mut tell);
        while field.step(&mut tell) {}
    }
    assert_eq!((starts, cuts), (1, 2), "one motion, both cuts done");
    world.edits.change(changed);
    for x in [1, 41] {
        assert!((8..48).all(|y| (y == 47) != (now(&world, [x, y, 1]) == Kind::Bearing)), "post at x = {x} a site lower");
    }
}
