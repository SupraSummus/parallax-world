//! A blast in the forest (docs/mechanics.md): a patch of it about its
//! spawn, its ground and trees as matter, each site of what the forest
//! makes it of, and energy let go at a point on the ground, as the speed
//! of the ground about it, outwards. Nothing in
//! it knows of craters or trees: what is thrown, what falls and what
//! breaks is the one law's. At a level of the world's: each of its sites
//! a voxel of matter.
//!
//! What it tells, as it goes and at the end: how long a step takes; the
//! hole left, and the ground thrown; and of the wood, by how far it stood
//! from the blast, how much moved and how much broke.
//!
//! cargo run --release -p matter --example blast [level] [megajoules] [seconds] [soft|ticks]
//!
//! `soft` leaves what is stiff (`STIFF`) standing, as matter that is not
//! points would be (docs/physics.md); `ticks` steps the rest by ticks
//! (`Field::ticks`), to tell what each costs on the same matter.

use std::sync::Arc;
use std::time::Instant;

use lattice::{ALPHA, FastMap};
use matter::{Crew, Field, Material, V3};
use worldgen::tiles::Reader;
use worldgen::units::UNIT_SIZE;

/** Leaves, which the forest names no material for: light, soft and weak; carried by the wood they hang on. */
const LEAVES: Material = Material { rho: 60.0, e: 1e6, nu: 0.3, strength: 1e4, friction: 0.5 };
/** The patch: how far about the blast, m, and how deep its ground is matter; below that, and beyond, the world stands still. */
const ACROSS: f64 = 12.0;
const DEEP: f64 = 2.0;
/** The matter the blast sets moving: within so many metres of it, at least a few sites. */
const CHARGE: f64 = 2.0;
/** How far a column's ground is looked for about it, m: farther than a trunk is wide, so the ground under a trunk is that about it. */
const GROUND: f64 = 2.0;
/** Matter in which sound goes faster than this, m/s, is stiff: not what ticks are for. */
const STIFF: f64 = 500.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Is {
    Empty,
    Loose,
    Bears,
}

/** Whether site `s` holds anything as `made` reads it, and whether that bears. */
fn is_at(made: &mut Reader, s: [i64; 3]) -> Is {
    let ((pieces, _), _, solid, ..) = made.held(s);
    match () {
        _ if pieces == 0 => Is::Empty,
        _ if solid > ALPHA / 2 => Is::Bears,
        _ => Is::Loose,
    }
}

/** What a voxel of the patch is: of its ground, wood over it, or leaves. */
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Ground,
    Wood,
    Leaves,
}

fn arg(n: usize, or: f64) -> f64 {
    std::env::args().nth(n).map_or(or, |a| a.parse().expect("a number"))
}

fn main() {
    let level = arg(1, 2.0) as u32;
    let energy = arg(2, 10.0) * 1e6;
    let seconds = arg(3, 3.0);
    let way = std::env::args().nth(4).unwrap_or_default();
    let (soft, ticks) = (way == "soft" || way == "ticks", way == "ticks");
    let size = UNIT_SIZE * f64::from(1u32 << level);
    let sites = |metres: f64| (metres / size).round() as i64;
    let world = Arc::new((worlds::by_name("forest").expect("forest").make)(12345));
    let spawn = world.spawn.map(|v| v >> level);
    // Its sites of the level, as generated.
    let mut made = Reader::new(world, level, Arc::default());

    // Each column's ground: the first site up from deep below that holds nothing that bears; under a trunk, the middling
    // of that about it.
    let (r, deep, around) = (sites(ACROSS), sites(DEEP), sites(GROUND));
    let (low, high) = (spawn[1] - sites(20.0), spawn[1] + sites(30.0));
    let wide = r + around + 2;
    let mut first: FastMap<[i64; 2], i64> = FastMap::default();
    for x in -wide..=wide {
        for z in -wide..=wide {
            let (x, z) = (spawn[0] + x, spawn[2] + z);
            let y = (low..high).find(|&y| is_at(&mut made, [x, y, z]) != Is::Bears).expect("ground with air over it");
            first.insert([x, z], y);
        }
    }
    let ground = |x: i64, z: i64| {
        let mut about: Vec<i64> = (-around..=around)
            .flat_map(|dx| (-around..=around).map(move |dz| [x + dx, z + dz]))
            .filter_map(|c| first.get(&c).copied())
            .collect();
        about.sort_unstable();
        about[about.len() / 2]
    };

    // The patch: within ACROSS, its ground DEEP down moving and wood and leaves above it; about it and below, ground standing.
    let mut field = Field::new(size);
    field.crew = Crew::new(std::thread::available_parallelism().map_or(1, |n| n.get()), |work| _ = std::thread::spawn(work));
    let mut standing = lattice::FastMap::default();
    let mut moving: Vec<([i64; 3], Part, Material)> = Vec::new();
    for x in -(r + 2)..=r + 2 {
        for z in -(r + 2)..=r + 2 {
            let (cx, cz) = (spawn[0] + x, spawn[2] + z);
            let g = ground(cx, cz);
            let inside = x * x + z * z <= r * r;
            for y in g - deep - 2..high {
                let s = [cx, y, cz];
                let is = is_at(&mut made, s);
                if is == Is::Empty {
                    continue;
                }
                let (ground, (.., of)) = (y < g, made.held(s));
                match () {
                    _ if ground && (!inside || y < g - deep) => {
                        standing.insert(s, of);
                    }
                    _ if !inside => {}
                    // Of what moves as the world made it, not as leaves.
                    _ if soft && (ground || is == Is::Bears) && (of.e / of.rho).sqrt() > STIFF => {
                        standing.insert(s, of);
                    }
                    _ if ground => moving.push((s, Part::Ground, of)),
                    _ if is == Is::Bears => moving.push((s, Part::Wood, of)),
                    _ => moving.push((s, Part::Leaves, LEAVES)),
                }
            }
        }
    }
    for (&s, &of) in &standing {
        field.stand(s, of);
    }
    for &(s, part, of) in &moving {
        let next = lattice::VOXEL_FACES
            .iter()
            .any(|f| standing.contains_key(&[s[0] + i64::from(f[0]), s[1] + i64::from(f[1]), s[2] + i64::from(f[2])]));
        field.add(s, of, 1.0, matter::HOLDS_ALL, part != Part::Leaves && next);
    }

    // The blast: energy let go at the ground in the middle, the matter within CHARGE of it thrown out.
    let at: V3 = [spawn[0] as f64 + 0.5, ground(spawn[0], spawn[2]) as f64, spawn[2] as f64 + 0.5].map(|v| v * size);
    field.blast(at, CHARGE, energy);
    // Each point is the voxel of `moving` of its number.
    let count = |part: Part| moving.iter().filter(|m| m.1 == part).count();
    println!(
        "level {level}, voxels {size} m: {} of ground, {} of wood, {} of leaves moving; {} standing",
        count(Part::Ground),
        count(Part::Wood),
        count(Part::Leaves),
        standing.len()
    );
    println!("{:.1} MJ let go, within {CHARGE} m", energy / 1e6);

    // On till it is at rest, or the time is up.
    let was: Vec<V3> = field.points.iter().map(|p| p.x).collect();
    let (start, mut steps, mut rounds, mut told) = (Instant::now(), 0usize, 0usize, 0.0);
    while field.time < seconds && !field.settled {
        if ticks {
            field.ticks(0.01)
        } else {
            field.step(0.01)
        };
        steps += 1;
        rounds += field.rounds;
        if field.time >= told {
            told += 0.25;
            println!(
                "{:5.2} s: {steps} steps, {:.1} rounds a step, {:.0} ms a step; fastest {:.1} m/s, {} broken",
                field.time,
                rounds as f64 / steps as f64,
                start.elapsed().as_secs_f64() * 1e3 / steps as f64,
                field.fastest(),
                field.broke
            );
        }
    }

    // The hole: how far down the ground about the blast's middle now is; the ground thrown farther than a metre.
    let top_near = |points: &mut dyn Iterator<Item = V3>| {
        points.filter(|x| (x[0] - at[0]).hypot(x[2] - at[2]) < 1.0).map(|x| x[1]).fold(f64::MIN, f64::max)
    };
    let ground = |i: &usize| moving[*i].1 == Part::Ground;
    let before = top_near(&mut (0..was.len()).filter(ground).map(|i| was[i]));
    let after = top_near(&mut (0..was.len()).filter(ground).map(|i| field.points[i].x));
    let thrown = (0..was.len()).filter(ground).filter(|&i| distance(was[i], field.points[i].x) > 1.0).count();
    println!("a hole {:.2} m deep; {thrown} voxels of ground thrown more than 1 m", before - after);
    println!("wood, by how far it stood from the blast: voxels, moved more than 0.5 m, broken");
    for ring in 0..4 {
        let (from, to) = (ring as f64 * ACROSS / 4.0, (ring + 1) as f64 * ACROSS / 4.0);
        let wood: Vec<usize> = (0..was.len())
            .filter(|&i| moving[i].1 == Part::Wood)
            .filter(|&i| (from..to).contains(&(was[i][0] - at[0]).hypot(was[i][2] - at[2])))
            .collect();
        let moved = wood.iter().filter(|&&i| distance(was[i], field.points[i].x) > 0.5).count();
        let broken = wood.iter().filter(|&&i| field.points[i].broken).count();
        println!("  {from:4.1} to {to:4.1} m: {:6} {moved:6} {broken:6}", wood.len());
    }
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn len(a: V3) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

fn distance(a: V3, b: V3) -> f64 {
    len(sub(a, b))
}
