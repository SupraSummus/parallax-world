use super::*;

const UNIT: f64 = 0.125;

fn voxels(lo: [i64; 3], hi: [i64; 3]) -> Vec<[i64; 3]> {
    (lo[0]..hi[0]).flat_map(|x| (lo[1]..hi[1]).flat_map(move |y| (lo[2]..hi[2]).map(move |z| [x, y, z]))).collect()
}

/** The voxels of `field` that stand still but may move: asleep. */
fn asleep(field: &Field) -> impl Iterator<Item = [i64; 3]> {
    field.rest.iter().filter(|(_, v)| v.still && !v.fixed).map(|(&u, _)| u)
}

/** How much matter that may move `field` has, at all its levels, in voxels of the finest: its sites' shares, and what is asleep. */
fn matter(field: &Field) -> f64 {
    let (levels, level) = (field.levels(), |field: &Field| field.shares().values().sum::<f64>() + asleep(field).count() as f64);
    let finest = levels.last().expect("a level").unit;
    levels.iter().map(|field| level(field) * (field.unit / finest).powi(3)).sum()
}

/** A turn about `axis`, as far as `angle`. */
fn about(axis: V3, angle: f64) -> Q {
    exp(scale(axis, angle / len(axis)))
}

/**
 * A post in the air, turned askew to the lattice, moving and spinning
 * about its length, with nothing to pull it: each step it is carried, and
 * its sites read anew. It is to stay one rigid thing, though it turns
 * far: all its sites agree where each one's middle came from, and how it
 * is turned; none of its matter is lost; and no beam is strained.
 */
#[test]
fn what_turns_as_a_whole_is_carried_with_no_error() {
    let post = voxels([0, 0, 0], [2, 8, 2]);
    let mut field = Field::new(UNIT, WOOD, rest(post.iter().map(|&v| (v, false)), false));
    field.gravity = [0.0; 3];
    let q = about([1.0, 0.3, 0.2], 0.7);
    field.place(&post, q, [0.3, 0.1, 0.7]);
    let (spin, speed) = (scale(times(&matrix(q), [0.0, 1.0, 0.0]), 9.0), [0.5, 0.2, -0.3]);
    let middle = add([1.0, 4.0, 1.0], [0.3, 0.1, 0.7]);
    for (s, site) in &mut field.sites {
        (site.v, site.w) = (add(speed, cross(spin, scale(sub(mid(*s), middle), UNIT))), spin);
    }
    let whole = post.len() as f64;
    assert!((matter(&field) / whole - 1.0).abs() < 0.02, "placed: matter {}", matter(&field) / whole);
    let steps = 240;
    for _ in 0..steps {
        field.step();
        assert!((matter(&field) / whole - 1.0).abs() < 0.02, "matter {}", matter(&field) / whole);
    }
    let any = *field.sites.values().next().expect("a site");
    assert!(len(between(q, any.q)) > 1.0, "it turned {}", len(between(q, any.q)));
    for (&s, site) in &field.sites {
        assert!(len(between(any.q, site.q)) < 1e-9 && len(sub(site.w, spin)) < 1e-9, "turned alike");
        for t in around(s, 1).filter(|t| field.sites.contains_key(t)) {
            let says = field.seen(t).expect("a site").came(sub(mid(s), mid(t)));
            assert!(len(sub(says, site.xi)) < 1e-9, "{s:?} and {t:?} disagree by {}", len(sub(says, site.xi)));
        }
    }
}

/**
 * A beam out of a wall, under its own weight: how far its end sags, over
 * what beam theory has, shear and all, its matter as stiff against
 * sliding as along.
 */
fn sag(long: i64, thick: i64) -> f64 {
    let wall = voxels([-2, -2, -2], [0, thick + 2, thick + 2]);
    let beam = voxels([0, 0, 0], [long, thick, thick]);
    let mut field = Field::new(UNIT, WOOD, rest(wall.iter().map(|&v| (v, true)).chain(beam.iter().map(|&v| (v, false))), true));
    // Within a horizon: past it the beam, having left no site, is asleep, drawn unstrained.
    for _ in 0..240 {
        field.step();
    }
    let end = field.sites[&[long - 1, 0, 0]];
    let (l, t) = (long as f64 * UNIT, thick as f64 * UNIT);
    let (load, area, second) = (WOOD.rho * 9.81 * t * t, t * t, t.powi(4) / 12.0);
    let theory = load * l.powi(4) / (8.0 * WOOD.e * second) + load * l * l / (2.0 * (5.0 / 6.0) * WOOD.e / 2.0 * area);
    (end.xi[1] - 0.5) * UNIT / theory
}

#[test]
fn a_beam_out_of_a_wall_sags_as_beam_theory_has_it() {
    // Over by a site or so in its length: its sites are rigid, and bend only between them.
    for (long, thick) in [(16, 1), (16, 2)] {
        let sags = sag(long, thick);
        assert!((1.0..1.1).contains(&sags), "{long} long, {thick} thick: {sags} of theory");
    }
}

/** How fast the fastest of `field`'s matter moves, m/s, at any of its levels. */
fn fastest(field: &Field) -> f64 {
    field.levels().iter().flat_map(|level| level.sites.values()).map(|s| len(s.v)).fold(0.0, f64::max)
}

/**
 * Steps `field` till all of it has been still for half a second, `seconds`
 * at most: whether it came to rest, and the least matter it had on the
 * way, of `whole` voxels.
 */
fn settled(field: &mut Field, whole: usize, seconds: f64) -> (bool, f64) {
    let (mut least, mut still) = (1.0_f64, 0);
    for _ in 0..(seconds / field.dt()) as usize {
        field.step();
        least = least.min(matter(field) / whole as f64);
        still = if fastest(field) < 0.005 { still + 1 } else { 0 };
        if still as f64 * field.dt() > 0.5 {
            return (true, least);
        }
    }
    (false, least)
}

/** Wood, `weak` as strong. */
fn weak(weak: f64) -> Material {
    Material { tension: WOOD.tension * weak, compression: WOOD.compression * weak, shear: WOOD.shear * weak, ..WOOD }
}

/** The sites of `field` that hold matter that may move. */
fn lies(field: &Field) -> impl Iterator<Item = [i64; 3]> {
    field.sites.keys().copied().chain(asleep(field))
}

/** How high the highest of `field`'s matter that may move is. */
fn top(field: &Field) -> i64 {
    lies(field).map(|s| s[1]).max().expect("matter")
}

/**
 * A post two across on the edge of a stump, on the ground, pushed over
 * the edge: it topples off, falls and lies still, whole. Askew, the
 * samples of its sites count its matter a few parts in a hundred off.
 */
#[test]
fn a_post_topples_off_a_stump_and_lies_whole() {
    let (ground, stump) = (voxels([-12, -2, -12], [40, 0, 14]), voxels([0, 0, -1], [4, 4, 3]));
    let post = voxels([3, 4, 0], [5, 20, 2]);
    let still = ground.iter().chain(&stump).map(|&v| (v, true));
    let mut field = Field::new(UNIT, WOOD, rest(still.chain(post.iter().map(|&v| (v, false))), false));
    for (s, site) in &mut field.sites {
        let from = scale(sub(mid(*s), [4.0, 4.0, 0.0]), UNIT);
        (site.v, site.w) = (cross([0.0, 0.0, -0.6], [from[0], from[1], 0.0]), [0.0, 0.0, -0.6]);
    }
    let (rests, least) = settled(&mut field, post.len(), 4.0);
    let left = matter(&field) / post.len() as f64;
    assert!(
        rests && field.broke == 0 && least > 0.95 && (left - 1.0).abs() < 0.01,
        "at rest {rests}, broke {}, matter {least} at least, {left} left",
        field.broke
    );
    assert!(top(&field) < 3 && lies(&field).any(|s| s[0] > 12), "lying, off the stump: as high as {}", top(&field));
    // Drawn anew where it lies, it lies there still, whole, along the lattice.
    field.anew();
    let (rests, _) = settled(&mut field, post.len(), 1.0);
    assert!(rests && pieces(&field) == (1, post.len()) && top(&field) < 3, "drawn anew: at rest {rests}, {:?}", pieces(&field));
    assert!(matter(&field) == post.len() as f64 && fastest(&field) < 1e-6, "drawn anew: matter {}", matter(&field));
}

/**
 * A beam out of a wall, over the ground: of matter strong enough it
 * holds; of weaker it breaks at the wall, across the one face there, and
 * falls, and lies on the ground whole.
 */
#[test]
fn a_beam_out_of_a_wall_holds_or_breaks_at_the_wall_and_lies_whole() {
    for (strong, broke, high) in [(0.02, 0, 4), (0.005, 1, 0)] {
        let (wall, ground) = (voxels([-2, 2, -2], [0, 8, 3]), voxels([-4, -2, -8], [30, 0, 9]));
        let beam = voxels([0, 4, 0], [12, 5, 1]);
        let still = wall.iter().chain(&ground).map(|&v| (v, true));
        let mut field = Field::new(UNIT, weak(strong), rest(still.chain(beam.iter().map(|&v| (v, false))), true));
        let (rests, least) = settled(&mut field, beam.len(), 4.0);
        assert!(rests && least > 0.98, "{strong}: at rest {rests}, matter {least} at least");
        assert!(field.broke == broke && top(&field) == high, "{strong}: broke {}, as high as {}", field.broke, top(&field));
    }
}

/**
 * A weak beam dropped flat on a stump under its middle breaks over it,
 * into many pieces: they come to rest in their heaps, and none of its
 * matter is lost.
 */
#[test]
fn a_weak_beam_dropped_on_a_stump_breaks_and_its_pieces_lie_still() {
    let (ground, stump) = (voxels([-12, -2, -8], [24, 0, 9]), voxels([5, 0, -1], [7, 3, 3]));
    let beam = voxels([2, 7, 0], [10, 9, 2]);
    let still = ground.iter().chain(&stump).map(|&v| (v, true));
    let mut field = Field::new(UNIT, weak(0.0002), rest(still.chain(beam.iter().map(|&v| (v, false))), false));
    let (rests, least) = settled(&mut field, beam.len(), 4.0);
    let left = matter(&field) / beam.len() as f64;
    assert!(rests && field.broke > 20, "at rest {rests}, broke {}", field.broke);
    assert!(least > 0.95 && (left - 1.0).abs() < 0.02, "matter {least} at least, {left} left");
    // Drawn anew, the heaps lie as they lay, a voxel a site.
    let before = pieces(&field);
    field.anew();
    let (rests, _) = settled(&mut field, beam.len(), 1.0);
    assert!(rests && pieces(&field) == before && before.1 == beam.len(), "drawn anew: at rest {rests}, {:?} of {before:?}", pieces(&field));
}

/**
 * A voxel dropped on another, askew to it, lies where it lands, flat:
 * held by a corner of each in the other and the edges that cross
 * between; with a face in the plane of one of the other's, by corners on
 * that plane; and turned an eighth, no corner of either in the other, by
 * the edges that cross alone.
 */
#[test]
fn a_voxel_dropped_on_another_lies_on_it_however_it_is_placed() {
    let eighth = about([0.0, 1.0, 0.0], std::f64::consts::FRAC_PI_4);
    for (q, aside) in [(ID, [0.3, 0.4]), (ID, [0.4, 0.0]), (eighth, [0.0, 0.0])] {
        let (ground, under, loose) = (voxels([-3, -2, -3], [4, 0, 4]), [0, 0, 0], [0, 2, 0]);
        let still = ground.iter().chain([&under]).map(|&v| (v, true));
        let mut field = Field::new(UNIT, WOOD, rest(still.chain([(loose, false)]), false));
        field.place(&[loose], q, [aside[0], -0.7, aside[1]]);
        let (rests, least) = settled(&mut field, 1, 2.0);
        assert!(rests && least > 0.7, "{aside:?}: at rest {rests}, matter {least} at least");
        // Where the voxel's middle is, and which way its top faces, as any of its sites has it.
        let (s, site) = field.sites.iter().next().expect("a site");
        let turn = matrix(site.q);
        let lies = sub(add(mid(*s), times(&turn, sub(mid(loose), site.xi))), [0.5 + aside[0], 1.5, 0.5 + aside[1]]);
        assert!(len(lies) < 1e-3 && turn[1][1] > 1.0 - 1e-6, "{aside:?}: off by {lies:?}, its top {:?}", turn.map(|row| row[1]));
    }
}

/**
 * What matter does is no matter of what else moves far from it: a post
 * dropped askew lands alike with a voxel flying off, far away and fast,
 * as with none. To what the rounds leave: they end for all at once.
 */
#[test]
fn what_moves_far_off_changes_nothing() {
    let fall = |far: bool| {
        let (ground, post, loose) = (voxels([-6, -2, -6], [8, 0, 8]), voxels([0, 2, 0], [2, 8, 2]), [60, 30, 0]);
        let moving = post.iter().chain(far.then_some(&loose)).map(|&v| (v, false));
        let mut field = Field::new(UNIT, WOOD, rest(ground.iter().map(|&v| (v, true)).chain(moving), false));
        field.place(&post, about([1.0, 0.0, 0.5], 0.3), [0.2, -0.4, 0.1]);
        if far {
            field.sites.get_mut(&loose).expect("a site").v = [14.0, 0.0, 0.0];
        }
        for _ in 0..40 {
            field.step();
        }
        let mut sites: Vec<([i64; 3], Site)> = field.sites.into_iter().filter(|(_, site)| site.own != loose).collect();
        sites.sort_unstable_by_key(|(s, _)| *s);
        sites
    };
    let (alone, with) = (fall(false), fall(true));
    assert!(alone.len() == with.len() && alone.iter().any(|(_, site)| len(site.w) > 0.1), "it lands, and turns");
    for ((s, a), (t, b)) in alone.iter().zip(&with) {
        let off = len(sub(a.xi, b.xi)).max(len(sub(a.v, b.v)));
        assert!(s == t && off < 1e-6, "{s:?} and {t:?}: off by {off}");
    }
}

/** How many pieces what moves of `field` is, by the faces it holds on across; and how many voxels. */
fn pieces(field: &Field) -> (usize, usize) {
    let mut left: FastSet<[i64; 3]> = field.rest.iter().filter(|(_, v)| !v.fixed).map(|(&u, _)| u).collect();
    let (all, mut count) = (left.len(), 0);
    while let Some(&first) = left.iter().next() {
        left.remove(&first);
        count += 1;
        let mut todo = vec![first];
        while let Some(u) = todo.pop() {
            for way in ways(field.rest[&u].holds, field.rest[&u].joins) {
                if left.remove(&plus(u, way)) {
                    todo.push(plus(u, way));
                }
            }
        }
    }
    (count, all)
}

/** Of what moves, per voxel: its momentum, its turning about its middle, and twice its energy of motion; each voxel as fast as its site has it. */
fn motion(field: &Field) -> (V3, V3, f64) {
    // Of each voxel stepped, at whichever level: where it is, how fast, how fast it turns, how heavy, and how far across.
    let mut voxels: Vec<(V3, V3, V3, f64, f64)> = Vec::new();
    for field in field.levels() {
        let mut keys: Vec<[i64; 3]> = field.sites.keys().copied().collect();
        keys.sort_unstable();
        let index: FastMap<[i64; 3], u32> = keys.iter().enumerate().map(|(i, &s)| (s, i as u32)).collect();
        voxels.extend(field.placed(&index, |_| true).iter().map(|u| {
            let site = field.sites[&keys[u.site as usize]];
            let v = add(site.v, scale(cross(site.w, sub(u.middle, u.from)), field.unit));
            (scale(u.middle, field.unit), v, site.w, field.rest[&u.voxel].matter * field.unit.powi(3), field.unit)
        }));
    }
    let n: f64 = voxels.iter().map(|u| u.3).sum();
    let at = scale(voxels.iter().fold([0.0; 3], |m, u| add(m, scale(u.0, u.3))), 1.0 / n);
    let own = |u: &(V3, V3, V3, f64, f64)| u.4 * u.4 / 6.0;
    let p = voxels.iter().fold([0.0; 3], |m, u| add(m, scale(u.1, u.3)));
    let l = voxels.iter().fold([0.0; 3], |m, u| add(m, scale(add(cross(sub(u.0, at), u.1), scale(u.2, own(u))), u.3)));
    let e: f64 = voxels.iter().map(|u| u.3 * (dot(u.1, u.1) + own(u) * dot(u.2, u.2))).sum();
    (scale(p, 1.0 / n), scale(l, 1.0 / n), e / n)
}

/**
 * A voxel that flies into a block at rest in the air, nothing pulling
 * either, moves on with it: the momentum of the two is kept, and shared,
 * in a few rounds, though a contact is far stiffer than either is heavy.
 */
#[test]
fn a_voxel_that_flies_into_a_block_moves_on_with_it() {
    for (speed, aside) in [(2.0, 0.0), (8.0, 0.3)] {
        let (block, loose) = (voxels([0, 0, 0], [3, 3, 3]), [-3, 1, 1]);
        let mut field = Field::new(UNIT, WOOD, rest(block.iter().chain([&loose]).map(|&v| (v, false)), false));
        field.gravity = [0.0; 3];
        field.place(&[loose], ID, [0.0, aside, aside]);
        for site in field.sites.values_mut().filter(|site| site.own == loose) {
            site.v = [speed, 0.0, 0.0];
        }
        let (before, mut rounds) = (motion(&field), 0);
        for _ in 0..60 {
            field.step();
            rounds = rounds.max(field.rounds);
        }
        let after = motion(&field);
        let (lost, together) = (len(sub(after.0, before.0)) / len(before.0), dot(before.0, before.0));
        assert!(lost < 1e-3 && rounds < 32, "{aside}: momentum off by {lost} of it, in {rounds} rounds");
        assert!((0.999 * together..1.2 * together).contains(&after.2), "{aside}: energy {} of moving on together", after.2 / together);
    }
}

/**
 * Things two voxels thick or more, askew to the lattice, flying and
 * spinning, drawn anew: each voxel has a site of its own, at rest there,
 * and none is lost; the thing is one piece still; its momentum is what it
 * was; and it flies on whole, turning nearly as it did, with no more
 * energy.
 */
#[test]
fn what_is_drawn_anew_keeps_its_matter_whole_and_as_fast() {
    for hi in [[2, 8, 2], [3, 9, 3], [6, 2, 6]] {
        let shape = voxels([0; 3], hi);
        let mut field = Field::new(UNIT, WOOD, rest(shape.iter().map(|&v| (v, false)), false));
        field.gravity = [0.0; 3];
        field.place(&shape, about([1.0, 0.3, 0.2], 0.7), [0.3, 0.1, 0.7]);
        let (spin, speed) = ([0.3, 2.0, 1.0], [0.5, 0.2, -0.3]);
        let middle = add(scale(real(hi), 0.5), [0.3, 0.1, 0.7]);
        for (s, site) in &mut field.sites {
            (site.v, site.w) = (add(speed, cross(spin, scale(sub(mid(*s), middle), UNIT))), spin);
        }
        for _ in 0..40 {
            field.step();
        }
        let before = motion(&field);
        field.anew();
        let after = motion(&field);
        assert!(pieces(&field) == (1, shape.len()), "{hi:?}: {:?} pieces, voxels", pieces(&field));
        assert!(field.sites.iter().all(|(s, site)| site.own == *s && site.xi == mid(*s) && site.q == ID), "{hi:?}: at rest where it is");
        assert!(matter(&field) == shape.len() as f64 && len(sub(after.0, before.0)) < 1e-12, "{hi:?}: matter {}", matter(&field));
        for _ in 0..40 {
            field.step();
        }
        let later = motion(&field);
        assert!(field.broke == 0 && pieces(&field).0 == 1, "{hi:?}: broke {}, {} pieces", field.broke, pieces(&field).0);
        let (flies, turns, energy) = (len(sub(later.0, before.0)) / len(before.0), len(later.1) / len(before.1), later.2 / before.2);
        assert!(
            flies < 0.01 && (0.95..1.05).contains(&turns) && (0.9..1.0).contains(&energy),
            "{hi:?}: off by {flies}, turning {turns}, energy {energy}"
        );
    }
}

/**
 * A slab and a post one voxel thick, askew, flying and spinning, drawn
 * anew time after time: drawn askew they have too few faces to hold on
 * across, and hold on across edges and corners; each is one piece still,
 * all its matter there, nothing of it broken.
 */
#[test]
fn what_is_one_voxel_thick_is_drawn_anew_whole() {
    for (hi, times) in [([6, 1, 6], 4), ([1, 8, 1], 2)] {
        let shape = voxels([0; 3], hi);
        let mut field = Field::new(UNIT, WOOD, rest(shape.iter().map(|&v| (v, false)), false));
        field.gravity = [0.0; 3];
        field.place(&shape, about([1.0, 0.3, 0.2], 0.7), [0.3, 0.1, 0.7]);
        let (spin, speed) = ([0.3, 2.0, 1.0], [0.5, 0.2, -0.3]);
        let middle = add(scale(real(hi), 0.5), [0.3, 0.1, 0.7]);
        for (s, site) in &mut field.sites {
            (site.v, site.w) = (add(speed, cross(spin, scale(sub(mid(*s), middle), UNIT))), spin);
        }
        for time in 0..times {
            field.anew();
            assert!(field.rest.values().any(|v| v.joins != 0), "{hi:?}, time {time}: held across edges");
            assert!(matter(&field) == shape.len() as f64, "{hi:?}, time {time}: matter {}", matter(&field));
            for _ in 0..40 {
                field.step();
            }
            assert!(pieces(&field) == (1, shape.len()) && field.broke == 0, "{hi:?}, time {time}: {:?} pieces, voxels", pieces(&field));
        }
    }
}

/** Steps `field` till none of it is awake, `seconds` at most: whether none is. */
fn sleeps(field: &mut Field, seconds: f64) -> bool {
    for _ in 0..(seconds / field.dt()) as usize {
        if field.sites.is_empty() {
            return true;
        }
        field.step();
    }
    field.sites.is_empty()
}

/**
 * A post standing on the ground, which no horizon moves off its sites,
 * falls asleep: no site of it is stepped. Cut through, both parts wake,
 * the upper falls onto the lower, and they sleep again where they lie.
 * The lower cut off the ground then falls a site, and the upper, asleep
 * and resting on it, wakes and follows.
 */
#[test]
fn what_no_horizon_moves_sleeps_till_what_it_rests_on_goes() {
    let (ground, post) = (voxels([-4, -2, -4], [6, 0, 6]), voxels([0, 0, 0], [2, 9, 2]));
    let mut field = Field::new(UNIT, WOOD, rest(ground.iter().map(|&v| (v, true)).chain(post.iter().map(|&v| (v, false))), false));
    assert!(sleeps(&mut field, 3.0) && (top(&field), pieces(&field)) == (8, (1, 36)), "standing, asleep");
    field.cut(&voxels([0, 4, 0], [2, 5, 2]));
    assert!(field.sites.len() == 32, "both parts awake: {} sites", field.sites.len());
    assert!(sleeps(&mut field, 6.0) && (top(&field), pieces(&field)) == (7, (2, 32)), "the upper on the lower: {}", top(&field));
    field.cut(&voxels([0, 0, 0], [2, 1, 2]));
    assert!(field.sites.len() == 12, "the lower awake, the upper asleep on it: {} sites", field.sites.len());
    assert!(sleeps(&mut field, 6.0) && (top(&field), pieces(&field)) == (6, (2, 28)), "both a site lower: {}", top(&field));
}

/**
 * A post hanging from a ceiling, asleep, is cut off it: all of it wakes,
 * not only what was by the cut, and falls to the ground; though the
 * world is drawn anew a few steps after the cut, before it has left its
 * sites.
 */
#[test]
fn what_hangs_asleep_falls_when_cut_off() {
    let (ground, ceiling) = (voxels([-4, -2, -4], [6, 0, 6]), voxels([-2, 14, -2], [4, 16, 4]));
    let post = voxels([0, 6, 0], [2, 14, 2]);
    let fixed = ground.iter().chain(&ceiling).map(|&v| (v, true));
    let mut field = Field::new(UNIT, WOOD, rest(fixed.chain(post.iter().map(|&v| (v, false))), true));
    assert!(sleeps(&mut field, 3.0) && top(&field) == 13, "hanging, asleep");
    for _ in 0..HORIZON - 6 {
        field.step();
    }
    field.cut(&voxels([0, 13, 0], [2, 14, 2]));
    assert!(field.sites.len() == 28, "all of it awake: {} sites", field.sites.len());
    assert!(sleeps(&mut field, 8.0) && pieces(&field).1 == 28 && top(&field) < 8, "fallen: as high as {}", top(&field));
}

/**
 * Posts stepped two levels up, their sites four voxels across, askew,
 * flying and spinning: drawn anew, each is drawn at the finest level, all
 * its voxels there, in one piece, and each level above read from the one
 * below, its matter and momentum what they were; it flies on turning
 * nearly as it did, with no more energy. One of them is a site thick at
 * its level, and whole all the same: it is four voxels thick within.
 */
#[test]
fn what_is_stepped_coarsely_is_drawn_anew_at_the_finest_level() {
    for hi in [[8, 32, 8], [4, 32, 4]] {
        let shape = voxels([0; 3], hi);
        let finest = Field::new(UNIT, WOOD, rest(shape.iter().map(|&v| (v, false)), false));
        let mut field = Field::over(Field::over(finest));
        field.gravity = [0.0; 3];
        let coarse: Vec<[i64; 3]> = field.rest.keys().copied().collect();
        field.place(&coarse, about([1.0, 0.3, 0.2], 0.7), [0.3, 0.1, 0.7]);
        let (spin, speed, unit) = ([0.3, 2.0, 1.0], [0.5, 0.2, -0.3], field.unit);
        let middle = add(scale(real(hi), 0.5 * UNIT / unit), [0.3, 0.1, 0.7]);
        for (s, site) in &mut field.sites {
            (site.v, site.w) = (add(speed, cross(spin, scale(sub(mid(*s), middle), unit))), spin);
        }
        for time in 0..3 {
            for _ in 0..40 {
                field.step();
            }
            let before = motion(&field);
            field.anew();
            let after = motion(&field);
            let finest = field.finer.as_ref().and_then(|finer| finer.finer.as_ref()).expect("two levels below");
            assert!(pieces(finest) == (1, shape.len()), "{hi:?}, time {time}: {:?} pieces, voxels", pieces(finest));
            let voxels = matter(&field);
            assert!((voxels - shape.len() as f64).abs() < 1e-9 && field.broke == 0, "{hi:?}, time {time}: matter {voxels}");
            assert!(len(sub(after.0, before.0)) < 1e-9, "{hi:?}, time {time}: momentum {:?} of {:?}", after.0, before.0);
            // The first time it is drawn askew, its voxels are no longer whole ones at its level: no measure of how it turns.
            let (turns, energy) = (len(after.1) / len(before.1), after.2 / before.2);
            assert!(
                time == 0 || (0.95..1.05).contains(&turns) && (0.9..1.0).contains(&energy),
                "{hi:?}, time {time}: turning {turns}, energy {energy}"
            );
        }
    }
}

/**
 * A post stepped two levels up, dropped flat or askew on ground that
 * lies along no face of its sites: what it meets is found at the finest
 * level, so it lands on the ground, not a site above it, and lies still,
 * unbroken. Drawn anew, it is whole, and lies on the ground.
 */
#[test]
fn what_is_stepped_coarsely_meets_the_ground_at_the_finest_level() {
    for (post, q, high) in [(voxels([0, 6, 0], [8, 14, 24]), ID, 9), (voxels([0, 10, 0], [8, 18, 24]), about([1.0, 0.3, 0.2], 0.5), 11)] {
        let ground = voxels([-8, -2, -8], [20, 1, 36]);
        let finest = Field::new(UNIT, WOOD, rest(ground.iter().map(|&v| (v, true)).chain(post.iter().map(|&v| (v, false))), false));
        let mut field = Field::over(Field::over(finest));
        let coarse: Vec<[i64; 3]> = field.rest.keys().copied().collect();
        field.place(&coarse, q, [0.0; 3]);
        for _ in 0..90 {
            field.step();
        }
        assert!(fastest(&field) < 1e-3 && field.broke == 0, "at rest: as fast as {}, broke {}", fastest(&field), field.broke);
        field.anew();
        let (pieces, low, top) = lying(&field);
        assert!(pieces == (1, post.len()) && low == 1 && top <= high, "drawn anew: {pieces:?}, from {low} to {top}");
    }
}

/** How many sites each level of `field` steps, coarse to fine. */
fn sites(field: &Field) -> Vec<usize> {
    field.levels().iter().map(|level| level.sites.len()).collect()
}

/** What may move of `field`, at its finest level: how many pieces and voxels, and from how low to how high. */
fn lying(field: &Field) -> ((usize, usize), i64, i64) {
    let finest = *field.levels().last().expect("a level");
    let high: Vec<i64> = finest.rest.iter().filter(|(_, v)| !v.fixed).map(|(u, _)| u[1]).collect();
    (pieces(finest), *high.iter().min().expect("matter"), high.iter().max().expect("matter") + 1)
}

/**
 * Two posts stepped two levels up, one dropped across the other, which
 * lies on the ground. Where they come near, their voxels that are matter
 * only in part are stepped as their eights, down to the finest level,
 * the rest as coarsely as before: none of their matter is lost, and they
 * come to rest unbroken. Drawn anew, they are two, one on the other.
 */
#[test]
fn two_things_stepped_coarsely_lie_on_each_other_as_two() {
    let ground = voxels([-8, -2, -8], [24, 1, 24]);
    let (under, over) = (voxels([0, 1, 4], [16, 9, 12]), voxels([4, 11, 0], [12, 19, 16]));
    let all = ground.iter().map(|&v| (v, true)).chain(under.iter().chain(&over).map(|&v| (v, false)));
    let mut field = Field::over(Field::over(Field::new(UNIT, WOOD, rest(all, false))));
    assert!(sites(&field)[2] == 0, "stepped coarsely: sites {:?}", sites(&field));
    let whole = (under.len() + over.len()) as f64;
    for step in 0..60 {
        field.step();
        assert!((matter(&field) - whole).abs() < 1e-9, "step {step}: matter {}", matter(&field));
    }
    let stepped = sites(&field);
    assert!(stepped[0] > 0 && stepped[2] > 0 && stepped[2] < 256, "finer where they meet: sites {stepped:?}");
    assert!(fastest(&field) < 1e-3 && field.broke == 0, "at rest: as fast as {}, broke {}", fastest(&field), field.broke);
    field.anew();
    assert!(lying(&field) == ((2, under.len() + over.len()), 1, 17), "drawn anew: {:?}", lying(&field));
}

/**
 * A post on a stump that stands still, holding on to it, stepped two
 * levels up: the stump is a voxel of the finest level alone, and the
 * post stands by the faces it holds on across there. Cut off, all of it
 * is awake, the voxels by the cut stepped at the levels below; it drops
 * on what is left on the stump, and stands. Drawn anew, they are two.
 */
#[test]
fn what_holds_on_to_what_stands_still_stands_stepped_coarsely_till_cut_off() {
    let (stump, post) = (voxels([0, 0, 0], [8, 3, 8]), voxels([0, 3, 0], [8, 35, 8]));
    let all = stump.iter().map(|&v| (v, true)).chain(post.iter().map(|&v| (v, false)));
    let mut field = Field::over(Field::over(Field::new(UNIT, WOOD, rest(all, true))));
    for _ in 0..60 {
        field.step();
    }
    assert!(sites(&field)[1..] == [0, 0] && !field.ties.is_empty(), "stepped coarsely: sites {:?}", sites(&field));
    assert!(fastest(&field) < 1e-3 && field.broke == 0, "standing: as fast as {}, broke {}", fastest(&field), field.broke);
    assert!(matter(&field) == post.len() as f64, "standing: matter {}", matter(&field));
    field.cut(&voxels([0, 6, 0], [8, 7, 8]));
    assert!(sites(&field)[1] > 0, "finer by the cut: sites {:?}", sites(&field));
    for _ in 0..90 {
        field.step();
    }
    let left = post.len() - 64;
    assert!(fastest(&field) < 1e-3 && field.broke == 0, "cut off: as fast as {}, broke {}", fastest(&field), field.broke);
    assert!((matter(&field) - left as f64).abs() < 1e-9, "cut off: matter {}", matter(&field));
    field.anew();
    assert!(lying(&field) == ((2, left), 3, 34), "drawn anew: {:?}", lying(&field));
}

/**
 * A beam out of a wall, over the ground, stepped two levels up. Of
 * matter strong enough it holds, by the faces of the finest level it
 * holds on to the wall across. Of weaker, what is past its strength is
 * stepped as its eights from there, down to the finest level, and breaks
 * there: by the wall, as it does stepped at that level throughout; and
 * it falls, and lies on the ground.
 */
#[test]
fn what_is_stepped_coarsely_breaks_at_the_finest_level() {
    for (strong, breaks) in [(0.03, false), (0.012, true)] {
        let (wall, ground) = (voxels([-4, 4, -4], [0, 20, 8]), voxels([-8, -2, -8], [48, 0, 12]));
        let beam = voxels([0, 8, 0], [32, 12, 4]);
        let still = wall.iter().chain(&ground).map(|&v| (v, true));
        let finest = Field::new(UNIT, weak(strong), rest(still.chain(beam.iter().map(|&v| (v, false))), true));
        let mut field = Field::over(Field::over(finest));
        for _ in 0..120 {
            field.step();
        }
        assert!(fastest(&field) < 1e-3 && (field.broke > 0) == breaks, "{strong}: as fast as {}, broke {}", fastest(&field), field.broke);
        assert!((matter(&field) - beam.len() as f64).abs() < 1e-9, "{strong}: matter {}", matter(&field));
        assert!(breaks || sites(&field)[1..] == [0, 0], "{strong}: sites {:?}", sites(&field));
        field.anew();
        let finest = *field.levels().last().expect("a level");
        let fell = finest.rest.iter().filter(|(u, v)| !v.fixed && u[1] < 4).count();
        let stays = finest.rest.iter().filter(|(u, v)| !v.fixed && u[1] >= 4).all(|(u, _)| breaks && u[0] < 2 || !breaks && u[1] >= 8);
        assert!(stays && (fell > 480) == breaks, "{strong}: {fell} voxels fell, {:?}", lying(&field));
    }
}
