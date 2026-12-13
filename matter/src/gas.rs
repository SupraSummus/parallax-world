//! A blast's gas (docs/mechanics.md, "A blast"): energy shut in among
//! matter, pressing on it for as long as it is held in. A rule beside the
//! law of matter, not of it, and tried on one crater: that gas presses as
//! its energy in its room does, cools as it swells and is gone at the
//! air's pressure is how gas is; its skin, and `SOUND`, `TIGHT` and
//! `SEEPS`, are set by hand.

use super::*;
use std::f64::consts::PI;

/** The ratio of its specific heats. */
const GAMMA: f64 = 1.4;
/** How fast it swells where nothing is about it, m/s. */
const SOUND: f64 = 1000.0;
/** How much of what is about it must be matter for none of it to leak. */
const TIGHT: f64 = 0.6;
/** How long it takes to seep away and cool, shut in, s. */
const SEEPS: f64 = 0.1;
/** How hard the air presses, Pa: gas that presses no harder is gone. */
const AIR: f64 = 1e5;

/**
 * Gas a blast let go: where; the energy left in it, J; and the room it
 * has taken, m³, a ball about where it was let go. It presses on the
 * matter about that ball, out of it, as hard as so much energy in so
 * much room does (pV = (γ - 1)E), over a skin a couple of sites thick,
 * which the sites can carry. The work it does on matter it loses, and it
 * takes the room that matter leaves it, cooling as it swells (pV^γ kept).
 * Where too little matter is about it (`TIGHT`) it leaks, swelling as
 * fast as its sound (`SOUND`), and that is lost to the air.
 */
#[derive(Clone, Copy, Debug)]
pub(crate) struct Gas {
    at: V3,
    energy: f64,
    room: f64,
}

impl Gas {
    /** How hard it presses, Pa. */
    fn pressure(&self) -> f64 {
        (GAMMA - 1.0) * self.energy / self.room
    }

    /** How far out its ball is, m. */
    fn radius(&self) -> f64 {
        (self.room * 3.0 / (4.0 * PI)).cbrt()
    }

    /**
     * How much of its pressure falls off at `x`, a metre out, 1/m, and
     * the way out there: over its skin, `skin` m thick, smoothly, all of
     * it from the skin's inside to its outside.
     */
    fn falls(&self, x: V3, skin: f64) -> Option<(f64, V3)> {
        let off = sub(x, self.at);
        let far = len(off);
        let s = (far - self.radius()) / skin;
        (s > 0.0 && s < 1.0).then(|| (6.0 * s * (1.0 - s) / skin, scale(off, 1.0 / far)))
    }

    /** What it pushes the point `p` by, N. */
    fn pushes(&self, p: &Point, skin: f64) -> V3 {
        self.falls(p.x, skin).map_or([0.0; 3], |(falls, out)| scale(out, self.pressure() * p.volume * falls))
    }
}

/**
 * How far out the gas of a blast of `energy`, J, could swell, m, before
 * it presses no harder than the air: the ball it fills then, were it to
 * lose none on the way. Farther, it presses on nothing.
 */
pub fn swells_to(energy: f64) -> f64 {
    Gas { at: [0.0; 3], energy, room: (GAMMA - 1.0) * energy / AIR }.radius()
}

impl Field {
    /**
     * Gas let go at `at`, with `energy`, J, in a ball of `radius` m, a
     * site's width at least: it presses on the matter about it for as
     * long as that holds it in (`Gas`).
     */
    pub fn gas(&mut self, at: V3, radius: f64, energy: f64) {
        let radius = radius.max(self.spacing());
        self.gas.push(Gas { at, energy, room: 4.0 / 3.0 * PI * radius.powi(3) });
    }

    /** How thick a gas's skin is, m. */
    fn skin(&self) -> f64 {
        2.0 * self.spacing()
    }

    /**
     * What gas pushes each point by over a step, N, and of each gas, how
     * fast it leaks, m³/s, and how hard it presses over the step, of how
     * hard as the step begins; nothing where there is no gas. The step,
     * `dt` s, is made no longer than takes a gas that leaks a part of its
     * skin further out, nor than takes what is pushed hardest, from rest,
     * as far as a step may carry it.
     */
    pub(crate) fn blown(&self, dt: &mut f64) -> (Vec<V3>, Vec<(f64, f64)>) {
        if self.gas.is_empty() {
            return (Vec::new(), Vec::new());
        }
        let (skin, room) = (self.skin(), self.size.powi(3));
        let leaks: Vec<f64> = (self.gas.iter())
            .map(|gas| {
                // How much of its skin is matter, moving or still, each bit weighed as it would be pushed; of the skin's
                // area, weighed so through it.
                let radius = gas.radius();
                let points = self.points.iter().map(|p| (p.x, p.volume));
                let still = self.still.keys().map(|v| (v.map(|v| (v as f64 + 0.5) * self.size), room));
                let covered: f64 = points.chain(still).filter_map(|(x, volume)| Some(volume * gas.falls(x, skin)?.0)).sum();
                let area = 4.0 * PI * (radius * radius + radius * skin + 0.3 * skin * skin);
                let leak = SOUND * area * (1.0 - covered / (TIGHT * area)).max(0.0);
                *dt = dt.min(gas.room * (((radius + CARRY * skin) / radius).powi(3) - 1.0) / leak.max(1e-9));
                leak
            })
            .collect();
        let pushed = |p: &Point| self.gas.iter().fold([0.0; 3], |all, gas| add(all, gas.pushes(p, skin)));
        let hardest = self.points.iter().map(|p| len(pushed(p)) / p.mass).fold(0.0, f64::max);
        *dt = dt.min((2.0 * CARRY * self.spacing() / hardest.max(1e-9)).sqrt());
        // Leaking, it presses less by the step's end: over the step, as hard as it does swelling so, on average.
        let eased: Vec<f64> = (leaks.iter().zip(&self.gas))
            .map(|(leak, gas)| {
                let swells = leak * *dt / gas.room;
                if swells > 1e-6 { (1.0 - (1.0 + swells).powf(1.0 - GAMMA)) / ((GAMMA - 1.0) * swells) } else { 1.0 }
            })
            .collect();
        let blown = (self.points.iter())
            .map(|p| self.gas.iter().zip(&eased).fold([0.0; 3], |all, (gas, eased)| add(all, scale(gas.pushes(p, skin), *eased))))
            .collect();
        (blown, leaks.into_iter().zip(eased).collect())
    }

    /**
     * Each gas after a step of `dt` s that moved the points as `motion`
     * has them, having leaked and pressed as `leaking` has it (`blown`): the
     * did it has lost, and it has taken the room matter left it and what
     * it leaked into. Gas that presses no harder than the air is gone.
     */
    pub(crate) fn spent(&mut self, leaking: &[(f64, f64)], motion: &[(V3, M3)], dt: f64) {
        let skin = self.skin();
        for (gas, &(leak, eased)) in self.gas.iter_mut().zip(leaking) {
            let pressure = gas.pressure() * eased;
            let work: f64 = (self.points.iter().zip(motion))
                .filter_map(|(p, (v, _))| gas.falls(p.x, skin).map(|(falls, out)| pressure * p.volume * falls * dot(out, *v) * dt))
                .sum();
            let room = gas.room + (work / pressure + leak * dt).max(-0.5 * gas.room);
            gas.energy *= (gas.room / room).powf(GAMMA - 1.0) * (-dt / SEEPS).exp();
            gas.room = room;
        }
        self.gas.retain(|gas| gas.pressure() > AIR);
    }
}
