// How the block under a landing changes the fall.

use crate::entity::DamageSource;

/// What counts of a fall that ends on a block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Landing {
    /// Fall distance that counts.
    pub distance: f64,
    /// Factor on the damage.
    pub factor: f32,
    /// True on an upward tip, which has a damage type of its own.
    pub spike: bool,
}

/// The fall that counts when landing on a block.
pub fn landing(state: u32, distance: f64) -> Landing {
    let n = magnetite_data::blocks::block_of_state(state).map_or("", |b| b.name);
    let n = n.strip_prefix("minecraft:").unwrap_or(n);
    let plain = Landing {
        distance,
        factor: 1.0,
        spike: false,
    };
    match n {
        "hay_block" | "honey_block" => Landing {
            factor: 0.2,
            ..plain
        },
        "slime_block" | "powder_snow" => Landing {
            factor: 0.0,
            ..plain
        },
        "pointed_dripstone" | "icicle"
            if crate::ext::prop(state, "vertical_direction") == Some("up")
                && crate::ext::prop(state, "thickness") == Some("tip") =>
        {
            Landing {
                distance: distance + 2.5,
                factor: 2.0,
                spike: true,
            }
        }
        _ if n == "shelf_mushroom" || n.ends_with("_bed") => Landing {
            distance: distance * 0.5,
            ..plain
        },
        _ => plain,
    }
}

impl Landing {
    /// Whole damage for a safe distance and the damage multiplier of the entity.
    pub fn damage(&self, safe: f64, multiplier: f64) -> i32 {
        ((self.distance + 1.0e-6 - safe) * f64::from(self.factor) * multiplier).floor() as i32
    }

    /// The source of the fall damage on the block at a position.
    pub fn source(&self, pos: [i32; 3]) -> DamageSource {
        if self.spike {
            DamageSource::named("stalagmite").by_block(pos)
        } else {
            DamageSource::fall()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_data::blocks;

    fn on(name: &str) -> Landing {
        landing(blocks::default_state(name).unwrap(), 10.0)
    }

    fn tip(name: &str, dir: &str) -> Landing {
        let props = [("vertical_direction", dir), ("thickness", "tip")];
        let state = blocks::by_name(name).unwrap().state_with(&props).unwrap();
        landing(state, 10.0)
    }

    #[test]
    fn soft_blocks_take_damage_or_distance_off_a_fall() {
        assert_eq!(on("minecraft:stone").damage(3.0, 1.0), 7);
        assert_eq!(on("minecraft:hay_block").damage(3.0, 1.0), 1);
        assert_eq!(on("minecraft:honey_block").damage(3.0, 1.0), 1);
        // A bed halves the distance before the safe distance comes off.
        assert_eq!(on("minecraft:red_bed").damage(3.0, 1.0), 2);
        assert_eq!(on("minecraft:shelf_mushroom").damage(3.0, 1.0), 2);
        assert_eq!(on("minecraft:slime_block").damage(3.0, 1.0), 0);
        assert_eq!(on("minecraft:powder_snow").damage(3.0, 1.0), 0);
    }

    #[test]
    fn an_upward_tip_hurts_more_with_its_own_damage_type() {
        for name in ["minecraft:pointed_dripstone", "minecraft:icicle"] {
            let up = tip(name, "up");
            assert_eq!(up.damage(3.0, 1.0), 19);
            let src = up.source([1, 2, 3]);
            assert_eq!(src.type_name(), "minecraft:stalagmite");
            assert_eq!(src.note.block, Some([1, 2, 3]));
            let down = tip(name, "down");
            assert_eq!(down.damage(3.0, 1.0), 7);
            assert_eq!(down.source([1, 2, 3]).type_name(), "minecraft:fall");
        }
    }
}
