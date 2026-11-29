//! The physics: what is awake moves, by one solver (XPBD), in substeps
//! of one iteration each. Bonds keep their length, as stiff as their
//! compliance lets them, and break stretched past their strain; contacts
//! keep particles apart, with friction. What is asleep is fixed: it bears
//! what is awake on it. A particle still long enough, among neighbours as still, sleeps again.
//! Groups of particles are moved together first, each substep, coarse to
//! fine, so what is far moves as soon as what is near (sim/coarse.rs).
//!
//! Places are fixed point; the solver sees only differences between them,
//! and each particle's displacement in the substep, small floats.

mod coarse;

use crate::{FINEST, Material, NONE, Pos, ROOT, World, delta, moved, outside, size};

const GRAVITY: f32 = 9.81;
/** How much the air holds a particle back, kg/(m² s): by how wide it is, for how heavy. */
const AIR: f32 = 5.0;
/**
 * How far a particle may go and be still, m, and for how long it is still
 * before it sleeps, s: it may tremble in place, as Jacobi's corrections do.
 */
const STILL: f32 = 0.03;
const DROWSE: f32 = 1.0;
/** How far contacts look past a particle for what it may meet within a step, at most, m. */
const MARGIN: f32 = 0.1;
/** How fast moving matter wakes what it strikes, m/s. */
const STRIKES: f32 = 1.0;
/** How far the walker reaches, m. */
pub const REACH: f32 = 6.0;
/** How near where a chop strikes the boxes it takes away come, m. */
const CHOP: f32 = 0.1;

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn add(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/** How much of the mean of its corrections a particle takes: over 1, as Jacobi's converge slowly (Macklin et al. 2014). */
const RELAX: f32 = 1.5;

/**
 * A bond or a contact, as one of its ends sees it. A contact has no bond,
 * and its rest is how much of their boxes the two keep apart: all, or as
 * little as kept them apart as they were generated.
 */
#[derive(Clone)]
struct Edge {
    other: u32,
    rest: f32,
    compliance: f32,
    strain: f32,
    bond: u32,
}

/** What one step did, for a report. */
#[derive(Default, Clone, Copy)]
pub struct Stepped {
    pub contacts: usize,
    pub bonds: usize,
    pub broken: usize,
}

impl World {
    /** Asleep particles whose boxes may come within `r` of `p` along each axis, of any class: a class's reach half its cells wide. */
    pub(crate) fn near(&self, p: Pos, r: f32, mut each: impl FnMut(u32)) {
        for level in 0..=ROOT {
            if self.still_count[level as usize] == 0 {
                continue;
            }
            let reach = r + size(level) as f32 / 2.0;
            let lo = World::cell(moved(p, [-reach; 3]), level);
            let hi = World::cell(moved(p, [reach; 3]), level);
            for x in lo[0]..=hi[0] {
                for y in lo[1]..=hi[1] {
                    for z in lo[2]..=hi[2] {
                        if let Some(list) = self.still.get(&(level, [x, y, z])) {
                            list.iter().for_each(|&q| each(q));
                        }
                    }
                }
            }
        }
    }

    /**
     * The pairs that may touch within a step of `dt`: each awake particle
     * with those near it, found on threads.
     */
    fn contacts(&mut self, dt: f32) -> Vec<(u32, u32)> {
        let player = self.player;
        let movers: Vec<u32> = self.awake.iter().copied().filter(|&a| !(a == player && self.flying)).collect();
        // How far one may go in a step, as far as contacts look: no farther than a fine particle's size, a step.
        let margin = |p: &crate::Particle| (dot(p.vel, p.vel).sqrt() * dt * 1.5).min(MARGIN) + 0.01;
        // Awake ones, in cells twice as wide as the finest.
        let mut grid: crate::Map<[i64; 3], Vec<u32>> = crate::Map::default();
        for &a in &movers {
            if a != player {
                grid.entry(World::cell(self.particle(a).pos, 1)).or_default().push(a);
            }
        }
        let biggest = movers.iter().filter(|&&a| a != player).map(|&a| self.particle(a).reach()).fold(0.0, f32::max);
        let partner = biggest + MARGIN + 0.01;
        let world = &*self;
        let find = |chunk: &[u32]| {
            let mut pairs = Vec::new();
            let mut struck = Vec::new();
            for &a in chunk {
                let pa = world.particle(a);
                let speed = dot(pa.vel, pa.vel).sqrt();
                let ma = margin(pa);
                let mut consider = |b: u32| {
                    let pb = world.particle(b);
                    let d = delta(pa.pos, pb.pos);
                    let apart = (0..3).any(|i| d[i].abs() >= pa.half[i] + pb.half[i] + pa.round + pb.round + ma + margin(pb));
                    if apart || pa.bonds.iter().any(|&id| world.bonds[id as usize].as_ref().is_some_and(|k| k.a == b || k.b == b)) {
                        return;
                    }
                    pairs.push((a, b));
                    if a != player && !pb.awake && speed > STRIKES {
                        struck.push(b);
                    }
                };
                world.near(pa.pos, pa.reach() + ma + MARGIN + 0.01, &mut consider);
                // Awake ones: each pair once, the walker with all.
                let reach = pa.reach() + ma + partner;
                let lo = World::cell(moved(pa.pos, [-reach; 3]), 1);
                let hi = World::cell(moved(pa.pos, [reach; 3]), 1);
                for x in lo[0]..=hi[0] {
                    for y in lo[1]..=hi[1] {
                        for z in lo[2]..=hi[2] {
                            for &b in grid.get(&[x, y, z]).into_iter().flatten() {
                                if b > a || a == player {
                                    consider(b);
                                }
                            }
                        }
                    }
                }
            }
            (pairs, struck)
        };
        let threads = self.threads;
        let chunk = movers.len().div_ceil(threads).max(64);
        let mut pairs = Vec::new();
        let mut struck = Vec::new();
        std::thread::scope(|s| {
            let threads: Vec<_> = movers.chunks(chunk).map(|c| s.spawn(move || find(c))).collect();
            for (p, s) in threads.into_iter().map(|t| t.join().expect("found")) {
                pairs.extend(p);
                struck.extend(s);
            }
        });
        self.struck.extend(struck);
        self.struck.sort_unstable();
        self.struck.dedup();
        pairs
    }

    /**
     * Moves what is awake on by `dt`, in `substeps`. The particles it
     * touches are taken out of the world into arrays of their own, their
     * places as floats relative to the walker, small; at the end each is
     * moved by as much in fixed point.
     *
     * Each iteration is Jacobi's, gathered: each awake particle reads its
     * neighbours' places as they were, and works out its own correction
     * from each of its bonds and contacts, in an order of its own (by
     * neighbour), then takes their mean. What moves it is its neighbours
     * alone; particles are moved on threads, each by one, and the same bit
     * for bit on any number of them. A bond is worked out by both its ends,
     * each to the same bits, so both find it broken together.
     */
    pub fn step(&mut self, dt: f32, substeps: usize) -> Stepped {
        let pairs = self.contacts(dt);
        // Local indices: the awake first, then the asleep they meet.
        let mut local: crate::Map<u32, u32> = crate::Map::default();
        let mut ids: Vec<u32> = Vec::new();
        let mut index = |p: u32, ids: &mut Vec<u32>| {
            *local.entry(p).or_insert_with(|| {
                ids.push(p);
                (ids.len() - 1) as u32
            })
        };
        for &a in &self.awake {
            index(a, &mut ids);
        }
        let awake = ids.len();
        // Each awake particle's edges: its bonds, then its contacts, by neighbour.
        let mut edges: Vec<Vec<Edge>> = vec![Vec::new(); awake];
        for i in 0..awake {
            for &id in &self.particle(ids[i]).bonds {
                let bond = self.bonds[id as usize].as_ref().expect("a bond");
                let other = if bond.a == ids[i] { bond.b } else { bond.a };
                let other = index(other, &mut ids);
                edges[i].push(Edge { other, rest: bond.rest, compliance: bond.compliance, strain: bond.strain, bond: id });
            }
        }
        let origin = self.particle(self.player).pos;
        let place = |p: u32| delta(self.particle(p).pos, origin);
        for &(a, b) in &pairs {
            let (a, b) = (index(a, &mut ids), index(b, &mut ids));
            // Contacts keep particles' boxes apart, or as little of them as
            // kept them apart as they were generated: what was born
            // overlapping stays so, at rest, and nothing presses in a little
            // more each step.
            let (pa, pb) = (self.particle(ids[a as usize]), self.particle(ids[b as usize]));
            let born = |p: &crate::Particle| self.nodes.get(p.node as usize).map(|n| n.matter.centre);
            let rest = match (born(pa), born(pb)) {
                (Some(ca), Some(cb)) => {
                    (0..3).map(|i| ((ca[i] - cb[i]).abs() / f64::from(pa.half[i] + pb.half[i])) as f32).fold(0.0, f32::max).min(1.0)
                }
                _ => 1.0,
            };
            for (i, other) in [(a, b), (b, a)] {
                if (i as usize) < awake {
                    edges[i as usize].push(Edge { other, rest, compliance: 0.0, strain: f32::INFINITY, bond: NONE });
                }
            }
        }
        for e in &mut edges {
            e.sort_by_key(|e| (e.bond == NONE, e.other, e.bond));
        }
        let mut x: Vec<[f32; 3]> = ids.iter().map(|&p| place(p)).collect();
        let mut v: Vec<[f32; 3]> = ids.iter().map(|&p| self.particle(p).vel).collect();
        let w: Vec<f32> = ids.iter().map(|&p| self.particle(p)).map(|p| if p.awake { 1.0 / p.mass } else { 0.0 }).collect();
        let mu: Vec<f32> = ids.iter().map(|&p| self.particle(p).material.props().friction).collect();
        let start = x.clone();
        let h = dt / substeps as f32;
        // How wide each is, on average over directions: a quarter of its surface, about.
        let wide = |p: &crate::Particle| {
            let [x, y, z] = p.half;
            2.0 * (x * y + y * z + z * x) + std::f32::consts::PI * p.round * p.round
        };
        let drag: Vec<f32> = ids.iter().map(|&p| self.particle(p)).map(|p| (-AIR * wide(p) / p.mass * h).exp()).collect();
        let half: Vec<[f32; 3]> = ids.iter().map(|&p| self.particle(p).half).collect();
        let round: Vec<f32> = ids.iter().map(|&p| self.particle(p).round).collect();
        let player = local[&self.player] as usize;
        let walker_falls = !self.flying;
        let mut broken: Vec<Vec<bool>> = edges.iter().map(|e| vec![false; e.len()]).collect();
        let mut grounded = false;
        let mut prev = x.clone();
        // How far particles `i` and `j`, `d` apart, overlap, kept `rest` of their boxes apart, and the way out.
        let press = |i: usize, j: usize, d: [f32; 3], rest: f32| -> Option<([f32; 3], f32)> {
            // How far apart their boxes are along each axis, less than 0 overlapping.
            let gap: [f32; 3] = [0, 1, 2].map(|a| d[a].abs() - rest * (half[i][a] + half[j][a]));
            let r = round[i] + round[j];
            if gap.iter().all(|&g| g < 0.0) {
                // Overlapping: out the shortest way.
                let a = (0..3).max_by(|&a, &b| gap[a].total_cmp(&gap[b])).expect("an axis");
                let mut n = [0.0; 3];
                n[a] = d[a].signum();
                return Some((n, r - gap[a]));
            }
            let out = gap.map(|g| g.max(0.0));
            let len = dot(out, out).sqrt();
            (len < r).then(|| ([0, 1, 2].map(|a| d[a].signum() * out[a] / len), r - len))
        };
        let matter = coarse::Matter { awake, w: &w, half: &half, edges: &edges, h, substeps, threads: self.threads };
        let at: Vec<Pos> = ids[..awake].iter().map(|&p| self.particle(p).pos).collect();
        let groups = coarse::Groups::new(&matter, &x, &at);
        let threads = self.threads;
        let chunk = awake.div_ceil(threads).max(256);
        for _ in 0..substeps {
            prev.copy_from_slice(&x);
            for i in 0..awake {
                if i != player || walker_falls {
                    v[i][1] -= GRAVITY * h;
                }
                x[i] = add(x[i], v[i], h);
            }
            let ahead = x.clone();
            groups.correct(&matter, &mut x, &ahead, &broken);
            let (x_was, prev, ahead) = (x.clone(), &prev, &ahead);
            let gather = |i: usize, broken: &mut [bool], out: &mut [f32; 3]| -> bool {
                let mut sum = [0.0f32; 3];
                let mut count = 0.0f32;
                // Friction apart, its mean over contacts alone: over bonds too, it would be as weak as they are many.
                let (mut rub, mut rubs) = ([0.0f32; 3], 0.0f32);
                let mut grounded = false;
                for (e, broken) in edges[i].iter().zip(broken.iter_mut()) {
                    if *broken {
                        continue;
                    }
                    let j = e.other as usize;
                    let d = sub(x_was[i], x_was[j]);
                    let (wi, wj) = (w[i], w[j]);
                    if e.bond != NONE {
                        let len = dot(d, d).sqrt();
                        let c = len - e.rest;
                        if c > e.strain * e.rest {
                            *broken = true;
                            continue;
                        }
                        if len < 1e-9 {
                            continue;
                        }
                        let lambda = -c / (wi + wj + e.compliance / (h * h));
                        sum = add(sum, d, lambda * wi / len);
                        count += 1.0;
                        continue;
                    }
                    let Some((n, depth)) = press(i, j, d, e.rest) else { continue };
                    sum = add(sum, n, depth * wi / (wi + wj));
                    count += 1.0;
                    if i == player || j == player {
                        grounded |= i == player && n[1] > 0.6;
                        continue;
                    }
                    // Friction: of how they slid past each other this substep, as much as
                    // they were pressed together, by groups too (coarse.rs) or by these alone.
                    let depth = press(i, j, sub(ahead[i], ahead[j]), e.rest).map_or(depth, |(_, d)| d.max(depth));
                    let slid = sub(sub(x_was[i], prev[i]), sub(x_was[j], prev[j]));
                    let tangent = add(slid, n, -dot(slid, n));
                    let t = dot(tangent, tangent).sqrt();
                    if t > 1e-9 {
                        let k = (mu[i].min(mu[j]) * depth / t).min(1.0);
                        rub = add(rub, tangent, -k * wi / (wi + wj));
                        rubs += 1.0;
                    }
                }
                *out = if count > 0.0 { add(x_was[i], sum, RELAX / count) } else { x_was[i] };
                if rubs > 0.0 {
                    *out = add(*out, rub, 1.0 / rubs);
                }
                grounded
            };
            let found = std::thread::scope(|s| {
                let work = x[..awake].chunks_mut(chunk).zip(broken.chunks_mut(chunk)).enumerate();
                let threads: Vec<_> = work
                    .map(|(k, (out, broken))| {
                        let gather = &gather;
                        s.spawn(move || {
                            let mut grounded = false;
                            for (n, (out, broken)) in out.iter_mut().zip(broken.iter_mut()).enumerate() {
                                grounded |= gather(k * chunk + n, broken, out);
                            }
                            grounded
                        })
                    })
                    .collect();
                threads.into_iter().map(|t| t.join().expect("gathered")).fold(false, |a, b| a | b)
            });
            grounded = found;
            for i in 0..awake {
                v[i] = sub(x[i], prev[i]).map(|d| d / h * drag[i]);
            }
        }
        self.grounded = grounded;
        for i in 0..awake {
            let d = sub(x[i], start[i]);
            let p = self.particle_mut(ids[i]);
            p.pos = moved(p.pos, d);
            p.vel = v[i];
            let far = delta(p.pos, p.anchor);
            if dot(far, far) < STILL * STILL {
                p.calm += dt;
            } else {
                (p.anchor, p.calm) = (p.pos, 0.0);
            }
        }
        let mut gone: Vec<u32> =
            edges.iter().zip(&broken).flat_map(|(e, b)| e.iter().zip(b).filter(|(_, b)| **b).map(|(e, _)| e.bond)).collect();
        gone.sort_unstable();
        gone.dedup();
        let bonds = edges.iter().flatten().filter(|e| e.bond != NONE).count();
        let stepped = Stepped { contacts: pairs.len(), bonds, broken: gone.len() };
        for id in gone {
            self.unbond(id);
        }
        self.drowse();
        stepped
    }

    /**
     * Puts to sleep each particle that has been still long enough, and its
     * bonded neighbours awake as long: each by what is around it alone.
     * One that sleeps is fixed, and bears what is bonded to it.
     */
    fn drowse(&mut self) {
        let calm = |a: u32| {
            let p = self.particle(a);
            !p.awake || p.calm > DROWSE
        };
        let sleepy: Vec<u32> = self
            .awake
            .iter()
            .copied()
            .filter(|&a| {
                a != self.player
                    && calm(a)
                    && self
                        .particle(a)
                        .bonds
                        .iter()
                        .all(|&b| self.bonds[b as usize].as_ref().is_none_or(|bond| calm(if bond.a == a { bond.b } else { bond.a })))
            })
            .collect();
        if sleepy.is_empty() {
            return;
        }
        let set: std::collections::HashSet<u32> = sleepy.iter().copied().collect();
        self.awake.retain(|a| !set.contains(a));
        for p in sleepy {
            self.sleep(p);
        }
    }

    /** The first particle on the ray from `eye` along `dir` (unit), within `reach`: it and how far. */
    pub fn ray(&self, eye: Pos, dir: [f32; 3], reach: f32) -> Option<(u32, f32)> {
        let mut best: Option<(u32, f32)> = None;
        let mut test = |q: u32| {
            if q == self.player {
                return;
            }
            let p = self.particle(q);
            let (t, out) = within(delta(eye, p.pos), dir, p.half);
            if t >= 0.0 && t <= out && t <= reach && best.is_none_or(|(_, u)| t < u) {
                best = Some((q, t));
            }
        };
        self.awake.iter().for_each(|&q| test(q));
        let steps = (reach / (FINEST as f32 / 4.0)) as usize;
        let mut seen = std::collections::HashSet::new();
        for i in 0..=steps {
            let at = moved(eye, dir.map(|d| d * i as f32 * FINEST as f32 / 4.0));
            self.near(at, FINEST as f32 / 2.0, |q| {
                if seen.insert(q) {
                    test(q);
                }
            });
        }
        best
    }

    /**
     * A chop where the walker looks from `eye` along `dir`: the finest
     * matter within CHOP of where it strikes taken away, what it strikes
     * too; and what it strikes woken, with what holds to it: what holds it
     * up may no longer.
     * Whether it struck.
     */
    pub fn chop(&mut self, eye: Pos, dir: [f32; 3]) -> bool {
        let Some((p, t)) = self.ray(eye, dir, REACH) else { return false };
        if !self.whole(p) {
            return false;
        }
        self.wake(p);
        let at = moved(eye, dir.map(|d| d * t));
        let mut taken = Vec::new();
        let mut take = |q: u32, world: &World| {
            let p = world.particle(q);
            let d = delta(p.pos, at);
            if q != world.player && world.whole(q) && p.material != Material::Rock && outside(d, p.half) < CHOP {
                taken.push(q);
            }
        };
        self.near(at, CHOP, |q| take(q, self));
        for &q in &self.awake {
            take(q, self);
        }
        taken.sort_unstable();
        taken.dedup();
        // And the long bonds through what is taken away.
        let mut across = Vec::new();
        for &q in &self.awake {
            for &id in &self.particle(q).bonds {
                let Some(bond) = &self.bonds[id as usize] else { continue };
                let (a, b) = (self.particle(bond.a).pos, self.particle(bond.b).pos);
                let through = |t: &crate::Particle| {
                    let a = delta(a, t.pos);
                    let (from, to) = within(a, sub(delta(b, t.pos), a), t.half);
                    from.max(0.0) <= to.min(1.0)
                };
                if taken.iter().any(|&t| through(self.particle(t))) {
                    across.push(id);
                }
            }
        }
        for id in across {
            self.unbond(id);
        }
        for q in taken {
            let node = self.particle(q).node;
            if node != NONE {
                self.pin(node);
            }
            // Its neighbours keep what they held of it: woken, they would not bond again.
            self.remove(q);
        }
        true
    }

    /** A push where the walker looks: what it strikes woken, and what is near where it strikes set moving along `dir`. */
    pub fn push(&mut self, eye: Pos, dir: [f32; 3], speed: f32) -> bool {
        let Some((p, t)) = self.ray(eye, dir, REACH) else { return false };
        if !self.whole(p) {
            return false;
        }
        self.wake(p);
        let at = moved(eye, dir.map(|d| d * t));
        for &q in &self.awake.clone() {
            if q == self.player {
                continue;
            }
            let particle = self.particle_mut(q);
            let d = delta(particle.pos, at);
            if dot(d, d) < 1.0 {
                particle.vel = add(particle.vel, dir, speed);
            }
        }
        true
    }

    /** Whether `p` is of a piece split no further. */
    fn whole(&self, p: u32) -> bool {
        self.nodes.get(self.particle(p).node as usize).is_some_and(|n| !n.piece.divisible())
    }

    /** Wakes what moving matter struck, if fine; splits it, if coarse: what of it is struck then wakes. */
    pub fn wake_struck(&mut self) {
        for p in std::mem::take(&mut self.struck) {
            if !self.particles.get(p as usize).is_some_and(|p| p.as_ref().is_some_and(|p| !p.awake)) {
                continue;
            }
            match self.nodes.get(self.particle(p).node as usize) {
                Some(node) if node.piece.divisible() => self.split(self.particle(p).node),
                _ => self.wake(p),
            }
        }
    }
}

/**
 * Where the line through `a` along `d` is within a box `half` wide about
 * the origin: from `a + t·d` to `a + u·d`, (t, u); none if t > u.
 */
fn within(a: [f32; 3], d: [f32; 3], half: [f32; 3]) -> (f32, f32) {
    let (mut t, mut u) = (f32::MIN, f32::MAX);
    for i in 0..3 {
        if d[i] == 0.0 {
            // Along its faces: within them, or not at all.
            if a[i].abs() > half[i] {
                return (f32::MAX, f32::MIN);
            }
            continue;
        }
        let (near, far) = ((-half[i] - a[i]) / d[i], (half[i] - a[i]) / d[i]);
        (t, u) = (t.max(near.min(far)), u.min(near.max(far)));
    }
    (t, u)
}
