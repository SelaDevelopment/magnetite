// How the block under a landing changes the fall.

use crate::entity::DamageSource;

/// What counts of a fall that ends on a block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Landing {
    /// Fall distance that counts.
    pub distance: f64,
    /// Factor on the damage.
    pub factor: f32,
    /// True on an upward tip.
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
mod tests {}
