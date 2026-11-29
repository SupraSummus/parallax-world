use super::*;

const UNIT: f64 = 0.125;
const SPEED: f64 = 8.0;
const WOOD: f64 = 600.0;
const DT: f64 = 1.0 / 60.0;
/** Sites a post is high; its section is 2 by 2. */
const HIGH: i64 = 32;

fn sites(lo: [i64; 3], hi: [i64; 3]) -> impl Iterator<Item = [i64; 3]> {
    (lo[0]..hi[0]).flat_map(move |x| (lo[1]..hi[1]).flat_map(move |y| (lo[2]..hi[2]).map(move |z| [x, y, z])))
}

/** A post of wood from y = 0 up, on a layer that stays at its rest, and `more` wood. */
fn post(more: impl Iterator<Item = [i64; 3]>) -> Matter {
    let held = sites([0, -1, 0], [2, 0, 2]).map(|s| (s, f64::INFINITY));
    held.chain(sites([0, 0, 0], [2, HIGH, 2]).chain(more).map(|s| (s, WOOD))).collect()
}

/** The cell of `field` that holds the post's top. */
fn top(field: &Field) -> usize {
    field.at([0, HIGH - 1, 0].map(|v| v >> field.level)).expect("the top")
}

/**
 * The field of `matter` at `level`, its top pushed along x for half a
 * second and let go: how long a sway of it then takes, s, from one time
 * it comes back through its rest to the next but one, halved; and how
 * much of a sway is left a sway later.
 */
fn swaying(matter: &Matter, level: u32) -> (f64, f64) {
    let mut field = Field::new(matter, UNIT, level, SPEED);
    let top = top(&field);
    let mut out = Vec::new();
    while field.time < 60.0 {
        if field.time < 0.5 {
            field.push(top, [10.0, 0.0, 0.0]);
        } else {
            out.push(field.out(top)[0]);
        }
        field.step(DT);
    }
    let back: Vec<usize> = (1..out.len()).filter(|&i| out[i - 1] < 0.0 && out[i] >= 0.0).collect();
    let most = |sway: usize| out[back[sway]..back[sway + 1]].iter().copied().fold(0.0, f64::max);
    ((back[2] - back[0]) as f64 * DT / 2.0, most(1) / most(0))
}

/**
 * A post held at its foot sways as a wave goes up and down it twice: its
 * length, from the middle of what holds it, four times over, at the
 * wave's speed. And dies away.
 */
#[test]
fn a_post_pushed_sways_as_long_as_waves_take_along_it_and_dies_away() {
    let (period, left) = swaying(&post(std::iter::empty()), 0);
    let theory = 4.0 * (HIGH as f64 + 0.5) * UNIT / SPEED;
    assert!((period / theory - 1.0).abs() < 0.03, "{period} s, in theory {theory}");
    assert!((0.3..0.8).contains(&left), "dying away: {left} of a sway left a sway later");
}

/** Alike, not the same: a post is held from the middle of the cell under it, so half a cell longer. */
#[test]
fn a_post_sways_alike_at_every_level() {
    let matter = post(std::iter::empty());
    let (fine, _) = swaying(&matter, 0);
    for level in 1..=2 {
        let (period, _) = swaying(&matter, level);
        assert!((period / fine - 1.0).abs() < 0.1, "level {level}: {period} s, at level 0 {fine}");
    }
}

#[test]
fn a_crown_slows_its_post() {
    let (bare, _) = swaying(&post(std::iter::empty()), 0);
    let (crowned, _) = swaying(&post(sites([-3, HIGH, -3], [5, HIGH + 8, 5])), 0);
    assert!(crowned > 1.5 * bare, "{crowned} s, bare {bare}");
}

/** Pushed steadily, a post comes to rest bent as its layers, springs end to end, give. */
#[test]
fn a_post_pushed_steadily_rests_as_far_out_as_its_stiffness_has_it() {
    let mut field = Field::new(&post(std::iter::empty()), UNIT, 0, SPEED);
    let (top, force) = (top(&field), 10.0);
    while field.time < 30.0 {
        for s in sites([0, HIGH - 1, 0], [2, HIGH, 2]) {
            field.push(field.at(s).expect("a cell"), [force / 4.0, 0.0, 0.0]);
        }
        field.step(DT);
    }
    let section = 4.0 * UNIT * UNIT;
    let theory = force * HIGH as f64 * UNIT / (SPEED * SPEED * WOOD * section);
    assert!((field.out(top)[0] / theory - 1.0).abs() < 0.02, "{} m, in theory {theory}", field.out(top)[0]);
    assert!(field.speed(top)[0].abs() < 1e-4, "at rest");
}

/** Wind pushes the faces open to the air and turned against it, and a post in it leans the way it blows. */
#[test]
fn wind_pushes_what_faces_it() {
    let mut field = Field::new(&post(std::iter::empty()), UNIT, 0, SPEED);
    field.blow(|_| [10.0, 0.0, 0.0]);
    let pushed = |x: i64| field.push[field.at([x, 8, 0]).expect("a cell")][0];
    assert!(pushed(0) > 0.0 && pushed(1) == 0.0, "the side the wind meets: {} and {}", pushed(0), pushed(1));
    while field.time < 10.0 {
        field.blow(|_| [10.0, 0.0, 0.0]);
        field.step(DT);
    }
    let out = field.out(top(&field));
    assert!(out[0] > 1e-3 && out[1] == 0.0 && out[2] == 0.0, "downwind: {out:?}");
}
