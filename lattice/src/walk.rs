//! Walking on the ground, as in Minecraft: a body that gravity pulls down
//! and the world's voxels hold up and stop, that steps up onto (and down
//! from) what is low enough as it walks, and jumps.
//! Lattice units throughout, 0.125 m (worldgen's UNIT_SIZE).

use crate::{MOST_SPEED, Tiles};

/** Lattice units per metre. */
const M: f64 = 8.0;
const EYE_HEIGHT: f64 = 1.62 * M;
const HEIGHT: f64 = 1.8 * M;
const HALF_WIDTH: f64 = 0.3 * M;
/** What the body walks up onto, or down from, without jumping. */
const STEP: f64 = 0.55 * M;
const WALK_SPEED: f64 = 4.3 * M;
const SNEAK_SPEED: f64 = 1.3 * M;
const GRAVITY: f64 = 32.0 * M;
/** Lifts the feet about 1.1 m. */
const JUMP_SPEED: f64 = 8.9 * M;
/** How fast the eye catches up with a step, per second (see Walker::lag). */
const LAG_DECAY: f64 = 15.0;
/** No move is longer, so none passes through a voxel. */
const MAX_MOVE: f64 = 1.0;

/**
 * The level whose grid the body collides with: 0.25 m voxels, in which
 * pebbles, cones and blades of grass have coarsened away.
 */
pub const COLLISION_LEVEL: u32 = 1;

/** What the body collides with: voxels of the lattice `scale()` units apart, those at the sites `solid` says. */
pub trait Solid {
    fn solid(&self, site: [i32; 3]) -> bool;
    fn scale(&self) -> f64;
}

/**
 * The voxels of COLLISION_LEVEL's tiles that stop a walking body (lattice's
 * Grid::solid). Sites no tile has a grid for are solid: the body stops
 * there rather than fall.
 */
pub struct Ground<'a> {
    pub tiles: &'a Tiles,
}

impl Solid for Ground<'_> {
    fn solid(&self, [x, y, z]: [i32; 3]) -> bool {
        self.tiles.solid(x, y, z).unwrap_or(true)
    }

    fn scale(&self) -> f64 {
        (1 << COLLISION_LEVEL) as f64
    }
}

/** Held keys: forward and right each −1, 0 or 1, along `yaw` (degrees, as the view's). */
#[derive(Clone, Copy, Default)]
pub struct WalkInput {
    pub forward: f64,
    pub right: f64,
    pub yaw: f64,
    pub jump: bool,
    pub sneak: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Walker {
    /** The middle of the soles. */
    feet: [f64; 3],
    /** Upward speed, units a second, as its fall or its jump gives it. */
    vy: f64,
    /** Standing on something, or held where it is (see walk). */
    held: bool,
    /** How far the eye is above where the feet put it: it lags behind steps, so that small ones glide. */
    lag: f64,
}

impl Walker {
    /** A body with its eye at `eye`, about to fall. */
    pub fn at(eye: [f64; 3]) -> Walker {
        Walker { feet: [eye[0], eye[1] - EYE_HEIGHT, eye[2]], vy: 0.0, held: false, lag: 0.0 }
    }

    /** Where the camera goes. */
    pub fn eye(&self) -> [f64; 3] {
        [self.feet[0], self.feet[1] + EYE_HEIGHT + self.lag, self.feet[2]]
    }

    /** Whether it stays put while nothing is held. */
    pub fn settled(&self) -> bool {
        self.held && self.lag.abs() < 0.01
    }

    /**
     * The body `dt` seconds on, holding `input`. In something solid it
     * gets out on top if that is near; else (inside a hill, or where the
     * world isn't generated yet) it is held there, walking level, until out.
     */
    pub fn walk(mut self, input: WalkInput, dt: f64, ground: &impl Solid) -> Walker {
        let (sin, cos) = input.yaw.to_radians().sin_cos();
        let (mut dx, mut dz) = (input.right * cos + input.forward * sin, input.forward * cos - input.right * sin);
        let length = dx.hypot(dz).max(1.0);
        // The body is carried as mechanics' matter is (docs/mechanics.md, "The most speed"): for less of `dt` the
        // faster it is, `vy` of its speed upward, so it never moves as fast as the most speed, whichever way.
        // Its legs give it the speed that walks at its pace so, on the ground.
        let (pace, most) = (if input.sneak { SNEAK_SPEED } else { WALK_SPEED }, MOST_SPEED * M);
        let speed = pace / (1.0 - (pace / most).powi(2)).sqrt() / length;
        let (vx, vz) = (dx * speed, dz * speed);
        let carried = |vy: f64| dt / ((vx * vx + vy * vy + vz * vz).sqrt() / most).hypot(1.0);
        (dx, dz) = (vx * carried(self.vy), vz * carried(self.vy));
        self.lag *= (-LAG_DECAY * dt).exp();

        if blocked(ground, self.feet) {
            self.vy = 0.0;
            self.held = true;
            match (1..=(HEIGHT / MAX_MOVE) as usize)
                .map(|n| n as f64 * MAX_MOVE)
                .find(|up| !blocked(ground, [self.feet[0], self.feet[1] + up, self.feet[2]]))
            {
                Some(up) => {
                    self.feet[1] += up;
                    self.lag -= up;
                }
                None => {
                    self.feet[0] += dx;
                    self.feet[2] += dz;
                }
            }
            return self;
        }

        let steps = (dx.abs().max(dz.abs()) / MAX_MOVE).ceil();
        for _ in 0..steps as usize {
            self.walk_along(ground, 0, dx / steps);
            self.walk_along(ground, 2, dz / steps);
        }

        if input.jump && self.held {
            self.vy = JUMP_SPEED;
            self.held = false;
        }
        if self.held {
            // Down onto what is at most STEP lower; off a higher edge, it falls.
            let before = self.feet;
            if shift(ground, &mut self.feet, 1, -STEP) {
                self.lag += before[1] - self.feet[1];
                return self;
            }
            self.feet = before;
            self.held = false;
        }
        self.vy -= GRAVITY * dt;
        let dy = self.vy * carried(self.vy);
        let moves = (dy.abs() / MAX_MOVE).ceil();
        for _ in 0..moves as usize {
            if shift(ground, &mut self.feet, 1, dy / moves) {
                self.held = dy < 0.0;
                self.vy = 0.0;
                break;
            }
        }
        self
    }

    /** A move along `axis`: if blocked while standing, lifted STEP, moved and lowered onto what is there. */
    fn walk_along(&mut self, ground: &impl Solid, axis: usize, d: f64) {
        let mut ahead = self.feet;
        ahead[axis] += d;
        if !blocked(ground, ahead) {
            self.feet = ahead;
            return;
        }
        let mut lifted = [ahead[0], ahead[1] + STEP, ahead[2]];
        if self.held && !blocked(ground, [self.feet[0], self.feet[1] + STEP, self.feet[2]]) && !blocked(ground, lifted) {
            shift(ground, &mut lifted, 1, -STEP);
            self.lag += self.feet[1] - lifted[1];
            self.feet = lifted;
            return;
        }
        shift(ground, &mut self.feet, axis, d);
    }
}

/** Whether the body, a box, with its feet at `feet` overlaps a solid voxel: a cube `scale()` a side. */
fn blocked(ground: &impl Solid, feet: [f64; 3]) -> bool {
    let scale = ground.scale();
    let (lo, hi) = ([feet[0] - HALF_WIDTH, feet[1], feet[2] - HALF_WIDTH], [feet[0] + HALF_WIDTH, feet[1] + HEIGHT, feet[2] + HALF_WIDTH]);
    // The sites whose cubes [p, p + 1) · scale meet the box, open at its sides.
    let range = |i: usize| (lo[i] / scale).floor() as i32..(hi[i] / scale).ceil() as i32;
    range(0).any(|x| range(1).any(|y| range(2).any(|z| ground.solid([x, y, z]))))
}

/** Moves `feet` by `d` along `axis` as far as nothing blocks it, to within a 64th; returns whether something did. */
fn shift(ground: &impl Solid, feet: &mut [f64; 3], axis: usize, d: f64) -> bool {
    let at = |t: f64| {
        let mut p = *feet;
        p[axis] += t * d;
        blocked(ground, p)
    };
    if !at(1.0) {
        feet[axis] += d;
        return false;
    }
    let (mut free, mut hit) = (0.0, 1.0);
    for _ in 0..6 {
        let mid = (free + hit) / 2.0;
        if at(mid) { hit = mid } else { free = mid }
    }
    feet[axis] += free * d;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /** Cubes 2 units a side: a floor, its top at y = 0, and those at sites in boxes [min, max) on it. */
    struct Scene(&'static [([f64; 3], [f64; 3])]);

    impl Solid for Scene {
        fn solid(&self, site: [i32; 3]) -> bool {
            let p = site.map(|v| v as f64 * self.scale());
            p[1] < 0.0 || self.0.iter().any(|(lo, hi)| (0..3).all(|d| (lo[d]..hi[d]).contains(&p[d])))
        }
        fn scale(&self) -> f64 {
            2.0
        }
    }

    const STILL: WalkInput = WalkInput { forward: 0.0, right: 0.0, yaw: 0.0, jump: false, sneak: false };
    const FORWARD: WalkInput = WalkInput { forward: 1.0, ..STILL };

    fn run(ground: &impl Solid, mut body: Walker, input: WalkInput, seconds: f64) -> Walker {
        for _ in 0..(seconds * 60.0) as usize {
            body = body.walk(input, 1.0 / 60.0, ground);
        }
        body
    }

    /** Dropped from 3 m at (0, z), once standing. */
    fn standing(ground: &impl Solid, z: f64) -> Walker {
        run(ground, Walker::at([0.0, 24.0 + EYE_HEIGHT, z]), STILL, 2.0)
    }

    #[test]
    fn stands_on_the_ground_and_walks_at_walking_speed() {
        let ground = Scene(&[]);
        let body = standing(&ground, 0.0);
        assert!(body.settled() && body.feet[1].abs() < 0.1, "{body:?}");
        let walked = run(&ground, body, FORWARD, 2.0);
        assert!((walked.feet[2] - 2.0 * WALK_SPEED).abs() < 1.0, "{walked:?}");
    }

    #[test]
    fn falls_ever_nearer_the_most_speed_and_never_as_fast_whichever_way_it_walks() {
        let (ground, most) = (Scene(&[]), MOST_SPEED * M / 60.0);
        let mut body = Walker::at([0.0, 4000.0, 0.0]);
        let mut farthest: f64 = 0.0;
        for _ in 0..180 {
            let before = body.feet;
            body = body.walk(FORWARD, 1.0 / 60.0, &ground);
            farthest = farthest.max((0..3).map(|a| (body.feet[a] - before[a]).powi(2)).sum::<f64>().sqrt());
        }
        assert!(farthest > 0.95 * most && farthest < most, "{} of the most a step", farthest / most);
    }

    #[test]
    fn keeps_its_feet_on_the_floor_wherever_it_stands_and_walks() {
        let ground = Scene(&[]);
        for (x, yaw) in [(0.0, 0.0), (0.5, 30.0), (1.0, 45.0), (1.5, 90.0)] {
            let mut body = run(&ground, Walker::at([x, 24.0 + EYE_HEIGHT, 0.7]), STILL, 2.0);
            for _ in 0..60 {
                assert!(body.held && body.feet[1].abs() < 0.1, "at x = {x}, walking {yaw}°: {body:?}");
                body = body.walk(WalkInput { yaw, ..FORWARD }, 1.0 / 60.0, &ground);
            }
        }
    }

    #[test]
    fn steps_up_and_down_a_low_step_but_stops_at_a_wall() {
        let ground = Scene(&[([-48.0, 0.0, 0.0], [48.0, 2.0, 24.0]), ([-48.0, 0.0, 48.0], [48.0, 16.0, 56.0])]);
        let body = run(&ground, standing(&ground, -16.0), FORWARD, 4.0);
        assert!(body.feet[2] > 40.0 && body.feet[2] < 48.0 && body.feet[1].abs() < 0.1 && body.held, "{body:?}");
    }

    #[test]
    fn jumps_onto_a_ledge_it_cannot_step_onto() {
        let ground = Scene(&[([-48.0, 0.0, 0.0], [48.0, 8.0, 96.0])]);
        let walked = run(&ground, standing(&ground, -16.0), FORWARD, 2.0);
        assert!(walked.feet[2] < 0.0 && walked.feet[1] < 1.0, "{walked:?}");
        let jumped = run(&ground, walked, WalkInput { jump: true, ..FORWARD }, 1.0);
        assert!(jumped.feet[2] > 0.0 && jumped.feet[1] > 7.0, "{jumped:?}");
    }

    #[test]
    fn is_held_where_no_tile_is_yet_and_walks_level() {
        let none = Tiles::new(0, []);
        let ground = Ground { tiles: &none };
        let body = run(&ground, Walker::at([0.0, 50.0, 0.0]), FORWARD, 1.0);
        assert!(body.settled() && body.eye()[1] == 50.0 && body.feet[2] > 30.0, "{body:?}");
    }
}
