use super::*;

const SIZE: f64 = 0.125;

fn voxels(lo: [i64; 3], hi: [i64; 3]) -> Vec<[i64; 3]> {
    (lo[0]..hi[0]).flat_map(|x| (lo[1]..hi[1]).flat_map(move |y| (lo[2]..hi[2]).map(move |z| [x, y, z]))).collect()
}

/** A field of matter `of` one material: voxels `still` stand still; `moving` move, whole, `anchored` to what stands still next to them. */
fn world(of: Material, still: &[[i64; 3]], moving: &[[i64; 3]], anchored: bool) -> Field {
    let mut field = Field::new(SIZE);
    for &v in still {
        field.stand(v, of);
    }
    let set: lattice::FastSet<[i64; 3]> = still.iter().copied().collect();
    for &v in moving {
        let next = (0..6).any(|f| set.contains(&add3(v, lattice::VOXEL_FACES[f].map(i64::from))));
        field.add(v, of, 1.0, HOLDS_ALL, anchored && next);
    }
    field
}

fn add3(a: [i64; 3], b: [i64; 3]) -> [i64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/** Where the middle of `points` is, m. */
fn middle(points: &[Point]) -> V3 {
    let whole: f64 = points.iter().map(|p| p.mass).sum();
    scale(points.iter().fold([0.0; 3], |m, p| add(m, scale(p.x, p.mass))), 1.0 / whole)
}

/** How a field is stepped: by steps solved for (`Field::step`), or by ticks (`Field::ticks`). */
type Way = fn(&mut Field, f64) -> f64;
/** Both: what is soft enough for ticks is held to the same by either. */
const WAYS: [(&str, Way); 2] = [("steps", Field::step), ("ticks", Field::ticks)];

/** Steps `field` for `seconds`, `most` long each at most. */
fn run(field: &mut Field, seconds: f64, most: f64) {
    run_by(field, seconds, most, Field::step);
}

/** Steps `field` so, the way `way` is. */
fn run_by(field: &mut Field, seconds: f64, most: f64, way: Way) {
    let end = field.time + seconds;
    while field.time < end {
        way(field, most.min(end - field.time).max(1e-6));
    }
}

/** The most two points that were neighbours at rest are farther apart or nearer than they were, of how far that was. */
fn strained(field: &Field) -> f64 {
    let at: FastMap<[i64; 3], V3> = field.points.iter().map(|p| (p.voxel, p.x)).collect();
    let mut most: f64 = 0.0;
    for p in &field.points {
        for f in lattice::VOXEL_FACES {
            if let Some(&q) = at.get(&add3(p.voxel, f.map(i64::from))) {
                most = most.max((len(sub(q, p.x)) / SIZE - 1.0).abs());
            }
        }
    }
    most
}

/** A block of wood in the air falls as anything does, whole: no slower for how fast it has come to go, its steps shorter. */
#[test]
fn what_falls_falls_as_it_would() {
    let block = voxels([0, 0, 0], [4, 4, 4]);
    let mut field = world(WOOD, &[], &block, false);
    let was = middle(&field.points);
    let t = 2.0;
    run(&mut field, t, 0.01);
    let fell = was[1] - middle(&field.points)[1];
    // As much as backward Euler gives: a step's fall more, at most.
    assert!((fell - 0.5 * 9.81 * t * t).abs() < 9.81 * t * 0.01, "fell {fell} m");
    assert!(field.broke == 0 && strained(&field) < 1e-3, "broke {}, strained {}", field.broke, strained(&field));
}

/**
 * A post in the air, tumbling and moving, with nothing to pull it: it is
 * to turn as one thing, as fast as it was set to, nothing stretched,
 * though nothing in the law says it is one.
 */
#[test]
fn what_tumbles_in_the_air_turns_as_one_thing() {
    let post = voxels([0, 0, 0], [2, 8, 2]);
    let mut field = world(WOOD, &[], &post, false);
    field.gravity = [0.0; 3];
    let (spin, speed) = ([0.0, 0.0, 9.0], [0.5, 0.2, -0.3]);
    let at = middle(&field.points);
    for p in &mut field.points {
        p.v = add(speed, cross(spin, sub(p.x, at)));
        p.c = [[0.0, -spin[2], spin[1]], [spin[2], 0.0, -spin[0]], [-spin[1], spin[0], 0.0]];
    }
    let axis = |field: &Field| {
        let ends = |top: bool| field.points.iter().filter(move |p| (p.voxel[1] == 7) == top && (p.voxel[1] == 0 || top));
        let mean = |top| scale(ends(top).fold([0.0; 3], |m, p| add(m, p.x)), 1.0 / 4.0);
        sub(mean(true), mean(false))
    };
    let was = axis(&field);
    let t = 0.3;
    run(&mut field, t, 0.01);
    let now = axis(&field);
    let turned = (was[0] * now[1] - was[1] * now[0]).atan2(was[0] * now[0] + was[1] * now[1]);
    assert!((turned / (spin[2] * t) - 1.0).abs() < 0.02, "turned {turned}");
    let moved = sub(middle(&field.points), at);
    assert!(len(sub(moved, scale(speed, t))) < 0.01, "moved {moved:?}");
    assert!(field.broke == 0 && strained(&field) < 5e-3, "broke {}, strained {}", field.broke, strained(&field));
}

/**
 * A beam out of a wall, under its own weight: how far its end sags, over
 * what beam theory has, shear and all.
 */
fn sag(long: i64, thick: i64) -> f64 {
    let wall = voxels([-4, -4, -4], [0, thick + 4, thick + 4]);
    let beam = voxels([0, 0, 0], [long, thick, thick]);
    let mut field = world(WOOD, &wall, &beam, true);
    run(&mut field, 1.0, 0.01);
    let end: Vec<&Point> = field.points.iter().filter(|p| p.voxel[0] == long - 1).collect();
    let sagged = end.iter().map(|p| (p.voxel[1] as f64 + 0.5) * SIZE - p.x[1]).sum::<f64>() / end.len() as f64;
    let (l, t) = (long as f64 * SIZE, thick as f64 * SIZE);
    let (load, area, second) = (WOOD.rho * 9.81 * t * t, t * t, t.powi(4) / 12.0);
    let g = WOOD.e / (2.0 * (1.0 + WOOD.nu));
    let theory = load * l.powi(4) / (8.0 * WOOD.e * second) + load * l * l / (2.0 * (5.0 / 6.0) * g * area);
    sagged / theory
}

#[test]
fn a_beam_out_of_a_wall_sags_as_beam_theory_has_it() {
    // One cell thick, its points are two layers, as stiff as 3/4 of the matter between them.
    for (long, thick, most) in [(16, 2, 1.35), (32, 4, 1.15), (32, 8, 1.1)] {
        let sags = sag(long, thick);
        assert!((0.9..most).contains(&sags), "{long} long, {thick} thick: {sags} of theory");
    }
}

/** Steps `field` till it lies still, `seconds` at most: whether it does. */
fn settled(field: &mut Field, seconds: f64) -> bool {
    let end = field.time + seconds;
    while field.time < end && !field.settled {
        field.step(0.01);
    }
    field.settled
}

/** Wood as strong and as stiff as so much of it: it breaks as far strained. */
fn weak(weak: f64) -> Material {
    Material { strength: WOOD.strength * weak, e: WOOD.e * weak, ..WOOD }
}

/** How high the highest point is, m. */
fn top(field: &Field) -> f64 {
    field.points.iter().map(|p| p.x[1]).fold(f64::MIN, f64::max)
}

/**
 * A beam out of a wall, over the ground: of matter strong enough it
 * holds; of weaker it breaks first at the wall, where it bears most,
 * and falls. Landing, it may break again. Either comes to rest.
 */
#[test]
fn a_beam_out_of_a_wall_holds_or_breaks_at_the_wall() {
    for (strong, holds) in [(1.0, true), (0.0125, false)] {
        let (wall, ground) = (voxels([-4, 0, -4], [0, 12, 6]), voxels([-6, -4, -8], [40, 0, 10]));
        let beam = voxels([0, 6, 0], [24, 8, 2]);
        let mut field = world(weak(strong), &[wall, ground].concat(), &beam, true);
        while field.broke == 0 && field.time < 1.0 {
            field.step(0.01);
        }
        let far = field.points.iter().filter(|p| p.broken && p.voxel[0] > 4).count();
        let rests = settled(&mut field, 4.0);
        assert!(rests, "{strong}: not at rest");
        if holds {
            assert!(field.broke == 0 && top(&field) > 7.5 * SIZE - 0.01, "{strong}: broke {}, as high as {}", field.broke, top(&field));
        } else {
            assert!(field.broke > 0 && far == 0, "{strong}: broke {} first, {far} of them far from the wall", field.broke);
            assert!(top(&field) < 5.0 * SIZE, "{strong}: fell, as high as {}", top(&field));
        }
    }
}

/** A post on the ground, pushed over the edge of its foot, topples and lies on the ground, whole. */
#[test]
fn a_post_topples_and_lies_whole() {
    let ground = voxels([-12, -2, -12], [40, 0, 14]);
    let post = voxels([0, 0, 0], [2, 16, 2]);
    let mut field = world(WOOD, &ground, &post, false);
    for p in &mut field.points {
        p.v = cross([0.0, 0.0, -0.6], sub(p.x, [2.0 * SIZE, 0.0, 0.0]));
    }
    let rests = settled(&mut field, 4.0);
    assert!(rests && field.broke == 0, "at rest {rests}, broke {}", field.broke);
    let far = field.points.iter().map(|p| p.x[0]).fold(f64::MIN, f64::max);
    assert!(top(&field) < 2.5 * SIZE && far > 14.0 * SIZE, "lying: as high as {}, as far as {far}", top(&field));
    assert!(strained(&field) < 1e-2, "strained {}", strained(&field));
}

/** A post on its stump, cut through, pushed: it is two pieces, which do not hold on to each other, and it topples off the stump. */
#[test]
fn a_post_cut_through_topples_off_its_stump() {
    let ground = voxels([-12, -2, -12], [40, 0, 14]);
    let post: Vec<[i64; 3]> = voxels([0, 0, 0], [2, 20, 2]).into_iter().filter(|v| v[1] != 4).collect();
    let mut field = world(WOOD, &ground, &post, true);
    for p in field.points.iter_mut().filter(|p| p.voxel[1] > 4) {
        p.v = cross([0.0, 0.0, -0.6], sub(p.x, [2.0 * SIZE, 5.0 * SIZE, 0.0]));
    }
    let rests = settled(&mut field, 4.0);
    let cut: Vec<Point> = field.points.iter().filter(|p| p.voxel[1] > 4).copied().collect();
    let at = middle(&cut);
    assert!(rests && field.broke == 0, "at rest {rests}, broke {}", field.broke);
    assert!(at[0] > 1.0 && at[1] < 0.5, "what was cut off lies about {at:?}");
}

/** A post on its stump, cut through: it drops down its kerf, and stands on the stump, a piece of its own. */
#[test]
fn a_post_cut_through_drops_down_its_kerf_and_stands() {
    let ground = voxels([-12, -2, -12], [12, 0, 14]);
    let post: Vec<[i64; 3]> = voxels([0, 0, 0], [2, 20, 2]).into_iter().filter(|v| v[1] != 4).collect();
    let mut field = world(WOOD, &ground, &post, true);
    let rests = settled(&mut field, 2.0);
    let cut: Vec<Point> = field.points.iter().filter(|p| p.voxel[1] > 4).copied().collect();
    let dropped = middle(&cut)[1] - 12.5 * SIZE;
    let tilted = cut.iter().map(|p| (p.x[0] - (p.voxel[0] as f64 + 0.5) * SIZE).abs()).fold(0.0, f64::max);
    assert!(rests && field.broke == 0, "at rest {rests}, broke {}", field.broke);
    assert!((dropped + SIZE).abs() < 0.25 * SIZE && tilted < 0.1 * SIZE, "dropped {dropped} m, tilted {tilted} m");
}

/** A block on flat ground, the world tilted: it stays where friction holds it, and slides where it does not. */
#[test]
fn a_block_on_a_slope_stays_or_slides_as_friction_has_it() {
    let friction = WOOD.friction;
    for (angle, slides) in [(friction.atan() - 0.1, false), (friction.atan() + 0.1, true)] {
        let ground = voxels([-40, -2, -8], [40, 0, 8]);
        let block = voxels([0, 0, 0], [4, 4, 4]);
        let mut field = world(WOOD, &ground, &block, false);
        field.gravity = [9.81 * angle.sin(), -9.81 * angle.cos(), 0.0];
        run(&mut field, 0.5, 0.01);
        let moved = middle(&field.points)[0] - 2.0 * SIZE;
        let would = 0.5 * 9.81 * (angle.sin() - friction * angle.cos()) * 0.25;
        if slides {
            assert!(moved > 0.5 * would, "at {angle}: slid {moved} m, would {would}");
        } else {
            assert!(moved.abs() < 0.01, "at {angle}: slid {moved} m");
        }
    }
}

/**
 * A column of soil broken loose slumps into a heap no steeper than its
 * friction holds; it does not come to rest (docs/todo.md, "Mechanics").
 */
#[test]
fn soil_broken_slumps_into_a_heap() {
    let ground = voxels([-30, -2, -30], [30, 0, 30]);
    let column = voxels([-3, 0, -3], [3, 24, 3]);
    for (name, way) in WAYS {
        let mut field = world(SOIL, &ground, &column, false);
        for p in &mut field.points {
            p.broken = true;
        }
        run_by(&mut field, 6.0, 0.01, way);
        let (high, wide) = field.points.iter().fold((0.0f64, 0.0f64), |(h, w), p| (h.max(p.x[1]), w.max(p.x[0].hypot(p.x[2]))));
        let slope = high / (wide - 3.0 * SIZE);
        assert!(slope < SOIL.friction * 1.3 && high < 12.0 * SIZE, "by {name}: {high} m high, {wide} m wide");
    }
}

/**
 * Soil, the ground below it standing still, gas let go half a metre
 * under its face: what is over it is thrown out, and leaves a hole. As
 * hard however long the steps: in steps a tenth as long at most, the
 * soil goes up as fast.
 */
#[test]
fn soil_blasted_leaves_a_crater() {
    let ground = voxels([-12, -10, -12], [12, -8, 12]);
    let soil = voxels([-12, -8, -12], [12, 0, 12]);
    let at = [0.0, -0.5, 0.0];
    for (name, way) in WAYS {
        let blasted = |most: f64| {
            let mut field = world(SOIL, &ground, &soil, true);
            field.gas(at, 0.0, 3e5);
            run_by(&mut field, 0.05, most, way);
            let up: f64 = field.points.iter().map(|p| p.mass * p.v[1]).sum();
            (field, up)
        };
        let ((mut field, up), (_, finely)) = (blasted(0.01), blasted(0.001));
        assert!((up / finely - 1.0).abs() < 0.1, "by {name}: going up with {up} kg m/s, {finely} in short steps");
        run_by(&mut field, 0.1, 0.01, way);
        let left = field.points.iter().filter(|p| len(sub(p.x, at)) < 0.4).count();
        let thrown = field.points.iter().filter(|p| p.x[1] > 0.25).count();
        assert!(left < 30 && thrown > 200, "by {name}: {left} left in the hole, {thrown} thrown over it");
    }
}

/**
 * A post cut through, toppling off its stump, thick enough that threads
 * share each part of a step: it is where it is stepped alone, to the last
 * bit, by steps and by ticks.
 */
#[test]
fn threads_find_what_one_does() {
    let ground = voxels([-6, -2, -6], [12, 0, 8]);
    let post: Vec<[i64; 3]> = voxels([0, 0, 0], [4, 16, 4]).into_iter().filter(|v| v[1] != 4).collect();
    for (name, way) in WAYS {
        let stepped = |crew: Crew| {
            let mut field = world(WOOD, &ground, &post, true);
            field.crew = crew;
            for p in field.points.iter_mut().filter(|p| p.voxel[1] > 4) {
                p.v = cross([0.0, 0.0, -0.6], sub(p.x, [2.0 * SIZE, 5.0 * SIZE, 0.0]));
            }
            run_by(&mut field, 0.1, 0.01, way);
            field.points.iter().map(|p| (p.x, p.v)).collect::<Vec<_>>()
        };
        assert!(stepped(Crew::alone()) == stepped(Crew::new(3, |work| _ = std::thread::spawn(work))), "by {name}");
    }
}

// Laws of the large that nothing in the law states, measured against theory: a fault in the law shows as one gone or
// wrong in form.

/** How fast `points` go together, m/s. */
fn speed(points: &[Point]) -> V3 {
    let momentum = points.iter().fold([0.0; 3], |m, p| add(m, scale(p.v, p.mass)));
    scale(momentum, 1.0 / points.iter().map(|p| p.mass).sum::<f64>())
}

/** The points of `field` that `which` picks. */
fn part(field: &Field, which: impl Fn(&Point) -> bool) -> Vec<Point> {
    field.points.iter().filter(|p| which(p)).copied().collect()
}

/** Angular momentum about the origin, kg m²/s: of the points moving, and turning as APIC has them (`c`). */
fn angular(field: &Field) -> V3 {
    let spread = field.spacing().powi(2) / 4.0;
    field.points.iter().fold([0.0; 3], |l, p| {
        let c = p.c;
        let turning = [c[2][1] - c[1][2], c[0][2] - c[2][0], c[1][0] - c[0][1]];
        add(l, add(scale(cross(p.x, p.v), p.mass), scale(turning, p.mass * spread)))
    })
}

/** Steps `field` till `seconds` in, `dt` long each at most, its gravity `g` reached evenly over `ramp` seconds: loaded slowly, as statics has it. */
fn ramped(field: &mut Field, g: V3, ramp: f64, seconds: f64, dt: f64) {
    while field.time < seconds {
        field.gravity = scale(g, (field.time / ramp).min(1.0));
        field.step(dt);
    }
}

/**
 * A brick spun about each of its axes in the air: about the longest and
 * the shortest it keeps spinning; about the middle one it turns over
 * (Dzhanibekov's), as rigid things do, keeping its angular momentum,
 * though nothing in the law knows of rigid things or of axes.
 */
#[test]
fn a_brick_spun_about_its_middle_axis_turns_over() {
    // 2 x 4 x 8: about x it is hardest to turn, about z easiest, about y between.
    let sides = [2, 4, 8];
    for axis in 0..3 {
        let mut field = world(WOOD, &[], &voxels([0, 0, 0], sides), false);
        field.gravity = [0.0; 3];
        let mut spin = [0.06; 3];
        spin[axis] = 6.0;
        let at = middle(&field.points);
        for p in &mut field.points {
            p.v = cross(spin, sub(p.x, at));
            p.c = [[0.0, -spin[2], spin[1]], [spin[2], 0.0, -spin[0]], [-spin[1], spin[0], 0.0]];
        }
        // Where the brick's own axis points: from the middle of one end to the other's.
        let along = |field: &Field| {
            let end = |k: i64| middle(&part(field, |p| p.voxel[axis] == k));
            let way = sub(end(sides[axis] - 1), end(0));
            way[axis] / len(way)
        };
        let had = angular(&field);
        let mut least: f64 = 1.0;
        while field.time < 3.0 {
            run(&mut field, 0.25, 0.01);
            least = least.min(along(&field));
        }
        let has = angular(&field);
        assert!(len(sub(has, had)) < 1e-2 * len(had), "about {axis}: angular momentum {had:?}, then {has:?}");
        assert_eq!(least < 0.0, axis == 1, "about {axis}: its axis as near the other way as {least}");
    }
}

/**
 * A block slid along the ground stops after v²/2μg, as Amontons has it:
 * however heavy, however much of it touches the ground, whichever way it
 * slides over the lattice, wherever on it.
 */
#[test]
fn friction_stops_what_slides_alike_whatever_its_weight_size_or_way() {
    let dense = Material { rho: 2400.0, ..WOOD };
    let diagonal = [0.5f64.sqrt(), 0.0, 0.5f64.sqrt()];
    for (size, material, way, by) in [
        ([4, 4, 4], WOOD, [1.0, 0.0, 0.0], 0),
        ([4, 2, 4], WOOD, [1.0, 0.0, 0.0], 0),
        ([2, 2, 2], WOOD, [1.0, 0.0, 0.0], 0),
        ([4, 4, 4], dense, [1.0, 0.0, 0.0], 0),
        ([4, 4, 4], WOOD, [0.0, 0.0, 1.0], 0),
        ([4, 4, 4], WOOD, diagonal, 0),
        ([4, 4, 4], WOOD, [1.0, 0.0, 0.0], 1),
    ] {
        let ground = voxels([-10, -2, -10], [30, 0, 30]);
        let block = voxels([by, 0, by], [by + size[0], size[1], by + size[2]]);
        let mut field = world(material, &ground, &block, false);
        for p in &mut field.points {
            p.v = scale(way, 2.0);
        }
        let at = middle(&field.points);
        run(&mut field, 1.0, 0.005);
        let went = sub(middle(&field.points), at);
        let theory = 2.0 * 2.0 / (2.0 * material.friction * 9.81);
        let aside = len(sub(went, scale(way, dot(went, way))));
        assert!(
            (dot(went, way) / theory - 1.0).abs() < 0.05 && aside < 1e-4 && len(speed(&field.points)) < 1e-3,
            "{size:?} of {} kg/m³ along {way:?}, a voxel on {by}: went {went:?}, theory {theory} m",
            material.rho
        );
    }
}

/**
 * A voxel a little over the edge of another, and into it, meets it
 * there where neither's piece goes on. Not where the other's goes on
 * past that edge, or its own back over it: the voxel next to either
 * meets flat on instead, and what slides over a floor of voxels does not
 * catch on their edges.
 */
#[test]
fn a_voxel_over_an_edge_meets_it_only_where_no_piece_goes_on() {
    let (alone, east, west) =
        (|_: usize, _: i64| false, |k: usize, side: i64| (k, side) == (0, 1), |k: usize, side: i64| (k, side) == (0, -1));
    let meets = |its: &dyn Fn(usize, i64) -> bool, others: &dyn Fn(usize, i64) -> bool| {
        apart(([0.52, 0.98, 0.0], &ID, 1.0, its), ([0.0; 3], &ID, 1.0, others), 1.0).0 < 0.0
    };
    assert!(meets(&alone, &alone));
    assert!(!meets(&alone, &east), "the other goes on past the edge");
    assert!(!meets(&west, &alone), "its own goes on back over the other");
    assert!(meets(&east, &west), "both go on, away from each other");
}

/**
 * A soft column standing on the ground shortens under its weight as
 * Hooke has it, ρgL²/2E, and bulges at its foot as Poisson has it, as
 * much as it is squeezed there and its ratio.
 */
#[test]
fn a_soft_column_shortens_and_bulges_as_hooke_and_poisson_have_it() {
    for nu in [0.0, 0.3] {
        let soft = Material { rho: 600.0, e: 2.5e5, nu, strength: 1e9, friction: 0.6 };
        let ground = voxels([-6, -2, -6], [10, 0, 10]);
        let mut field = world(soft, &ground, &voxels([0, 0, 0], [4, 16, 4]), true);
        // Settled, its last half second, longer than it rings, averaged.
        let mut shortened = Vec::new();
        while field.time < 2.5 {
            field.step(0.005);
            shortened.push(15.5 * SIZE - middle(&part(&field, |p| p.voxel[1] == 15))[1]);
        }
        let shortened = shortened[shortened.len() - 100..].iter().sum::<f64>() / 100.0;
        let (l, weight) = (16.0 * SIZE, 600.0 * 9.81);
        let theory = weight * l * l / (2.0 * soft.e);
        assert!((shortened / theory - 1.0).abs() < 0.05, "ν {nu}: shortened {shortened} m, theory {theory}");
        // Three voxels from the outermost points' middles across, squeezed as much as what is over them weighs.
        let xs = || field.points.iter().filter(|p| p.voxel[1] == 2).map(|p| p.x[0]);
        let bulged = xs().fold(f64::MIN, f64::max) - xs().fold(f64::MAX, f64::min) - 3.0 * SIZE;
        let theory = nu * weight * (l - 2.5 * SIZE) / soft.e * 3.0 * SIZE;
        assert!((bulged - theory).abs() < 0.25 * theory.max(1e-4), "ν {nu}: bulged {bulged} m, theory {theory}");
    }
}

/**
 * A soft beam out of a wall, let go straight, rings about where it sags,
 * as fast as so stiff and heavy a thing does: its frequency squared times
 * its sag is beam theory's, which neither knows alone of the other
 * (Rayleigh's), and it is near Euler–Bernoulli's own.
 */
#[test]
fn a_beam_out_of_a_wall_rings_as_fast_as_it_sags() {
    let (soft, long, thick) = (Material { e: 1e8, ..WOOD }, 32, 4);
    let wall = voxels([-4, -4, -4], [0, thick + 4, thick + 4]);
    let mut field = world(soft, &wall, &voxels([0, 0, 0], [long, thick, thick]), true);
    let mut ends = Vec::new();
    while field.time < 3.0 {
        field.step(0.005);
        ends.push((field.time, middle(&part(&field, |p| p.voxel[0] == long - 1))[1] - 0.5 * thick as f64 * SIZE));
    }
    let late: Vec<f64> = ends.iter().filter(|e| e.0 > 2.0).map(|e| e.1).collect();
    let rest = late.iter().sum::<f64>() / late.len() as f64;
    let rises: Vec<f64> = ends.windows(2).filter(|w| w[0].1 < rest && w[1].1 >= rest).map(|w| w[1].0).collect();
    let f = (rises.len() - 1) as f64 / (rises[rises.len() - 1] - rises[0]);
    let (l, t) = (long as f64 * SIZE, thick as f64 * SIZE);
    let stiff = soft.e * t.powi(4) / 12.0;
    let theory = 1.875f64.powi(2) / (2.0 * std::f64::consts::PI) * (stiff / (soft.rho * t * t * l.powi(4))).sqrt();
    let sags = soft.rho * 9.81 * t * t * l.powi(4) / (8.0 * stiff);
    assert!((f * f * -rest / (theory * theory * sags) - 1.0).abs() < 0.05, "{f} Hz, sags {} m; theory {theory} Hz, {sags} m", -rest);
    assert!((f / theory - 1.0).abs() < 0.1, "{f} Hz, theory {theory}");
}

/**
 * A slender soft column on the ground, pushed aside by a hundredth of its
 * weight. Shorter than Greenhill's length, 1.986 (EI/ρgA)^⅓, it leans as
 * far as that push alone bends it, made more of by its weight on it,
 * 1/(1 − (L/Lc)³) times: so much more, that close, as gives Lc within a
 * tenth (as stiff in bending as so few voxels across are, a little less
 * than beam theory has it). Longer, it buckles.
 */
#[test]
fn a_slender_column_buckles_under_its_weight_past_greenhills_length() {
    let (t, critical) = (4.0 * SIZE, 3.0);
    let e = (critical / 1.986f64).powi(3) * 600.0 * 9.81 / (t * t / 12.0);
    let soft = Material { rho: 600.0, e, nu: 0.3, strength: 1e12, friction: 0.6 };
    // How far its top leans, of its length, so pushed, averaged over a second, longer than it rings.
    let leaning = |long: i64, down: f64| {
        let ground = voxels([-6, -2, -6], [10, 0, 10]);
        let mut field = world(soft, &ground, &voxels([0, 0, 0], [4, long, 4]), true);
        ramped(&mut field, [0.098, -down, 0.0], 2.0, 2.5, 0.01);
        let mut leans = 0.0;
        for _ in 0..100 {
            field.step(0.01);
            leans += (middle(&part(&field, |p| p.voxel[1] == long - 1))[0] - 2.0 * SIZE) / (long as f64 * SIZE) / 100.0;
        }
        leans
    };
    let short = 20;
    let (leans, pushed) = (leaning(short, 9.81), leaning(short, 0.0));
    let found = short as f64 * SIZE / (1.0 - pushed / leans).cbrt();
    assert!((found / critical - 1.0).abs() < 0.1, "{short} long: leans {leans}, pushed alone {pushed}, as if Lc were {found} m");
    let leans = leaning(28, 9.81);
    assert!(leans > 0.1, "28 long: leans {leans}");
}

/**
 * A rod hanging from a ceiling, loaded slowly, breaks at its top if it
 * weighs more there than its strength, ρgL, and holds if less; loaded at
 * once, it rings, bearing up to twice that, and breaks at less.
 */
#[test]
fn a_hanging_rod_breaks_at_its_strength_and_struck_at_half_of_it() {
    let long = 16;
    for (strong, ramp, breaks) in [(0.85, 2.0, true), (1.2, 2.0, false), (1.5, 0.0, true), (2.2, 0.0, false)] {
        let strength = strong * 600.0 * 9.81 * long as f64 * SIZE;
        let m = Material { rho: 600.0, e: 250.0 * strength, nu: 0.3, strength, friction: 0.6 };
        let ceiling = voxels([-4, 0, -4], [8, 2, 8]);
        let mut field = world(m, &ceiling, &voxels([0, -long, 0], [4, 0, 4]), true);
        ramped(&mut field, [0.0, -9.81, 0.0], ramp, ramp + 0.5, 0.005);
        let lowest = field.points.iter().filter(|p| p.broken).map(|p| p.voxel[1]).min();
        assert_eq!(field.broke > 0, breaks, "{strong} of ρgL strong, loaded over {ramp} s: broke {}", field.broke);
        assert!(lowest.is_none_or(|y| y >= -2), "{strong} of ρgL strong: broke as low as {lowest:?}");
    }
}

/** A layer of broken soil on rough ground, tilted: it stays while gentler than its friction's angle, and flows down steeper. */
#[test]
fn broken_soil_flows_down_a_slope_steeper_than_its_friction() {
    let soil = Material { friction: 0.5, ..SOIL };
    // Rough under it, and at its sides walls nothing rubs on: friction of two is their mean.
    let (rough, smooth) = (Material { friction: 20.0, ..SOIL }, Material { friction: -soil.friction, ..SOIL });
    for ((name, way), (off, flows)) in WAYS.into_iter().flat_map(|way| [(way, (-0.1, false)), (way, (0.15, true))]) {
        let angle = soil.friction.atan() + off;
        let mut field = Field::new(SIZE);
        for v in voxels([-30, -2, -2], [30, 0, 8]) {
            field.stand(v, rough);
        }
        for v in voxels([-30, 0, -2], [30, 8, 0]).into_iter().chain(voxels([-30, 0, 6], [30, 8, 8])) {
            field.stand(v, smooth);
        }
        for v in voxels([-24, 0, 0], [24, 6, 6]) {
            field.add(v, soil, 1.0, HOLDS_ALL, false);
        }
        for p in &mut field.points {
            p.broken = true;
        }
        field.gravity = [9.81 * angle.sin(), -9.81 * angle.cos(), 0.0];
        run_by(&mut field, 0.5, 0.01, way);
        let flowing = speed(&part(&field, |p| p.voxel[0].abs() < 8))[0];
        assert_eq!(flowing > 0.1, flows, "by {name}, at {:.0}°: flows at {flowing} m/s", angle.to_degrees());
        assert!(flows || flowing < 0.02, "by {name}, at {:.0}°: creeps at {flowing} m/s", angle.to_degrees());
    }
}

/** A step goes by ticks where they are few, in soil half a metre a voxel; and is solved for in wood, where they would be many. */
#[test]
fn a_step_goes_by_ticks_in_soil_and_is_solved_for_in_wood() {
    for (of, ticked) in [(SOIL, true), (WOOD, false)] {
        let mut field = Field::new(0.5);
        for v in voxels([-4, -2, -4], [4, 0, 4]) {
            field.stand(v, of);
        }
        for v in voxels([-2, 0, -2], [2, 2, 2]) {
            field.add(v, of, 1.0, HOLDS_ALL, false);
        }
        let took = field.advance(1.0 / 60.0);
        assert_eq!(field.rounds == 0, ticked, "of {} kg/m³: {} rounds", of.rho, field.rounds);
        assert!(!ticked || (took - 1.0 / 60.0).abs() < 1e-9, "ticks go all the step: {took} s");
    }
}
