//! What a host tells matter of the world, and is told back to show:
//! voxels of the world at rest, still or to move, each of what it is of,
//! as full as it is and holding on across which faces, lying as it was
//! left; cut; and where what they were is now. Matter knows no materials:
//! a voxel's is what the law asks of it, a host's to mix as it likes.

use super::*;

/**
 * Across which of its faces a voxel's matter holds on, a bit per kind of
 * `VOXEL_FACES`: two voxels are joined across a face where both hold on
 * across it, so what only touches is not.
 */
pub type Holds = u8;

/** Holding on across every face. */
pub const HOLDS_ALL: Holds = (1 << lattice::FACE_KINDS) - 1;

/**
 * A voxel of the world at rest that holds matter, as a host tells of it:
 * whether it stands still; what it is of; across which faces (of
 * `VOXEL_FACES`) it holds on; how full it is, of 1, not where in it; and
 * how it lies, if not at rest where it is.
 */
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Voxel {
    pub still: bool,
    pub of: Material,
    pub holds: Holds,
    pub fill: f64,
    pub lies: Option<Lies>,
}

/**
 * How a voxel that moved lies: where its middle is, m; how it is strained
 * and turned (`f`), and turned alone; whether it is broken. All of it a
 * host keeps for matter that lies still, to tell of it again as it was.
 */
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lies {
    pub x: V3,
    pub f: M3,
    pub turn: Q,
    pub broken: bool,
}

/** How far out of a voxel, of its size, a site it nearly reaches is shown as its: what two turned a little differently leave between them. */
const SEAM: f64 = 0.01;

impl Field {
    /** The point of the voxel at rest `v`, by number, if it moves. */
    fn moving(&self, v: [i64; 3]) -> Option<usize> {
        self.index.get(&v).map(|&i| i as usize)
    }

    /** Whether a point of `voxel`, holding on across `holds`, holds on to something that stands still. */
    fn anchors(&self, voxel: [i64; 3], holds: Holds) -> bool {
        (0..6).any(|f| holds >> f & 1 == 1 && self.still.contains_key(&next(voxel, f)))
    }

    /**
     * Voxels of the world, as a host tells of them: each standing still,
     * or to move, at rest where it is or lying as it was left (`Lies`),
     * holding on to what stands still across the faces it holds on
     * across. What was told to move before is as it is: it is where it
     * was no longer.
     */
    pub fn tell(&mut self, voxels: &[([i64; 3], Voxel)]) {
        for &(v, told) in voxels {
            if self.moving(v).is_some() {
                continue;
            }
            if told.still {
                self.stand(v, told.of);
            } else {
                self.still.remove(&v);
                let anchored = self.anchors(v, told.holds);
                self.add(v, told.of, told.fill, told.holds, anchored);
                if let Some(lies) = told.lies {
                    let p = self.points.last_mut().expect("the point added");
                    (p.x, p.f, p.turn, p.broken) = (lies.x, lies.f, lies.turn, lies.broken);
                    p.yields();
                }
            }
        }
    }

    /**
     * Voxels cut, each as what is left of it at rest, as a host tells of
     * it: as full, holding on across no more faces than it did, of what
     * it was; or none of it, its matter gone.
     */
    pub fn cut(&mut self, voxels: &[([i64; 3], Option<Voxel>)]) {
        let mut gone = FastSet::default();
        for &(v, left) in voxels {
            match (self.moving(v), left) {
                (Some(i), Some(left)) => {
                    let holds = self.points[i].holds & left.holds;
                    let anchored = self.anchors(v, holds);
                    let volume = self.size.powi(3) * left.fill;
                    let p = &mut self.points[i];
                    (p.mass, p.volume, p.holds) = (p.mass * volume / p.volume, volume, holds);
                    p.anchored &= anchored;
                }
                (Some(_), None) => _ = gone.insert(v),
                (None, None) => _ = self.still.remove(&v),
                (None, Some(_)) => {}
            }
        }
        self.points.retain(|p| !gone.contains(&p.voxel));
        self.index = self.points.iter().enumerate().map(|(i, p)| (p.voxel, i as u32)).collect();
    }

    /**
     * The voxel at rest `v`, as matter has it now: standing still; or
     * moving, holding on across the faces it holds on across while it is
     * whole, as full as it was told, lying as it does; or none.
     */
    pub fn rest(&self, v: [i64; 3]) -> Option<Voxel> {
        match self.moving(v) {
            Some(i) => {
                let p = &self.points[i];
                let lies = Some(Lies { x: p.x, f: p.f, turn: p.turn, broken: p.broken });
                let (holds, fill) = (if p.broken { 0 } else { p.holds }, p.volume / self.size.powi(3));
                Some(Voxel { still: false, of: p.of, holds, fill, lies })
            }
            None => self.still.get(&v).map(|&of| Voxel { still: true, of, holds: HOLDS_ALL, fill: 1.0, lies: None }),
        }
    }

    /** Each point's piece of matter, by number: 0 what is broken, a heap; else matter whole that holds on to itself (`pieces`). */
    pub fn pieces(&self) -> Vec<u32> {
        pieces(&self.points, &self.index)
    }

    /** The voxels matter that moves is in now. */
    pub fn moves(&self) -> impl Iterator<Item = [i64; 3]> + '_ {
        self.points.iter().map(|p| p.x.map(|v| (v / self.size).floor() as i64))
    }

    /**
     * What is where, for a host to show, at a level `parts` of whose
     * sites lie along a voxel here: of each such site whose middle is in
     * matter that moves, where that came from at rest, in those sites,
     * and how it is turned; matter only where the host `holds` that a site
     * of that level held some at rest, as a voxel here is only as full as
     * it is. Each voxel carried as it is turned, whole: where two meet,
     * the nearer's middle has a site. What is one piece turns as one, and
     * its voxels leave no room between them but SEAM.
     */
    pub fn shown(&self, parts: i64, holds: impl Fn([i64; 3]) -> bool) -> Vec<([i64; 3], [i64; 3], M3)> {
        let fine = self.size / parts as f64;
        let mut best: FastMap<[i64; 3], (f64, [i64; 3], M3)> = FastMap::default();
        let reach = (0.87 * parts as f64).ceil() as i64 + 1;
        for p in &self.points {
            let turn = matrix(p.turn);
            let middle = p.x.map(|v| (v / fine).floor() as i64);
            for o in (0..(2 * reach + 1).pow(3))
                .map(|k| [k % (2 * reach + 1), k / (2 * reach + 1) % (2 * reach + 1), k / (2 * reach + 1).pow(2)])
            {
                let site: [i64; 3] = std::array::from_fn(|a| middle[a] + o[a] - reach);
                let off = sub(site.map(|v| (v as f64 + 0.5) * fine), p.x);
                // Where it came from, in this voxel's sizes, about its middle: within half of one, it is of it.
                let back = scale(times(&transposed(&turn), off), 1.0 / self.size);
                let out = back.iter().map(|v| (v.abs() - 0.5).max(0.0)).fold(0.0, f64::max);
                if out > SEAM {
                    continue;
                }
                // In whole sites of the voxel: a voxel's number may be too large to add a part of one to.
                let came: [i64; 3] =
                    std::array::from_fn(|a| p.voxel[a] * parts + ((0.5 + back[a].clamp(-0.499, 0.499)) * parts as f64).floor() as i64);
                if !holds(came) {
                    continue;
                }
                let score = out * 1e6 + dot(off, off);
                if best.get(&site).is_none_or(|b| score < b.0) {
                    best.insert(site, (score, came, turn));
                }
            }
        }
        best.into_iter().map(|(site, (_, came, turn))| (site, came, turn)).collect()
    }
}
