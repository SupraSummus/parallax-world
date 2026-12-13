//! A cell as rays see the sites of a finer level in it, and a coarser site
//! from the finer level's: the one measure the contract holds levels to
//! (checks::cells) and what a coarser level shows where the finer one is
//! known (tiles.rs), not drawn anew. Rays along each of the lattice's
//! directions run along the rows of the finer sites through the cell, each
//! composited site by site, of whatever it stops, on average: the cell
//! crossed as a site is (`Crossed`, `seen_through`). A coarser site is the eight in its cube so seen: its
//! pieces and their glow through each face, as light sees them, where they
//! differ (as the generator holds them, `pieces` in generate.rs), as a whole
//! the most of any face; its medium, alike through every face, what the
//! media alone stop and show on average, its pieces the rest; what
//! stops a body, as pieces through the face it stops the most through;
//! and its material, the mean of what stops a body in the eight.

use lattice::material::Material;
use lattice::{FACE_KINDS, VOXEL_FACES};

use crate::grid::{ALPHA, COLOUR_ONE, Faces, GLOW_ONE, Held, lit_through};

/** What a ray crossing a site, or a cell, stops of each channel, what that shows (premultiplied), and what glows to it: each a share of one. */
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Crossed {
    pub stops: [f64; 3],
    pub shows: [f64; 3],
    pub glow: [f64; 3],
}

impl Crossed {
    /** How much of a ray it stops, in the channel most gets through in, as pictures count it. */
    pub fn stopped(&self) -> f64 {
        self.stops.into_iter().fold(1.0, f64::min)
    }
}

/** A site that holds `held` crossed by light entering it by face `f`: its pieces and medium (grid's `lit_through`). */
pub fn light(held: &Held, f: usize) -> Crossed {
    let ((pieces, shows), (medium, tint), glow) = lit_through(held, f);
    let share = |v: u32, of: u32| f64::from(v) / f64::from(of);
    Crossed {
        stops: medium.map(|m| share(u32::from(pieces) + u32::from(m), ALPHA.into())),
        shows: std::array::from_fn(|c| share(shows[c] + tint[c], COLOUR_ONE.into())),
        glow: glow.map(|g| share(g, GLOW_ONE)),
    }
}

/** Its medium alone, crossed. */
fn medium(held: &Held) -> Crossed {
    let (stops, tint) = held.1;
    Crossed {
        stops: stops.map(|m| f64::from(m) / f64::from(ALPHA)),
        shows: tint.map(|t| f64::from(t) / f64::from(COLOUR_ONE)),
        glow: [0.0; 3],
    }
}

/** What stops a walking body, alone, crossed as pieces are. */
fn solid(held: &Held) -> Crossed {
    Crossed { stops: [f64::from(held.2) / f64::from(ALPHA); 3], ..Crossed::default() }
}

/**
 * Cell `cell` crossed by rays entering it through face `f`, each site of
 * the level `by` levels finer in it as `crossed` says: along each row of
 * them, one site after another, on average over the rows.
 */
pub fn seen_through(mut crossed: impl FnMut([i64; 3]) -> Crossed, cell: [i64; 3], by: u32, f: usize) -> Crossed {
    let (n, axis) = (1i64 << by, f / 2);
    let (u, w) = ((axis + 1) % 3, (axis + 2) % 3);
    let first = cell.map(|v| v * n);
    let (rows, mut seen) = ((n * n) as f64, Crossed::default());
    for row in 0..n * n {
        let mut through = [1.0; 3];
        for step in 0..n {
            let mut site = first;
            // Entered by the face on the far side of its axis, the row is crossed from there back.
            site[axis] += if VOXEL_FACES[f][axis] > 0 { n - 1 - step } else { step };
            (site[u], site[w]) = (site[u] + row % n, site[w] + row / n);
            let Crossed { stops, shows, glow } = crossed(site);
            for c in 0..3 {
                seen.shows[c] += through[c] * shows[c] / rows;
                seen.glow[c] += through[c] * glow[c] / rows;
                through[c] -= through[c] * stops[c];
            }
        }
        (0..3).for_each(|c| seen.stops[c] += (1.0 - through[c]) / rows);
    }
    seen
}

/** Site `p` of the level one coarser than that whose sites `finer` reads: the eight in its cube, as rays see them. Nothing where they hold nothing. */
pub fn coarser(mut finer: impl FnMut([i64; 3]) -> Held, p: [i64; 3]) -> Held {
    let children: [Held; 8] = std::array::from_fn(|k| finer([0, 1, 2].map(|a| 2 * p[a] + (k as i64 >> a & 1))));
    // Only to be quick, as most cubes are so (rock, wood, nothing): eight alike, whole or nothing, are seen as one.
    if children.iter().all(|c| *c == children[0]) && matches!(children[0].0.0, 0 | ALPHA) && children[0].1 == ([0; 3], [0; 3]) {
        return children[0];
    }
    let child = |site: [i64; 3]| &children[(0..3).map(|a| (site[a] - 2 * p[a]) << a).sum::<i64>() as usize];
    let seen = |crossed: &dyn Fn(&Held, usize) -> Crossed| -> [Crossed; FACE_KINDS] {
        std::array::from_fn(|f| seen_through(|site| crossed(child(site), f), p, 1, f))
    };
    let (lit, media, solids) = (seen(&light), seen(&|held, _| medium(held)), seen(&|held, _| solid(held)));
    let mean = |of: fn(&Crossed) -> [f64; 3]| -> [f64; 3] {
        std::array::from_fn(|c| media.iter().map(|m| of(m)[c]).sum::<f64>() / FACE_KINDS as f64)
    };
    let (medium, tint) = (mean(|m| m.stops), mean(|m| m.shows));
    // Through each face, its pieces what the medium leaves of what the rows stop and show: read in the channel it stops least.
    let clear = (0..3).min_by(|&a, &b| medium[a].total_cmp(&medium[b])).expect("a channel");
    let faces = Faces::by(|f| {
        let Crossed { stops, shows, glow } = lit[f];
        let pieces = if medium[clear] < 1.0 { ((stops[clear] - medium[clear]) / (1.0 - medium[clear])).clamp(0.0, 1.0) } else { 0.0 };
        let colour: [f64; 3] = std::array::from_fn(|c| (shows[c] - (1.0 - pieces) * tint[c]).clamp(0.0, 1.0));
        let sight = ((pieces * f64::from(ALPHA)).round() as u8, colour.map(|c| (c * f64::from(COLOUR_ONE)).round() as u16));
        (sight, glow.map(|g| (g * f64::from(GLOW_ONE)).round() as u32))
    });
    let unlike = faces.each().len() > 1;
    let most = |of: &mut dyn Iterator<Item = [u32; 3]>| of.fold([0; 3], |m: [u32; 3], c| std::array::from_fn(|i| m[i].max(c[i])));
    let views = faces.map(|(sight, _)| sight);
    let pieces = (
        views.each().iter().map(|s| s.0).max().expect("a sight"),
        most(&mut views.each().iter().map(|s| s.1.map(u32::from))).map(|c| c as u16),
    );
    let glows = faces.map(|(_, glow)| glow);
    let glow = most(&mut glows.each().iter().copied());
    let of_alpha = |v: f64| (v * f64::from(ALPHA)).round() as u8;
    (
        pieces,
        (medium.map(of_alpha), tint.map(|t| (t * f64::from(COLOUR_ONE)).round() as u16)),
        of_alpha(solids.iter().map(Crossed::stopped).fold(0.0, f64::max)),
        glow,
        unlike.then_some(views),
        (unlike && glow != [0; 3]).then(|| std::array::from_fn(|f| glows.get(f))),
        Material::mixed(&children.each_ref().map(|&(_, _, solid, .., material)| (material, f64::from(solid)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::{Box3, VoxelGrid};
    use crate::picture::{composited, seen_whole};

    /** Pieces stopping `alpha` of a site's rays, of `colour` (linear, unpremultiplied, of 255), glowing `glow` (of 255); a medium stopping `medium` of each channel, showing half that. */
    fn site(alpha: u8, colour: [u8; 3], glow: [u8; 3], medium: [u8; 3]) -> Held {
        let premultiplied = colour.map(|c| (u32::from(c) * u32::from(COLOUR_ONE) / 255 * u32::from(alpha) / u32::from(ALPHA)) as u16);
        let tint = medium.map(|m| (u32::from(m) * u32::from(COLOUR_ONE) / 255 / 2) as u16);
        let solid = if alpha > ALPHA / 2 { ALPHA } else { 0 };
        ((alpha, premultiplied), (medium, tint), solid, glow.map(|g| u32::from(g) * (GLOW_ONE / 255)), None, None, Material::default())
    }

    /** Sites 8 a side, each of `kinds` as a hash of where it is says. */
    fn mixed(kinds: &[Held]) -> VoxelGrid {
        let mut grid = VoxelGrid::new(&Box3 { min: [0; 3], max: [8; 3] });
        for k in 0..512i64 {
            let [x, y, z] = [k % 8, k / 8 % 8, k / 64];
            grid.put(x, y, z, &kinds[(crate::noise::hash64(7, x, y, z) % kinds.len() as u64) as usize]);
        }
        grid
    }

    /** Whether `a` is `b` to within `near` of 255 in how much it stops, what it shows and what glows. */
    fn near(a: &Crossed, b: &Crossed, near: f64) -> bool {
        let close = |x: f64, y: f64| (x - y).abs() * 255.0 <= near;
        close(a.stopped(), b.stopped()) && (0..3).all(|c| close(a.shows[c], b.shows[c]) && close(a.glow[c], b.glow[c]))
    }

    /**
     * Rows of sites one, two and three levels finer are crossed as rays
     * along them cross them, as pictures cast them (`composited`), pieces
     * and media mixed: so the contract's checker sees what pictures do.
     */
    #[test]
    fn rows_are_crossed_as_rays_cross_them() {
        let finer = mixed(&[
            Held::default(),
            site(ALPHA, [200, 30, 30], [0; 3], [0; 3]),
            site(60, [250, 250, 250], [120, 80, 0], [0; 3]),
            site(0, [0; 3], [0; 3], [40, 90, 160]),
        ]);
        for by in 1..=3u32 {
            let n = 1i64 << by;
            for (f, face) in VOXEL_FACES.iter().enumerate() {
                let (axis, direction) = (f / 2, face.map(|v| -f64::from(v)));
                let mut rays = Crossed::default();
                for row in 0..n * n {
                    let mut origin = [0.5; 3];
                    (origin[(axis + 1) % 3], origin[(axis + 2) % 3]) = ((row % n) as f64 + 0.5, (row / n) as f64 + 0.5);
                    origin[axis] = if face[axis] > 0 { n as f64 } else { 0.0 };
                    for (_, seen) in composited(&finer, origin, direction, n as f64 - 1e-9) {
                        let share = (n * n) as f64;
                        rays.stops = rays.stops.map(|s| s + seen.stopped / share);
                        (0..3).for_each(|c| {
                            (rays.shows[c], rays.glow[c]) = (rays.shows[c] + seen.shown[c] / share, rays.glow[c] + seen.glow[c] / share)
                        });
                    }
                }
                let rows = seen_through(|[x, y, z]| light(&finer.held(x, y, z), f), [0; 3], by, f);
                assert!(near(&rows, &rays, 1e-4), "by {by}, through {f}: {rows:?} for {rays:?}");
            }
        }
    }

    /**
     * A coarser site, seen whole through each face, is crossed as the rows
     * of the eight in its cube are, to within a level's rounding: of
     * pieces whole and in part, coloured and glowing; and, pieces and a
     * medium mixed, about so, as how much of each is not one answer.
     */
    #[test]
    fn a_coarser_site_is_crossed_as_the_rows_in_it_are() {
        let pieces = [
            Held::default(),
            site(ALPHA, [200, 30, 30], [0; 3], [0; 3]),
            site(100, [20, 200, 40], [0; 3], [0; 3]),
            site(60, [250, 250, 250], [120, 80, 0], [0; 3]),
            site(ALPHA, [10, 10, 220], [0; 3], [0; 3]),
        ];
        let media = [Held::default(), site(0, [0; 3], [0; 3], [40, 90, 160]), site(80, [200, 200, 30], [0; 3], [0; 3])];
        for (kinds, within) in [(&pieces[..], 1.5), (&media[..], 12.0)] {
            let finer = mixed(kinds);
            let mut coarse = VoxelGrid::new(&Box3 { min: [0; 3], max: [4; 3] });
            let cells = (0..64i64).map(|k| [k % 4, k / 4 % 4, k / 16]);
            for p in cells.clone() {
                coarse.put(p[0], p[1], p[2], &coarser(|[x, y, z]| finer.held(x, y, z), p));
            }
            for (p, (f, face)) in cells.flat_map(|p| VOXEL_FACES.iter().enumerate().map(move |f| (p, f))) {
                let rows = seen_through(|[x, y, z]| light(&finer.held(x, y, z), f), p, 1, f);
                let whole = seen_whole(&coarse, p, face.map(|v| -f64::from(v)));
                let whole = Crossed { stops: [whole.stopped; 3], shows: whole.shown, glow: whole.glow };
                assert!(near(&whole, &rows, within), "{p:?} through {f}: {whole:?} for {rows:?}");
            }
        }
    }
}
