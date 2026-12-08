use super::*;

const SIZE: f64 = 0.125;

fn voxels(lo: [i64; 3], hi: [i64; 3]) -> Vec<[i64; 3]> {
    (lo[0]..hi[0]).flat_map(|x| (lo[1]..hi[1]).flat_map(move |y| (lo[2]..hi[2]).map(move |z| [x, y, z]))).collect()
}

/** A field of `materials`: voxels `still` stand still, of the first; `moving`, of each its own, whole, `anchored` to what stands still next to them. */
fn world(materials: &[Material], still: &[[i64; 3]], moving: &[([i64; 3], u8)], anchored: bool) -> Field {
    let mut field = Field::new(SIZE, materials);
    for &v in still {
        field.stand(v, 0);
    }
    let set: lattice::FastSet<[i64; 3]> = still.iter().copied().collect();
    for &(v, m) in moving {
        let next = (0..6).any(|f| set.contains(&add3(v, lattice::VOXEL_FACES[f].map(i64::from))));
        field.add(v, m, 1.0, lattice::HOLDS_ALL, anchored && next);
    }
    field
}

fn add3(a: [i64; 3], b: [i64; 3]) -> [i64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn of(voxels: &[[i64; 3]], m: u8) -> Vec<([i64; 3], u8)> {
    voxels.iter().map(|&v| (v, m)).collect()
}

/** Where the middle of `points` is, m. */
fn middle(points: &[Point]) -> V3 {
    let whole: f64 = points.iter().map(|p| p.mass).sum();
    scale(points.iter().fold([0.0; 3], |m, p| add(m, scale(p.x, p.mass))), 1.0 / whole)
}

/** Steps `field` for `seconds`, `most` long each at most. */
fn run(field: &mut Field, seconds: f64, most: f64) {
    let end = field.time + seconds;
    while field.time < end {
        field.step(most.min(end - field.time).max(1e-6));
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

/** A block of wood in the air falls as anything does, whole. */
#[test]
fn what_falls_falls_as_it_would() {
    let block = voxels([0, 0, 0], [4, 4, 4]);
    let mut field = world(&[WOOD], &[], &of(&block, 0), false);
    let was = middle(&field.points);
    let t = 0.5;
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
    let mut field = world(&[WOOD], &[], &of(&post, 0), false);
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
    let mut field = world(&[WOOD], &wall, &of(&beam, 0), true);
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

/** Steps `field` till it has moved slower than 5 cm/s for half a second, `seconds` at most: whether it did. */
fn settled(field: &mut Field, seconds: f64) -> bool {
    let (end, mut still) = (field.time + seconds, 0.0);
    while field.time < end {
        let dt = field.step(0.01);
        still = if field.fastest() < 0.05 { still + dt } else { 0.0 };
        if still > 0.5 {
            return true;
        }
    }
    false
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
 * and falls. Landing, it may break again.
 */
#[test]
fn a_beam_out_of_a_wall_holds_or_breaks_at_the_wall() {
    for (strong, holds) in [(1.0, true), (0.0125, false)] {
        let (wall, ground) = (voxels([-4, 0, -4], [0, 12, 6]), voxels([-6, -4, -8], [40, 0, 10]));
        let beam = voxels([0, 6, 0], [24, 8, 2]);
        let mut field = world(&[weak(strong)], &[wall, ground].concat(), &of(&beam, 0), true);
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
    let mut field = world(&[WOOD], &ground, &of(&post, 0), false);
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
    let mut field = world(&[WOOD], &ground, &of(&post, 0), true);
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
    let mut field = world(&[WOOD], &ground, &of(&post, 0), true);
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
        let mut field = world(&[WOOD], &ground, &of(&block, 0), false);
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

/** A column of soil broken loose slumps into a heap no steeper than its friction holds. */
#[test]
fn soil_broken_slumps_into_a_heap() {
    let ground = voxels([-30, -2, -30], [30, 0, 30]);
    let column = voxels([-3, 0, -3], [3, 24, 3]);
    let mut field = world(&[SOIL], &ground, &of(&column, 0), false);
    for p in &mut field.points {
        p.broken = true;
    }
    let rests = settled(&mut field, 6.0);
    let (high, wide) = field.points.iter().fold((0.0f64, 0.0f64), |(h, w), p| (h.max(p.x[1]), w.max(p.x[0].hypot(p.x[2]))));
    let slope = high / (wide - 3.0 * SIZE);
    assert!(rests && slope < SOIL.friction * 1.3 && high < 12.0 * SIZE, "at rest {rests}, {high} m high, {wide} m wide");
}

/** Soil, the ground below it standing still, a blast under its face: what is struck is thrown out, and leaves a hole. */
#[test]
fn soil_blasted_leaves_a_crater() {
    let ground = voxels([-16, -10, -16], [16, -8, 16]);
    let soil = voxels([-16, -8, -16], [16, 0, 16]);
    let mut field = world(&[SOIL], &ground, &of(&soil, 0), true);
    let at = [0.0, -0.25, 0.0];
    field.blast(at, 1.0, 3e5);
    run(&mut field, 0.3, 0.01);
    let left = field.points.iter().filter(|p| len(sub(p.x, at)) < 0.4).count();
    let thrown = field.points.iter().filter(|p| p.x[1] > 0.25).count();
    assert!(left < 20 && thrown > 50, "{left} left in the hole, {thrown} thrown over it");
}

/** A post cut through, toppling off its stump, thick enough that threads share each part of a step: it is where it is stepped alone, to the last bit. */
#[test]
fn threads_find_what_one_does() {
    let ground = voxels([-6, -2, -6], [12, 0, 8]);
    let post: Vec<[i64; 3]> = voxels([0, 0, 0], [4, 16, 4]).into_iter().filter(|v| v[1] != 4).collect();
    let stepped = |crew: Crew| {
        let mut field = world(&[WOOD], &ground, &of(&post, 0), true);
        field.crew = crew;
        for p in field.points.iter_mut().filter(|p| p.voxel[1] > 4) {
            p.v = cross([0.0, 0.0, -0.6], sub(p.x, [2.0 * SIZE, 5.0 * SIZE, 0.0]));
        }
        run(&mut field, 0.1, 0.01);
        field.points.iter().map(|p| (p.x, p.v)).collect::<Vec<_>>()
    };
    assert!(stepped(Crew::alone()) == stepped(Crew::new(3, |work| _ = std::thread::spawn(work))));
}
