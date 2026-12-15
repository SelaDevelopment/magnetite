// Golden dandelions stop babies from growing up.

use crate::entity::{Effect, Entity};
use crate::ext::in_entity_tag;
use crate::gameevent::center;
use crate::math::Vec3;
use crate::missile::particles;
use crate::sound::{PLAYERS, sound_packet};
use magnetite_data::entity_data::{ageable_mob, tadpole};
use magnetite_protocol::types::MetaValue;

/// Ticks of particles after a change. Nothing changes it again before they end.
const SHOW_TICKS: i32 = 40;

impl<P> Entity<P> {
    fn age_lock_slot(&self) -> u8 {
        if self.kind.name == "minecraft:tadpole" {
            tadpole::AGE_LOCKED.index
        } else {
            ageable_mob::AGE_LOCKED.index
        }
    }

    /// True for a baby that never grows up.
    pub fn age_locked(&self) -> bool {
        matches!(
            self.meta.get(self.age_lock_slot()),
            Some(MetaValue::Boolean(true))
        )
    }

    /// True when a golden dandelion does something to the mob.
    pub fn takes_golden_dandelion(&self) -> bool {
        let Some(m) = self.mob() else {
            return false;
        };
        let young = m.x.name == "tadpole" || m.x.age < 0 && super::nbt::saves_age(m.x.name);
        young
            && m.x.lock_show == 0
            && !in_entity_tag(self.kind.id, "minecraft:cannot_be_age_locked")
    }

    /// Locks or unlocks the age of a baby and makes it as young as can be.
    pub fn toggle_age_lock(&mut self, fx: &mut Vec<Effect>) {
        let locked = !self.age_locked();
        self.meta
            .set(self.age_lock_slot(), MetaValue::Boolean(locked));
        if self.kind.name == "minecraft:tadpole" {
            self.set_tadpole_age(0, fx);
        } else {
            self.apply_age(super::state::baby_age(self.kind.name));
        }
        let m = self.m();
        m.x.lock_show = SHOW_TICKS;
        m.x.persistent |= locked;
        if self.is_silent() {
            return;
        }
        let sound = if locked {
            "minecraft:item.golden_dandelion.use"
        } else {
            "minecraft:item.golden_dandelion.unuse"
        };
        let pos = Vec3::from_array(center(self.block_pos()));
        let seed = self.rng.next_long();
        if let Some(packet) = sound_packet(sound, PLAYERS, pos, 1.0, 1.0, seed) {
            fx.push(Effect::Sound { pos, packet });
        }
    }

    /// Particles after the age of a baby was locked or unlocked.
    pub(crate) fn tick_age_lock(&mut self, fx: &mut Vec<Effect>) {
        let left = self.m().x.lock_show;
        if left <= 0 {
            return;
        }
        self.m().x.lock_show = left - 1;
        if left % 2 != 0 {
            return;
        }
        let locked = self.age_locked();
        let size = self.size();
        let (width, height) = (f64::from(size.width), f64::from(size.height));
        let mut side = || (2.0 * self.rng.next_double() - 1.0) * width;
        let (x, z) = (side(), side());
        let up = height * (1.0 + 0.2 * self.rng.next_double()) + if locked { 0.2 } else { 0.0 };
        let name = if locked {
            "minecraft:pause_mob_growth"
        } else {
            "minecraft:reset_mob_growth"
        };
        let at = self.pos + Vec3::new(x, up, z);
        particles(name, at, 1, 0.0, 0.0, fx);
    }
}
