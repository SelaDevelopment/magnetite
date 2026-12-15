// Damage to players, armor math, absorption, totems and knockback.

use super::{CombatEntry, effects, food, info, is_dead, is_invulnerable_mode, rules, state};
use crate::game::GameEntity;
use crate::names::{display_name, renamed_item};
use magnetite_command::GameMode;
use magnetite_command::score::Scoreboard;
use magnetite_entity::loot::{KillerGear, with_killers};
use magnetite_entity::{DamageSource, Effect, Store, Vec3, item_info, plugin_hooks, sound_packet};
use magnetite_inventory::stack::item_id;
use magnetite_protocol::packets::play::{
    DamageEvent, EntityEvent, HurtAnimation, SetPlayerInventory,
};
use magnetite_protocol::types::ItemStack;
use magnetite_text::Component;
use parking_lot::RwLock;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::OnceLock;

/// One hit on a player.
pub(crate) struct Hit {
    /// Damage type and cause.
    pub src: DamageSource,
    /// Damage before armor.
    pub amount: f32,
    /// Who death messages name, the attacker or the thing that dealt the hit.
    pub attacker: Option<Striker>,
    /// Server tick.
    pub tick: u64,
}

/// The entity behind a hit as death messages tell it.
#[derive(Debug, Clone)]
pub(crate) struct Striker {
    /// Display name.
    pub name: Component,
    /// Name of its weapon when that was renamed.
    pub weapon: Option<Component>,
    /// False for a thing nobody stands behind, such as an arrow of a dispenser.
    pub causer: bool,
}

impl Striker {
    /// The entity that caused a hit with what it holds.
    pub(crate) fn causing(teams: Option<&Scoreboard>, e: &GameEntity) -> Self {
        let held = (e.is_player() || e.mob().is_some()).then(|| crate::combat::main_hand(e));
        Self {
            name: display_name(teams, e),
            weapon: held.as_ref().and_then(renamed_item),
            causer: true,
        }
    }

    /// Who to name for a hit, none when nothing is left of who dealt it.
    pub(crate) fn behind(
        teams: &Scoreboard,
        entities: &mut Store<GameEntity>,
        src: &DamageSource,
    ) -> Option<Self> {
        if let Some(e) = src.attacker.and_then(|id| entities.get(id)) {
            return Some(Self::causing(Some(teams), e));
        }
        let thing = entities.get(src.direct?)?;
        Some(Self {
            name: display_name(Some(teams), thing),
            weapon: None,
            causer: false,
        })
    }
}

fn names() -> &'static RwLock<HashMap<i32, String>> {
    static N: OnceLock<RwLock<HashMap<i32, String>>> = OnceLock::new();
    N.get_or_init(|| RwLock::new(HashMap::new()))
}

/// Remembers a player name by entity id.
pub(crate) fn remember_name(id: i32, name: &str) {
    names().write().insert(id, name.to_owned());
}

/// Name of an online player by entity id, its scoreboard holder name.
pub(crate) fn remembered_name(id: i32) -> Option<String> {
    names().read().get(&id).cloned()
}

/// Restores health up to the maximum.
pub(crate) fn heal(e: &mut GameEntity, amount: f32, reason: &str, fast: bool) {
    if !state(e).is_some_and(|st| st.health > 0.0) {
        return;
    }
    let who = magnetite_entity::entity_events::Who::of(e);
    let Some(amount) = magnetite_entity::entity_events::regain_health(who, amount, reason, fast)
    else {
        return;
    };
    if let Some(st) = state(e) {
        st.health = (st.health + amount).min(st.max_health());
    }
}

/// Instant health heals, instant damage hurts, both with the magic type.
pub(crate) fn heal_or_harm(
    e: &mut GameEntity,
    amount: f32,
    heal_it: bool,
    tick: u64,
    fx: &mut Vec<Effect>,
) {
    if heal_it {
        heal(
            e,
            amount,
            magnetite_entity::entity_events::regain::MAGIC,
            false,
        );
    } else {
        hurt_simple(e, &DamageSource::named("magic"), amount, tick, fx);
    }
}

/// Damage with no attacker.
pub(crate) fn hurt_simple(
    e: &mut GameEntity,
    src: &DamageSource,
    amount: f32,
    tick: u64,
    fx: &mut Vec<Effect>,
) -> bool {
    hurt(
        e,
        Hit {
            src: *src,
            amount,
            attacker: None,
            tick,
        },
        fx,
    )
}

/// Counts down the hurt cooldowns.
pub(crate) fn tick_cooldowns(e: &mut GameEntity) {
    if let Some(st) = state(e) {
        st.invul = (st.invul - 1).max(0);
        st.hurt_time = (st.hurt_time - 1).max(0);
        st.xp_delay = (st.xp_delay - 1).max(0);
        st.totem_cooldown = (st.totem_cooldown - 1).max(0);
        if st.invul == 0 {
            st.last_hurt = 0.0;
        }
    }
}

/// Protection points of worn enchantments against a source, capped at twenty.
fn enchantment_protection(e: &GameEntity, src: &DamageSource) -> f32 {
    crate::combat::protection(e, src).clamp(0.0, 20.0)
}

// Armor worn out by a hit, each piece loses a quarter of the damage and at least one.
fn hurt_armor(e: &mut GameEntity, amount: f32) {
    let wear = ((amount / 4.0).floor() as i32).max(1);
    let pid = e.id;
    let Some(p) = e.player_mut() else {
        return;
    };
    let mut seed = (p.survival.invul as u64).wrapping_mul(0x9e37_79b9) ^ amount.to_bits() as u64;
    for slot in 36..40 {
        let stack = &mut p.inventory.slots[slot];
        if stack.is_empty() || item_info::max_damage(stack) <= 0 {
            continue;
        }
        let mut roll = |n: i32| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((seed >> 33) % n.max(1) as u64) as i32
        };
        magnetite_entity::player_hooks::hurt(pid, stack, wear, &mut roll);
        let now: ItemStack = stack.clone();
        p.host.inventory.lock()[slot] = now.clone();
        p.link.send(&SetPlayerInventory {
            slot: slot as i32,
            item: now,
        });
    }
}

fn magic_absorb(e: &GameEntity, src: &DamageSource, mut damage: f32) -> f32 {
    if src.is("minecraft:bypasses_effects") {
        return damage;
    }
    let res = effects::level_of(e, "resistance");
    if res > 0 && !src.is("minecraft:bypasses_resistance") {
        let absorb = 25 - res * 5;
        damage = (damage * absorb as f32 / 25.0).max(0.0);
    }
    if damage <= 0.0 {
        return 0.0;
    }
    if src.is("minecraft:bypasses_enchantments") {
        return damage;
    }
    let ench = enchantment_protection(e, src);
    if ench > 0.0 {
        damage *= 1.0 - ench.clamp(0.0, 20.0) / 25.0;
    }
    damage
}

fn actually_hurt(e: &mut GameEntity, hit: &Hit, mut dmg: f32) -> f32 {
    let src = &hit.src;
    if !src.is("minecraft:bypasses_armor") {
        hurt_armor(e, dmg);
        let (armor, tough) = state(e).map_or((0.0, 0.0), |s| {
            (
                s.attrs.value("armor") as f32,
                s.attrs.value("armor_toughness") as f32,
            )
        });
        let toughness = 2.0 + tough / 4.0;
        let real = (armor - dmg / toughness).clamp(armor * 0.2, 20.0);
        // A weapon with breach lowers how much the armor counts.
        let fraction = crate::combat::armor_fraction(e, &hit.src, real / 25.0);
        dmg *= 1.0 - fraction;
    }
    dmg = magic_absorb(e, src, dmg);
    let exhaustion = info::damage_info(src.kind).exhaustion;
    let Some(st) = state(e) else {
        return 0.0;
    };
    let original = dmg;
    dmg = (dmg - st.absorption).max(0.0);
    st.absorption -= original - dmg;
    if dmg != 0.0 {
        st.health -= dmg;
        food::add_exhaustion(e, exhaustion);
    }
    dmg
}

fn totem_slot(e: &GameEntity) -> Option<usize> {
    let p = e.player()?;
    [p.inventory.selected, 40].into_iter().find(|&s| {
        let st = &p.inventory.slots[s];
        !st.is_empty() && item_info::default_component(st, "death_protection").is_some()
    })
}

// Takes one totem from a slot and returns what it was.
fn spend_totem(e: &mut GameEntity, slot: usize) -> ItemStack {
    let item = e
        .player()
        .map_or_else(ItemStack::empty, |p| p.inventory.slots[slot].clone());
    crate::advancements::fire(e, "minecraft:used_totem", || {
        vec![(
            "item",
            crate::advancements::Arg::Item(crate::advancements::ItemF::of(&item)),
        )]
    });
    if let Some(p) = e.player_mut() {
        let stack = &mut p.inventory.slots[slot];
        stack.count -= 1;
        if stack.count <= 0 {
            *stack = ItemStack::empty();
        }
        let now = stack.clone();
        p.host.inventory.lock()[slot] = now.clone();
        p.link.send(&SetPlayerInventory {
            slot: slot as i32,
            item: now,
        });
    }
    item
}

// A totem in either hand saves the player once, or a plugin does.
fn try_totem(e: &mut GameEntity, src: &DamageSource, tick: u64, fx: &mut Vec<Effect>) -> bool {
    if src.is("minecraft:bypasses_invulnerability") {
        return false;
    }
    let slot = totem_slot(e);
    let id = e.id;
    let hand = slot.map(|s| u8::from(s == 40));
    if !plugin_hooks::resurrects(id, e.kind.name, e.pos.to_array(), hand) {
        return false;
    }
    let item = match slot {
        Some(slot) => spend_totem(e, slot),
        // A plugin saved a player without a totem, which works like one.
        None => ItemStack::new(item_id("minecraft:totem_of_undying"), 1),
    };
    if let Some(st) = state(e) {
        st.health = 1.0;
    }
    let totem = magnetite_entity::entity_events::EffectCause::of(
        magnetite_entity::entity_events::cause::TOTEM,
    );
    effects::clear_effects(e, totem);
    if let Some(Value::Object(o)) = item_info::default_component(&item, "death_protection") {
        for eff in o
            .get("death_effects")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            super::consume::apply_consume_effect(e, eff, totem, tick, fx);
        }
    }
    let bytes = super::encode(&EntityEvent {
        entity_id: id,
        event: 35,
    });
    fx.push(Effect::Tracking {
        id,
        packet: bytes.clone(),
    });
    super::send_self(
        e,
        &EntityEvent {
            entity_id: id,
            event: 35,
        },
    );
    true
}

fn play(e: &GameEntity, name: &str, fx: &mut Vec<Effect>) {
    if let Some(packet) = sound_packet(
        name,
        magnetite_entity::PLAYERS,
        e.pos,
        1.0,
        1.0,
        e.id as i64,
    ) {
        fx.push(Effect::Sound { pos: e.pos, packet });
    }
}

fn hurt_sound(info: &info::DamageInfo) -> &'static str {
    match info.effects.as_str() {
        "burning" => "minecraft:entity.player.hurt_on_fire",
        "drowning" => "minecraft:entity.player.hurt_drown",
        "freezing" => "minecraft:entity.player.hurt_freeze",
        "poking" => "minecraft:entity.player.hurt_sweet_berry_bush",
        "thorns" => "minecraft:enchant.thorns.hit",
        _ => "minecraft:entity.player.hurt",
    }
}

/// Damages a player. Returns true when the hit counted.
pub(crate) fn hurt(e: &mut GameEntity, hit: Hit, fx: &mut Vec<Effect>) -> bool {
    hurt_blocking(e, hit, fx, &mut false)
}

/// Same as hurt, also telling whether a raised shield blocked the hit.
pub(crate) fn hurt_blocking(
    e: &mut GameEntity,
    hit: Hit,
    fx: &mut Vec<Effect>,
    blocked: &mut bool,
) -> bool {
    let src = hit.src;
    if is_dead(e) || e.player().is_none() {
        return false;
    }
    let bypass_inv = src.is("minecraft:bypasses_invulnerability");
    if is_invulnerable_mode(e) && !bypass_inv {
        return false;
    }
    // The entity invulnerable flag a plugin set.
    if crate::plugin_player::invulnerable(e) && !bypass_inv {
        return false;
    }
    if crate::combat::immune(e, &src) {
        return false;
    }
    if src.is("minecraft:is_fire") && effects::has_effect(e, "fire_resistance") {
        return false;
    }
    if src.is("minecraft:is_drowning") && !rules::drowning()
        || src.is("minecraft:is_fall") && !rules::fall()
        || src.is("minecraft:is_fire") && !rules::fire()
        || src.is("minecraft:is_freezing") && !rules::freeze()
    {
        return false;
    }
    let dinfo = info::damage_info(src.kind);
    let mut damage = if hit.amount.is_finite() {
        hit.amount.max(0.0)
    } else {
        f32::MAX
    };
    let scales = dinfo.scaling == "always"
        || dinfo.scaling == "when_caused_by_living_non_player"
            && src.attacker.is_some()
            && !src.by_player;
    if scales {
        damage = match rules::difficulty() {
            0 => 0.0,
            1 => damage.min(damage / 2.0 + 1.0),
            3 => damage * 3.0 / 2.0,
            _ => damage,
        };
    }
    if damage == 0.0 {
        return false;
    }
    if shield_blocks(e, &src, damage, hit.tick) {
        *blocked = true;
        return false;
    }
    match crate::plugin_events::damage(e.id, &src, damage) {
        None => return false,
        Some(d) => damage = d,
    }
    // Native plugin event first, the Java EntityDamageEvent call goes after it.
    if let Some(n) = crate::native_plugins::current() {
        let name = info::damage_info(src.kind).name;
        if n.damage(e.id, &name, src.attacker, &mut damage).cancelled {
            return false;
        }
    }
    // Sleeping players wake up when hurt.
    super::sleep::wake(e, fx);
    if src.is("minecraft:damages_helmet") {
        let has_helmet = e
            .player()
            .is_some_and(|p| !p.inventory.slots[39].is_empty());
        if has_helmet {
            damage *= 0.75;
        }
    }
    let (cool, last) = state(e).map_or((0, 0.0), |s| (s.invul, s.last_hurt));
    // Half the immunity blocks weaker hits.
    let immunity = crate::plugin_player::max_no_damage(e);
    let mut full = true;
    let dealt;
    if cool as f32 > immunity as f32 / 2.0 && !src.is("minecraft:bypasses_cooldown") {
        if damage <= last {
            return false;
        }
        dealt = actually_hurt(e, &hit, damage - last);
        if let Some(st) = state(e) {
            st.last_hurt = damage;
        }
        full = false;
    } else {
        if let Some(st) = state(e) {
            st.last_hurt = damage;
            st.invul = immunity;
            st.hurt_time = 10;
        }
        dealt = actually_hurt(e, &hit, damage);
    }
    let fall = e.fall_distance as f32;
    let id = e.id;
    if dealt > 0.0 {
        crate::stats::damage(e, "minecraft:damage_taken", dealt);
        fx.push(Effect::GameEvent(Box::new(
            magnetite_entity::gameevent::Emission::new(
                magnetite_entity::gameevent::GameEvent::EntityDamage,
                e.pos.to_array(),
            )
            .by(Some(crate::gameevents::source_of(e))),
        )));
    }
    crate::advancements::fire(e, "minecraft:entity_hurt_player", || {
        let kind = info::damage_info(src.kind).name.clone();
        vec![(
            "damage",
            crate::advancements::Arg::Dmg(crate::advancements::DmgF {
                dealt: f64::from(damage),
                taken: f64::from(dealt),
                blocked: false,
                kind,
                source: src.attacker,
                direct: src.attacker,
                ..Default::default()
            }),
        )]
    });
    let (age, alive, water) = (e.age, !is_dead(e), e.in_water);
    if dealt > 0.0
        && let Some(st) = state(e)
    {
        // A stale combat ends before the hit counts.
        super::recheck_combat(st, age, true);
        let by_entity = src.attacker.is_some();
        st.combat.push(CombatEntry {
            src,
            attacker: hit.attacker.clone(),
            fall_distance: fall,
            tick: hit.tick,
            damage: dealt,
            fall_location: water.then_some("water"),
        });
        let t = &mut st.tracker;
        t.last_damage = age;
        t.taking_damage = true;
        if !t.in_combat && alive && by_entity {
            t.in_combat = true;
            t.start = age;
            t.end = age;
        }
    }
    if full {
        let ev = DamageEvent {
            entity_id: id,
            source_type: src.kind,
            source_cause_id: src.attacker.unwrap_or(-1),
            source_direct_id: src.direct_entity().unwrap_or(-1),
            source_pos: None,
        };
        fx.push(Effect::Tracking {
            id,
            packet: super::encode(&ev),
        });
        super::send_self(e, &ev);
        if let Some(sp) = src.source_pos {
            let dir = (sp.z - e.pos.z).atan2(sp.x - e.pos.x).to_degrees() as f32 - e.yaw;
            super::send_self(e, &HurtAnimation { id, yaw: dir });
        }
        if !src.is("minecraft:no_knockback")
            && let Some(sp) = src.source_pos
        {
            knockback(e, 0.4, e.pos.x - sp.x, e.pos.z - sp.z, true);
        }
    }
    let dead = state(e).is_some_and(|s| s.health <= 0.0);
    if dead {
        if !try_totem(e, &src, hit.tick, fx) {
            if full {
                play(e, "minecraft:entity.player.death", fx);
            }
            super::death::die(e, &hit, fx);
        }
    } else if full {
        play(e, hurt_sound(&dinfo), fx);
    }
    true
}

/// Pushes a player away from a direction, and tells the client.
pub(crate) fn knockback(e: &mut GameEntity, power: f64, dx: f64, dz: f64, send: bool) {
    let resist = state(e).map_or(0.0, |s| s.attrs.value("knockback_resistance"));
    let power = power * (1.0 - resist);
    if power <= 0.0 {
        return;
    }
    // The direction points from the attacker to the victim.
    let (xd, zd) = (dx, dz);
    let len2 = xd * xd + zd * zd;
    let d = if len2 < 1.0e-5 {
        Vec3::new(0.0, 0.0, 0.0)
    } else {
        Vec3::new(xd, 0.0, zd).normalize() * power
    };
    let v = e.vel;
    e.vel = Vec3::new(
        v.x / 2.0 + d.x,
        if e.on_ground {
            0.4f64.min(v.y / 2.0 + power)
        } else {
            v.y
        },
        v.z / 2.0 + d.z,
    );
    if send {
        crate::player_events::send_motion(e);
    }
}

/// Game mode of a player entity.
pub(crate) fn mode_of(e: &GameEntity) -> GameMode {
    e.player().map_or(GameMode::Survival, |p| p.game_mode)
}

/// Applies hits an entity tick queued for players, in the commit phase.
pub(crate) fn apply_queued(
    who: (&mut Store<GameEntity>, &Scoreboard),
    id: i32,
    src: DamageSource,
    amount: f32,
    tick: u64,
    level_rng: &mut magnetite_entity::Rng,
) -> Vec<Effect> {
    apply_queued_hit(who, id, src, amount, tick, level_rng).0
}

// Everyone behind a hit with their gear, none while no loot table for players reads it.
fn gear_behind(
    entities: &mut Store<GameEntity>,
    id: i32,
    src: &DamageSource,
    tick: u64,
) -> Option<Vec<KillerGear>> {
    magnetite_entity::pack_loot_table(super::death::PLAYER_TABLE)?;
    let last = entities
        .get(id)
        .map(|e| crate::plugin_player::killer(e, tick));
    let gear = [src.attacker, src.direct, last]
        .into_iter()
        .flatten()
        .filter(|&a| a != id)
        .filter_map(|a| entities.get(a).map(crate::cmd_host::killer_gear))
        .collect();
    Some(gear)
}

/// Same as apply_queued, also true when the player took the hit.
pub(crate) fn apply_queued_hit(
    (entities, teams): (&mut Store<GameEntity>, &Scoreboard),
    id: i32,
    src: DamageSource,
    amount: f32,
    tick: u64,
    level_rng: &mut magnetite_entity::Rng,
) -> (Vec<Effect>, bool) {
    let src = crate::kills::with_tamer(entities, src);
    let attacker = Striker::behind(teams, entities, &src);
    let mut fx = Vec::new();
    let mut blocked = false;
    let mut hurt = false;
    let mut defender = None;
    let dealers = crate::plugin_events::dealers(entities, &src);
    let gear = gear_behind(entities, id, &src, tick);
    if let Some(e) = entities.get_mut(id) {
        let hit = Hit {
            src,
            amount,
            attacker,
            tick,
        };
        hurt = crate::plugin_events::with_dealers(dealers, || {
            let run = || hurt_blocking(e, hit, &mut fx, &mut blocked);
            match gear {
                Some(g) => with_killers(g, run),
                None => run(),
            }
        });
        let resist = state(e).map_or(0.0, |s| s.attrs.value("knockback_resistance"));
        defender = Some((e.pos, resist));
    }
    let (Some(at), Some((pos, resist))) = (src.attacker, defender) else {
        return (fx, hurt);
    };
    // An axe in the attacker's hand disables the shield that blocked it.
    if blocked && !src.is("minecraft:is_projectile") {
        let secs = entities
            .get(at)
            .map_or(0.0, crate::combat::mob_disables_blocking);
        if secs > 0.0
            && let Some(e) = entities.get_mut(id)
        {
            crate::combat::disable_blocking(e, secs, tick, level_rng, &mut fx);
        }
    }
    // A blocked bite tells the attacker, a ravager staggers and adult hoglins throw the defender.
    let push = if blocked && !src.is("minecraft:is_projectile") {
        entities
            .get_mut(at)
            .and_then(|a| a.shield_blocked(pos, resist, level_rng, &mut fx))
    } else if hurt && src.kind == DamageSource::kind_of("minecraft:mob_attack") {
        // An adult hoglin or zoglin throws the player it hit.
        entities
            .get(at)
            .and_then(|a| a.hoglin_throw(pos, resist, level_rng))
    } else {
        None
    };
    if let Some(push) = push
        && let Some(e) = entities.get_mut(id)
    {
        push_player(e, push);
    }
    (fx, hurt)
}

// Adds velocity to a player and tells its client.
pub(crate) fn push_player(e: &mut GameEntity, v: Vec3) {
    e.vel = e.vel + v;
    crate::player_events::send_motion(e);
}

/// Knockback from a direction pointing from the attacker to the victim.
pub(crate) fn knockback_from(e: &mut GameEntity, power: f64, dx: f64, dz: f64) {
    knockback(e, power, dx, dz, true);
}

// A raised shield facing the source blocks the hit and wears.
fn shield_blocks(e: &mut GameEntity, src: &DamageSource, damage: f32, tick: u64) -> bool {
    if src.is("minecraft:bypasses_shield") || !crate::interact::is_blocking(e, tick) {
        return false;
    }
    let Some(sp) = src.source_pos else {
        return false;
    };
    let view = magnetite_entity::mth::view_vector(e.yaw, e.pitch);
    let (dx, dz) = (e.pos.x - sp.x, e.pos.z - sp.z);
    let len = (dx * dx + dz * dz).sqrt();
    if len < 1.0e-6 || (dx / len) * view.x + (dz / len) * view.z >= 0.0 {
        return false;
    }
    if damage >= 3.0 {
        let wear = 1 + damage.floor() as i32;
        let pid = e.id;
        if let Some(p) = e.player_mut() {
            let slots = [p.inventory.selected, 40];
            for slot in slots {
                let st = &mut p.inventory.slots[slot];
                if !st.is_empty() && item_info::default_component(st, "blocks_attacks").is_some() {
                    magnetite_entity::player_hooks::hurt(pid, st, wear, &mut |_| 1);
                    let now = st.clone();
                    p.host.inventory.lock()[slot] = now.clone();
                    p.link.send(&SetPlayerInventory {
                        slot: slot as i32,
                        item: now,
                    });
                    break;
                }
            }
        }
    }
    crate::stats::damage(e, "minecraft:damage_blocked_by_shield", damage);
    true
}
