//! The world of particles: places exact far away; the contract its
//! generators keep (a node is what its way down makes it, its parts weigh
//! what it does, as its generator estimated near enough); a post that
//! stands and falls once cut, a tree woken that stands and wakes whole
//! again, and falls the same on any number of threads.

use std::sync::Arc;

use crate::forest::{BASE, Rolling, Tree, Trees, whole};
use crate::{FINEST, Material, World, delta, fixed, metres};

#[test]
fn places_are_as_exact_far_away() {
    let far = 1e9;
    let (a, b) = (fixed([far, 0.0, -far]), fixed([far + 0.1, 0.0, -far]));
    assert!((delta(b, a)[0] - 0.1).abs() < 1e-6);
}

/** Where the post stands, on flat ground at BASE, 4 m high and 0.9 m wide, a tree with no crown. */
const POST: [f64; 3] = [BASE, BASE, BASE];
const ID: u32 = 7;
/** Where it is looked at from. */
const EYE: [f64; 3] = [BASE + 3.0, BASE + 1.7, BASE];

fn post() -> World {
    let trees = Trees::Listed(vec![Tree::new(ID, POST, 4.0, 0.45, 0.0, 7)]);
    let mut world = World::new(whole(Arc::new(Rolling::new(1, 0.0)), trees), EYE);
    world.flying = true;
    while world.refine(EYE, usize::MAX) > 0 {}
    world
}

/** Which thing `p` is of, as its generator marked it. */
fn thing(world: &World, p: &crate::Particle) -> u32 {
    world.nodes.get(p.node as usize).map_or(u32::MAX, |n| n.matter.thing)
}

/** The post's particles. */
fn of_post(world: &World) -> Vec<&crate::Particle> {
    world.particles.iter().flatten().filter(|p| thing(world, p) == ID).collect()
}

/** The post's top: the mean place of its highest particles. */
fn top(world: &World) -> [f64; 3] {
    let post = of_post(world);
    let high = post.iter().map(|p| metres(p.pos)[1]).fold(f64::MIN, f64::max);
    let tops: Vec<_> = post.iter().map(|p| metres(p.pos)).filter(|p| p[1] > high - 0.2).collect();
    [0, 1, 2].map(|i| tops.iter().map(|p| p[i]).sum::<f64>() / tops.len() as f64)
}

/** Steps `world` on for `seconds`. */
fn run(world: &mut World, seconds: f32) {
    for _ in 0..(seconds * 60.0) as usize {
        world.step(1.0 / 60.0, 10);
        world.wake_struck();
    }
}

#[test]
fn the_generators_matter_comes_back_the_same() {
    let mut world = post();
    let seen = |world: &World| {
        let all = world.particles.iter().flatten().filter(|p| thing(world, p) != u32::MAX);
        let mut all: Vec<_> = all.map(|p| (p.pos, p.mass.to_bits(), p.half.map(f32::to_bits))).collect();
        all.sort();
        all
    };
    let before = seen(&world);
    assert!(of_post(&world).len() > 100, "the post split all the way: {}", of_post(&world).len());
    while world.refine([-1e5; 3], usize::MAX) > 0 {}
    assert!(seen(&world).len() < before.len() / 4);
    while world.refine(EYE, usize::MAX) > 0 {}
    assert_eq!(seen(&world), before);
}

#[test]
fn a_post_stands_and_once_cut_falls() {
    let mut world = post();
    let q = world.particles.iter().position(|p| p.as_ref().is_some_and(|p| thing(&world, p) == ID)).expect("the post");
    world.wake(q as u32);
    let count = of_post(&world).len();
    assert_eq!(world.awake.len(), 1 + count);
    let before = top(&world);
    run(&mut world, 6.0);
    let after = top(&world);
    assert!(delta(fixed(after), fixed(before)).iter().all(|d| d.abs() < 0.1), "it stands: {before:?} {after:?}");
    assert_eq!(world.awake.len(), 1, "and sleeps");
    // Cut through at the ground, pushed: it falls.
    for dz in [-0.4, -0.2, 0.0, 0.2, 0.4] {
        for _ in 0..8 {
            world.chop(fixed([EYE[0], BASE + FINEST / 2.0, BASE + dz]), [-1.0, 0.0, 0.0]);
        }
    }
    // Pushed gently, a post 0.9 m wide on its stump only rocks: it is stiff.
    world.push(fixed([EYE[0], BASE + 3.5, BASE]), [-1.0, 0.0, 0.0], 8.0);
    run(&mut world, 6.0);
    let fallen = top(&world);
    assert!(fallen[1] < BASE + 1.0, "it fell: {fallen:?}");
}

/** The forest world, split around each of `eyes` in turn. */
fn forest_at(eyes: &[[f64; 3]]) -> World {
    let (root, at) = crate::forest::world(1);
    let mut world = World::new(root, at);
    world.flying = true;
    for &eye in eyes {
        while world.refine(eye, usize::MAX) > 0 {}
    }
    world
}

/** The nodes of `world` in use, by their way down: what each is. */
fn by_path(world: &World) -> crate::Map<u64, String> {
    let used = world.nodes.iter().filter(|n| n.children.is_some() || n.particle.is_some());
    used.map(|n| (n.path, format!("{:?}", n.matter))).collect()
}

#[test]
fn a_node_is_what_its_way_down_makes_it() {
    // Which nodes are split depends on the way (merging lags splitting);
    // what each is may not.
    let (_, at) = crate::forest::world(1);
    let there = [at[0] + 300.0, at[1] + 40.0, at[2] - 200.0];
    let (direct, roundabout) = (by_path(&forest_at(&[at])), by_path(&forest_at(&[there, at])));
    let common: Vec<_> = direct.keys().filter(|k| roundabout.contains_key(k)).collect();
    assert!(common.len() > direct.len() * 9 / 10, "{} of {}", common.len(), direct.len());
    for k in common {
        assert_eq!(direct[k], roundabout[k]);
    }
}

/**
 * Checks `world`'s split nodes: their parts weigh what they do, as their
 * generator estimated near enough, and their centres of mass near enough
 * where it said its own was; on average by mass: a sliver of water at a
 * square's edge may be estimated badly, and only weighs less.
 */
fn weighed(world: &World) {
    let (mut split, mut off) = (0, 0.0f64);
    let (mut wrong, mut all) = (0.0, 0.0);
    for node in &world.nodes {
        let Some(children) = &node.children else { continue };
        let whole = node.matter;
        let parts: Vec<_> = children.iter().map(|&c| &world.nodes[c as usize]).collect();
        let mass: f64 = parts.iter().map(|n| n.matter.mass).sum();
        let volume: f64 = parts.iter().map(|n| n.matter.volume).sum();
        assert!((mass - whole.mass).abs() <= 1e-9 * whole.mass, "mass {mass} of {}", whole.mass);
        assert!((volume - whole.volume).abs() <= 1e-9 * whole.volume, "volume {volume} of {}", whole.volume);
        // How much weighing changed what the generator said.
        let said: f64 = parts.iter().map(|n| n.piece.matter().mass).sum();
        wrong += mass * (said / mass).ln().abs();
        all += mass;
        // The centre of mass is kept only near enough, by mass too.
        let centre = [0, 1, 2].map(|i| parts.iter().map(|n| n.matter.mass * n.matter.centre[i]).sum::<f64>() / mass);
        let d = (0..3).map(|i| (centre[i] - whole.centre[i]).powi(2)).sum::<f64>().sqrt() / node.piece.bounds().size();
        off += mass * d;
        split += 1;
    }
    assert!(split > 1000, "{split} split");
    let mean = wrong / all;
    assert!(mean < 0.05f64.ln_1p(), "estimates off by {:.1}% on average", mean.exp_m1() * 100.0);
    assert!(off / all < 0.02, "centres of mass off by {:.3} of their pieces' sizes on average", off / all);
}

#[test]
fn a_pieces_parts_weigh_what_it_does() {
    let (_, at) = crate::forest::world(1);
    weighed(&forest_at(&[at]));
}

#[test]
fn a_tree_woken_stands_as_it_was_generated() {
    let (_, at) = crate::forest::world(1);
    let tree = crate::forest::forest(1).nearest(at[0], at[2]).expect("a tree");
    let mut world = forest_at(&[at, [tree.base[0], tree.base[1] + 2.0, tree.base[2]]]);
    let wood = world.particles.iter().position(|p| p.as_ref().is_some_and(|p| thing(&world, p) == tree.id)).expect("its wood");
    world.wake(wood as u32);
    let of_tree = |world: &World| -> Vec<(Material, [f64; 3])> {
        let of = world.particles.iter().flatten().filter(|p| thing(world, p) == tree.id);
        of.map(|p| (p.material, metres(p.pos))).collect()
    };
    let before = of_tree(&world);
    assert!(before.len() > 1000, "all of it woken: {}", before.len());
    // Settling, it sways a while.
    run(&mut world, 16.0);
    let after = of_tree(&world);
    assert_eq!(before.len(), after.len(), "none of it broke off");
    let moved = |m: Material| {
        let moved = before.iter().zip(&after).filter(|(a, _)| a.0 == m);
        moved.map(|((_, a), (_, b))| (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()).fold(0.0, f64::max)
    };
    // Born with its bonds at rest, it sags under its weight once woken: a
    // little; a clump of leaves at its crown's edge, held by a corner, hangs.
    assert!(moved(Material::Wood) < 0.05, "its trunk stands: {:.3} m", moved(Material::Wood));
    assert!(moved(Material::Leaves) < 1.0, "its leaves hang: {:.3} m", moved(Material::Leaves));
    assert_eq!(world.awake.len(), 1, "and it sleeps again");
    // Woken again, its hanging leaves too: one asleep would be fixed, holding it up.
    world.wake(wood as u32);
    assert_eq!(world.awake.len(), 1 + after.len(), "all of it wakes again");
}

#[test]
fn a_tree_falls_the_same_on_one_thread_as_on_several() {
    let (_, at) = crate::forest::world(1);
    let tree = crate::forest::forest(1).nearest(at[0], at[2]).expect("a tree");
    let [x, y, z] = tree.base;
    let fallen = |threads: usize| {
        let mut world = forest_at(&[at, [x, y + 2.0, z]]);
        world.threads = threads;
        // Its trunk chopped through at a metre, from the west, and pushed east.
        for dz in [-0.4, -0.2, 0.0, 0.2, 0.4] {
            for _ in 0..6 {
                world.chop(fixed([x - 2.0, y + 1.0, z + dz]), [1.0, 0.0, 0.0]);
            }
        }
        world.push(fixed([x - 2.0, y + 3.0, z]), [1.0, 0.0, 0.0], 3.0);
        run(&mut world, 2.0);
        let mut all: Vec<_> = world.particles.iter().flatten().filter(|p| p.awake).map(|p| (p.pos, p.vel.map(f32::to_bits))).collect();
        all.sort();
        all
    };
    let one = fallen(1);
    assert!(one.len() > 1000, "it moves: {}", one.len());
    assert!(one == fallen(4), "the same bit for bit");
}

/** The valley world, split around each of `eyes` in turn. */
fn valley_at(eyes: &[[f64; 3]]) -> World {
    let (root, at, _) = crate::valley::world(1);
    let mut world = World::new(root, at);
    world.flying = true;
    for &eye in eyes {
        while world.refine(eye, usize::MAX) > 0 {}
    }
    world
}

#[test]
fn the_valleys_parts_weigh_what_it_does() {
    let (_, at, _) = crate::valley::world(1);
    weighed(&valley_at(&[at]));
}

/** Wakes the thing `id` in `world`, all of it, and checks it stands as it was, then sleeps. */
fn stands(mut world: World, id: u32, most: f64) {
    let p = world.particles.iter().position(|p| p.as_ref().is_some_and(|p| thing(&world, p) == id)).expect("the thing");
    world.wake(p as u32);
    let of = |world: &World| -> Vec<[f64; 3]> {
        world.particles.iter().flatten().filter(|p| thing(world, p) == id).map(|p| metres(p.pos)).collect()
    };
    let before = of(&world);
    assert!(before.len() > 1000, "all of it woken: {}", before.len());
    run(&mut world, 8.0);
    let after = of(&world);
    assert_eq!(before.len(), after.len(), "none of it broke off");
    let moved = before.iter().zip(&after).map(|(a, b)| (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()).fold(0.0, f64::max);
    assert!(moved < most, "it stands: moved {moved:.3} m");
    assert_eq!(world.awake.len(), 1, "and sleeps again");
}

#[test]
fn a_house_woken_stands_as_it_was_built() {
    let valley = crate::valley::Valley::new(1);
    let house = valley.houses.iter().find(|h| h.wall > 5.0 && h.tower.is_none()).expect("a house of two storeys");
    let [x, y, z] = house.frame.origin;
    // Its floor and roof sag by millimetres.
    stands(valley_at(&[[x, y + 2.0, z]]), house.id, 0.03);
}

#[test]
fn the_bridge_woken_stands_as_it_was_built() {
    let valley = crate::valley::Valley::new(1);
    let [x, y, z] = valley.bridge.frame.origin;
    // Its middle too, many bonds from its ends: groups carry it (sim/coarse.rs).
    stands(valley_at(&[[x, y + 2.0, z]]), valley.bridge.id, 0.03);
}
