use super::*;
use lattice::GRID_LEVELS;

/**
 * Ground of soil under y = 0; two posts of wood half a metre square and 6 m high,
 * 5 m apart; leaves about the first's top; 5 m on, a post 1 m square
 * and 8 m high; and 5 m to the first's side, a post with an arm out of its
 * side, whose end droops lower than its foot.
 */
pub fn grove() -> worldgen::World {
    use worldgen::generator::{Field, Generator, KindDef, Layer, Op, SOIL, WOOD};
    let kinds = vec![
        KindDef { name: "ground", kind_type: 10, colors: &["#806040"], walk_through: false, glows: false, medium: false, material: SOIL },
        KindDef { name: "wood", kind_type: 4, colors: &["#604020"], walk_through: false, glows: false, medium: false, material: WOOD },
        KindDef { name: "leaves", kind_type: 5, colors: &["#40a040"], walk_through: true, glows: false, medium: false, material: WOOD },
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

/** The grove, and mechanics in it. */
fn grove_field() -> Field {
    Field::new(Arc::new(grove()))
}

/**
 * Cuts `sites` of `field`'s world, as a stroke does, and has it simulate
 * what that sets moving till it lies still, or for `seconds`: what each
 * site but those cut that shows other matter holds then, and what was
 * found. The world is as mechanics told it.
 */
fn cut(field: &mut Field, sites: Vec<[i64; 3]>, seconds: f64) -> (FastMap<[i64; 3], Held>, String) {
    let world = field.view.made.world().clone();
    let mut was = View::new(&world, &world.edits.sites());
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
    field.strike(Job::Cut(sites), &mut tell);
    while time.get() < seconds && field.step(&mut tell) {}
    world.edits.change(changed.iter().map(|(&s, &h)| (s, h)));
    (changed.into_iter().filter(|&(s, held)| !cut.contains(&s) && was.held(s) != held).collect(), found)
}

/** What `field`'s world holds at `site` now, as it was told: edits and all. */
fn now(field: &Field, site: [i64; 3]) -> Kind {
    let world = field.view.made.world();
    View::new(world, &world.edits.sites()).kind(site)
}

/** The sites where what fell is drawn: matter's of rest spaces of its own. */
fn lying(field: &Field) -> Vec<[i64; 3]> {
    let fell = |drawn: &Drawn| drawn.leaf.is_none() && field.sites[&drawn.of].space != 0;
    field.picture.iter().filter(|(_, drawn)| fell(drawn)).map(|(&s, _)| s).collect()
}

/** What fell: how many bodies of rest spaces of their own, and how many sites they are of. */
fn fallen(field: &Field) -> (usize, usize) {
    let own = |body: &&Body| field.sites[&body.sites[0]].space != 0;
    (field.bodies.values().filter(own).count(), field.sites.values().filter(|site| site.space != 0).count())
}

/** A voxel of matter's is of what the world made its sites of, at whatever level: the grove's ground soil, its posts wood. */
#[test]
fn a_voxel_of_matters_is_of_what_the_world_made_its_sites_of() {
    use matter::{SOIL, WOOD};
    let mut field = grove_field();
    for level in 0..3 {
        field.level = level;
        let mut of = |c: [i64; 3]| field.voxel(c, false).map(|voxel| voxel.of);
        assert_eq!([of([0, -1, 0]), of([0, 0, 0]), of([8, 8, 8])], [Some(SOIL), Some(WOOD), None], "level {level}");
    }
}

fn layer(y: i64) -> impl Iterator<Item = [i64; 3]> {
    (0..16).map(move |i| [i % 4, y, i / 4])
}

#[test]
fn a_post_cut_through_drops_down_its_kerf_and_stands_its_leaves_with_it() {
    let mut field = grove_field();
    let (changed, found) = cut(&mut field, layer(8).collect(), f64::INFINITY);
    let column = |s: &[i64; 3]| (0..4).contains(&s[0]) && (0..4).contains(&s[2]);
    assert!((8..48).all(|y| (y == 47) != (now(&field, [1, y, 1]) == Kind::Bearing)), "a site lower, upright: {found}");
    assert!(changed.keys().any(|s| !column(s) && s[1] > 40), "its leaves moved with it");
    assert!(changed.keys().all(|s| s[0] < 20), "nothing of the other post");
}

/**
 * A post dropped onto its stump only stands on it: cut under them both,
 * they drop down the kerf together, and lie as two bodies, the post and
 * what was cut off the stump, of all their sites.
 */
#[test]
fn a_post_dropped_onto_its_stump_does_not_hold_on_to_it_when_both_move() {
    let mut field = grove_field();
    cut(&mut field, layer(8).collect(), f64::INFINITY);
    let (_, found) = cut(&mut field, layer(4).collect(), f64::INFINITY);
    assert!((4..46).all(|y| now(&field, [1, y, 1]) == Kind::Bearing), "both a site lower: {found}");
    assert_eq!(fallen(&field), (2, (3 + 39) * 16), "the post and the stump's top, each one body: {found}");
}

#[test]
fn a_post_cut_twice_drops_both_kerfs() {
    let mut field = grove_field();
    let (_, found) = cut(&mut field, layer(8).chain(layer(24)).collect(), f64::INFINITY);
    assert!((8..48).all(|y| (y >= 46) != (now(&field, [1, y, 1]) == Kind::Bearing)), "{found}");
}

/** What a nick wakes holds on to the post, and sleeps holding on to it: nicked again there, it stands still. */
#[test]
fn a_post_nicked_stands_and_nicked_again() {
    let mut field = grove_field();
    for nick in [vec![[0, 8, 0], [1, 8, 0]], vec![[2, 8, 0], [0, 8, 1]]] {
        let (changed, found) = cut(&mut field, nick, f64::INFINITY);
        assert!(changed.is_empty() && fallen(&field) == (0, 0), "{found}");
    }
}

/**
 * What a cut frees falls, all of it: an arm cut at its foot, and
 * its end with it, which droops lower than the cut, and lands on the
 * ground first; the post it was an arm of stands. Lying turned, its
 * elbow may show a site more (docs/todo.md, "Mechanics").
 */
#[test]
fn an_arm_cut_at_its_foot_falls_with_its_end_that_droops_lower() {
    let mut field = grove_field();
    let foot = (0..8).map(|i| [4 + i % 2, 30 + i / 2 % 2, 41 + i / 4]).collect();
    let (changed, found) = cut(&mut field, foot, f64::INFINITY);
    let lies: Vec<[i64; 3]> = changed.iter().filter(|(_, h)| kind(h) == Kind::Bearing).map(|(&s, _)| s).collect();
    assert!((64..=66).contains(&lies.len()) && lies.iter().all(|s| s[1] < 12 && s[0] >= 4), "{} sites, {lies:?}: {found}", lies.len());
    assert!(now(&field, [11, 25, 41]) == Kind::Empty && now(&field, [1, 30, 41]) == Kind::Bearing, "{found}");
}

/**
 * What fell is matter's as it lies, site for site: the arm, cut at its
 * foot and fallen, is one body of as many sites as it was, where the
 * world showed a site more or fewer of it turned; cut again at its end,
 * where it lies, it wakes as it lay, and is one body still, a site less,
 * lying where it did.
 */
#[test]
fn what_fell_wakes_again_as_it_lay() {
    let mut field = grove_field();
    let foot = (0..8).map(|i| [4 + i % 2, 30 + i / 2 % 2, 41 + i / 4]).collect();
    let (_, found) = cut(&mut field, foot, f64::INFINITY);
    assert_eq!(fallen(&field), (1, 64), "{found}");
    let lay: FastSet<[i64; 3]> = lying(&field).into_iter().collect();
    let end = *lay.iter().max().expect("a site shown");
    let (_, found) = cut(&mut field, vec![end], f64::INFINITY);
    assert_eq!(fallen(&field), (1, 63), "{found}");
    let lies: FastSet<[i64; 3]> = lying(&field).into_iter().collect();
    assert!(lay.symmetric_difference(&lies).count() <= 3, "it lay at {lay:?}, lies at {lies:?}: {found}");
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
    let mut field = grove_field();
    let (_, found) = cut(&mut field, (9..12).flat_map(|y| slab(y, 80)).collect(), f64::INFINITY);
    assert!(found.contains("level 1"), "{found}");
    for site in (8..64).flat_map(|y| slab(y, 80)) {
        assert_eq!(now(&field, site) == Kind::Bearing, site[1] < 61, "at {site:?}: {found}");
    }
}

/**
 * Notched and cut through under the notch, it falls towards the notch
 * and lies on the ground, whole: as many sites of it as stood, none far
 * over the ground.
 */
#[test]
fn a_thick_post_notched_and_cut_through_falls_and_lies_whole() {
    let mut field = grove_field();
    let (changed, found) = cut(&mut field, (10..14).flat_map(|y| slab(y, 82)).collect(), f64::INFINITY);
    assert!(changed.is_empty(), "notched, it stands: {found}");
    let (changed, found) = cut(&mut field, slab(8, 80).chain(slab(9, 80)).collect(), f64::INFINITY);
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
 * What fell is cut where it lies as what stands is, at whatever level:
 * the thick post, felled, a level coarser, lies whole, each site of it
 * matter's. Sawn through in its middle there, then one half in its
 * middle, it is three bodies, of all its sites but those sawn out. The
 * least, nicked at its end, is few enough sites to be stepped site by
 * site, lying as its cubes left it; and when the half is nicked then,
 * and stepped in cubes again, what lies by it wakes into that as it
 * lies. All of it lies on the ground throughout, where it lay.
 */
#[test]
fn a_thick_post_felled_is_sawn_where_it_lies_and_wakes_at_any_level_as_it_lay() {
    let mut field = grove_field();
    cut(&mut field, (10..14).flat_map(|y| slab(y, 82)).collect(), f64::INFINITY);
    let (_, found) = cut(&mut field, slab(8, 80).chain(slab(9, 80)).collect(), f64::INFINITY);
    let mut sites = 54 * 64 - 4 * 48;
    assert_eq!(fallen(&field), (1, sites), "{found}");
    // Where the least and the most of those of `shown` along x are, and their middle.
    let along = |shown: &[[i64; 3]]| {
        let (low, high) = (shown.iter().map(|s| s[0]).min().expect("a site"), shown.iter().map(|s| s[0]).max().expect("a site"));
        (low, (low + high) / 2, high)
    };
    let lay = lying(&field);
    let (low, middle, high) = along(&lay);
    for (x, bodies, level) in [(middle, 2, "level 1"), ((low + middle) / 2, 3, "level 1"), (low, 3, "level 0"), (high, 3, "level 1")] {
        let saw: Vec<[i64; 3]> = lying(&field).into_iter().filter(|s| (x..x + 2).contains(&s[0])).collect();
        sites -= saw.len();
        let (_, found) = cut(&mut field, saw, f64::INFINITY);
        assert!(found.contains(level), "sawn at x = {x}: {found}");
        assert_eq!(fallen(&field), (bodies, sites), "{found}");
        let lies = lying(&field);
        let top = lies.iter().map(|s| s[1]).max().expect("a site");
        assert!(top < 14 && lies.len().abs_diff(sites) * 50 < sites, "{} sites shown, as high as {top}: {found}", lies.len());
        assert!(
            along(&lies).0.abs_diff(low) <= 4 && along(&lies).2.abs_diff(high) <= 4,
            "from {:?} to {:?}: {found}",
            (low, high),
            along(&lies)
        );
    }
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
    let mut field = Field::new(world.clone());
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
    let (changed, found) = cut(&mut field, notch, f64::INFINITY);
    assert!(changed.is_empty(), "notched, it stands: {found}");
    // Cut under it, two sites high, as a stroke cuts at least: all but the site the most towards the notch.
    let hinge = *low.iter().max_by(|a, b| lean(a).total_cmp(&lean(b))).expect("a trunk");
    let back = low.iter().filter(|&&s| s != hinge).flat_map(|&[x, y, z]| [[x, y, z], [x, y - 1, z]]);
    let (changed, found) = cut(&mut field, back.collect(), f64::INFINITY);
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
    for level in 1..GRID_LEVELS as u32 {
        let mut read = Reader::new(world.clone(), level, world.edits.sites());
        let (s, coarse): (i64, FastSet<[i64; 3]>) = (1 << level, changed.keys().map(|z| z.map(|v| v >> level)).collect());
        let mut empty = |p: [i64; 3]| {
            (0..s * s * s).all(|k| drawn.kind([p[0] * s + k % s, p[1] * s + k / s % s, p[2] * s + k / (s * s)]) == Kind::Empty)
        };
        for p in coarse.into_iter().filter(|&p| empty(p)) {
            assert_eq!(kind(&read.held(p)), Kind::Empty, "level {level}, site {p:?}: {found}");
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
            field.strike(Job::Cut(stroke.clone()), &mut tell);
            for _ in 0..5 {
                assert!(field.step(&mut tell), "the first still falls");
            }
        }
        while field.step(&mut tell) {}
    }
    assert_eq!((starts, cuts), (1, 3), "one motion, all its cuts done");
    world.edits.change(strokes.concat().into_iter().map(|s| (s, Held::default())).chain(changed));
    for x in [1, 41] {
        assert!((8..48).all(|y| (y == 47) != (now(&field, [x, y, 1]) == Kind::Bearing)), "post at x = {x} a site lower");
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
        field.strike(Job::Cut(layer(8).collect()), &mut tell);
        for _ in 0..steps {
            field.step(&mut tell);
        }
        let mut shown = View::new(&world, &world.edits.sites());
        let top: Vec<[i64; 3]> = (40..48).flat_map(layer).filter(|&s| shown.kind(s) == Kind::Bearing).collect();
        field.strike(Job::Cut(top), &mut tell);
        while field.step(&mut tell) {}
        let mut world_now = View::new(&world, &world.edits.sites());
        for s in (0..56).flat_map(|y| around([2, y, 2], 2)) {
            assert_eq!(kind(&world_now.held(s)), kind(&field.view.shown(s)), "at {s:?}, cut {steps} steps in");
        }
    }
}

/**
 * A blast of two megajoules by the side of the grove's first post, a
 * little over its foot: nothing is taken, yet it breaks the post there,
 * and the post falls, none of it left standing 3 m up; the other posts
 * stand.
 */
#[test]
fn a_blast_by_a_post_breaks_it_and_it_falls() {
    let world = Arc::new(grove());
    let mut field = Field::new(world.clone());
    let mut tell = |t| {
        if let Told::Frame(_, _, changes) = t {
            world.edits.change(changes);
        }
    };
    field.strike(Job::Blast([2, 2, 4], 2e6), &mut tell);
    while field.field.time < 1.5 && field.step(&mut tell) {}
    assert!((24..48).all(|y| now(&field, [1, y, 1]) != Kind::Bearing), "the post fallen");
    assert!([[41, 20, 1], [84, 20, 4]].iter().all(|&s| now(&field, s) == Kind::Bearing), "the others stand");
}

/** A stroke that wakes nothing, a blast in the air, is done all the same: the host waits for none that never ends. */
#[test]
fn a_blast_that_wakes_nothing_is_done() {
    let mut field = grove_field();
    let (mut changed, mut done) = (0, 0);
    let mut tell = |t| match t {
        Told::Frame(_, _, changes) => changed += changes.len(),
        Told::Done(strokes, _) => done += strokes,
        Told::Start => {}
    };
    field.strike(Job::Blast([20, 40, 20], 1e6), &mut tell);
    while field.step(&mut tell) {}
    assert_eq!((changed, done), (0, 1));
}
