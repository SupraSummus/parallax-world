//! What voxels are made of, as worlds say of their kinds (worldgen's
//! KindDef) and mechanics takes it (matter/, docs/mechanics.md): all its
//! law asks of matter.

/**
 * A material: density, kg/m³; stiffness, Pa, and Poisson's ratio; its
 * strength in tension while whole, Pa; and its friction, as the tangent
 * of the angle it slides past, whole or broken. Nothing is of none
 * (`Material::default`).
 */
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Material {
    pub rho: f64,
    pub e: f64,
    pub nu: f64,
    pub strength: f64,
    pub friction: f64,
}

pub const WOOD: Material = Material { rho: 600.0, e: 10e9, nu: 0.3, strength: 40e6, friction: 0.6 };
/** Soil: earth bound a little by roots and water, which broken is a heap of sand. */
pub const SOIL: Material = Material { rho: 1600.0, e: 50e6, nu: 0.3, strength: 10e3, friction: 0.7 };
/** Stone: rock, and what is built of it or as it is, which broken is rubble. */
pub const STONE: Material = Material { rho: 2600.0, e: 50e9, nu: 0.25, strength: 10e6, friction: 0.8 };

impl Material {
    /**
     * What a site, or a voxel, holding several is of: their mean, each by
     * its share, as its colour is; of none, none. A site of a world's,
     * a coarser one, and a voxel of matter's are all mixed so.
     */
    pub fn mixed(parts: &[(Material, f64)]) -> Material {
        let all: f64 = parts.iter().map(|part| part.1).sum();
        let Some(&(first, _)) = parts.iter().find(|part| part.1 > 0.0) else { return Material::default() };
        // About the first: of parts all alike, exactly that.
        let mean = |of: fn(&Material) -> f64| of(&first) + parts.iter().map(|(m, share)| (of(m) - of(&first)) * share).sum::<f64>() / all;
        Material {
            rho: mean(|m| m.rho),
            e: mean(|m| m.e),
            nu: mean(|m| m.nu),
            strength: mean(|m| m.strength),
            friction: mean(|m| m.friction),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_holds_several_is_of_their_mean_by_share() {
        assert_eq!(Material::mixed(&[(SOIL, 0.0)]), Material::default(), "of none, none");
        assert_eq!(Material::mixed(&[(WOOD, 0.0), (SOIL, 1.0), (SOIL, 6.0)]), SOIL, "alike, exactly that");
        let mixed = Material::mixed(&[(WOOD, 3.0), (SOIL, 1.0)]);
        assert_eq!((mixed.rho, mixed.strength), (850.0, 0.75 * WOOD.strength + 0.25 * SOIL.strength));
    }
}
