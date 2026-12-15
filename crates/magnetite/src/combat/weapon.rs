// Weapon components of a held item.

use crate::game::GameEntity;
use magnetite_entity::{
    DamageSource, Effect, Rng, Vec3, body_hooks, enchant_fx, item_info, sound_packet,
};
use magnetite_protocol::packets::play::EntityEvent;
use magnetite_protocol::types::{ComponentValue, ItemStack};
use serde_json::Value;

const LUNGE: &str = "lunge";

/// The weapon component of an item.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct WeaponFacts {
    /// Durability lost per hit.
    pub damage_per_attack: i32,
    /// Seconds a hit disables a raised shield.
    pub disable_seconds: f32,
}

/// The weapon component of a stack.
pub(crate) fn weapon(item: &ItemStack) -> Option<WeaponFacts> {
    if item.is_empty() {
        return None;
    }
    if let Some(ComponentValue::Weapon(w)) = item_info::patched(item, "weapon") {
        return Some(WeaponFacts {
            damage_per_attack: w.item_damage_per_attack,
            disable_seconds: w.disable_blocking_for_seconds,
        });
    }
    let v = item_info::default_component(item, "weapon")?;
    Some(WeaponFacts {
        damage_per_attack: v
            .get("item_damage_per_attack")
            .and_then(Value::as_i64)
            .unwrap_or(1) as i32,
        disable_seconds: v
            .get("disable_blocking_for_seconds")
            .and_then(Value::as_f64)
            .unwrap_or(0.0) as f32,
    })
}

/// Charge an item needs before it attacks.
pub(crate) fn minimum_charge(item: &ItemStack) -> f32 {
    if item.is_empty() {
        return 0.0;
    }
    if let Some(ComponentValue::Float(f)) = item_info::patched(item, "minimum_attack_charge") {
        return *f;
    }
    item_info::default_component(item, "minimum_attack_charge")
        .and_then(Value::as_f64)
        .unwrap_or(0.0) as f32
}

/// True for weapons that stab instead of swinging.
pub(crate) fn pierces(item: &ItemStack) -> bool {
    !item.is_empty()
        && (item_info::patched(item, "piercing_weapon").is_some()
            || item_info::default_component(item, "piercing_weapon").is_some())
}

fn is_mace(item: &ItemStack) -> bool {
    !item.is_empty() && item_info::item_name(item.item) == "mace"
}

/// True while gliding with an elytra.
pub(crate) fn fall_flying(e: &GameEntity) -> bool {
    matches!(
        e.meta.get(0),
        Some(magnetite_protocol::types::MetaValue::Byte(b)) if b & (1 << 7) != 0
    )
}

/// True when the attacker fell far enough for a mace smash.
pub(crate) fn can_smash(e: &GameEntity) -> bool {
    e.fall_distance > 1.5 && !fall_flying(e)
}

/// The damage source of a hit with an item.
pub(crate) fn damage_source(item: &ItemStack, attacker: &GameEntity) -> DamageSource {
    let mut src = typed_source(item, attacker);
    src.creative = creative(attacker);
    src
}

/// True for a player in creative mode.
pub(crate) fn creative(e: &GameEntity) -> bool {
    e.player()
        .is_some_and(|p| p.game_mode == magnetite_command::GameMode::Creative)
}

fn typed_source(item: &ItemStack, attacker: &GameEntity) -> DamageSource {
    let by_player = attacker.is_player();
    let (id, pos) = (attacker.id, attacker.pos);
    let typed = match item_info::patched(item, "damage_type") {
        Some(ComponentValue::VarInt(k)) => Some(*k),
        _ => item_info::default_component(item, "damage_type")
            .and_then(Value::as_str)
            .map(DamageSource::kind_of),
    };
    if let Some(kind) = typed.filter(|_| !item.is_empty()) {
        return DamageSource {
            kind,
            attacker: Some(id),
            source_pos: Some(pos),
            by_player,
            bypasses_cooldown: false,
            creative: false,
            direct: None,
            note: Default::default(),
        };
    }
    if is_mace(item) && can_smash(attacker) {
        return DamageSource::named("minecraft:mace_smash").caused_by(id, pos, by_player);
    }
    if by_player {
        DamageSource::player_attack(id, pos)
    } else if attacker.kind.name == "minecraft:bee" {
        DamageSource::named("minecraft:sting").caused_by(id, pos, false)
    } else {
        DamageSource::mob_attack(id, pos)
    }
}

/// Extra damage of a mace smash before enchantments.
pub(crate) fn smash_bonus(attacker: &GameEntity, per_block: f32) -> f32 {
    let fall = attacker.fall_distance;
    let damage = if fall <= 3.0 {
        4.0 * fall
    } else if fall <= 8.0 {
        12.0 + 2.0 * (fall - 3.0)
    } else {
        22.0 + fall - 8.0
    };
    (damage + f64::from(per_block) * fall) as f32
}

/// True when the item is a mace that smashes a victim. Plugins have the last word.
pub(crate) fn smashes(item: &ItemStack, attacker: &GameEntity, victim: &GameEntity) -> bool {
    is_mace(item) && body_hooks::smash(attacker, victim, item, can_smash(attacker))
}

/// The weapon as it lunges. None when it does not.
pub(super) fn lunging(attacker: &GameEntity, weapon: &ItemStack) -> Option<ItemStack> {
    if !enchant_fx::has_component(weapon, "post_piercing_attack") {
        return None;
    }
    let level = item_info::enchantment_level(weapon, LUNGE);
    if level <= 0 {
        return Some(weapon.clone());
    }
    let power = body_hooks::lunge(attacker, level)?;
    Some(if power == level {
        weapon.clone()
    } else {
        enchant_fx::with_level(weapon, LUNGE, power)
    })
}

/// Entity event of a broken item in a slot.
pub(crate) fn break_event(slot: &str) -> i8 {
    match slot {
        "offhand" => 48,
        "head" => 49,
        "chest" => 50,
        "legs" => 51,
        "feet" => 52,
        "body" => 65,
        "saddle" => 68,
        _ => 47,
    }
}

/// Inventory index of a player equipment slot.
pub(crate) fn player_index(e: &GameEntity, slot: &str) -> Option<usize> {
    let p = e.player()?;
    Some(match slot {
        "mainhand" => p.inventory.selected,
        "offhand" => 40,
        "feet" => 36,
        "legs" => 37,
        "chest" => 38,
        "head" => 39,
        _ => return None,
    })
}

/// Mob equipment index of a slot.
fn mob_index(slot: &str) -> Option<usize> {
    Some(match slot {
        "mainhand" => 0,
        "offhand" => 1,
        "feet" => 2,
        "legs" => 3,
        "chest" => 4,
        "head" => 5,
        _ => return None,
    })
}

/// Wears the item in a slot of a player or mob.
pub(crate) fn wear_slot(
    e: &mut GameEntity,
    slot: &'static str,
    amount: i32,
    rng: &mut Rng,
    fx: &mut Vec<Effect>,
) {
    if e.player().is_some_and(|p| p.creative) {
        return;
    }
    let player_slot = player_index(e, slot);
    let mut stack = match player_slot {
        Some(i) => e.player().map(|p| p.inventory.slots[i].clone()),
        None => mob_index(slot)
            .filter(|_| e.mob().is_some())
            .map(|i| e.equipment(i)),
    }
    .unwrap_or_default();
    if !enchant_fx::damageable(&stack) {
        return;
    }
    let item = stack.item;
    let broke = if player_slot.is_some() {
        magnetite_entity::player_hooks::wear(e.id, &mut stack, amount, rng)
    } else {
        enchant_fx::wear_of(e, &mut stack, amount, rng)
    };
    match player_slot {
        Some(i) => crate::mobs::set_slot(e, i, stack),
        None => {
            if let Some(i) = mob_index(slot) {
                e.set_equipment(i, stack);
            }
        }
    }
    if broke {
        if e.is_player() {
            crate::stats::item(e, crate::stats::Kind::Broken, item, 1);
        }
        let event = EntityEvent {
            entity_id: e.id,
            event: break_event(slot),
        };
        crate::survival::send_self(e, &event);
        fx.push(Effect::Tracking {
            id: e.id,
            packet: crate::survival::encode(&event),
        });
    }
}

// The stack a player raises to block.
fn blocking_item(e: &GameEntity) -> Option<ItemStack> {
    let p = e.player()?;
    let hand = p.actions.using_hand()?;
    let slot = if hand == 0 { p.inventory.selected } else { 40 };
    Some(p.inventory.slots[slot].clone()).filter(|s| !s.is_empty())
}

/// Disables a raised shield for the seconds of a weapon.
pub(crate) fn disable_blocking(
    victim: &mut GameEntity,
    attacker: i32,
    seconds: f32,
    tick: u64,
    rng: &mut Rng,
    fx: &mut Vec<Effect>,
) {
    let Some(item) = blocking_item(victim) else {
        return;
    };
    let (scale, sound) = match item_info::patched(&item, "blocks_attacks") {
        Some(ComponentValue::BlocksAttacks(b)) => (
            b.disable_cooldown_scale,
            b.disable_sound.as_ref().and_then(|s| match s {
                magnetite_protocol::types::Holder::Reference(id) => {
                    magnetite_data::registries::SOUND_EVENT
                        .name(*id as u32)
                        .map(str::to_owned)
                }
                magnetite_protocol::types::Holder::Direct(d) => Some(d.id.clone()),
            }),
        ),
        _ => {
            let v = item_info::default_component(&item, "blocks_attacks");
            let scale = v
                .and_then(|v| v.get("disable_cooldown_scale"))
                .and_then(Value::as_f64)
                .unwrap_or(1.0) as f32;
            let sound = v
                .and_then(|v| v.get("disabled_sound"))
                .and_then(Value::as_str)
                .map(str::to_owned);
            (scale, sound)
        }
    };
    let secs = seconds * scale;
    if secs <= 0.0 {
        return;
    }
    let ticks = crate::combat::effects::java_round(secs * 20.0);
    if ticks <= 0 {
        return;
    }
    let Some(ticks) = crate::deeds::shield_disable(victim.id, attacker, ticks) else {
        return;
    };
    crate::interact::disable_shield(victim, tick, ticks);
    if let Some(sound) = sound {
        let pitch = 0.8 + rng.next_float() * 0.4;
        if let Some(packet) = sound_packet(
            &sound,
            magnetite_entity::PLAYERS,
            victim.pos,
            0.8,
            pitch,
            rng.next_long(),
        ) {
            fx.push(Effect::Sound {
                pos: victim.pos,
                packet,
            });
        }
    }
}

/// Seconds a mob's held weapon disables a shield.
pub(crate) fn mob_disables_blocking(attacker: &GameEntity) -> f32 {
    weapon(&crate::combat::main_hand(attacker)).map_or(0.0, |w| w.disable_seconds)
}

/// Pushes the entities around a smash away from the victim.
pub(crate) fn smash_push(attacker_fall: f64, center: Vec3, other: &GameEntity) -> Option<Vec3> {
    let d = other.pos - center;
    let resist = crate::combat::attack::knockback_resistance(other);
    let power = (3.5 - d.length())
        * 0.699999988079071
        * if attacker_fall > 5.0 { 2.0 } else { 1.0 }
        * (1.0 - resist);
    (power > 0.0).then(|| {
        let v = d.normalize() * power;
        Vec3::new(v.x, 0.699999988079071, v.z)
    })
}
