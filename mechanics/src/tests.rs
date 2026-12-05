use super::*;
use lattice::{HOLDS_ALL, Holds, opposite};

const UNIT: f64 = 0.125;

/**
 * A lattice of level 0: the ground (`ground`, holding on across
 * `ground_holds`), and the sites of cells asleep; across which faces
 * each site holds on, as woken or as it fell asleep.
 */
struct World<'a> {
    ground: &'a dyn Fn([i64; 3]) -> bool,
    ground_holds: Holds,
    holds: FastMap<[i64; 3], Holds>,
    asleep: FastSet<[i64; 3]>,
}

impl Lattice for World<'_> {
    fn asleep(&mut self, s: [i64; 3]) -> Option<Material> {
        (self.asleep.contains(&s) || (self.ground)(s)).then_some(WOOD)
    }

    fn joined(&mut self, s: [i64; 3], f: usize) -> bool {
        let holds = |s: [i64; 3]| self.holds.get(&s).copied().unwrap_or(if (self.ground)(s) { self.ground_holds } else { 0 });
        let t = faces(s).nth(f).expect("a face");
        holds(s) & 1 << f != 0 && holds(t) & 1 << opposite(f) != 0
    }
}

/** Cells of `material` at `sites`, holding on across every face. */
fn of(material: Material, sites: impl Iterator<Item = [i64; 3]>) -> Vec<Cell<()>> {
    let mass = material.rho * UNIT * UNIT * UNIT;
    sites.map(|site| Cell { site, mass, material, bears: true, holds: HOLDS_ALL, what: () }).collect()
}

/** A block of wood: sites from `lo` to `hi`, not that. */
fn block(lo: [i64; 3], hi: [i64; 3]) -> Vec<Cell<()>> {
    of(WOOD, (lo[0]..hi[0]).flat_map(move |x| (lo[1]..hi[1]).flat_map(move |y| (lo[2]..hi[2]).map(move |z| [x, y, z]))))
}

/** A post 4 sites square and 40 high, from y = `foot` up. */
fn post(foot: i64) -> Vec<Cell<()>> {
    block([0, foot, 0], [4, foot + 40, 4])
}

/** Wakes `cells` on `ground`, which holds on across `ground_holds`: the lattice and what is awake of it. */
fn wake<'a>(cells: Vec<Cell<()>>, ground: &'a dyn Fn([i64; 3]) -> bool, ground_holds: Holds) -> (World<'a>, Matter<()>) {
    let holds = cells.iter().map(|c| (c.site, c.holds)).collect();
    let mut world = World { ground, ground_holds, holds, asleep: FastSet::default() };
    let mut matter = Matter::new(UNIT);
    matter.wake(cells, &mut world);
    (world, matter)
}

/** Steps `matter` in `world` till all of it is asleep, or 10 s: the sites it holds then, asleep or not. */
fn run(matter: &mut Matter<()>, world: &mut World) -> Vec<[i64; 3]> {
    while matter.time() < 10.0 && matter.awake() {
        for c in matter.step(world) {
            world.holds.insert(c.site, c.holds);
            world.asleep.insert(c.site);
        }
    }
    world.asleep.iter().copied().chain(matter.cells.iter().map(|c| c.site)).collect()
}

fn heights(sites: &[[i64; 3]]) -> (i64, i64) {
    (sites.iter().map(|s| s[1]).min().expect("sites"), sites.iter().map(|s| s[1]).max().expect("sites"))
}

/** The ground under y = −1, and on it a stump under half of a post's foot, its −x half. */
fn stump(s: [i64; 3]) -> bool {
    match s[1] {
        ..-1 => true,
        -1 => (0..2).contains(&s[0]) && (0..4).contains(&s[2]),
        _ => false,
    }
}

/** Fine, and of coarser cells: its cells meet the ground as they are, each a ball. */
#[test]
fn a_post_on_a_stump_under_half_of_it_topples_off_it_and_lies() {
    for (level, pieces) in [(0, 4 * 4 * 40), (1, 4 * 19 + 2 * 4)] {
        let (mut world, mut matter) = wake(post(1), &stump, 0);
        matter.gather(move |_| level);
        assert_eq!(matter.body.len(), pieces, "at level 1 cubes of eight, but its foot and top, which lie across them, of four");
        let sites = run(&mut matter, &mut world);
        assert_eq!(sites.len(), 4 * 4 * 40, "all of it");
        assert!(heights(&sites).1 < 12, "lying: {:?}", heights(&sites));
        assert!(sites.iter().any(|s| s[0] > 25), "off the side it is not borne on, +x");
    }
}

/**
 * A tree 9 m high, its crown 3 m across, on one cell under its trunk:
 * the cell bends slowly and breaks before anything sleeps. By the cell
 * matter is slow, but it turns with the tree, which is not.
 */
#[test]
fn a_tree_on_one_cell_breaks_it_before_it_sleeps() {
    let ground = |s: [i64; 3]| s[1] < 0;
    let mut cells = block([1, 0, 1], [2, 1, 2]);
    cells.extend(block([0, 1, 0], [4, 65, 4]));
    cells.extend(block([-10, 65, -10], [14, 73, 14]));
    let n = cells.len();
    let (mut world, mut matter) = wake(cells, &ground, HOLDS_ALL);
    matter.gather(|_| 1);
    while matter.broke == 0 && matter.cells.len() == n {
        matter.step(&mut world);
    }
    assert!(matter.broke > 0, "the cell breaks; {} of {n} cells awake at {:.2} s", matter.cells.len(), matter.time());
}

/** Landed, it holds on to itself, not to the ground. */
#[test]
fn a_post_on_nothing_falls_till_it_meets_the_ground_and_stands_on_it() {
    let ground = |s: [i64; 3]| s[1] < -20;
    let (mut world, mut matter) = wake(post(1), &ground, HOLDS_ALL);
    let sites = run(&mut matter, &mut world);
    let (low, high) = heights(&sites);
    assert!(low == -20 && high >= low + 38, "on the ground, upright: {low} to {high}");
    let (down, up) = (1 << 2, 1 << 3);
    assert_eq!(world.holds[&[1, low, 1]] & (down | up), up, "to what is over it, not to the ground");
}

/**
 * A post on another, over its edge, its weight past it: holding on, the
 * two stand as one, their weight over the lower; only touching, the upper
 * topples off, over the edge.
 */
#[test]
fn a_post_over_the_edge_of_another_stands_if_they_hold_on_and_topples_off_if_not() {
    let ground = |s: [i64; 3]| s[1] < 0;
    let posts = |holding: bool| {
        let mut cells = block([0, 0, 0], [6, 10, 2]);
        let upper = block([5, 10, 0], [8, 20, 2])
            .into_iter()
            .map(|c| Cell { holds: if holding || c.site[1] > 10 { HOLDS_ALL } else { HOLDS_ALL & !(1 << 2) }, ..c });
        cells.extend(upper);
        let (mut world, mut matter) = wake(cells, &ground, 0);
        let sites = run(&mut matter, &mut world);
        (heights(&sites).1, sites.iter().map(|s| s[0]).max().expect("sites"), matter.broke)
    };
    let (holding, touching) = (posts(true), posts(false));
    assert!(holding == (19, 7, 0), "standing, as high and as far out, whole: {holding:?}");
    // How far it goes off is chaotic; nothing strikes it hard enough to break it.
    assert!(touching.0 < 19 && touching.1 > 7 && touching.2 == 0, "toppled off, whole: as high and as far out as {touching:?}");
}

/**
 * The most speed: a block falling through nothing is sped up without end,
 * and carried ever nearer a cell a step, never as far.
 */
#[test]
fn what_falls_far_is_carried_nearly_a_cell_a_step_and_never_as_far() {
    let nothing = |_: [i64; 3]| false;
    let (mut world, mut matter) = wake(block([0, 0, 0], [2, 2, 2]), &nothing, 0);
    let (mut at, mut farthest) = (matter.middle(0)[1], 0.0);
    while matter.time() < 6.0 {
        matter.step(&mut world);
        let now = matter.middle(0)[1];
        (at, farthest) = (now, f64::max(farthest, at - now));
    }
    assert!(farthest > 0.9 * UNIT && farthest < UNIT, "nearly a cell a step: {} of one", farthest / UNIT);
    let speed = len(matter.body[0].v);
    assert!(speed > 2.0 * MOST_SPEED, "faster than a cell a step would be, by its momentum: {speed} m/s");
}

/**
 * Every level alike, and the most speed the same at each: a post of
 * cells twice the size, its steps twice as long, dropped as far, lands
 * and rests as soon.
 */
#[test]
fn a_post_of_cells_twice_the_size_falls_and_rests_as_soon() {
    let ground = |s: [i64; 3]| s[1] < 0;
    let falls = |level: u32| {
        let (size, unit) = (1 << level, UNIT * f64::from(1 << level));
        // Half a metre square and 2.5 m high, its foot 2 m up.
        let post = block([0, 16 / size, 0], [4 / size, 36 / size, 4 / size]);
        let cells: Vec<Cell<()>> = post.into_iter().map(|c| Cell { mass: WOOD.rho * unit.powi(3), ..c }).collect();
        let holds = cells.iter().map(|c| (c.site, c.holds)).collect();
        let mut world = World { ground: &ground, ground_holds: 0, holds, asleep: FastSet::default() };
        let mut matter = Matter::new(unit);
        matter.wake(cells, &mut world);
        let (low, high) = heights(&run(&mut matter, &mut world));
        assert_eq!((low * size, (high + 1) * size), (0, 20), "on the ground, upright, at level {level}");
        matter.time()
    };
    let (fine, coarse) = (falls(0), falls(1));
    assert!((coarse - fine).abs() < 0.05, "at rest as soon: {fine} s, {coarse} s");
}

/** Two turns a second about z. */
const SPIN: V3 = [0.0, 0.0, 4.0 * std::f64::consts::PI];

/**
 * A beam 16 cells long spinning in the air, end over end, for 1.5 s,
 * gathered at each of `levels` in turn, 0.3 s apart: it stays as long as
 * it is and whole, and spins as fast.
 */
fn spins(levels: &[u32]) {
    let nothing = |_: [i64; 3]| false;
    let (mut world, mut matter) = wake(block([0, 0, 0], [16, 1, 1]), &nothing, 0);
    let middle = matter.body.iter().fold([0.0; 3], |m, b| add(m, scale(b.x, 1.0 / 16.0)));
    for b in &mut matter.body {
        (b.v, b.w) = (cross(SPIN, sub(b.x, middle)), SPIN);
    }
    // Its end cells, as woken: they hop from site to site as it turns.
    let length = |m: &Matter<()>| len(sub(m.middle(15), m.middle(0)));
    let before = length(&matter);
    for (k, &level) in levels.iter().enumerate() {
        while matter.time() < 0.3 * (k + 1) as f64 {
            matter.step(&mut world);
        }
        matter.gather(move |_| level);
    }
    while matter.time() < 1.5 {
        matter.step(&mut world);
    }
    assert_eq!(matter.broke, 0, "whole");
    let after = length(&matter);
    assert!((after / before - 1.0).abs() < 1e-4, "as long: {before} m, then {after} m");
    let turns: Vec<f64> = matter.body.iter().map(|b| b.w[2] / SPIN[2]).collect();
    assert!(turns.iter().all(|t| (t - 1.0).abs() < 0.01), "as fast: its pieces turn {turns:?} as fast");
}

/** Each end of a bond is fixed in its cell's own frame, and what turns is carried round whole. */
#[test]
fn a_beam_spinning_in_the_air_keeps_its_length_and_its_spin() {
    spins(&[]);
}

/**
 * Gathered coarser and coarser, then its cells again: a piece's momentum
 * and angular momentum are its cells' summed, and it is as hard to turn
 * as they were.
 */
#[test]
fn a_beam_gathered_as_it_spins_keeps_its_length_and_its_spin() {
    spins(&[1, 2, 0]);
}

/**
 * A slab spinning in the air, a quarter of it gathered as one piece and
 * the rest, about two sides of that, as another: they hold on across
 * faces two ways, each way a beam of its own, its section a flat patch:
 * one beam for both, its patch bent, is not stiff against every turn.
 */
#[test]
fn pieces_held_on_across_faces_two_ways_stay_one_solid() {
    let nothing = |_: [i64; 3]| false;
    let (mut world, mut matter) = wake(block([0, 0, 0], [4, 4, 2]), &nothing, 0);
    matter.gather(|s| if s[0] < 2 && s[1] < 2 { 1 } else { 2 });
    assert_eq!((matter.body.len(), matter.beams.len()), (2, 2), "two pieces, a beam each way");
    let mass: f64 = matter.solid.iter().map(|s| s.mass).sum();
    let middle = matter.body.iter().zip(&matter.solid).fold([0.0; 3], |m, (b, s)| add(m, scale(b.x, s.mass / mass)));
    for b in &mut matter.body {
        (b.v, b.w) = (cross(SPIN, sub(b.x, middle)), SPIN);
    }
    let across = |m: &Matter<()>| len(sub(m.middle(31), m.middle(0)));
    let before = across(&matter);
    while matter.time() < 0.5 {
        matter.step(&mut world);
    }
    assert_eq!(matter.broke, 0, "whole");
    assert!((across(&matter) / before - 1.0).abs() < 1e-3, "as far across: {before} m, then {} m", across(&matter));
}

/**
 * A beam a cell thick out of a wall, of wood that holds only 1 MPa
 * pulled: beam theory puts the stress at the wall at 3 ρ g L² / h, its
 * strength reached at about 21 cells. Half that holds, sagging as much
 * as beam theory says within a half; twice that breaks at the wall.
 */
#[test]
fn a_beam_out_of_a_wall_holds_if_short_and_breaks_at_the_wall_if_long() {
    let weak = Material { tension: 1e6, ..WOOD };
    let wall = |s: [i64; 3]| s[0] < 0;
    let beam = |n: i64| wake(of(weak, (0..n).map(|x| [x, 0, 0])), &wall, HOLDS_ALL);
    let (mut world, mut short) = beam(10);
    // How low its tip is, as it last was awake.
    let mut tip = 0.0;
    while short.time() < 10.0 && short.awake() {
        tip = short.middle(short.at([9, 0, 0]).expect("awake"))[1] - 0.5 * UNIT;
        short.step(&mut world);
    }
    assert_eq!(short.broke, 0, "nothing breaks");
    // w L⁴ / 8 E I, I = h⁴ / 12, at the middle of the last cell.
    let (l, w) = (9.5 * UNIT, weak.rho * -GRAVITY[1] * UNIT * UNIT);
    let theory = w * l.powi(4) / (8.0 * weak.e * UNIT.powi(4) / 12.0);
    assert!((-tip / theory - 1.0).abs() < 0.5, "sags {:.3e} m, beam theory {theory:.3e}", -tip);
    let (mut world, mut long) = beam(40);
    while long.broke == 0 && long.time() < 1.0 && long.awake() {
        long.step(&mut world);
    }
    assert!(long.broke > 0, "it breaks");
    assert!(long.bonds.iter().all(|b| b.at.iter().all(|s| matches!(s, Site::Awake(_)))), "at the wall");
}

/** A post toppling off a stump, chaotic as that is, moves alike on one thread and on several: each cell sums its springs in one order. */
#[test]
fn threads_change_nothing() {
    let topple = |threads: usize| {
        let (mut world, mut matter) = wake(post(1), &stump, 0);
        matter.threads = threads;
        while matter.time() < 0.2 {
            matter.step(&mut world);
        }
        assert!(threads == 1 || matter.bonds.len() / SPRINGS_A_THREAD >= threads, "on {threads} threads");
        (0..matter.cells.len()).map(|i| matter.middle(i)).collect::<Vec<_>>()
    };
    assert_eq!(topple(1), topple(4));
}

/** Levels to gather at, by site: all fine; all a level up, and two; a beam's far half a level up; coarsest at the wall, fine amid, a level up beyond. */
const GATHERED: [fn([i64; 3]) -> u32; 5] =
    [|_| 0, |_| 1, |_| 2, |s| u32::from(s[0] >= 8), |s| if s[0] < 4 { 2 } else { u32::from(s[0] >= 12) }];

/**
 * A beam out of a wall, gathered into coarser cells, all of it or part,
 * sags as far as fine, to a few parts in a hundred: square, a plank flat
 * and one on edge, each in a corner of its coarser cells. A piece's mass
 * and middle are its cells' summed; a beam between two is as long as
 * their middles are apart, its section the patch they hold on across.
 * And a long one breaks at the wall, at the same time.
 */
#[test]
fn a_beam_out_of_a_wall_sags_and_breaks_alike_at_any_level_and_at_several() {
    let weak = Material { tension: 1e6, ..WOOD };
    let wall = |s: [i64; 3]| s[0] < 0;
    let beam = |n: i64, [high, wide]: [i64; 2], level: fn([i64; 3]) -> u32| {
        let cells = block([0, 0, 0], [n, high, wide]).into_iter().map(|c| Cell { material: weak, ..c }).collect();
        let (world, mut matter) = wake(cells, &wall, HOLDS_ALL);
        matter.gather(level);
        (world, matter)
    };
    for section in [[1, 1], [2, 2], [1, 2], [2, 1]] {
        let sag = |level| {
            let (mut world, mut matter) = beam(16, section, level);
            // Kept awake till it has settled.
            while matter.time() < 2.0 {
                matter.slow.fill(0);
                matter.step(&mut world);
            }
            assert_eq!(matter.broke, 0, "nothing breaks");
            0.5 * UNIT - matter.middle(matter.at([15, 0, 0]).expect("awake"))[1]
        };
        let fine = sag(GATHERED[0]);
        for (k, &level) in GATHERED.iter().enumerate().skip(1) {
            let coarse = sag(level);
            assert!((coarse / fine - 1.0).abs() < 0.06, "{section:?} gathered as {k}: sags {coarse:.3e} m, fine {fine:.3e}");
        }
    }
    let breaks = |level| {
        let (mut world, mut long) = beam(40, [1, 1], level);
        while long.broke == 0 && long.time() < 1.0 {
            long.step(&mut world);
        }
        assert!(long.broke > 0 && long.bonds.iter().all(|b| b.at.iter().all(|s| matches!(s, Site::Awake(_)))), "it breaks at the wall");
        long.time()
    };
    let fine = breaks(GATHERED[0]);
    for &level in &GATHERED[1..] {
        assert!((breaks(level) / fine - 1.0).abs() < 0.1, "as soon");
    }
}

/**
 * A push changes what pushes and what is pushed by as much, however fast
 * either moves: a block flung at one at rest, both in the air, and their
 * momentum together after as before.
 */
#[test]
fn what_strikes_gives_as_much_momentum_as_what_is_struck_takes() {
    let nothing = |_: [i64; 3]| false;
    let cells: Vec<Cell<()>> = block([0, 0, 0], [2, 2, 2]).into_iter().chain(block([5, 0, 0], [7, 2, 2])).collect();
    let (mut world, mut matter) = wake(cells, &nothing, 0);
    let flung: Vec<usize> = (0..matter.cells.len()).filter(|&i| matter.cells[i].site[0] < 2).map(|i| matter.of[i] as usize).collect();
    for &p in &flung {
        matter.body[p].v = [10.0, 0.0, 0.0];
    }
    let along = |m: &Matter<()>| m.body.iter().zip(&m.solid).map(|(b, s)| s.mass * b.v[0]).sum::<f64>();
    let before = along(&matter);
    while matter.time() < 0.3 {
        matter.step(&mut world);
    }
    let struck = matter.body.iter().map(|b| b.v[0]).fold(f64::INFINITY, f64::min);
    assert!(struck > 1.0, "what was at rest moves: {struck} m/s");
    let after = along(&matter);
    assert!((after / before - 1.0).abs() < 0.01, "as much momentum: {before}, then {after}");
}
