//! Corrections coarse to fine: a correction crosses a bond an iteration, so
//! what is far moves late, and a trunk is rubber. Awake matter is grouped,
//! at each level, by the cells of the grids particles are found by, and by
//! what is bonded together within each, anew each step: so a group is a
//! function of where matter is and what holds it, not of how it was
//! generated. A group moves as a rigid piece, and turns. Each substep, a
//! cycle over the levels (a V-cycle: down settling, up correcting) finds
//! the groups' moves that best settle what is unsettled, linearised;
//! then each particle settles its own (sim.rs).
//!
//! What is settled is a substep's: the particles as near where they would
//! go as their constraints let them, each constraint as stiff as the
//! particles' own iterations take it to be, lest the two fight
//! (docs/particles.md).

use super::{Edge, sub};
use crate::NONE;

type V6 = [f64; 6];
type M6 = [[f64; 6]; 6];

/**
 * The finest groups' cells, 2^FIRST finest cells wide, 2 m: what is nearer
 * each particle settles well enough on its own. Twice as wide, a post 4 m
 * high was a group or two, and its own iterations too slow for it.
 */
const FIRST: u8 = 3;

/** Each level's groups, coarsest last. */
pub(super) struct Groups {
    levels: Vec<Level>,
    /** Of each awake particle's edges, those that may move groups: bonds between groups, and contacts. Particle `i`'s are `edges[from[i]..from[i + 1]]`. */
    from: Vec<usize>,
    edges: Vec<u32>,
}

struct Level {
    /** The group of each awake particle. */
    of: Vec<u32>,
    /** Each group's centre of mass, as the step began. */
    centre: Vec<[f64; 3]>,
    /** Its block of the linearised system: its inertia, and the bonds out of it; contacts pressed in are added each substep. And inverted. */
    block: Vec<M6>,
    inverse: Vec<M6>,
    /** The group of the next level each is in, and how it moves as that one does. */
    up: Vec<u32>,
    carry: Vec<M6>,
    /** The blocks joining it to its neighbours, by neighbour. */
    off: Vec<Vec<(u32, M6)>>,
}

/** The awake particles' masses, boxes and constraints: what the groups are made of. */
pub(super) struct Matter<'a> {
    pub awake: usize,
    pub w: &'a [f32],
    pub half: &'a [[f32; 3]],
    pub edges: &'a [Vec<Edge>],
    pub h: f32,
    pub substeps: usize,
    pub threads: usize,
}

impl Matter<'_> {
    /**
     * Edge `e` of particle `i` linearised at `x`: the way that pushing `i`
     * along stretches it or eases it, how far from settled it is (less
     * than 0 too short, or too near), and how stiff. A contact only while
     * pressed in: it pushes, never holds.
     */
    fn law(&self, x: &[[f32; 3]], i: usize, e: &Edge) -> Option<([f64; 3], f64, f64)> {
        let j = e.other as usize;
        let d = sub(x[i], x[j]);
        let w = f64::from(self.w[i] + self.w[j]);
        if e.bond != NONE {
            let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            if len < 1e-9 {
                return None;
            }
            let stiff = 1.0 / (f64::from(e.compliance) / f64::from(self.h * self.h) + w);
            return Some((d.map(|d| f64::from(d / len)), f64::from(len - e.rest), stiff));
        }
        // As the contact in sim.rs, of boxes: overlapping, out the shortest way.
        let gap: [f32; 3] = [0, 1, 2].map(|a| d[a].abs() - e.rest * (self.half[i][a] + self.half[j][a]));
        if gap.iter().any(|&g| g >= 0.0) {
            return None;
        }
        let a = (0..3).max_by(|&a, &b| gap[a].total_cmp(&gap[b])).expect("an axis");
        let mut n = [0.0; 3];
        n[a] = f64::from(d[a].signum());
        Some((n, f64::from(gap[a]), 1.0 / w))
    }
}

impl Groups {
    /** The groups of `matter` at `x`, at `at` in fixed point: the cells they are in. */
    pub(super) fn new(matter: &Matter, x: &[[f32; 3]], at: &[crate::Pos]) -> Groups {
        let n = matter.awake;
        // Cells are as wide as a power of two units: which one is a shift (World::cell).
        let cell = |i: usize, level: u8| {
            let bits = ((crate::size(level) * crate::UNIT) as i64).trailing_zeros();
            at[i].map(|p| p >> bits)
        };
        let mut bonded: Vec<(usize, usize)> = (0..n)
            .flat_map(|i| {
                matter.edges[i]
                    .iter()
                    .filter(move |e| e.bond != NONE && i < e.other as usize && (e.other as usize) < n)
                    .map(move |e| (i, e.other as usize))
            })
            .collect();
        let mut levels: Vec<Level> = Vec::new();
        let mut count = n;
        // Joined as each level's cells join them, coarser ones joining more.
        let mut root: Vec<usize> = (0..n).collect();
        for level in FIRST..=crate::ROOT {
            fn find(root: &mut [usize], mut i: usize) -> usize {
                while root[i] != i {
                    root[i] = root[root[i]];
                    i = root[i];
                }
                i
            }
            for &(i, j) in &bonded {
                if cell(i, level) == cell(j, level) {
                    let (a, b) = (find(&mut root, i), find(&mut root, j));
                    root[a.max(b)] = a.min(b);
                }
            }
            let mut label = vec![u32::MAX; n];
            let mut of = vec![0u32; n];
            let mut groups = 0;
            for (i, of) in of.iter_mut().enumerate() {
                let r = find(&mut root, i);
                if label[r] == u32::MAX {
                    label[r] = groups;
                    groups += 1;
                }
                *of = label[r];
            }
            // Pairs already together stay so above.
            bonded.retain(|&(i, j)| of[i] != of[j]);
            if groups as usize == count {
                continue;
            }
            count = groups as usize;
            let next = match levels.last_mut() {
                None => Level::new(matter, x, of, count),
                Some(below) => Level::above(below, matter, x, of, count),
            };
            levels.push(next);
            // All bonded together that ever will be: coarser cells join no more.
            if bonded.is_empty() {
                break;
            }
        }

        let (mut from, mut edges) = (vec![0], Vec::new());
        if let Some(finest) = levels.first() {
            for i in 0..n {
                let between = |e: &Edge| e.bond == NONE || (e.other as usize) >= n || finest.of[i] != finest.of[e.other as usize];
                edges.extend(matter.edges[i].iter().enumerate().filter(|(_, e)| between(e)).map(|(k, _)| k as u32));
                from.push(edges.len());
            }
        }
        Groups { levels, from, edges }
    }

    /**
     * Moves the awake particles at `x`, which would go to `ahead`, by their
     * groups, coarsest first: each level's moves that best settle what
     * the moves before left unsettled.
     */
    pub(super) fn correct(&self, matter: &Matter, x: &mut [[f32; 3]], ahead: &[[f32; 3]], broken: &[Vec<bool>]) {
        let Some(finest) = self.levels.first() else { return };
        // About where each group is now: a particle alone does not turn.
        let centre = finest.centres(matter, x);
        // What is unsettled, a force on each particle; and how stiff its
        // contacts pressed in now are, the other end held: found on threads.
        let each = |i: usize| {
            let m = 1.0 / f64::from(matter.w[i]);
            let mut f = [0, 1, 2].map(|a| -m * f64::from(x[i][a] - ahead[i][a]));
            let mut k = [[0.0; 3]; 3];
            // Not bonds within a group: one pulls its ends alike and opposite, along the line through them, no force on the group, nor a turn.
            for &at in &self.edges[self.from[i]..self.from[i + 1]] {
                let (e, broken) = (&matter.edges[i][at as usize], broken[i][at as usize]);
                if broken {
                    continue;
                }
                let Some((n, c, stiff)) = matter.law(x, i, e) else { continue };
                (0..3).for_each(|a| f[a] -= stiff * c * n[a]);
                if e.bond == NONE {
                    (0..3).for_each(|a| (0..3).for_each(|b| k[a][b] += stiff * n[a] * n[b]));
                }
            }
            (f, k)
        };
        let chunk = matter.awake.div_ceil(matter.threads).max(256);
        let found: Vec<([f64; 3], [[f64; 3]; 3])> = std::thread::scope(|s| {
            let each = &each;
            let parts: Vec<_> = (0..matter.awake)
                .step_by(chunk)
                .map(|a| s.spawn(move || (a..(a + chunk).min(matter.awake)).map(each).collect::<Vec<_>>()))
                .collect();
            parts.into_iter().flat_map(|t| t.join().expect("forces")).collect()
        });
        let mut rest: Vec<V6> = vec![[0.0; 6]; centre.len()];
        // Each level's blocks with the contacts pressed in now: a contact
        // left out, groups would press into what it meets, and what is
        // pushed out again would fly off.
        let mut pressed: Vec<Option<M6>> = vec![None; centre.len()];
        for (i, (f, k)) in found.iter().enumerate() {
            let g = finest.of[i] as usize;
            let t = cross(arm(x[i], centre[g]), *f);
            (0..3).for_each(|a| (rest[g][a], rest[g][a + 3]) = (rest[g][a] + f[a], rest[g][a + 3] + t[a]));
            if k.iter().flatten().any(|&v| v != 0.0) {
                add_point(pressed[g].get_or_insert([[0.0; 6]; 6]), k, arm(x[i], centre[g]));
            }
        }
        // Up the levels, each group's moved as the group it is in moves;
        // only the blocks of groups pressed are changed, and inverted anew.
        let mut blocks: Vec<Vec<Option<(M6, M6)>>> = Vec::with_capacity(self.levels.len());
        for (k, level) in self.levels.iter().enumerate() {
            let changed = pressed.iter().enumerate().map(|(g, p)| {
                p.map(|p| {
                    let b: M6 = std::array::from_fn(|r| std::array::from_fn(|c| level.block[g][r][c] + p[r][c]));
                    (b, inverse(&b))
                })
            });
            blocks.push(changed.collect());
            if let Some(next) = self.levels.get(k + 1) {
                let mut up: Vec<Option<M6>> = vec![None; next.centre.len()];
                for (g, p) in pressed.iter().enumerate() {
                    if let Some(p) = p {
                        let m = product(&transposed(&level.carry[g]), &product(p, &level.carry[g]));
                        let into = up[level.up[g] as usize].get_or_insert([[0.0; 6]; 6]);
                        (0..6).for_each(|r| (0..6).for_each(|c| into[r][c] += m[r][c]));
                    }
                }
                pressed = up;
            }
        }
        let moves = self.cycle(0, &rest, &blocks);
        for (i, x) in x.iter_mut().enumerate().take(matter.awake) {
            let g = finest.of[i] as usize;
            let m = &moves[g];
            let turn = cross([m[3], m[4], m[5]], arm(*x, centre[g]));
            let d = [0, 1, 2].map(|a| m[a] + turn[a]);
            // No farther than contacts looked this step: past that, what it would meet is unseen.
            let far = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() * matter.substeps as f64;
            let k = if far > super::MARGIN as f64 { super::MARGIN as f64 / far } else { 1.0 };
            (0..3).for_each(|a| x[a] += (d[a] * k) as f32);
        }
    }

    /**
     * The moves of level `k`'s groups that settle `rest`, about: settled
     * group by group, what is left settled by the next level's groups,
     * moved with theirs, and settled group by group again.
     */
    fn cycle(&self, k: usize, rest: &[V6], blocks: &[Vec<Option<(M6, M6)>>]) -> Vec<V6> {
        let level = &self.levels[k];
        let mut moves = vec![[0.0; 6]; rest.len()];
        level.settle(&blocks[k], rest, &mut moves, false);
        if let Some(next) = self.levels.get(k + 1) {
            let mut left = vec![[0.0; 6]; next.centre.len()];
            for (g, r) in rest.iter().enumerate() {
                let mut r = *r;
                let o = level.times(&blocks[k], g, &moves);
                (0..6).for_each(|a| r[a] -= o[a]);
                let q = level.up[g] as usize;
                let t = cross(sub64(level.centre[g], next.centre[q]), [r[0], r[1], r[2]]);
                (0..3).for_each(|a| (left[q][a], left[q][a + 3]) = (left[q][a] + r[a], left[q][a + 3] + r[a + 3] + t[a]));
            }
            let coarse = self.cycle(k + 1, &left, blocks);
            for (g, m) in moves.iter_mut().enumerate() {
                let q = level.up[g] as usize;
                let c = &coarse[q];
                let turn = cross([c[3], c[4], c[5]], sub64(level.centre[g], next.centre[q]));
                (0..3).for_each(|a| (m[a], m[a + 3]) = (m[a] + c[a] + turn[a], m[a + 3] + c[a + 3]));
            }
        }
        level.settle(&blocks[k], rest, &mut moves, true);
        moves
    }
}

impl Level {
    /** Gauss and Seidel's, by blocks: each group's move from its neighbours' as they are, so it settles whatever their coupling; forth, or back. */
    fn settle(&self, pressed: &[Option<(M6, M6)>], rest: &[V6], moves: &mut [V6], back: bool) {
        let n = moves.len();
        let order: Box<dyn Iterator<Item = usize>> = if back { Box::new((0..n).rev()) } else { Box::new(0..n) };
        for g in order {
            let mut r = rest[g];
            for (k, block) in &self.off[g] {
                let o = times(block, &moves[*k as usize]);
                (0..6).for_each(|a| r[a] -= o[a]);
            }
            moves[g] = times(pressed[g].as_ref().map_or(&self.inverse[g], |p| &p.1), &r);
        }
    }

    /** Group `g`'s row of the system times `moves`. */
    fn times(&self, pressed: &[Option<(M6, M6)>], g: usize, moves: &[V6]) -> V6 {
        let mut out = times(pressed[g].as_ref().map_or(&self.block[g], |p| &p.0), &moves[g]);
        for (k, block) in &self.off[g] {
            let o = times(block, &moves[*k as usize]);
            (0..6).for_each(|a| out[a] += o[a]);
        }
        out
    }

    /** Groups `of`, at `x`: their centres, nothing else yet. */
    fn bare(matter: &Matter, x: &[[f32; 3]], of: Vec<u32>, groups: usize) -> Level {
        let mut level = Level {
            of,
            centre: Vec::new(),
            block: vec![[[0.0; 6]; 6]; groups],
            inverse: Vec::new(),
            up: Vec::new(),
            carry: Vec::new(),
            off: vec![Vec::new(); groups],
        };
        level.centre = level.centres(matter, x);
        level
    }

    fn new(matter: &Matter, x: &[[f32; 3]], of: Vec<u32>, groups: usize) -> Level {
        let mut level = Level::bare(matter, x, of, groups);
        let mut block = std::mem::take(&mut level.block);
        // Inertia: each particle's mass where it is, and its box's own, turning.
        for i in 0..matter.awake {
            let (g, m) = (level.of[i] as usize, 1.0 / f64::from(matter.w[i]));
            let r = level.arm(x, i);
            let h = matter.half[i].map(f64::from);
            let own = [h[1] * h[1] + h[2] * h[2], h[0] * h[0] + h[2] * h[2], h[0] * h[0] + h[1] * h[1]].map(|s| m * s / 3.0);
            let b = &mut block[g];
            let rr = r[0] * r[0] + r[1] * r[1] + r[2] * r[2];
            for a in 0..3 {
                b[a][a] += m;
                b[a + 3][a + 3] += m * rr + own[a];
                for c in 0..3 {
                    b[a + 3][c + 3] -= m * r[a] * r[c];
                }
            }
            let s = skew(r);
            for a in 0..3 {
                for c in 0..3 {
                    b[a][c + 3] -= m * s[a][c];
                    b[a + 3][c] += m * s[a][c];
                }
            }
        }
        // Bonds: each once, from its lower end, or its awake one. One within
        // a group is neither stretched nor pressed by its moving: it adds nothing.
        for (i, edges) in matter.edges.iter().enumerate().take(matter.awake) {
            for e in edges {
                let j = e.other as usize;
                if e.bond == NONE || (j < matter.awake && (j < i || level.of[i] == level.of[j])) {
                    continue;
                }
                let Some((n, _, stiff)) = matter.law(x, i, e) else { continue };
                let (gi, a) = (level.of[i] as usize, level.lever(x, i, n));
                if j >= matter.awake {
                    add_outer(&mut block[gi], stiff, &a, &a);
                    continue;
                }
                let (gj, b) = (level.of[j] as usize, level.lever(x, j, n));
                add_outer(&mut block[gi], stiff, &a, &a);
                add_outer(&mut block[gj], stiff, &b, &b);
                add_outer(neighbour(&mut level.off[gi], gj as u32), -stiff, &a, &b);
                add_outer(neighbour(&mut level.off[gj], gi as u32), -stiff, &b, &a);
            }
        }
        level.off.iter_mut().for_each(|o| o.sort_unstable_by_key(|(k, _)| *k));
        level.inverse = block.iter().map(inverse).collect();
        level.block = block;
        level
    }

    /**
     * The level of groups `of` above `below`, its groups' being unions of
     * those below: its blocks theirs, moved as each of theirs moves with
     * the group it is in (Galerkin's: the same as from the particles).
     */
    fn above(below: &mut Level, matter: &Matter, x: &[[f32; 3]], of: Vec<u32>, groups: usize) -> Level {
        let mut level = Level::bare(matter, x, of, groups);
        below.up = vec![0; below.centre.len()];
        (0..matter.awake).for_each(|i| below.up[below.of[i] as usize] = level.of[i]);
        // How a group below moves as the one it is in does.
        below.carry = (0..below.centre.len()).map(|g| shift(sub64(below.centre[g], level.centre[below.up[g] as usize]))).collect();
        let carry = &below.carry;
        for g in 0..below.centre.len() {
            let q = below.up[g];
            let entries = std::iter::once((g as u32, below.block[g])).chain(below.off[g].iter().copied());
            for (k, b) in entries {
                let r = below.up[k as usize];
                let m = product(&transposed(&carry[g]), &product(&b, &carry[k as usize]));
                let into = if r == q { &mut level.block[q as usize] } else { neighbour(&mut level.off[q as usize], r) };
                (0..6).for_each(|i| (0..6).for_each(|j| into[i][j] += m[i][j]));
            }
        }
        level.off.iter_mut().for_each(|o| o.sort_unstable_by_key(|(k, _)| *k));
        level.inverse = level.block.iter().map(inverse).collect();
        level
    }

    /** Each group's centre of mass at `x`. */
    fn centres(&self, matter: &Matter, x: &[[f32; 3]]) -> Vec<[f64; 3]> {
        let groups = self.off.len();
        let (mut centre, mut mass) = (vec![[0.0; 3]; groups], vec![0.0; groups]);
        for (i, x) in x.iter().enumerate().take(matter.awake) {
            let (g, m) = (self.of[i] as usize, 1.0 / f64::from(matter.w[i]));
            (0..3).for_each(|a| centre[g][a] += m * f64::from(x[a]));
            mass[g] += m;
        }
        (0..groups).for_each(|g| centre[g] = centre[g].map(|c| c / mass[g]));
        centre
    }

    /** From its group's centre to particle `i`. */
    fn arm(&self, x: &[[f32; 3]], i: usize) -> [f64; 3] {
        arm(x[i], self.centre[self.of[i] as usize])
    }

    /** How its group's move moves particle `i` along `n`: along, and turning. */
    fn lever(&self, x: &[[f32; 3]], i: usize, n: [f64; 3]) -> V6 {
        let t = cross(self.arm(x, i), n);
        [n[0], n[1], n[2], t[0], t[1], t[2]]
    }
}

fn sub64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn arm(x: [f32; 3], centre: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|a| f64::from(x[a]) - centre[a])
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/** [r]×: r × v is [r]× v. */
fn skew(r: [f64; 3]) -> [[f64; 3]; 3] {
    [[0.0, -r[2], r[1]], [r[2], 0.0, -r[0]], [-r[1], r[0], 0.0]]
}

/** `k`, a stiffness at a point `arm` from a group's centre, as its group's block. */
fn add_point(block: &mut M6, k: &[[f64; 3]; 3], arm: [f64; 3]) {
    // How the group's move moves the point: along, and turned (t - [arm]× ω).
    let s = skew(arm);
    let p: [[f64; 6]; 3] = std::array::from_fn(|a| std::array::from_fn(|c| if c < 3 { f64::from(u8::from(a == c)) } else { -s[a][c - 3] }));
    let kp: [[f64; 6]; 3] = std::array::from_fn(|a| std::array::from_fn(|c| (0..3).map(|b| k[a][b] * p[b][c]).sum()));
    for r in 0..6 {
        for c in 0..6 {
            block[r][c] += (0..3).map(|a| p[a][r] * kp[a][c]).sum::<f64>();
        }
    }
}

/** The block joining a group to `k`, among its neighbours', added if new. */
fn neighbour(off: &mut Vec<(u32, M6)>, k: u32) -> &mut M6 {
    let i = match off.iter().position(|(o, _)| *o == k) {
        Some(i) => i,
        None => {
            off.push((k, [[0.0; 6]; 6]));
            off.len() - 1
        }
    };
    &mut off[i].1
}

/** How a group `arm` from the centre of the one it is in moves as that one does: along, and turned. */
fn shift(arm: [f64; 3]) -> M6 {
    let mut m = [[0.0; 6]; 6];
    (0..6).for_each(|i| m[i][i] = 1.0);
    let s = skew(arm);
    (0..3).for_each(|i| (0..3).for_each(|j| m[i][j + 3] = -s[i][j]));
    m
}

fn transposed(m: &M6) -> M6 {
    std::array::from_fn(|i| std::array::from_fn(|j| m[j][i]))
}

fn product(a: &M6, b: &M6) -> M6 {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..6).map(|k| a[i][k] * b[k][j]).sum()))
}

fn add_outer(m: &mut M6, k: f64, a: &V6, b: &V6) {
    for r in 0..6 {
        for c in 0..6 {
            m[r][c] += k * a[r] * b[c];
        }
    }
}

fn times(m: &M6, v: &V6) -> V6 {
    [0, 1, 2, 3, 4, 5].map(|r| (0..6).map(|c| m[r][c] * v[c]).sum())
}

/** By Gauss and Jordan, pivoting; a block of a group that cannot turn has turning of its own (its boxes'), so none is singular. */
fn inverse(m: &M6) -> M6 {
    let mut a = *m;
    let mut out = [[0.0; 6]; 6];
    (0..6).for_each(|i| out[i][i] = 1.0);
    for c in 0..6 {
        let p = (c..6).max_by(|&x, &y| a[x][c].abs().total_cmp(&a[y][c].abs())).expect("a row");
        a.swap(c, p);
        out.swap(c, p);
        let d = a[c][c];
        if d.abs() < 1e-30 {
            continue;
        }
        for k in 0..6 {
            a[c][k] /= d;
            out[c][k] /= d;
        }
        for r in 0..6 {
            if r != c {
                let f = a[r][c];
                for k in 0..6 {
                    a[r][k] -= f * a[c][k];
                    out[r][k] -= f * out[c][k];
                }
            }
        }
    }
    out
}
