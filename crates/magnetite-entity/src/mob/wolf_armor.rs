// Wolf armor that takes the hits of its wolf, cracks and gets mended, like vanilla Wolf.

use super::equip::BODY;
use crate::entity::{DamageSource, Effect, Entity};
use crate::item_info::{damage, hurt_and_break, max_damage};
use crate::math::Vec3;
use magnetite_protocol::types::ItemStack;

/// Share of the durability one scute mends, like vanilla ARMOR_REPAIR_UNIT.
pub const ARMOR_REPAIR_UNIT: f32 = 0.125;

/// Crack level of wolf armor, none, low, medium or high, like vanilla Crackiness WOLF_ARMOR.
pub fn crackiness(damage: i32, max: i32) -> u8 {
    if max <= 0 {
        return 0;
    }
    let fraction = (max - damage) as f32 / max as f32;
    if fraction < 0.32 {
        3
    } else if fraction < 0.69 {
        2
    } else if fraction < 0.95 {
        1
    } else {
        0
    }
}

fn crack_of(stack: &ItemStack) -> u8 {
    if stack.is_empty() {
        0
    } else {
        crackiness(damage(stack), max_damage(stack))
    }
}

fn is_wolf_armor(stack: &ItemStack) -> bool {
    !stack.is_empty()
        && magnetite_data::registries::ITEM.name(stack.item as u32) == Some("minecraft:wolf_armor")
}

impl<P> Entity<P> {
    /// True when worn wolf armor takes a hit instead of its wolf, like vanilla canArmorAbsorb.
    pub fn wolf_armor_absorbs(&self, src: &DamageSource) -> bool {
        self.kind.name == "minecraft:wolf"
            && is_wolf_armor(&self.equipment(BODY))
            && !src.is("minecraft:bypasses_wolf_armor")
    }

    /// The armor wears instead of the wolf, cracking with a sound and scute bits like vanilla.
    pub(crate) fn wolf_armor_hurt(&mut self, amount: f32, fx: &mut Vec<Effect>) {
        let mut armor = self.equipment(BODY);
        let before = crack_of(&armor);
        let wear = amount.ceil() as i32;
        let rng = &mut self.rng;
        let broke = hurt_and_break(&mut armor, wear, &mut |b| rng.next_int(b));
        if broke {
            self.set_equipment(BODY, ItemStack::empty());
            self.broadcast_event(65, fx);
        } else {
            self.set_equipment(BODY, armor.clone());
        }
        let after = if broke { 0 } else { crack_of(&armor) };
        if before != after {
            self.play_sound("minecraft:item.wolf_armor.crack", 1.0, 1.0, fx);
            self.scute_particles(fx);
        }
    }

    // Twenty bits of scute burst from the wolf, like the vanilla sendParticles call.
    fn scute_particles(&self, fx: &mut Vec<Effect>) {
        use magnetite_protocol::Packet;
        use magnetite_protocol::types::{ItemStackTemplate, Particle, ParticleOptions};
        let Some(scute) = magnetite_data::registries::ITEM.id("armadillo_scute") else {
            return;
        };
        let at = self.pos + Vec3::new(0.0, 1.0, 0.0);
        let packet = magnetite_protocol::packets::play::LevelParticles {
            particle: Particle::named(
                "minecraft:item",
                ParticleOptions::Item(ItemStackTemplate::new(scute as i32, 1)),
            ),
            override_limiter: false,
            always_show: false,
            x: at.x,
            y: at.y,
            z: at.z,
            x_dist: 0.2,
            y_dist: 0.1,
            z_dist: 0.2,
            x_max_speed: 0.1,
            y_max_speed: 0.1,
            z_max_speed: 0.1,
            count: 20,
            randomization: 0,
        };
        fx.push(Effect::Sound {
            pos: at,
            packet: std::sync::Arc::new(packet.to_bytes()),
        });
    }

    /// A scute mends a damaged wolf armor of a sitting wolf by an eighth. True when used.
    pub fn repair_wolf_armor(&mut self, item: &ItemStack, fx: &mut Vec<Effect>) -> bool {
        let mut armor = self.equipment(BODY);
        let sitting = self.mob().is_some_and(|m| m.x.sitting);
        if !sitting || !is_wolf_armor(&armor) || damage(&armor) <= 0 {
            return false;
        }
        let repairs = crate::item_info::default_component(&armor, "repairable")
            .and_then(|v| v.get("items").cloned());
        let name = magnetite_data::registries::ITEM
            .name(item.item as u32)
            .unwrap_or("");
        let valid = match repairs {
            Some(serde_json::Value::String(s)) => match s.strip_prefix('#') {
                Some(tag) => super::sulfur::item_in_tag(tag, item.item),
                None => s == name,
            },
            Some(serde_json::Value::Array(list)) => list.iter().any(|v| v.as_str() == Some(name)),
            _ => false,
        };
        if item.is_empty() || !valid {
            return false;
        }
        let unit = (max_damage(&armor) as f32 * ARMOR_REPAIR_UNIT) as i32;
        let left = (damage(&armor) - unit).max(0);
        crate::enchant_fx::set_damage(&mut armor, left);
        self.set_equipment(BODY, armor);
        self.play_sound("minecraft:item.wolf_armor.repair", 1.0, 1.0, fx);
        true
    }
}
