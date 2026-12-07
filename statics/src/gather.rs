//! A coarser level measured from a finer one, every level by the same
//! rule: each cell of 2^l·Z³ keeps, for each pair of the nodes on its
//! faces, how much its matter joins them and how strongly, and what it
//! weighs on each.
//!
//! A level's nodes are pieces of the faces between its cells: the finer
//! nodes on a face are one piece as either cell's matter joins them, so a
//! face a cut parts is as many nodes as pieces, and what lies apart in a
//! cell stays apart. Each node is joined to the others of the same cell
//! by a beam where the cell's own matter joins them. A cell's beams are
//! found from the finer level as what moving one of its nodes does to
//! the others: each held as one (a handle) and moved alone along each
//! axis, the matter between at rest where that leaves it, the handles'
//! reactions are the cell's stiffness between them, and the beams'
//! sections those whose stiffness is nearest it. A beam bears what the
//! weakest cut between its two nodes does, as a full cell's bears its
//! own: so a cut inside a cell, or a narrowing, weakens the beams across
//! it. A cell's weight hangs on the nodes its matter reaches, as much as
//! each is joined.

use crate::bodies::{each, find, moved};
use crate::lattice::*;
use crate::model::*;
use std::collections::{BTreeMap, HashMap};

/// A cell's matter: its free parts (finer nodes inside it), the pieces
/// of its faces it reaches (each the coarser node it is), and the finer
/// bonds between them. Its places are its free parts first, then a
/// handle to each piece of a face.
#[derive(Default)]
struct Cell {
    free: Vec<usize>,
    across: Vec<usize>,
    bonds: Vec<(usize, usize, usize)>,
}

impl Cell {
    fn handle(&mut self, node: usize) -> usize {
        self.free.len()
            + self.across.iter().position(|&k| k == node).unwrap_or_else(|| {
                self.across.push(node);
                self.across.len() - 1
            })
    }
}

/// A cell's matter between its handles at `at`, as a lattice of its own
/// (the handles held), and what each handle moved alone along each axis
/// does to it: the finer bonds' forces, handle by handle, axis by axis.
/// The free parts come to rest where the handles leave them: the cell's
/// stiffness condensed onto its handles, by one elimination.
fn responses(fine: &Lattice, cell: &Cell, at: &[V3]) -> (Lattice, Vec<Vec<V3>>) {
    let (nf, nh) = (cell.free.len(), cell.across.len());
    let mut nodes: Vec<Node> = cell.free.iter().map(|&v| Node { held: false, ..fine.nodes[v].clone() }).collect();
    nodes.extend(at.iter().map(|&x| Node { x, m: 0.0, mat: STONE, held: true }));
    let bonds: Vec<Bond> = cell.bonds.iter().map(|&(i, j, b)| Bond { i, j, ..fine.bonds[b].clone() }).collect();
    let lat = Lattice { level: fine.level, nodes, bonds, around: vec![[[0; 3]; 2]; nf + nh] };
    // The free parts' six motions each, then the handles' three; a bond's
    // point moves by the columns of each side.
    let (n, m) = (6 * nf, 3 * nh);
    let column = |v: usize, d: usize, p: V3| -> V3 {
        let mut e = [0.0; 3];
        e[d % 3] = 1.0;
        if d < 3 { e } else { cross(e, sub(p, lat.nodes[v].x)) }
    };
    let dof = |v: usize, d: usize| {
        if v < nf {
            Some(6 * v + d)
        } else if d < 3 {
            Some(n + 3 * (v - nf) + d)
        } else {
            None
        }
    };
    let mut a = vec![vec![0.0; n + m]; n];
    for b in &lat.bonds {
        let s = b.stiffness();
        for (v, sv) in [(b.i, -1.0), (b.j, 1.0)] {
            for d in 0..6 {
                let Some(r) = dof(v, d).filter(|&r| r < n) else { continue };
                let cv = column(v, d, b.p);
                let scv: V3 = std::array::from_fn(|k| dot(s[k], cv));
                for (w, sw) in [(b.i, -1.0), (b.j, 1.0)] {
                    for e in 0..6 {
                        if let Some(c) = dof(w, e) {
                            // The handles' columns go to the right side.
                            let sign = if c < n { 1.0 } else { -1.0 };
                            a[r][c] += sign * sv * sw * dot(scv, column(w, e, b.p));
                        }
                    }
                }
            }
        }
    }
    let x = solve(a, m);
    let cases = (0..m)
        .map(|c| {
            let mut motion = vec![[0.0; 6]; nf + nh];
            for v in 0..nf {
                motion[v] = std::array::from_fn(|d| x[6 * v + d][c]);
            }
            motion[nf + c / 3][c % 3] = 1.0;
            moved(&lat, &motion)
        })
        .collect();
    (lat, cases)
}

/// The beams (a < b, and the stiffness of each along it) whose stiffness
/// is nearest a stiffness between handles at `at`, none less than nothing,
/// and none between handles the cell's matter does not join.
fn beams(k: &[Vec<f64>], at: &[V3], joined: &dyn Fn(usize, usize) -> bool) -> Vec<(usize, usize, f64)> {
    let n = 3 * at.len();
    let pairs: Vec<(usize, usize)> =
        (0..at.len()).flat_map(|a| (a + 1..at.len()).map(move |b| (a, b))).filter(|&(a, b)| joined(a, b)).collect();
    // A unit of each beam's stiffness, as a matrix.
    let units: Vec<Vec<f64>> = pairs
        .iter()
        .map(|&(a, b)| {
            let e = unit(sub(at[b], at[a]));
            let mut d = vec![0.0; n * n];
            for r in 0..3 {
                for c in 0..3 {
                    let v = e[r] * e[c];
                    d[(3 * a + r) * n + 3 * a + c] += v;
                    d[(3 * b + r) * n + 3 * b + c] += v;
                    d[(3 * a + r) * n + 3 * b + c] -= v;
                    d[(3 * b + r) * n + 3 * a + c] -= v;
                }
            }
            d
        })
        .collect();
    let target: Vec<f64> = (0..n * n).map(|i| 0.5 * (k[i / n][i % n] + k[i % n][i / n])).collect();
    let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
    // Least squares, dropping the most negative beam till none is.
    let mut on = vec![true; pairs.len()];
    loop {
        let idx: Vec<usize> = (0..pairs.len()).filter(|&p| on[p]).collect();
        let m = idx.len();
        let mut g = vec![vec![0.0; m + 1]; m];
        for (r, &p) in idx.iter().enumerate() {
            for (c, &q) in idx.iter().enumerate() {
                g[r][c] = dot(&units[p], &units[q]);
            }
            g[r][m] = dot(&units[p], &target);
        }
        let x: Vec<f64> = solve(g, 1).into_iter().map(|r| r[0]).collect();
        match idx.iter().zip(&x).filter(|(_, v)| **v < 0.0).min_by(|a, b| a.1.total_cmp(b.1)) {
            Some((&p, _)) => on[p] = false,
            None => return idx.iter().zip(&x).filter(|(_, v)| **v > 0.0).map(|(&p, &v)| (pairs[p].0, pairs[p].1, v)).collect(),
        }
    }
}

/// Gaussian elimination of a matrix with `rhs` columns to its right; a
/// direction it cannot tell, none. The solutions, row by row.
fn solve(mut a: Vec<Vec<f64>>, rhs: usize) -> Vec<Vec<f64>> {
    let n = a.len();
    let scale = (0..n).map(|r| a[r][r].abs()).fold(0.0, f64::max);
    let small = |v: f64| v.abs() <= 1e-12 * scale;
    for c in 0..n {
        let p = (c..n).max_by(|&x, &y| a[x][c].abs().total_cmp(&a[y][c].abs())).unwrap();
        a.swap(c, p);
        if small(a[c][c]) {
            continue;
        }
        let pivot = a[c].clone();
        for (r, row) in a.iter_mut().enumerate() {
            let f = row[c] / pivot[c];
            if r != c && f != 0.0 {
                for k in c..n + rhs {
                    row[k] -= f * pivot[k];
                }
            }
        }
    }
    (0..n).map(|r| (0..rhs).map(|k| if small(a[r][r]) { 0.0 } else { a[r][n + k] / a[r][r] }).collect()).collect()
}

/// How much can pass from the nodes `from` to the nodes `to` through
/// edges each bearing as much as its capacity either way: the least of
/// what any cut between them bears (max-flow, min-cut).
fn max_flow(n: usize, edges: &[(usize, usize, f64)], from: &[usize], to: &[usize]) -> f64 {
    let (source, sink) = (n, n + 1);
    let mut cap = vec![vec![0.0; n + 2]; n + 2];
    for &(u, v, c) in edges {
        cap[u][v] += c;
        cap[v][u] += c;
    }
    for &u in from {
        cap[source][u] = f64::INFINITY;
    }
    for &v in to {
        cap[v][sink] = f64::INFINITY;
    }
    let small = 1e-12 * edges.iter().map(|e| e.2).fold(0.0, f64::max);
    let mut flow = 0.0;
    loop {
        // The shortest path with room left, breadth first.
        let mut came = vec![usize::MAX; n + 2];
        came[source] = source;
        let mut queue = std::collections::VecDeque::from([source]);
        while let Some(u) = queue.pop_front() {
            for v in 0..n + 2 {
                if came[v] == usize::MAX && cap[u][v] > small {
                    came[v] = u;
                    queue.push_back(v);
                }
            }
        }
        if came[sink] == usize::MAX {
            return flow;
        }
        let (mut most, mut v) = (f64::INFINITY, sink);
        while v != source {
            most = most.min(cap[came[v]][v]);
            v = came[v];
        }
        let mut v = sink;
        while v != source {
            cap[came[v]][v] -= most;
            cap[v][came[v]] += most;
            v = came[v];
        }
        flow += most;
    }
}

/// The next level up: each cell's beams measured against a full cell's of
/// its material, class by class, so that a full cell is `SECTION` of its
/// material at every level. Faces held rigid stiffen a cell, and leave
/// the matter where two of them meet carrying all they move; a full cell
/// shows that as much, and is the measure.
pub fn gathered(fine: &Lattice) -> Lattice {
    measured(fine, true)
}

/// A full cell's beams, by class: section over the spacing squared, and
/// what its weakest cut bears over the spacing squared and the
/// material's strength.
type Full = [(f64, f64); 2];

/// What a full cell of a material measures as, by class: its beams'
/// sections, and what their weakest cuts bear.
fn full(mat: Mat) -> Full {
    static KNOWN: std::sync::Mutex<Vec<(&'static str, Full)>> = std::sync::Mutex::new(Vec::new());
    if let Some((_, known)) = KNOWN.lock().unwrap().iter().find(|(name, _)| *name == mat.name) {
        return *known;
    }
    let s = spacing(1);
    let coarse = measured(&build(0, &solids(0, [-1.5 * s; 3], [1.5 * s; 3], &|_| Some((mat, false)))), false);
    let mut sum = [(0.0, 0.0, 0.0); 2];
    for b in coarse.bonds.chunks(PER_BEAM) {
        let (i, j) = (b[0].i, b[0].j);
        if coarse.around[i].contains(&[0; 3]) && coarse.around[j].contains(&[0; 3]) {
            let k = class(coarse.nodes[i].x, coarse.nodes[j].x, centre([0; 3], 1));
            sum[k].0 += 4.0 * b[0].a / (s * s);
            sum[k].1 += 4.0 * b[0].a * b[0].mat.ft / (s * s * mat.ft);
            sum[k].2 += 1.0;
        }
    }
    let known = sum.map(|(a, c, n)| if n > 0.0 { (a / n, c / n) } else { (1.0, 1.0) });
    KNOWN.lock().unwrap().push((mat.name, known));
    known
}

/// The next level up, each cell's beams as its matter shows them, or
/// against a full cell's.
fn measured(fine: &Lattice, against_full: bool) -> Lattice {
    let level = fine.level + 1;
    let mut index: HashMap<[i64; 3], usize> = HashMap::new();
    let mut sites: Vec<[i64; 3]> = Vec::new();
    let mut cell_of = |site: [i64; 3]| {
        let key = coarse_site(site, level);
        *index.entry(key).or_insert_with(|| {
            sites.push(key);
            sites.len() - 1
        })
    };
    // Each fine node: the coarse cells it lies between; each fine bond:
    // the one its finer cell is in.
    let between: Vec<[usize; 2]> = fine.around.iter().map(|a| [cell_of(a[0]), cell_of(a[1])]).collect();
    let lies: Vec<usize> = fine
        .bonds
        .iter()
        .map(|b| cell_of(*fine.around[b.i].iter().find(|s| fine.around[b.j].contains(s)).expect("a beam is inside a cell")))
        .collect();
    let n = sites.len();
    let mut cells: Vec<Cell> = (0..n).map(|_| Cell::default()).collect();
    let mut mats: Vec<Vec<(Mat, f64)>> = vec![Vec::new(); n];
    // Each fine node on a face, by the face; each in a cell, in the cell.
    let mut faces: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
    for (v, &[x, y]) in between.iter().enumerate() {
        let part = &fine.nodes[v];
        for c in if x == y { vec![x] } else { vec![x, y] } {
            match mats[c].iter_mut().find(|(m, _)| m.name == part.mat.name) {
                Some((_, w)) => *w += part.m,
                None => mats[c].push((part.mat, part.m)),
            }
        }
        if x == y {
            cells[x].free.push(v);
        } else {
            faces.entry(if sites[x] < sites[y] { (x, y) } else { (y, x) }).or_default().push(v);
        }
    }
    // What each cell's own matter joins: each fine node seen from either
    // of its two cells (2v and 2v + 1), joined as that cell's bonds join it.
    let side = |v: usize, c: usize| 2 * v + usize::from(between[v][0] != c);
    let mut parent: Vec<usize> = (0..2 * fine.nodes.len()).collect();
    for (b, bond) in fine.bonds.iter().enumerate() {
        let (i, j) = (find(&mut parent, side(bond.i, lies[b])), find(&mut parent, side(bond.j, lies[b])));
        parent[i] = j;
    }
    let root: Vec<usize> = (0..parent.len()).map(|v| find(&mut parent, v)).collect();
    let held: Vec<bool> = cells.iter().map(|c| !c.free.is_empty() && c.free.iter().all(|&v| fine.nodes[v].held)).collect();
    let mat_of = |cs: &[usize]| {
        let mut all: Vec<(Mat, f64)> = Vec::new();
        for &(m, w) in cs.iter().flat_map(|&c| &mats[c]) {
            match all.iter_mut().find(|(a, _)| a.name == m.name) {
                Some((_, x)) => *x += w,
                None => all.push((m, w)),
            }
        }
        all.into_iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(STONE, |m| m.0)
    };
    // Each piece a node at the middle of its face: what weighs on it,
    // held if anything on it is, or either cell.
    let mut piece = vec![usize::MAX; fine.nodes.len()];
    let (mut nodes, mut around) = (Vec::new(), Vec::new());
    for (&(a, b), on) in &faces {
        let mut joins: Vec<usize> = (0..on.len()).collect();
        for c in [a, b] {
            let mut first: HashMap<usize, usize> = HashMap::new();
            for (k, &v) in on.iter().enumerate() {
                let f = *first.entry(root[side(v, c)]).or_insert(k);
                let (x, y) = (find(&mut joins, k), find(&mut joins, f));
                joins[x] = y;
            }
        }
        let mut made: HashMap<usize, usize> = HashMap::new();
        for (k, &v) in on.iter().enumerate() {
            let root = find(&mut joins, k);
            let id = *made.entry(root).or_insert_with(|| {
                let x = mul(add(centre(sites[a], level), centre(sites[b], level)), 0.5);
                nodes.push(Node { x, m: 0.0, mat: mat_of(&[a, b]), held: held[a] || held[b] });
                around.push([sites[a], sites[b]]);
                nodes.len() - 1
            });
            piece[v] = id;
            let (part, node) = (&fine.nodes[v], &mut nodes[id]);
            node.m += part.m;
            node.held |= part.held;
        }
    }
    // A fine node in a cell is itself there; on a face, its piece.
    let mut place = vec![usize::MAX; fine.nodes.len()];
    for cell in &cells {
        for (k, &v) in cell.free.iter().enumerate() {
            place[v] = k;
        }
    }
    for (b, bond) in fine.bonds.iter().enumerate() {
        let c = lies[b];
        let mut at = |v: usize| if between[v] == [c, c] { place[v] } else { cells[c].handle(piece[v]) };
        let (i, j) = (at(bond.i), at(bond.j));
        cells[c].bonds.push((i, j, b));
    }
    // Each cell's places: the pieces of its own matter each is in, a free
    // part one, a handle as many as its fine nodes are in.
    let reach: Vec<Vec<Vec<usize>>> = cells
        .iter()
        .enumerate()
        .map(|(c, cell)| {
            let mut reach: Vec<Vec<usize>> = cell.free.iter().map(|&v| vec![root[side(v, c)]]).collect();
            reach.resize(cell.free.len() + cell.across.len(), Vec::new());
            for &(i, j, b) in &cell.bonds {
                for (place, v) in [(i, fine.bonds[b].i), (j, fine.bonds[b].j)] {
                    if !reach[place].contains(&root[side(v, c)]) {
                        reach[place].push(root[side(v, c)]);
                    }
                }
            }
            reach
        })
        .collect();
    let joins = |c: usize, a: usize, b: usize| reach[c][a].iter().any(|r| reach[c][b].contains(r));
    let centre = |c: usize| centre(sites[c], level);
    let s = spacing(level);
    let ends: Vec<Vec<usize>> = cells.iter().map(|cell| cell.across.clone()).collect();
    let at: Vec<Vec<V3>> = ends.iter().map(|e| e.iter().map(|&k| nodes[k].x).collect()).collect();
    let mat: Vec<Mat> = (0..n).map(|c| mat_of(&[c])).collect();
    let fulls: Vec<Full> = mat.iter().map(|&m| if against_full { full(m) } else { [(1.0, 1.0); 2] }).collect();
    // Each cell's beams, all cells at once: its faces a and b, its
    // stiffness along it, how much stronger than its material.
    let found = each(n, |c| {
        let (cell, at, mat, full) = (&cells[c], &at[c], mat[c], &fulls[c]);
        let mut found = Vec::new();
        if !held[c] && !at.is_empty() {
            let (lat, cases) = responses(fine, cell, at);
            // The stiffness between handles: what holds each, each case.
            let nf = cell.free.len();
            let mut k = vec![vec![0.0; cases.len()]; cases.len()];
            for (case, force) in cases.iter().enumerate() {
                for (b, f) in lat.bonds.iter().zip(force) {
                    for (v, sign) in [(b.j, 1.0), (b.i, -1.0)] {
                        if v >= nf {
                            for s in 0..3 {
                                k[3 * (v - nf) + s][case] += sign * f[s];
                            }
                        }
                    }
                }
            }
            // The cell's finer matter as a graph, faces not made one: what
            // each finer bond bears in tension, which nodes are on each face.
            let mut local: HashMap<usize, usize> = HashMap::new();
            let mut on: Vec<Vec<usize>> = vec![Vec::new(); at.len()];
            let mut edges = Vec::new();
            for (&(i, j, b), bond) in cell.bonds.iter().zip(&lat.bonds) {
                let mut node = |place: usize, v: usize| {
                    let n = local.len();
                    *local.entry(v).or_insert_with(|| {
                        if place >= nf {
                            on[place - nf].push(n);
                        }
                        n
                    })
                };
                let (u, v) = (node(i, fine.bonds[b].i), node(j, fine.bonds[b].j));
                edges.push((u, v, bond.a * bond.mat.ft));
            }
            for (a, b, stiff) in beams(&k, at, &|a, b| joins(c, nf + a, nf + b)) {
                let length = norm(sub(at[b], at[a]));
                let k = class(at[a], at[b], centre(c));
                let section = stiff * length / mat.e / (s * s);
                let section = if against_full { section * SECTION[k] / full[k].0 } else { section };
                // A beam bears what its weakest cut does, as a full cell's
                // bears its own: so a cut inside a cell, or matter
                // narrowing, weakens the beams across it.
                let measure = if against_full { SECTION[k] / full[k].1 } else { 1.0 };
                let cut = max_flow(local.len(), &edges, &on[a], &on[b]);
                let stronger = measure * cut / (section * s * s * mat.ft);
                found.push((a, b, section * s * s * mat.e / length, stronger));
            }
        }
        found
    });
    let mut bonds = Vec::new();
    for (c, cell) in cells.iter().enumerate() {
        let (found, ends, at, mat) = (&found[c], &ends[c], &at[c], mat[c]);
        // The cell's weight on the faces its matter reaches, as much as
        // each is joined; matter that reaches none, on all alike.
        let mut joined = vec![0.0; at.len()];
        for &(a, b, k, _) in found {
            joined[a] += k;
            joined[b] += k;
        }
        let nf = cell.free.len();
        for (place, &v) in cell.free.iter().enumerate() {
            let reach: Vec<usize> = (0..at.len()).filter(|&h| joins(c, place, nf + h)).collect();
            let reach = if reach.is_empty() { (0..at.len()).collect() } else { reach };
            let total: f64 = reach.iter().map(|&h| joined[h]).sum();
            for &h in &reach {
                nodes[ends[h]].m += fine.nodes[v].m * if total > 0.0 { joined[h] / total } else { 1.0 / reach.len() as f64 };
            }
        }
        for &(a, b, k, stronger) in found {
            if !(nodes[ends[a]].held && nodes[ends[b]].held) {
                let length = norm(sub(at[b], at[a]));
                bonds.extend(beam(ends[a], ends[b], at[a], at[b], k * length / mat.e, mat.stronger(stronger)));
            }
        }
    }
    Lattice { level, nodes, bonds, around }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bodies::settle;

    /// A bar of steel, gathered: it weighs as much at every level.
    #[test]
    fn a_bar_weighs_as_much() {
        let fill = |x: V3| (x[0].abs() < 4.0 && x[1].abs() < 0.2 && x[2].abs() < 0.2).then_some((STEEL, false));
        let mut lat = build(0, &solids(0, [-4.5, -1.0, -1.0], [4.5, 1.0, 1.0], &fill));
        let weight = |l: &Lattice| l.nodes.iter().map(|v| v.m).sum::<f64>();
        let whole = weight(&lat);
        for _ in 0..3 {
            lat = gathered(&lat);
            assert!((weight(&lat) / whole - 1.0).abs() < 1e-9, "{} against {whole}", weight(&lat));
        }
    }

    /// A bar held at one end, cut through inside a cell of every level:
    /// no coarser level joins its halves through the faces it is cut
    /// between, and the far half falls at each; uncut, nothing does.
    #[test]
    fn a_bar_cut_through_falls_at_every_level() {
        for cut in [false, true] {
            let fill = move |x: V3| {
                let gap = cut && (0.5..0.625).contains(&x[0]);
                (x[0].abs() < 2.0 && x[1].abs() < 0.2 && x[2].abs() < 0.2 && !gap).then_some((STEEL, x[0] < -1.5))
            };
            let mut lat = build(0, &solids(0, [-2.0, -1.0, -1.0], [2.0, 1.0, 1.0], &fill));
            for level in 0..4 {
                if level > 0 {
                    lat = gathered(&lat);
                }
                let fallen = settle(&lat).fallen;
                // The far half: 1.375 m of the 3.375 m not held.
                let far = if cut { 1.375 / 3.375 } else { 0.0 };
                assert!((fallen - far).abs() < 0.1, "cut {cut}, level {level}: {fallen} fell, not {far}");
            }
        }
    }
}
