//! Hashes and noise, for generators: the same numbers for the same place,
//! whoever asks and whenever.

/** splitmix64 of `n`. */
pub fn mix(n: u64) -> u64 {
    let mut z = n.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

pub fn hash(seed: u64, x: i64, z: i64) -> u64 {
    mix(mix(seed ^ x as u64).wrapping_add(z as u64))
}

/** A hash as a number in [0, 1). */
pub fn unit(h: u64) -> f64 {
    (h >> 11) as f64 / (1u64 << 53) as f64
}

pub fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/** Value noise in [-1, 1], features `wavelength` apart. */
pub fn value(seed: u64, x: f64, z: f64, wavelength: f64) -> f64 {
    let (x, z) = (x / wavelength, z / wavelength);
    let (i, k) = (x.floor(), z.floor());
    let (fx, fz) = (x - i, z - k);
    let (sx, sz) = (fx * fx * (3.0 - 2.0 * fx), fz * fz * (3.0 - 2.0 * fz));
    let at = |di: i64, dk: i64| unit(hash(seed, i as i64 + di, k as i64 + dk)) * 2.0 - 1.0;
    let (a, b) = (at(0, 0) + (at(1, 0) - at(0, 0)) * sx, at(0, 1) + (at(1, 1) - at(0, 1)) * sx);
    a + (b - a) * sz
}

/** `octaves` of value noise, each half as long and half as strong: about [-1, 1]. */
pub fn fbm(seed: u64, x: f64, z: f64, wavelength: f64, octaves: u32) -> f64 {
    let (mut sum, mut amp, mut l) = (0.0, 0.5, wavelength);
    for o in 0..octaves {
        sum += amp * value(mix(seed ^ u64::from(o)), x, z, l);
        amp *= 0.5;
        l *= 0.5;
    }
    sum * 2.0
}

/** Ridges: noise folded at its zeroes, in [0, 1]; mountains' crests. */
pub fn ridged(seed: u64, x: f64, z: f64, wavelength: f64, octaves: u32) -> f64 {
    let (mut sum, mut amp, mut l, mut norm) = (0.0, 0.5, wavelength, 0.0);
    for o in 0..octaves {
        let r = 1.0 - value(mix(seed ^ u64::from(o)), x, z, l).abs();
        sum += amp * r * r;
        norm += amp;
        amp *= 0.5;
        l *= 0.5;
    }
    sum / norm
}
