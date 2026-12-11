// Worn and held enchantments of a player and the protection, immunity and armor rules damage reads.

use crate::game::GameEntity;
use magnetite_entity::enchant_fx::{self, EnchantContext, LocationOut, Wearer};
use magnetite_entity::{BlockView, DamageSource, Effect, Modifier, Rng, Vec3, item_info, mth};
use magnetite_protocol::types::ItemStack;

/// Slots of the worn array with their inventory index, none for the selected hotbar slot.
const WORN: [(&str, Option<usize>); 6] = [
    ("feet", Some(36)),
    ("legs", Some(37)),
    ("chest", Some(38)),
    ("head", Some(39)),
    ("mainhand", None),
    ("offhand", Some(40)),
];

fn enchanted(s: &ItemStack) -> bool {
    !s.is_empty()
        && matches!(
            item_info::patched(s, "enchantments"),
            Some(magnetite_protocol::types::ComponentValue::Enchantments(l)) if !l.is_empty()
        )
}

/// Brings enchantment modifiers and location effects in step with worn items, true if changed.
pub(crate) fn sync_worn(e: &mut GameEntity) -> bool {
    let Some(p) = e.player_mut() else {
        return false;
    };
    let sel = p.inventory.selected;
    let inv = &p.inventory;
    let st = &mut p.survival;
    let mut changed = Vec::new();
    for (i, (slot, idx)) in WORN.iter().enumerate() {
        let cur = &inv.slots[idx.unwrap_or(sel)];
        if *cur != st.melee.worn[i] {
            st.melee.worn[i] = cur.clone();
            changed.push(*slot);
        }
    }
    if changed.is_empty() {
        return false;
    }
    let mut out = Vec::new();
    let who = magnetite_entity::loot::LootEntity::default();
    for slot in &changed {
        let w = Wearer {
            slot,
            who: &who,
            pos: Vec3::ZERO,
        };
        enchant_fx::stop_location(w, &mut st.melee.active, &mut out);
        if !st.melee.pending.contains(slot) {
            st.melee.pending.push(slot);
        }
    }
    for o in out {
        if let LocationOut::RemoveAttr(m) = o {
            st.attrs.remove_modifier(&m.attribute, &m.id);
        }
    }
    for (attr, id) in std::mem::take(&mut st.melee.enchant_mods) {
        st.attrs.remove_modifier(&attr, &id);
    }
    let (mut location, mut tick, mut immunity) = (false, false, false);
    for (i, (slot, _)) in WORN.iter().enumerate() {
        let item = &st.melee.worn[i];
        if !enchanted(item) {
            continue;
        }
        for m in enchant_fx::attribute_mods(item, slot) {
            st.attrs.add_modifier(
                &m.attribute,
                Modifier {
                    id: m.id.clone(),
                    amount: m.amount,
                    op: m.op,
                },
            );
            st.melee.enchant_mods.push((m.attribute, m.id));
        }
        location |= enchant_fx::has_component(item, "location_changed");
        tick |= enchant_fx::has_component(item, "tick");
        immunity |= enchant_fx::has_component(item, "damage_immunity");
    }
    st.melee.has_location = location;
    st.melee.has_tick = tick;
    st.melee.has_immunity = immunity;
    true
}

// The block whose top a player stands on, like getBlockPosBelowThatAffectsMyMovement.
fn below(view: &impl BlockView, pos: Vec3) -> u32 {
    view.block(
        mth::floor(pos.x),
        mth::floor(pos.y - 0.5000001),
        mth::floor(pos.z),
    )
}

/// Per tick combat work of a player after its movement, like Player tick and LivingEntity.
pub(crate) fn player_tick(e: &mut GameEntity, view: &impl BlockView, fx: &mut Vec<Effect>) {
    let (pos, on_ground) = (e.pos, e.on_ground);
    let spectator = crate::survival::is_spectator(e);
    let Some(p) = e.player_mut() else {
        return;
    };
    let sel = p.inventory.selected;
    let main = &p.inventory.slots[sel];
    let m = &mut p.survival.melee;
    m.ticker += 1;
    m.age += 1;
    if *main != m.last_main {
        if main.item != m.last_main.item || main.is_empty() != m.last_main.is_empty() {
            m.ticker = 0;
        }
        m.last_main = main.clone();
    }
    m.known_movement = m.last_pos.map_or(Vec3::ZERO, |l| pos - l);
    m.last_pos = Some(pos);
    let landed = on_ground && !m.ground_before;
    m.ground_before = on_ground;
    let block = [mth::floor(pos.x), mth::floor(pos.y), mth::floor(pos.z)];
    let moved = m.block.replace(block) != Some(block);
    let wants_location = m.has_location || !m.active.is_empty();
    let pending = std::mem::take(&mut m.pending);
    let has_tick = m.has_tick;
    if spectator {
        stop_all(e);
        return;
    }
    let slots: Vec<&'static str> = if moved || landed {
        WORN.iter().map(|w| w.0).collect()
    } else {
        pending
    };
    if !(wants_location && !slots.is_empty() || has_tick) {
        return;
    }
    let mut who = super::loot_of(e);
    who.below = Some(below(view, pos));
    let mut rng = Rng::new(e.rng.next_long() as u64);
    let mut out = Vec::new();
    if wants_location {
        let Some(st) = crate::survival::state(e) else {
            return;
        };
        for slot in slots {
            let Some(i) = WORN.iter().position(|w| w.0 == slot) else {
                continue;
            };
            let item = st.melee.worn[i].clone();
            if !enchanted(&item) {
                continue;
            }
            let w = Wearer {
                slot: WORN[i].0,
                who: &who,
                pos,
            };
            enchant_fx::location_changed(&item, w, &mut st.melee.active, &mut rng, &mut out);
        }
    }
    let mut fired = Vec::new();
    if has_tick && let Some(st) = crate::survival::state(e) {
        for (i, (slot, _)) in WORN.iter().enumerate() {
            let item = &st.melee.worn[i];
            if enchanted(item) {
                fired.extend(enchant_fx::entity_effects(
                    "tick", item, slot, &who, pos, &mut rng,
                ));
            }
        }
    }
    apply_out(e, out, fx);
    for f in fired {
        fx.push(Effect::Enchanted(Box::new(f)));
    }
}

fn apply_out(e: &mut GameEntity, out: Vec<LocationOut>, fx: &mut Vec<Effect>) {
    let Some(st) = crate::survival::state(e) else {
        return;
    };
    for o in out {
        match o {
            LocationOut::AddAttr(m) => {
                st.attrs.add_modifier(
                    &m.attribute,
                    Modifier {
                        id: m.id,
                        amount: m.amount,
                        op: m.op,
                    },
                );
            }
            LocationOut::RemoveAttr(m) => {
                st.attrs.remove_modifier(&m.attribute, &m.id);
            }
            LocationOut::Fire(f) => fx.push(Effect::Enchanted(Box::new(f))),
        }
    }
}

// Turns off every location effect, like stopLocationBasedEffects for a spectator.
fn stop_all(e: &mut GameEntity) {
    let Some(st) = crate::survival::state(e) else {
        return;
    };
    if st.melee.active.is_empty() {
        return;
    }
    let who = magnetite_entity::loot::LootEntity::default();
    let mut out = Vec::new();
    for (slot, _) in WORN {
        let w = Wearer {
            slot,
            who: &who,
            pos: Vec3::ZERO,
        };
        enchant_fx::stop_location(w, &mut st.melee.active, &mut out);
    }
    for o in out {
        if let LocationOut::RemoveAttr(m) = o {
            st.attrs.remove_modifier(&m.attribute, &m.id);
        }
    }
}

// The damage of a hit as conditions see it, the attacker gear known while its hit runs.
fn attack_of(src: &DamageSource) -> magnetite_entity::loot::LootAttack {
    let gear = src.attacker.and_then(magnetite_entity::loot::killer_gear);
    magnetite_entity::loot::kill_attack(src, gear.as_ref())
}

fn gear_enchanted(e: &GameEntity) -> bool {
    e.player()
        .is_some_and(|p| p.survival.melee.worn.iter().any(enchanted))
}

/// Protection points of worn enchantments against a hit, like getDamageProtection.
pub(crate) fn protection(e: &GameEntity, src: &DamageSource) -> f32 {
    if !gear_enchanted(e) {
        return 0.0;
    }
    let who = super::loot_of(e);
    let attack = attack_of(src);
    let ctx = EnchantContext {
        this: Some(&who),
        attack: Some(&attack),
        origin: Some(e.pos.to_array()),
        ..Default::default()
    };
    let mut rng = Rng::new(e.age as u64 ^ src.kind as u64);
    enchant_fx::modify_worn_value("damage_protection", &who.equipment, ctx, 0.0, &mut rng)
}

/// True when a worn enchantment makes the player immune to a hit, like isImmuneToDamage.
pub(crate) fn immune(e: &GameEntity, src: &DamageSource) -> bool {
    if !e.player().is_some_and(|p| p.survival.melee.has_immunity) {
        return false;
    }
    let who = super::loot_of(e);
    let attack = attack_of(src);
    let ctx = EnchantContext {
        this: Some(&who),
        attack: Some(&attack),
        origin: Some(e.pos.to_array()),
        ..Default::default()
    };
    enchant_fx::immune(&who.equipment, ctx, &mut Rng::new(e.age as u64))
}

/// The armor share a hit keeps after the attacker's weapon, like modifyArmorEffectiveness.
pub(crate) fn armor_fraction(e: &GameEntity, src: &DamageSource, fraction: f32) -> f32 {
    let mut rng = Rng::new(e.age as u64 ^ 0x5eed);
    enchant_fx::weapon_armor_fraction(src, &|| super::loot_of(e), e.pos, fraction, &mut rng)
}

// Applies location results to a mob's attributes and the effects list.
fn mob_apply(e: &mut GameEntity, out: Vec<LocationOut>, fx: &mut Vec<Effect>) {
    for o in out {
        match o {
            LocationOut::AddAttr(m) => {
                e.add_mob_modifier(
                    &m.attribute,
                    Modifier {
                        id: m.id,
                        amount: m.amount,
                        op: m.op,
                    },
                );
            }
            LocationOut::RemoveAttr(m) => {
                e.remove_mob_modifier(&m.attribute, &m.id);
            }
            LocationOut::Fire(f) => fx.push(Effect::Enchanted(Box::new(f))),
        }
    }
}

// Brings a mob's enchantment modifiers in step with its gear. None when nothing is enchanted.
fn mob_sync(
    e: &mut GameEntity,
    mut w: Box<enchant_fx::MobWorn>,
    who: &magnetite_entity::loot::LootEntity,
    rng: &mut Rng,
    fx: &mut Vec<Effect>,
) -> Option<Box<enchant_fx::MobWorn>> {
    let pos = e.pos;
    // Mob equipment indexes follow the order of SLOTS.
    w.worn.resize(enchant_fx::SLOTS.len(), ItemStack::empty());
    let mut out = Vec::new();
    let mut fresh = Vec::new();
    for (i, slot) in enchant_fx::SLOTS.iter().enumerate() {
        let cur = e.equipment(i);
        if cur == w.worn[i] {
            continue;
        }
        let old = std::mem::replace(&mut w.worn[i], cur.clone());
        let wearer = Wearer { slot, who, pos };
        enchant_fx::stop_location(wearer, &mut w.active, &mut out);
        for m in enchant_fx::attribute_mods(&old, slot) {
            e.remove_mob_modifier(&m.attribute, &m.id);
            w.mods.retain(|(a, id)| *a != m.attribute || *id != m.id);
        }
        fresh.push(i);
    }
    mob_apply(e, std::mem::take(&mut out), fx);
    for i in fresh {
        let (slot, item) = (enchant_fx::SLOTS[i], w.worn[i].clone());
        if !enchanted(&item) || enchant_fx::broken(&item) {
            continue;
        }
        for m in enchant_fx::attribute_mods(&item, slot) {
            let modifier = Modifier {
                id: m.id.clone(),
                amount: m.amount,
                op: m.op,
            };
            if e.add_mob_modifier(&m.attribute, modifier) {
                w.mods.push((m.attribute, m.id));
            }
        }
        let wearer = Wearer { slot, who, pos };
        enchant_fx::location_changed(&item, wearer, &mut w.active, rng, &mut out);
    }
    mob_apply(e, out, fx);
    w.has_location = w
        .worn
        .iter()
        .any(|s| enchanted(s) && enchant_fx::has_component(s, "location_changed"));
    w.has_tick = w
        .worn
        .iter()
        .any(|s| enchanted(s) && enchant_fx::has_component(s, "tick"));
    let idle = !w.worn.iter().any(enchanted) && w.active.is_empty() && w.mods.is_empty();
    (!idle).then_some(w)
}

/// Per tick enchantment work of a mob after movement. Mobs without enchanted gear cost little.
pub(crate) fn mob_tick(e: &mut GameEntity, view: &impl BlockView, fx: &mut Vec<Effect>) {
    let (pos, on_ground, alive) = (e.pos, e.on_ground, e.is_alive());
    let Some(m) = e.mob_mut() else {
        return;
    };
    let changed = std::mem::take(&mut m.x.equip.worn_changed);
    if !changed && m.x.equip.worn.is_none() || !alive {
        return;
    }
    let state = m.x.equip.worn.take().unwrap_or_default();
    let mut who = super::loot_of(e);
    who.below = Some(below(view, pos));
    let mut rng = Rng::new(e.rng.next_long() as u64);
    let state = if changed {
        mob_sync(e, state, &who, &mut rng, fx)
    } else {
        Some(state)
    };
    let Some(mut w) = state else {
        return;
    };
    if w.has_tick {
        for (i, slot) in enchant_fx::SLOTS.iter().enumerate() {
            let item = &w.worn[i];
            if enchanted(item) {
                let fired = enchant_fx::entity_effects("tick", item, slot, &who, pos, &mut rng);
                fx.extend(fired.into_iter().map(|f| Effect::Enchanted(Box::new(f))));
            }
        }
    }
    let block = [mth::floor(pos.x), mth::floor(pos.y), mth::floor(pos.z)];
    let moved = w.block.replace(block) != Some(block);
    let landed = on_ground && !w.ground;
    w.ground = on_ground;
    if (moved || landed) && (w.has_location || !w.active.is_empty()) {
        let mut out = Vec::new();
        for (i, slot) in enchant_fx::SLOTS.iter().enumerate() {
            let item = w.worn[i].clone();
            if !enchanted(&item) {
                continue;
            }
            let wearer = Wearer {
                slot,
                who: &who,
                pos,
            };
            enchant_fx::location_changed(&item, wearer, &mut w.active, &mut rng, &mut out);
        }
        mob_apply(e, out, fx);
    }
    if let Some(m) = e.mob_mut() {
        m.x.equip.worn = Some(w);
    }
}
