use super::*;

const UNIT: f64 = 0.125;

fn voxels(lo: [i64; 3], hi: [i64; 3]) -> Vec<[i64; 3]> {
    (lo[0]..hi[0]).flat_map(|x| (lo[1]..hi[1]).flat_map(move |y| (lo[2]..hi[2]).map(move |z| [x, y, z]))).collect()
}

/**
 * A field of voxels that stand `still` and voxels that are `moving`, at
 * rest where they are, told of as a host tells: each holds on across
 * every face to the next of its kind, and, `welded`, of the other kind.
 */
fn world(unit: f64, material: Material, still: &[[i64; 3]], moving: &[[i64; 3]], welded: bool) -> Field {
    let moves: FastMap<[i64; 3], bool> = still.iter().map(|&v| (v, false)).chain(moving.iter().map(|&v| (v, true))).collect();
    let holds =
        |v: [i64; 3], f: usize| moves.get(&plus(v, VOXEL_FACES[f].map(i64::from))).is_some_and(|&other| welded || other == moves[&v]);
    let told: Vec<([i64; 3], Voxel)> = moves
        .iter()
        .map(|(&v, &moves)| (v, Voxel { still: !moves, holds: (0..6).filter(|&f| holds(v, f)).map(|f| 1 << f).sum(), fill: 1.0 }))
        .collect();
    let mut field = Field::new(unit, material);
    field.tell(&told);
    field
}

/**
 * `voxels`, as they are at rest, turned by `q` about their middle and
 * moved by `shift` sites: a site holds them wherever any of it is their
 * matter.
 */
fn place(field: &mut Field, voxels: &[[i64; 3]], q: Q, shift: V3) {
    let set: FastSet<[i64; 3]> = voxels.iter().copied().collect();
    field.sites.retain(|_, site| !set.contains(&site.own));
    let middle = scale(voxels.iter().fold([0.0; 3], |m, &v| add(m, mid(v))), 1.0 / voxels.len() as f64);
    let turn = matrix(q);
    let to = add(middle, shift);
    let mut cells: Vec<[i64; 3]> = voxels.iter().flat_map(|&v| around(floor(add(to, times(&turn, sub(mid(v), middle)))), 1)).collect();
    cells.sort_unstable();
    cells.dedup();
    for c in cells {
        let xi = add(middle, times_t(&turn, sub(mid(c), to)));
        let nearest =
            around(floor(xi), 1).filter(|v| set.contains(v)).min_by(|a, b| len(sub(mid(*a), xi)).total_cmp(&len(sub(mid(*b), xi))));
        let Some(own) = nearest else { continue };
        if field.seen(c).is_none() && field.fill(own, xi, &turn) > 0.0 {
            field.sites.insert(c, Site { own, xi, q, v: [0.0; 3], w: [0.0; 3] });
        }
    }
}

/** How much matter that moves `field` has, in voxels: its sites' shares. */
fn matter(field: &Field) -> f64 {
    field.shares().values().sum()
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
    let mut field = world(UNIT, WOOD, &[], &post, false);
    field.gravity = [0.0; 3];
    let q = about([1.0, 0.3, 0.2], 0.7);
    place(&mut field, &post, q, [0.3, 0.1, 0.7]);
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
    let mut field = world(UNIT, WOOD, &wall, &beam, true);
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
        still = if field.fastest() < 0.005 { still + 1 } else { 0 };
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

/** How high the highest of `field`'s matter that moves is. */
fn top(field: &Field) -> i64 {
    field.sites.keys().map(|s| s[1]).max().expect("matter")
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
    let mut field = world(UNIT, WOOD, &[ground, stump].concat(), &post, false);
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
    assert!(top(&field) < 3 && field.sites.keys().any(|s| s[0] > 12), "lying, off the stump: as high as {}", top(&field));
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
        let mut field = world(UNIT, weak(strong), &[wall, ground].concat(), &beam, true);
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
    let mut field = world(UNIT, weak(0.0002), &[ground, stump].concat(), &beam, false);
    let (rests, least) = settled(&mut field, beam.len(), 4.0);
    let left = matter(&field) / beam.len() as f64;
    assert!(rests && field.broke > 20, "at rest {rests}, broke {}", field.broke);
    assert!(least > 0.85 && (left - 1.0).abs() < 0.02, "matter {least} at least, {left} left");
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
        let mut field = world(UNIT, WOOD, &[ground, vec![under]].concat(), &[loose], false);
        place(&mut field, &[loose], q, [aside[0], -0.7, aside[1]]);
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
 * A block dropped onto the ground, the ground's top and the block each
 * as full as said, weighs that much of a full one and sinks a site
 * less the product of the two: not at all when both are full, as far
 * either way, and never half a site.
 */
#[test]
fn a_block_lies_as_far_into_the_ground_as_the_two_are_not_full() {
    for (ground, block, sinks) in [(1.0, 1.0, 0.0), (0.75, 1.0, 0.25), (1.0, 0.75, 0.25), (0.75, 0.875, 0.34375), (0.5, 1.0, 0.4)] {
        let (under, falls) = (voxels([-3, -2, -3], [5, 0, 5]), voxels([0, 1, 0], [2, 3, 2]));
        let mut field = world(UNIT, WOOD, &under, &falls, false);
        for (u, voxel) in field.rest.iter_mut() {
            voxel.fill = if voxel.still { if u[1] == -1 { ground } else { 1.0 } } else { block };
        }
        let weighs = matter(&field) / falls.len() as f64;
        let (rests, _) = settled(&mut field, falls.len(), 2.0);
        let (at, turned) = lies(&field, &falls);
        let into = 1.0 - at[1] / UNIT;
        assert!(
            (weighs - block).abs() < 1e-9 && rests && (into - sinks).abs() < 0.02 && turned < 1e-3,
            "ground {ground} full, block {block}: weighs {weighs} of a full one, at rest {rests}, {into} sites in, turned {turned}"
        );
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
        let moving: Vec<[i64; 3]> = post.iter().chain(far.then_some(&loose)).copied().collect();
        let mut field = world(UNIT, WOOD, &ground, &moving, false);
        place(&mut field, &post, about([1.0, 0.0, 0.5], 0.3), [0.2, -0.4, 0.1]);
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

/** Of what moves, per voxel: its momentum, its turning about its middle, and twice its energy of motion; each voxel as fast as its site has it. */
fn motion(field: &Field) -> (V3, V3, f64) {
    let mut keys: Vec<[i64; 3]> = field.sites.keys().copied().collect();
    keys.sort_unstable();
    let index: FastMap<[i64; 3], u32> = keys.iter().enumerate().map(|(i, &s)| (s, i as u32)).collect();
    // Of each voxel: where it is, how fast, and how fast it turns.
    let placed = field.placed(&index);
    let voxels: Vec<(V3, V3, V3)> =
        placed.iter().map(|u| (scale(u.middle, field.unit), u.speed, field.sites[&keys[u.site as usize]].w)).collect();
    let n = voxels.len() as f64;
    let at = scale(voxels.iter().fold([0.0; 3], |m, u| add(m, u.0)), 1.0 / n);
    let own = field.unit * field.unit / 6.0;
    let p = voxels.iter().fold([0.0; 3], |m, u| add(m, u.1));
    let l = voxels.iter().fold([0.0; 3], |m, u| add(m, add(cross(sub(u.0, at), u.1), scale(u.2, own))));
    let e: f64 = voxels.iter().map(|u| dot(u.1, u.1) + own * dot(u.2, u.2)).sum();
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
        let mut field = world(UNIT, WOOD, &[], &[block, vec![loose]].concat(), false);
        field.gravity = [0.0; 3];
        place(&mut field, &[loose], ID, [0.0, aside, aside]);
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

/** Where the middle of `voxels`, one rigid thing, is now, m, and how far it has turned, as its sites have it. */
fn lies(field: &Field, voxels: &[[i64; 3]]) -> (V3, f64) {
    let at = scale(voxels.iter().fold([0.0; 3], |m, &v| add(m, mid(v))), 1.0 / voxels.len() as f64);
    let sites: Vec<([i64; 3], Site)> =
        field.sites.iter().filter(|(_, site)| voxels.contains(&site.own)).map(|(&s, &site)| (s, site)).collect();
    let middle = |(s, site): &([i64; 3], Site)| add(mid(*s), times(&matrix(site.q), sub(at, site.xi)));
    let q = sites[0].1.q;
    (
        scale(sites.iter().fold([0.0; 3], |m, each| add(m, middle(each))), field.unit / sites.len() as f64),
        2.0 * len([q[1], q[2], q[3]]).atan2(q[0].abs()),
    )
}

/**
 * What falls with nothing under it gains speed as fast as it would, and
 * falls as far, while it is slow; fast, it is carried no farther in a
 * step than the most speed takes it.
 */
#[test]
fn what_falls_gains_speed_as_it_would_and_is_carried_no_faster_than_the_most_speed() {
    let block = voxels([0, 0, 0], [2, 2, 2]);
    let mut field = world(UNIT, WOOD, &[], &block, false);
    let (from, mut was) = (lies(&field, &block).0, lies(&field, &block).0);
    for n in 1..=240 {
        field.step();
        let (now, t) = (lies(&field, &block).0, field.time);
        assert!(was[1] - now[1] < MOST_SPEED * field.dt(), "step {n}: carried {} m", was[1] - now[1]);
        if n == 60 {
            let (drop, speed) = ((from[1] - now[1]) / (0.5 * 9.81 * t * t), field.fastest() / (9.81 * t));
            assert!((speed - 1.0).abs() < 1e-6 && (0.98..1.02).contains(&drop), "half a second: {speed} as fast, {drop} as far");
        }
        was = now;
    }
    assert!(field.fastest() > MOST_SPEED, "faster than it is carried: {} m/s", field.fastest());
}

/**
 * A block on a slope, the ground level and what pulls it turned: it
 * stays where friction can hold it, and slides as fast as friction lets
 * it where not, as Coulomb has it.
 */
#[test]
fn a_block_on_a_slope_stays_or_slides_as_friction_has_it() {
    for degrees in [25.0_f64, 40.0] {
        let (ground, block) = (voxels([-4, -2, -2], [40, 0, 6]), voxels([0, 0, 0], [4, 2, 4]));
        let mut field = world(UNIT, WOOD, &ground, &block, false);
        let slope = degrees.to_radians();
        field.gravity = [9.81 * slope.sin(), -9.81 * slope.cos(), 0.0];
        let from = lies(&field, &block).0;
        for _ in 0..120 {
            field.step();
        }
        let slid = lies(&field, &block).0[0] - from[0];
        let would = 0.5 * 9.81 * (slope.sin() - FRICTION * slope.cos()).max(0.0) * field.time * field.time;
        assert!((slid - would).abs() < 1e-3 + 0.03 * would, "{degrees}°: slid {slid} m, not {would}");
    }
}

/**
 * A post leaning on its corner on the ground topples as a rigid slab
 * about a corner that does not slip would, till it lies: alike of sites
 * 12.5 cm across and of sites twice that, the post as large.
 */
#[test]
fn a_post_topples_as_a_rigid_slab_does_whatever_the_size_of_its_sites() {
    for (unit, wide) in [(UNIT, 2), (2.0 * UNIT, 1)] {
        let (ground, post) = (voxels([-2 * wide, -2, -2 * wide], [12 * wide, 0, 3 * wide]), voxels([0, 0, 0], [wide, 8 * wide, wide]));
        let mut field = world(unit, WOOD, &ground, &post, false);
        let (lean, half) = (0.3_f64, wide as f64 / 2.0);
        place(&mut field, &post, about([0.0, 0.0, -1.0], lean), [0.0, 8.0 * half * (lean.cos() - 1.0) + half * lean.sin() + 0.01, 0.0]);
        // The slab: its middle as far from the corner, and that far off upright when it stands on its end.
        let (far, off) = (half * 65_f64.sqrt() * unit, (1.0_f64 / 8.0).atan());
        let would = |to: f64| {
            let (mut angle, mut rate, mut t, h) = (lean - off, 0.0, 0.0, 1e-5);
            while angle + off < to {
                rate += 3.0 * 9.81 / (4.0 * far) * angle.sin() * h;
                angle += rate * h;
                t += h;
            }
            t
        };
        let mut marks = vec![0.5, 0.8, 1.1];
        while field.time < 2.0 {
            field.step();
            if marks.first().is_some_and(|&to| lies(&field, &post).1 >= to) {
                let to = marks.remove(0);
                assert!(
                    (field.time - would(to)).abs() < 0.02 + field.dt(),
                    "sites {unit} m: to {to} rad in {} s, not {}",
                    field.time,
                    would(to)
                );
            }
        }
        let (at, turned) = lies(&field, &post);
        let lying = (at[1] - half * unit).abs() < 1e-3 && (turned - std::f64::consts::FRAC_PI_2).abs() < 1e-3;
        assert!(marks.is_empty() && lying && field.fastest() < 1e-3 && field.broke == 0, "sites {unit} m: lies {at:?}, turned {turned}");
    }
}

/**
 * A post a host tells of, standing on the ground and holding on to it,
 * stands; cut through, what is over the cut drops down it, and is shown
 * there: each site the voxel that was a site higher; and at a level
 * twice as fine, each site's eight parts the parts of that voxel.
 */
#[test]
fn what_a_host_tells_of_and_cuts_is_shown_where_it_comes_to_lie() {
    let (ground, post) = (voxels([-3, -2, -3], [5, 0, 5]), voxels([0, 0, 0], [2, 8, 2]));
    let all: FastSet<[i64; 3]> = ground.iter().chain(&post).copied().collect();
    let told = |voxels: &[[i64; 3]], moves: bool| -> Vec<([i64; 3], Voxel)> {
        let holds = |v: &[i64; 3]| (0..6).filter(|&f| all.contains(&plus(*v, VOXEL_FACES[f].map(i64::from)))).map(|f| 1 << f).sum();
        voxels.iter().map(|v| (*v, Voxel { still: !moves, holds: holds(v), fill: 1.0 })).collect()
    };
    let mut field = Field::new(UNIT, WOOD);
    field.tell(&told(&ground, false));
    field.tell(&told(&post, true));
    for _ in 0..60 {
        field.step();
    }
    assert!(
        field.fastest() < 1e-6 && field.shown(1, |_| true).iter().all(|&(site, xi, _)| site == floor(xi)),
        "it stands: {} m/s",
        field.fastest()
    );
    field.cut(&voxels([0, 2, 0], [2, 3, 2]).into_iter().map(|v| (v, None)).collect::<Vec<_>>());
    let (rests, _) = settled(&mut field, post.len() - 4, 2.0);
    for parts in [1, 2] {
        let shown = field.shown(parts, |_| true);
        assert!(rests && shown.len() == (post.len() - 4) * parts.pow(3) as usize, "at rest {rests}, {} sites shown", shown.len());
        for (site, xi, _) in shown {
            let dropped = i64::from(site[1] >= 2 * parts);
            assert_eq!(floor(xi), plus(site, [0, dropped * parts, 0]), "at {site:?}, {parts} parts a site");
        }
    }
}
