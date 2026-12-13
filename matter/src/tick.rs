//! Ticks, an experiment (docs/physics.md): a step whose speeds are not
//! solved for. Matter is moved by what it bears as a tick begins, and by
//! what it meets; so a tick is no longer than sound takes across a part
//! of the way between sites, in the stiffest matter there is. Matter soft
//! enough (soil, leaves) is followed so; with wood in it a tick is
//! microseconds long, so a host steps by ticks only where they are few
//! (`Field::advance`), and is solved for elsewhere.

use super::*;

/** A tick is no longer than sound takes across this much of the way between sites. */
const SOUND: f64 = 0.3;
/** What is near enough to meet is found again once a point has strayed this far, of a voxel. */
const STRAY: f64 = 0.25;
/**
 * How often what meets is pushed apart in a tick, each time by what is
 * left of how fast it comes on: once, what a point pushes it shares with
 * the points about it, and is pressed too little for friction to hold a
 * heap.
 */
const PUSHES: usize = 2;
/**
 * A step is taken by ticks when it is no more of them than this: about as
 * many as cost what a step solved for does (docs/physics.md, "What was
 * measured").
 */
const TICKS: f64 = 24.0;

impl Field {
    /** How fast sound goes in the stiffest matter that moves, m/s. */
    fn sound(&self) -> f64 {
        self.points.iter().map(|p| ((p.moduli.mu2 + p.moduli.lambda) * p.volume / p.mass).sqrt()).fold(0.0, f64::max)
    }

    /** How long a tick is at most, s: sound across `SOUND` of the way between sites, in the stiffest matter that moves. */
    fn tick_length(&self) -> f64 {
        SOUND * self.spacing() / self.sound().max(1e-9)
    }

    /**
     * A step of `most` seconds at most, the cheaper way: by ticks, if it
     * is no more of them than `TICKS`, as in matter soft enough; else
     * solved for (`Field::step`), as with wood or stone in it. How long it
     * was.
     */
    pub fn advance(&mut self, most: f64) -> f64 {
        if most <= TICKS * self.tick_length() { self.ticks(most) } else { self.step(most) }
    }

    /**
     * A step of `most` seconds, by ticks: as many as it takes. How long
     * it was. What is near enough to meet is found as it begins, and
     * again only once a point has strayed (`STRAY`).
     */
    pub fn ticks(&mut self, most: f64) -> f64 {
        let began = self.fastest();
        let tick = self.tick_length();
        // Where each point was when what is near was last found.
        let (mut was, mut near) = (Vec::new(), Vec::new());
        let mut gone = 0.0;
        while most - gone > 1e-9 * most {
            if was.is_empty() || self.points.iter().zip(&was).any(|(p, was)| len(sub(p.x, *was)) > STRAY * self.size) {
                (was, near) = (self.points.iter().map(|p| p.x).collect(), self.near(STRAY));
            }
            gone += self.tick((most - gone).min(tick), &near);
        }
        self.rounds = 0;
        self.settled = self.lies(began, gone);
        gone
    }

    /**
     * A tick, of `most` seconds at most: a step (`Field::begin`,
     * `Field::end`) whose speeds are what the sites gathered, and what
     * weight, the stress the points bear as it begins, and gas give
     * them. Then what meets, of `near`, is pushed apart: each two by what
     * stops them coming on, as heavy as they are to each other, each
     * sharing itself among what it meets; and held from sliding by no
     * more than friction has of that, stuck if it is enough.
     */
    fn tick(&mut self, most: f64, near: &[(u32, Near)]) -> f64 {
        let d = 4.0 / (self.spacing() * self.spacing());
        let crew = &self.crew.clone();
        let Begun { piece, grid, reach, cubes, still, dt, blown, leaking, .. } = self.begin(most);
        let (n, count) = (grid.site.len(), self.points.len());
        // What the sites have as the tick ends, kg m/s: what they gathered, their weight, what the points bear, and gas.
        let mut carried: Vec<V3> = (0..n).map(|i| add(grid.momentum[i], scale(self.gravity, grid.mass[i] * dt))).collect();
        cubes.scatter(
            crew,
            &mut carried,
            || (),
            |_, into, i| {
                let p = &self.points[i];
                let blown = blown.get(i).map_or([0.0; 3], |b| scale(*b, dt));
                reach[i].spread((blown, scaled(&p.stress, -p.volume * dt)), d, adding(into));
            },
        );
        let speeds = |carried: &[V3]| -> Vec<V3> {
            (0..n).map(|i| if still[i] { [0.0; 3] } else { scale(carried[i], 1.0 / grid.mass[i].max(1e-30)) }).collect()
        };
        // Each two that meet, held apart as heavy as they are to each other, each sharing itself among what it meets.
        let meeting = self.meeting(near, &piece, dt);
        let mut met = vec![0.0f64; count];
        for m in &meeting {
            m.sides().for_each(|(p, _)| met[p as usize] += 1.0);
        }
        let heft = |m: &Meet| 1.0 / m.sides().map(|(p, _)| met[p as usize] / self.points[p as usize].mass).sum::<f64>();
        let meeting: Vec<Meet> = meeting.into_iter().map(|m| Meet { held: heft(&m), ..m }).collect();
        // How hard each meet has pushed its two apart, and held them from sliding, so far, N s.
        let mut pushed = vec![(0.0f64, [0.0; 3]); meeting.len()];
        for _ in 0..PUSHES {
            let v = speeds(&carried);
            let goes: Vec<V3> = crew.map(count, |i| reach[i].motion(&v, d).0);
            let mut pushes = vec![[0.0; 3]; count];
            for (m, (out, rub)) in meeting.iter().zip(&mut pushed) {
                let by = m.sides().fold([0.0; 3], |by, (p, way)| add(by, scale(goes[p as usize], way)));
                let on = dot(by, m.out);
                let harder = (*out + m.held * (m.rise - on)).max(0.0);
                let stops = sub(*rub, scale(sub(by, scale(m.out, on)), m.held));
                let may = m.friction * harder;
                let held = if len(stops) > may { scale(stops, may / len(stops)) } else { stops };
                let push = add(scale(m.out, harder - *out), sub(held, *rub));
                (*out, *rub) = (harder, held);
                for (p, way) in m.sides() {
                    pushes[p as usize] = add(pushes[p as usize], scale(push, way));
                }
            }
            cubes.scatter(crew, &mut carried, || (), |_, into, i| reach[i].spread((pushes[i], ZERO), d, adding(into)));
        }
        let v = speeds(&carried);
        let motion: Vec<(V3, M3)> = crew.map(count, |i| reach[i].motion(&v, d));
        let pressing: Vec<f64> = pushed.iter().map(|(out, _)| out / dt).collect();
        self.end(&leaking, &motion, &meeting, &pressing, dt);
        dt
    }
}
