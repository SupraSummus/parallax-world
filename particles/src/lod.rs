//! The tree of matter: the world's particles are a cut through it, fine
//! near the eye and coarse far away. A node is a piece of matter
//! (generator.rs): nearer than DETAIL times its size it is split into the
//! pieces it says, each a node with a particle; far enough, merged back.
//! Its parts are weighed so their masses and volumes add up to its own:
//! what generators estimate is kept exactly.
//! Never woken matter is the generator's, and comes back the same; what was
//! woken or taken away is the world's, and its nodes stay split (pinned):
//! the world's memory is what changed.

use std::sync::Arc;

use crate::generator::{Matter, Piece};
use crate::noise::mix;
use crate::{NONE, Node, Particle, World, class, fixed};

/** How near a piece may be, in sizes of it, before it is split. */
pub const DETAIL: f64 = 32.0;
/** As near, for a piece out of sight inside matter: only kept from showing through. */
const THROUGH: f64 = 2.0;
/** How much farther than it was split at a node is merged. */
const HYSTERESIS: f64 = 1.3;

impl World {
    pub(crate) fn node(&mut self, piece: Arc<dyn Piece>, matter: Matter, parent: u32, path: u64) -> u32 {
        let node = Node { piece, matter, children: None, particle: None, pinned: false, parent, path };
        match self.free_nodes.pop() {
            Some(i) => {
                self.nodes[i as usize] = node;
                i
            }
            None => {
                self.nodes.push(node);
                (self.nodes.len() - 1) as u32
            }
        }
    }

    /** The particle of node `n`: its piece's matter at its centre of mass, as large as its piece says. */
    pub(crate) fn birth(&mut self, n: u32) {
        let matter = self.nodes[n as usize].matter;
        if matter.mass <= 0.0 {
            return;
        }
        let half = self.nodes[n as usize].piece.sides().map(|s| (s / 2.0) as f32);
        let pos = fixed(matter.centre);
        let particle = Particle {
            pos,
            vel: [0.0; 3],
            half,
            round: 0.0,
            mass: matter.mass as f32,
            material: matter.material,
            level: class(half.iter().fold(0.0, |a, &b| a.max(b))),
            shade: mix(pos.iter().fold(0, |h, &x| mix(h ^ x as u64))) as u8,
            awake: false,
            woken: false,
            calm: 0.0,
            anchor: pos,
            node: n,
            bonds: Vec::new(),
        };
        let p = self.add(particle);
        self.nodes[n as usize].particle = Some(p);
        self.rest(p);
    }

    pub(crate) fn split(&mut self, n: u32) {
        if let Some(p) = self.nodes[n as usize].particle {
            self.remove(p);
        }
        let (parts, path) = (self.nodes[n as usize].piece.split(), self.nodes[n as usize].path);
        let mut children = Vec::with_capacity(parts.len());
        for (i, (part, matter)) in weighed(&self.nodes[n as usize].matter, parts).into_iter().enumerate() {
            let child = self.node(part, matter, n, mix(path ^ (i as u64 + 1)));
            self.birth(child);
            children.push(child);
        }
        self.nodes[n as usize].children = Some(children);
    }

    fn merge(&mut self, n: u32) {
        let children = self.nodes[n as usize].children.take().expect("children");
        for c in children {
            if let Some(p) = self.nodes[c as usize].particle {
                self.remove(p);
            }
            self.free_nodes.push(c);
        }
        self.birth(n);
    }

    /** How near node `n` may be before it is split. */
    fn reach(&self, n: u32) -> f64 {
        let piece = &self.nodes[n as usize].piece;
        piece.bounds().size() * if piece.hidden() { THROUGH } else { DETAIL }
    }

    fn wants_split(&self, n: u32, eye: [f64; 3]) -> bool {
        let piece = &self.nodes[n as usize].piece;
        piece.divisible() && piece.bounds().distance(eye) < self.reach(n)
    }

    fn wants_merge(&self, n: u32, eye: [f64; 3]) -> bool {
        let node = &self.nodes[n as usize];
        !node.pinned
            && node.children.as_ref().is_some_and(|c| c.iter().all(|&c| self.nodes[c as usize].children.is_none()))
            && node.piece.bounds().distance(eye) > self.reach(n) * HYSTERESIS
    }

    /** Splits and merges nodes for an eye at `eye` (metres), at most `budget` of them: how many. */
    pub fn refine(&mut self, eye: [f64; 3], budget: usize) -> usize {
        let mut done = 0;
        let mut stack = vec![0u32];
        while let Some(n) = stack.pop() {
            match &self.nodes[n as usize].children {
                None => {
                    if done < budget && self.wants_split(n, eye) {
                        self.split(n);
                        done += 1;
                        stack.push(n);
                    }
                }
                Some(children) => {
                    if done < budget && self.wants_merge(n, eye) {
                        self.merge(n);
                        done += 1;
                    } else {
                        stack.extend(children.iter());
                    }
                }
            }
        }
        done
    }

    /** Pins `n` and the nodes above it: kept split. */
    pub(crate) fn pin(&mut self, mut n: u32) {
        while n != NONE && !self.nodes[n as usize].pinned {
            self.nodes[n as usize].pinned = true;
            n = self.nodes[n as usize].parent;
        }
    }
}

/**
 * `parts` of `whole`, weighed: their masses and volumes as they are to
 * each other, adding up to its own; evenly, if they say nothing. Where
 * each is is as it says: only near enough where `whole` is.
 */
pub fn weighed(whole: &Matter, parts: Vec<Arc<dyn Piece>>) -> Vec<(Arc<dyn Piece>, Matter)> {
    let matters: Vec<Matter> = parts.iter().map(|p| p.matter()).collect();
    let n = parts.len() as f64;
    let (mass, volume) = (matters.iter().map(|m| m.mass).sum::<f64>(), matters.iter().map(|m| m.volume).sum::<f64>());
    let share = |own: f64, all: f64, of: f64| if all > 0.0 { of * own / all } else { of / n };
    let out =
        matters.into_iter().map(|m| Matter { mass: share(m.mass, mass, whole.mass), volume: share(m.volume, volume, whole.volume), ..m });
    parts.into_iter().zip(out).collect()
}
