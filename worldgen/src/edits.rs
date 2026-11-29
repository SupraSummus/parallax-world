//! Edits: what a world's level-0 sites hold since it was generated. The
//! lattice never moves; matter moves between its sites: a site cut, or
//! left by what fell, holds nothing (`Held::default()`); one fallen to
//! holds what fell there. A coarser tile over an edited site is what the
//! tiles below show of it (tiles.rs's `sites_from`), not what was
//! generated there. A site's matter holds on to its neighbours as its
//! `Holds` say, which move with it; generated matter holds on across every face
//! (`holds`), as worlds give no bodies yet. Hosts and light take sites
//! from `make_sites` (tiles.rs), which carves edits in, so what is drawn
//! and what is lit agree. Each edit is counted (`epoch`), for hosts to make
//! again what was made before it.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

use lattice::{FastMap, HOLDS_ALL, Holds};

use crate::grid::{Box3, Held, VoxelGrid};

/** Level-0 sites edited: what each holds, and across which faces that holds on. */
pub type Sites = FastMap<[i64; 3], (Held, Holds)>;

/** Across which faces what a level-0 site holds holds on, edited or as generated. */
pub fn holds(edits: &Sites, site: [i64; 3]) -> Holds {
    edits.get(&site).map_or(HOLDS_ALL, |e| e.1)
}

/** A world's edits, shared by the threads that make its tiles and light them. */
#[derive(Default)]
pub struct Edits {
    sites: RwLock<Arc<Sites>>,
    epoch: AtomicU64,
}

impl Edits {
    /**
     * Has each of `changes` hold what it says, at its level-0 site. If any
     * changed, the edit's count (`epoch`) and the box of those that did.
     */
    pub fn change(&self, changes: impl IntoIterator<Item = ([i64; 3], (Held, Holds))>) -> Option<(u64, Box3)> {
        let mut sites = self.sites.write().expect("edits");
        let map = Arc::make_mut(&mut sites);
        let mut changed: Option<Box3> = None;
        for (site, held) in changes {
            if map.insert(site, held) != Some(held) {
                let b = changed.unwrap_or(Box3 { min: site, max: site });
                changed = Some(Box3 { min: [0, 1, 2].map(|a| b.min[a].min(site[a])), max: [0, 1, 2].map(|a| b.max[a].max(site[a] + 1)) });
            }
        }
        // Counted under the lock: what reads the count, then the sites, reads them as of that count or later.
        changed.map(|b| (self.epoch.fetch_add(1, Ordering::SeqCst) + 1, b))
    }

    /** The edits so far, kept as they are now. */
    pub fn sites(&self) -> Arc<Sites> {
        self.sites.read().expect("edits").clone()
    }
}

/** Has `grid`, of level 0, hold at each site what `edits` has it hold. */
pub fn carve(edits: &Sites, grid: &mut VoxelGrid) {
    let b = grid.clip();
    for (site, (held, _)) in edits {
        if b.holds(*site) {
            grid.put(site[0], site[1], site[2], held);
        }
    }
}
