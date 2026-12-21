// Striders shiver away from warm blocks.

use super::control::in_block_tag;
use crate::attributes::{ADD_MULTIPLIED_BASE, Modifier};
use crate::entity::{Effect, Entity, Level};
use crate::math::{Vec3, mth};
use crate::mob_hooks;
use magnetite_data::blocks::{self, Fluid};
use magnetite_data::entity_data::strider;
use magnetite_protocol::types::MetaValue;

/// Id of the slowdown of a cold strider.
const COLD_ID: &str = "minecraft:suffocating";

// True where the blocks at or under the feet are warm.
fn warm(level: &impl Level, pos: Vec3) -> bool {
    let (x, z) = (mth::floor(pos.x), mth::floor(pos.z));
    let at = |y: f64| level.block(x, mth::floor(y), z);
    let inside = at(pos.y);
    blocks::fluid(inside) == Fluid::Lava
        || [inside, at(pos.y - 0.2)]
            .iter()
            .any(|&s| in_block_tag(s, "minecraft:strider_warm_blocks"))
}

impl<P> Entity<P> {
    /// True for a strider that shivers.
    pub fn strider_cold(&self) -> bool {
        let cold = self.meta.get(strider::DATA_SUFFOCATING.index);
        self.kind.name == "minecraft:strider" && matches!(cold, Some(MetaValue::Boolean(true)))
    }

    /// Makes a strider shiver or warms it up.
    pub fn set_strider_cold(&mut self, cold: bool) {
        self.meta
            .set(strider::DATA_SUFFOCATING.index, MetaValue::Boolean(cold));
        if cold {
            self.add_mob_modifier(
                "movement_speed",
                Modifier {
                    id: COLD_ID.into(),
                    amount: -0.3400000035762787,
                    op: ADD_MULTIPLIED_BASE,
                },
            );
        } else {
            self.remove_mob_modifier("movement_speed", COLD_ID);
        }
    }

    /// Checks whether a strider is warm.
    pub(crate) fn tick_strider(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let goals = &self.m().goals;
        let (happy, scared) = (goals.tempted(), goals.panicking());
        let sound = if happy && self.rng.next_int(140) == 0 {
            Some("minecraft:entity.strider.happy")
        } else if scared && self.rng.next_int(60) == 0 {
            Some("minecraft:entity.strider.retreat")
        } else {
            None
        };
        if let Some(sound) = sound {
            let (volume, pitch) = (self.voice_volume(), self.voice_pitch());
            self.play_sound(sound, volume, pitch, fx);
        }
        self.tick_strider_warmth(level);
    }

    fn tick_strider_warmth(&mut self, level: &impl Level) {
        if self.m().x.no_ai {
            return;
        }
        let mut is_warm = self.in_lava || warm(level, self.pos);
        // A strider on a warm one stays warm as well.
        if !is_warm
            && let Some(v) = self.vehicle
            && level.place_of(v).is_some_and(|(_, k)| k == self.kind.id)
        {
            let cold = level.meta_of(v, strider::DATA_SUFFOCATING.index);
            is_warm = !matches!(cold, Some(MetaValue::Boolean(true)));
        }
        if is_warm == self.strider_cold() && !mob_hooks::strider_cold(self, !is_warm) {
            self.set_strider_cold(!is_warm);
        }
    }
}
