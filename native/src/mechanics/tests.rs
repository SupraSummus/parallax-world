use super::*;
use lattice::GRID_LEVELS;

/**
 * Ground under y = 0; two posts of wood half a metre square and 6 m high,
 * 5 m apart; leaves about the first's top; 5 m on, a post 1 m square
 * and 8 m high; and 5 m to the first's side, a post with an arm out of its
 * side, whose end droops lower than its foot.
 */
pub fn grove() -> worldgen::World {
    use worldgen::generator::{Field, Generator, KindDef, Layer, Op};
    let kinds = vec![
        KindDef { name: "ground", kind_type: 10, colors: &["#806040"], walk_through: false, glows: false, medium: false },
        KindDef { name: "wood", kind_type: 4, colors: &["#604020"], walk_through: false, glows: false, medium: false },
        KindDef { name: "leaves", kind_type: 5, colors: &["#40a040"], walk_through: true, glows: false, medium: false },
    ];
    let field = Field::at("grove", 0.0, Op::Fill, |x, y, z| {
        let post = |x0: i64| (x0..x0 + 4).contains(&x) && (0..4).contains(&z) && (0..48).contains(&y);
        let thick = (80..88).contains(&x) && (0..8).contains(&z) && (0..64).contains(&y);
        let armed = (0..4).contains(&x) && (40..44).contains(&z) && (0..48).contains(&y);
        let arm =
            (41..43).contains(&z) && ((4..12).contains(&x) && (30..32).contains(&y) || (10..12).contains(&x) && (20..30).contains(&y));
        let leaves = (x - 2).pow(2) + (y - 52).pow(2) + (z - 2).pow(2) <= 100;
        match () {
            _ if y < 0 => Some((0, None)),
            _ if post(0) || post(40) || thick || armed || arm => Some((1, None)),
            _ if leaves => Some((2, None)),
            _ => None,
        }
    });
    let generator = Generator { kinds, seed: 1, layers: vec![Layer::Field(field)] };
    worldgen::World { generator, spawn: [0; 3], heights: Some((-64, 128)), points: Vec::new(), edits: Default::default() }
}

/**
 * Cuts `sites` of `world`, as a stroke does, and simulates what that sets
 * moving till it lies still, or for `seconds`: what each site but those
 * cut whose matter changed holds then (not where only what holds on did),
 * and what was found. The world is as mechanics told it.
 */
fn cut(world: &Arc<worldgen::World>, sites: Vec<[i64; 3]>, seconds: f64) -> (FastMap<[i64; 3], Held>, String) {
    let mut was = View::new(world, &world.edits.sites());
    let cut: FastSet<[i64; 3]> = sites.iter().copied().collect();
    let (mut changed, mut found, time) = (FastMap::default(), String::new(), std::cell::Cell::new(0.0));
    let mut tell = |told| match told {
        Told::Frame(t, _, changes) => {
            time.set(t);
            changed.extend(changes);
        }
        Told::Done(_, f) => found = f,
        Told::Start => {}
    };
    let mut field = Field::new(world.clone());
    field.cut(sites, &mut tell);
    while time.get() < seconds && field.step(&mut tell) {}
    world.edits.change(changed.iter().map(|(&s, &h)| (s, h)));
    let changed = changed.into_iter().filter(|&(s, (held, _))| !cut.contains(&s) && was.held(s) != held);
    (changed.map(|(s, (held, _))| (s, held)).collect(), found)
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

#[test]
fn a_post_cut_through_drops_down_its_kerf_and_stands_its_leaves_with_it() {
    let world = Arc::new(grove());
    let (changed, found) = cut(&world, layer(8).collect(), f64::INFINITY);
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
#[test]
fn a_post_dropped_onto_its_stump_does_not_hold_on_to_it_when_both_move() {
    let world = Arc::new(grove());
    cut(&world, layer(8).collect(), f64::INFINITY);
    let (_, found) = cut(&world, layer(4).collect(), f64::INFINITY);
    assert!((4..46).all(|y| now(&world, [1, y, 1]) == Kind::Bearing), "both a site lower: {found}");
    assert!(joined_over(&world, [1, 5, 1]), "the stump whole: {found}");
    assert!(!joined_over(&world, [1, 6, 1]), "on it, the post apart: {found}");
}

#[test]
fn a_post_cut_twice_drops_both_kerfs() {
    let world = Arc::new(grove());
    let (_, found) = cut(&world, layer(8).chain(layer(24)).collect(), f64::INFINITY);
    assert!((8..48).all(|y| (y >= 46) != (now(&world, [1, y, 1]) == Kind::Bearing)), "{found}");
}

#[test]
fn a_post_nicked_stands() {
    let world = Arc::new(grove());
    let (changed, found) = cut(&world, vec![[0, 8, 0], [1, 8, 0]], f64::INFINITY);
    assert!(changed.is_empty(), "{found}");
}

/**
 * What a cut frees falls, all of it: an arm cut at its foot, and
 * its end with it, which droops lower than the cut, and lands on the
 * ground first; the post it was an arm of stands. Lying turned, its
 * elbow may show a site more (docs/todo.md, "Mechanics").
 */
#[test]
fn an_arm_cut_at_its_foot_falls_with_its_end_that_droops_lower() {
    let world = Arc::new(grove());
    let foot = (0..8).map(|i| [4 + i % 2, 30 + i / 2 % 2, 41 + i / 4]).collect();
    let (changed, found) = cut(&world, foot, f64::INFINITY);
    let lies: Vec<[i64; 3]> = changed.iter().filter(|(_, h)| kind(h) == Kind::Bearing).map(|(&s, _)| s).collect();
    assert!((64..=66).contains(&lies.len()) && lies.iter().all(|s| s[1] < 12 && s[0] >= 4), "{} sites, {lies:?}: {found}", lies.len());
    assert!(now(&world, [11, 25, 41]) == Kind::Empty && now(&world, [1, 30, 41]) == Kind::Bearing, "{found}");
}

/** A layer of the grove's thick post, from `x` on. */
fn slab(y: i64, x: i64) -> impl Iterator<Item = [i64; 3]> {
    (0..64).map(move |i| [80 + i % 8, y, i / 8]).filter(move |s| s[0] >= x)
}

/**
 * A post of more sites than flow steps at level 0 is stepped a level
 * coarser, cubes of two sites, and shown at level 0 all the same: cut
 * through three sites high, its kerf ending within the stump's cube,
 * it drops down the whole of it, each site of it: the trunk sinks into
 * that half empty cube as far as any two may, and the fifth of a site
 * left between them shows as none.
 */
#[test]
fn a_thick_post_cut_through_is_stepped_a_level_coarser_and_shown_site_by_site() {
    let world = Arc::new(grove());
    let (_, found) = cut(&world, (9..12).flat_map(|y| slab(y, 80)).collect(), f64::INFINITY);
    assert!(found.contains("level 1"), "{found}");
    for site in (8..64).flat_map(|y| slab(y, 80)) {
        assert_eq!(now(&world, site) == Kind::Bearing, site[1] < 61, "at {site:?}: {found}");
    }
}

/**
 * Notched and cut through under the notch, it falls towards the notch
 * and lies on the ground, whole: as many sites of it as stood, none far
 * over the ground.
 */
#[test]
fn a_thick_post_notched_and_cut_through_falls_and_lies_whole() {
    let world = Arc::new(grove());
    let (changed, found) = cut(&world, (10..14).flat_map(|y| slab(y, 82)).collect(), f64::INFINITY);
    assert!(changed.is_empty(), "notched, it stands: {found}");
    let (changed, found) = cut(&world, slab(8, 80).chain(slab(9, 80)).collect(), f64::INFINITY);
    let lies: Vec<[i64; 3]> = changed.iter().filter(|(_, h)| kind(h) == Kind::Bearing).map(|(&s, _)| s).collect();
    let stood = 54 * 64 - 4 * 48;
    assert!(
        found.contains("level 1") && (lies.len() as f64 / f64::from(stood) - 1.0).abs() < 0.05,
        "{} of {stood} sites: {found}",
        lies.len()
    );
    let (far, high) = (lies.iter().map(|s| s[0]).max().expect("a site"), lies.iter().map(|s| s[1]).max().expect("a site"));
    assert!(far > 120 && high < 14, "as far as x = {far}, as high as {high}: {found}");
}

/**
 * A tree of the forest, the `nth` nearest to the spawn, notched 0.75 m
 * over its foot on the side it leans to, stands on what is left; cut
 * under the notch then, all but the site of its trunk the most towards
 * the notch, it breaks that, falls towards the notch and lies on the
 * ground, whole, its leaves with it, at every level: none left where it
 * stood. Cut flat through, its weight over its stump, it would stand on
 * it, as a tree does.
 */
fn fell(nth: usize) {
    let world = Arc::new((worlds::by_name("forest").expect("forest").make)(12345));
    let mut voxels = View::new(&world, &world.edits.sites());
    // A trunk near the spawn: bearing 3 m high and more, with none half a metre to its side.
    let [x0, y0, z0] = world.spawn;
    let foot = (0..80)
        .flat_map(|r: i64| (-r..=r).flat_map(move |dx| (-r..=r).map(move |dz| [dx, dz])).filter(move |d| d[0].abs().max(d[1].abs()) == r))
        .filter_map(|[dx, dz]| {
            let (x, z) = (x0 + dx, z0 + dz);
            let top = (y0 - 200..y0 + 40).rev().find(|&y| voxels.kind([x, y, z]) == Kind::Bearing)?;
            let foot = (top - 200..=top).rev().find(|&y| voxels.kind([x, y, z]) != Kind::Bearing)? + 1;
            (top - foot > 24 && voxels.kind([x + 6, foot + 10, z]) != Kind::Bearing).then_some([x, foot, z])
        })
        .nth(nth)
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
    let (changed, found) = cut(&world, notch, f64::INFINITY);
    assert!(changed.is_empty(), "notched, it stands: {found}");
    // Cut under it, two sites high, as a stroke cuts at least: all but the site the most towards the notch.
    let hinge = *low.iter().max_by(|a, b| lean(a).total_cmp(&lean(b))).expect("a trunk");
    let back = low.iter().filter(|&&s| s != hinge).flat_map(|&[x, y, z]| [[x, y, z], [x, y - 1, z]]);
    let (changed, found) = cut(&world, back.collect(), f64::INFINITY);
    // What bore and is gone, and what bears where nothing bore: the tree as it stood, and as it lies, in leaves or not.
    let (mut left, mut came) = (Vec::new(), Vec::new());
    for (&s, h) in &changed {
        match (voxels.kind(s), kind(h)) {
            (Kind::Bearing, Kind::Empty) => left.push(s),
            (Kind::Empty | Kind::Loose, Kind::Bearing) => came.push(s),
            _ => {}
        }
    }
    assert!(came.len().abs_diff(left.len()) * 50 < left.len(), "whole: {} sites of {}; {found}", came.len(), left.len());
    assert!(changed.iter().any(|(_, h)| kind(h) == Kind::Loose), "its leaves with it: {found}");
    let top = |sites: &[[i64; 3]]| sites.iter().map(|s| s[1]).max();
    assert!(top(&came) < Some(foot[1] + m(3.0)), "on the ground: as high as {:?}, its foot at {}; {found}", top(&came), foot[1]);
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

#[test]
fn a_tree_of_the_forest_notched_and_cut_but_for_a_hinge_breaks_it_and_falls_towards_the_notch() {
    fell(0);
}

/** The next: once flung off its stump as it fell, and broken up. */
#[test]
fn another_tree_of_the_forest_so_felled_lies_whole_on_the_ground() {
    fell(1);
}

/**
 * The world is one lattice, a part of it awake: a cut while what another
 * set moving is still awake wakes into it, and both come to rest as one
 * motion, each post a site lower. The second post is cut in two strokes:
 * nicked, it stands, and cut through then, it is free.
 */
#[test]
fn a_cut_while_another_moves_wakes_into_what_is_awake() {
    let world = Arc::new(grove());
    let (nick, rest): (Vec<[i64; 3]>, Vec<[i64; 3]>) = layer(8).map(|[x, y, z]| [x + 40, y, z]).partition(|s| s[2] == 0);
    let strokes = [layer(8).collect(), nick, rest];
    let mut field = Field::new(world.clone());
    let (mut starts, mut cuts, mut changed) = (0, 0, FastMap::default());
    {
        let mut tell = |told| match told {
            Told::Start => starts += 1,
            Told::Frame(_, _, changes) => changed.extend(changes),
            Told::Done(done, _) => cuts += done,
        };
        for stroke in &strokes {
            field.cut(stroke.clone(), &mut tell);
            for _ in 0..5 {
                assert!(field.step(&mut tell), "the first still falls");
            }
        }
        while field.step(&mut tell) {}
    }
    assert_eq!((starts, cuts), (1, 3), "one motion, all its cuts done");
    world.edits.change(strokes.concat().into_iter().map(|s| (s, (Held::default(), 0))).chain(changed));
    for x in [1, 41] {
        assert!((8..48).all(|y| (y == 47) != (now(&world, [x, y, 1]) == Kind::Bearing)), "post at x = {x} a site lower");
    }
}

/**
 * What is cut while it moves stays cut: the world, as mechanics tells it,
 * holds what mechanics holds. The grove's first post, cut through, drops
 * down its kerf; its top is cut as the world shows it then: as it wakes,
 * and as it falls, between two things told (EVERY is six steps).
 */
#[test]
fn what_is_cut_while_it_moves_stays_cut() {
    for steps in [0, 9] {
        let world = Arc::new(grove());
        let mut field = Field::new(world.clone());
        let mut tell = |t| {
            if let Told::Frame(_, _, changes) = t {
                world.edits.change(changes);
            }
        };
        field.cut(layer(8).collect(), &mut tell);
        for _ in 0..steps {
            field.step(&mut tell);
        }
        let mut shown = View::new(&world, &world.edits.sites());
        let top: Vec<[i64; 3]> = (40..48).flat_map(layer).filter(|&s| shown.kind(s) == Kind::Bearing).collect();
        field.cut(top, &mut tell);
        while field.step(&mut tell) {}
        let mut world_now = View::new(&world, &world.edits.sites());
        for s in (0..56).flat_map(|y| around([2, y, 2], 2)) {
            assert_eq!(kind(&world_now.held(s)), field.view.kind(s), "at {s:?}, cut {steps} steps in");
        }
    }
}
