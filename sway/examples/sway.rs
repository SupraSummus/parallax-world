//! The sway experiment (docs/sway.md): a tree of the forest, its field at
//! each level from 0 to 3. Blown on for a while and let go: how long a
//! sway of its top takes, and how it dies away. Then in gusts: what a step
//! costs, and how far its top's motion is from level 0's.
//!
//! cargo run --release -p sway --example sway [speed]

use std::sync::Arc;
use std::time::Instant;

use lattice::{ALPHA, FastMap, FastSet, VOXEL_FACES};
use sway::{Field, Matter, gusts};
use worldgen::edits::Sites;
use worldgen::grid::VoxelGrid;
use worldgen::tiles::{TILE, made_with, sites_as};
use worldgen::units::{UNIT_SIZE, m};

/** Wood and leaves, kg/m³, as native/src/mechanics.rs has what bears and what is loose. */
const WOOD: f64 = 600.0;
const LEAVES: f64 = 60.0;
/** How stiff matter is, as how fast a push runs along a beam of it, m/s, if not said: what a tree's sway takes follows from it. */
const SPEED: f64 = 400.0;
/** How far from the trunk matter is of the field, lattice units: what it is joined to farther is held still. */
const ACROSS: i64 = m(6.0);
const DT: f64 = 1.0 / 60.0;
/** The wind, m/s, along x. */
const WIND: f64 = 10.0;

/** A world's level-0 sites as generated: whether each bears, is loose, or holds nothing (docs/mechanics.md). */
struct View {
    world: Arc<worldgen::World>,
    tiles: FastMap<[i64; 3], Arc<VoxelGrid>>,
}

impl View {
    /** What a site holds, if anything: how heavy, and whether it bears. */
    fn matter(&mut self, zero: [i64; 3]) -> Option<(f64, bool)> {
        let key = zero.map(|v| v.div_euclid(TILE));
        if !self.tiles.contains_key(&key) {
            let sites = Arc::new(sites_as(&self.world, 0, key, &Sites::default()));
            self.tiles.extend(made_with(&self.world, 0, key).map(|with| (with, sites.clone())));
        }
        let ((pieces, _), _, solid, ..) = self.tiles[&key].held(zero[0], zero[1], zero[2]);
        (pieces > 0).then_some(if solid > ALPHA / 2 { (WOOD, true) } else { (LEAVES, false) })
    }

    fn bears(&mut self, zero: [i64; 3]) -> bool {
        self.matter(zero).is_some_and(|(_, bears)| bears)
    }
}

fn across(s: [i64; 3]) -> impl Iterator<Item = [i64; 3]> {
    VOXEL_FACES.into_iter().map(move |d| [s[0] + i64::from(d[0]), s[1] + i64::from(d[1]), s[2] + i64::from(d[2])])
}

/**
 * The tree nearest the forest's spawn, as native/src/mechanics/tests.rs
 * finds it: the matter joined to its trunk, from a quarter of a metre
 * over its foot up and ACROSS about it, and, held still, what that is
 * joined to beyond, as heavy as the world. And the top of its wood.
 */
fn tree() -> (Matter, [i64; 3]) {
    let world = Arc::new((worlds::by_name("forest").expect("forest").make)(12345));
    let mut view = View { world: world.clone(), tiles: FastMap::default() };
    let [x0, y0, z0] = world.spawn;
    let foot = (0..80i64)
        .flat_map(|r| (-r..=r).flat_map(move |dx| (-r..=r).map(move |dz| [dx, dz])).filter(move |d| d[0].abs().max(d[1].abs()) == r))
        .find_map(|[dx, dz]| {
            let (x, z) = (x0 + dx, z0 + dz);
            let top = (y0 - 200..y0 + 40).rev().find(|&y| view.bears([x, y, z]))?;
            let foot = (top - 200..=top).rev().find(|&y| !view.bears([x, y, z]))? + 1;
            (top - foot > 24 && !view.bears([x + 6, foot + 10, z])).then_some([x, foot, z])
        })
        .expect("a tree near the spawn");
    let within = |s: [i64; 3]| s[1] >= foot[1] + 2 && (s[0] - foot[0]).abs() <= ACROSS && (s[2] - foot[2]).abs() <= ACROSS;
    let start = [foot[0], foot[1] + 2, foot[2]];
    let mut matter = Matter::default();
    matter.insert(start, WOOD);
    // What is joined to the trunk by wood alone is its own: the highest of that, its top.
    let mut own: FastSet<[i64; 3]> = [start].into_iter().collect();
    let (mut reached, mut top) = (vec![start], start);
    while let Some(s) = reached.pop() {
        if own.contains(&s) && s[1] > top[1] {
            top = s;
        }
        for other in across(s) {
            if let Some((density, bears)) = view.matter(other) {
                let new = matter.insert(other, if within(other) { density } else { f64::INFINITY }).is_none();
                let owned = own.contains(&s) && bears && own.insert(other);
                if within(other) && (new || owned) {
                    reached.push(other);
                }
            }
        }
    }
    (matter, top)
}

fn main() {
    let speed = std::env::args().nth(1).map_or(SPEED, |a| a.parse().expect("a speed"));
    let (matter, top) = tree();
    let free = matter.values().filter(|m| m.is_finite()).count();
    println!("a tree of {free} sites, {} held about it; its top {:?}; stiff as {speed} m/s", matter.len() - free, top);
    println!("level  cells  sway s  left after one  rounds/step  ms/step  lean m  about it  off level 0");
    let mut fine: Vec<f64> = Vec::new();
    for level in 0..4 {
        let mut field = Field::new(&matter, UNIT_SIZE, level, speed);
        let top = field.at(top.map(|v| v >> level)).expect("the top");
        // Blown on for 2 s, then in still air: how long a sway takes, between its top's coming back through its rest,
        // and how much of one is left a sway later.
        let mut out = Vec::new();
        while field.time < 20.0 {
            let blowing = if field.time < 2.0 { WIND } else { 0.0 };
            field.blow(|_| [blowing, 0.0, 0.0]);
            field.step(DT);
            out.push(field.out(top)[0]);
        }
        let back: Vec<usize> = (2 * 60..out.len()).filter(|&i| out[i - 1] < 0.0 && out[i] >= 0.0).collect();
        let most = |sway: usize| out[back[sway]..back[sway + 1]].iter().copied().fold(0.0, f64::max);
        let (sway, left) = if back.len() > 2 { ((back[2] - back[0]) as f64 * DT / 2.0, most(1) / most(0)) } else { (f64::NAN, f64::NAN) };
        // In gusts, from rest.
        let mut field = Field::new(&matter, UNIT_SIZE, level, speed);
        let (mut out, start) = (Vec::new(), Instant::now());
        while field.time < 30.0 {
            let time = field.time;
            field.blow(|x| gusts(WIND, x, time));
            field.step(DT);
            out.push(field.out(top)[0]);
        }
        let ms = start.elapsed().as_secs_f64() * 1000.0 / out.len() as f64;
        if level == 0 {
            fine = out.clone();
        }
        let n = out.len() as f64;
        let mean = |of: &[f64]| of.iter().sum::<f64>() / n;
        let (lean, fine_lean) = (mean(&out), mean(&fine));
        let rms = |of: &mut dyn Iterator<Item = f64>| (of.map(|v| v * v).sum::<f64>() / n).sqrt();
        let about = rms(&mut out.iter().map(|v| v - lean));
        let off = rms(&mut out.iter().zip(&fine).map(|(a, b)| (a - lean) - (b - fine_lean))) / rms(&mut fine.iter().map(|v| v - fine_lean));
        let rounds = field.rounds as f64 / n;
        println!("{level:5}  {:5}  {sway:6.2}  {left:14.2}  {rounds:11.1}  {ms:7.3}  {lean:6.3}  {about:7.4}  {off:11.2}", field.len());
    }
}
