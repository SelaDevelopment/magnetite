// Items that block hits while they are raised.

use super::effects::java_round;
use crate::game::GameEntity;
use crate::stats::Kind;
use magnetite_entity::{DamageSource, Effect, PLAYERS, Share, item_info, mth, sound_packet};
use magnetite_protocol::packets::play::SetPlayerInventory;
use magnetite_protocol::types::{BlocksAttacks, ComponentValue, Holder, HolderIdSet, SoundEvent};

/// The item a player has raised.
pub(crate) struct Guard {
    slot: usize,
    rules: BlocksAttacks,
}

// True when a set of damage types holds the one of a hit.
fn holds(set: &HolderIdSet, src: &DamageSource) -> bool {
    match set {
        HolderIdSet::Ids(ids) => ids.contains(&src.kind),
        HolderIdSet::Tag(tag) => src.is(tag),
    }
}

fn sound_name(sound: Option<&SoundEvent>) -> Option<String> {
    match sound? {
        Holder::Reference(id) => magnetite_data::registries::SOUND_EVENT
            .name(*id as u32)
            .map(str::to_owned),
        Holder::Direct(d) => Some(d.id.clone()),
    }
}

/// Plays a sound of a raised item at its holder.
fn play(sound: Option<&SoundEvent>, e: &mut GameEntity, volume: f32, fx: &mut Vec<Effect>) {
    let Some(name) = sound_name(sound) else {
        return;
    };
    let pitch = 0.8 + e.rng.next_float() * 0.4;
    let seed = e.rng.next_long();
    if let Some(packet) = sound_packet(&name, PLAYERS, e.pos, volume, pitch, seed) {
        fx.push(Effect::Sound { pos: e.pos, packet });
    }
}

impl Guard {
    /// The item a player uses when it can block.
    pub(crate) fn held(e: &GameEntity) -> Option<Self> {
        let p = e.player()?;
        let slot = match p.actions.using_hand()? {
            0 => p.inventory.selected,
            _ => 40,
        };
        let rules = match item_info::component(&p.inventory.slots[slot], "blocks_attacks")? {
            ComponentValue::BlocksAttacks(rules) => rules.clone(),
            _ => return None,
        };
        Some(Self { slot, rules })
    }

    /// The item a player has had up for long enough.
    pub(crate) fn raised(e: &GameEntity, tick: u64) -> Option<Self> {
        let (_, start, _) = e.player()?.actions.using_state()?;
        let up = tick.saturating_sub(start);
        let guard = Self::held(e)?;
        let delay = java_round(guard.rules.block_delay_seconds * 20.0);
        (up >= delay.max(0) as u64).then_some(guard)
    }

    /// True when the item tries to block a hit whatever its angle.
    pub(crate) fn tries(&self, src: &DamageSource) -> bool {
        let bypassed = self.rules.bypassed_by.as_ref();
        !src.note.pierces && !bypassed.is_some_and(|set| holds(set, src))
    }

    /// Shares the item takes from a hit on its holder.
    pub(crate) fn shares(&self, e: &GameEntity, src: &DamageSource) -> Vec<Share> {
        if !self.tries(src) {
            return Vec::new();
        }
        let angle = src.source_pos.map_or(std::f64::consts::PI, |from| {
            let view = mth::view_vector(e.yaw, 0.0);
            let (dx, dz) = (from.x - e.pos.x, from.z - e.pos.z);
            let len = (dx * dx + dz * dz).sqrt();
            if len < 1.0e-5 {
                std::f64::consts::FRAC_PI_2
            } else {
                ((dx * view.x + dz * view.z) / len).clamp(-1.0, 1.0).acos()
            }
        });
        let all = self.rules.damage_reductions.iter();
        all.filter(|r| angle <= f64::from(mth::DEG_TO_RAD * r.horizontal_blocking_angle))
            .filter(|r| r.damage_types.as_ref().is_none_or(|set| holds(set, src)))
            .map(|r| Share {
                base: r.base,
                factor: r.factor,
            })
            .collect()
    }

    /// Wears the item by the damage it took.
    pub(crate) fn wear(&self, e: &mut GameEntity, blocked: f32, fx: &mut Vec<Effect>) {
        let rule = &self.rules.item_damage;
        let wear = if blocked < rule.threshold {
            0
        } else {
            (rule.base + rule.factor * blocked).floor() as i32
        };
        let Some(mut now) = e.player().map(|p| p.inventory.slots[self.slot].clone()) else {
            return;
        };
        let item = now.item;
        if wear > 0 {
            crate::wear::hurt(e, &mut now, wear, crate::wear::hand_slot(self.slot), fx);
            let Some(p) = e.player_mut() else {
                return;
            };
            p.inventory.slots[self.slot] = now.clone();
            p.host.inventory.lock()[self.slot] = now.clone();
            p.link.send(&SetPlayerInventory {
                slot: self.slot as i32,
                item: now,
            });
        }
        crate::stats::item(e, Kind::Used, item, 1);
    }

    /// Plays the sound of a blocked hit.
    pub(crate) fn sound(&self, e: &mut GameEntity, fx: &mut Vec<Effect>) {
        play(self.rules.block_sound.as_ref(), e, 1.0, fx);
    }
}

/// Disables a raised item for the seconds of a weapon.
pub(crate) fn disable_blocking(
    victim: &mut GameEntity,
    attacker: i32,
    seconds: f32,
    tick: u64,
    fx: &mut Vec<Effect>,
) {
    let Some(guard) = Guard::held(victim) else {
        return;
    };
    let ticks = java_round(seconds * guard.rules.disable_cooldown_scale * 20.0);
    if ticks <= 0 {
        return;
    }
    let Some(ticks) = crate::deeds::shield_disable(victim.id, attacker, ticks) else {
        return;
    };
    crate::interact::disable_shield(victim, tick, ticks, fx);
    play(guard.rules.disable_sound.as_ref(), victim, 0.8, fx);
}
