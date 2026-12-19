// Damage to players, armor math, absorption, totems and knockback.

use super::{CombatEntry, effects, food, info, is_dead, is_invulnerable_mode, rules, state};
use crate::combat::Guard;
use crate::deeds::Tired;
use crate::game::GameEntity;
use crate::herds::scare;
use crate::names::{display_name, renamed_item};
use magnetite_command::GameMode;
use magnetite_command::score::Scoreboard;
use magnetite_entity::entity_hooks::{self, Push};
use magnetite_entity::gameevent::GameEvent;
use magnetite_entity::loot::{KillerGear, with_killers};
use magnetite_entity::{
    DamageSource, Effect, HitMath, HitParts, Plating, Store, Vec3, item_info,
    mob::infested::infested_hurt, plugin_hooks, thorns_sound,
};
use magnetite_inventory::stack::item_id;
use magnetite_protocol::packets::play::{
    DamageEvent, EntityEvent, HurtAnimation, SetPlayerInventory,
};
use magnetite_protocol::types::ItemStack;
use magnetite_text::Component;
use parking_lot::RwLock;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::OnceLock;

/// One hit on a player.
pub(crate) struct Hit {
    /// Damage type and cause.
    pub src: DamageSource,
    /// Damage before armor.
    pub amount: f32,
    /// Who death messages name.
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
    /// False for a thing nobody stands behind.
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

    /// Who to name for a hit.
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

/// Name of an online player by entity id.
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

/// Instant health heals.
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

// Wears worn items by the damage of a hit.
fn hurt_armor(
    e: &mut GameEntity,
    src: &DamageSource,
    amount: f32,
    slots: Range<usize>,
    fx: &mut Vec<Effect>,
) {
    if amount <= 0.0 {
        return;
    }
    let wear = ((amount / 4.0) as i32).max(1);
    for slot in slots {
        let Some(stack) = e.player().map(|p| p.inventory.slots[slot].clone()) else {
            return;
        };
        if item_info::max_damage(&stack) <= 0 || !item_info::worn_by(&stack, src) {
            continue;
        }
        let mut now = stack;
        const NAMES: [&str; 4] = ["feet", "legs", "chest", "head"];
        crate::wear::hurt(e, &mut now, wear, NAMES[slot - 36], fx);
        let Some(p) = e.player_mut() else {
            return;
        };
        if now.is_empty() {
            crate::gameevents::lose_armor(p);
        }
        p.inventory.slots[slot] = now.clone();
        p.host.inventory.lock()[slot] = now.clone();
        p.link.send(&SetPlayerInventory {
            slot: slot as i32,
            item: now,
        });
    }
}

// What stands between a hit and the health of a player.
fn hit_math(e: &mut GameEntity, src: &DamageSource, guard: Option<&Guard>) -> HitMath {
    let immunity = crate::plugin_player::max_no_damage(e);
    let block = guard.map_or_else(Vec::new, |g| g.shares(e, src));
    let magical = !src.is("minecraft:bypasses_effects");
    let resists = magical && !src.is("minecraft:bypasses_resistance");
    let enchanted = magical && !src.is("minecraft:bypasses_enchantments");
    let resistance = effects::level_of(e, "resistance");
    let protection = if enchanted {
        crate::combat::protection(e, src)
    } else {
        0.0
    };
    let armored = !src.is("minecraft:bypasses_armor");
    let scale = armored.then(|| crate::combat::armor_scale(e, src));
    let bare = e.player().is_none_or(|p| p.inventory.slots[39].is_empty());
    let mut math = HitMath {
        freezing: src.is("minecraft:is_freezing").then_some(1.0),
        helmet: src
            .is("minecraft:damages_helmet")
            .then_some(if bare { 1.0 } else { 0.75 }),
        block: Some(block),
        resistance: if resists { resistance } else { 0 },
        protection,
        magic: 1.0,
        ..HitMath::default()
    };
    if let Some(st) = state(e) {
        // Half the immunity blocks weaker hits.
        let fresh = st.invul as f32 > immunity as f32 / 2.0;
        math.last = (fresh && !src.is("minecraft:bypasses_cooldown")).then_some(st.last_hurt);
        math.absorption = st.absorption;
        math.plating = scale.map(|(scale, shift)| Plating {
            armor: (st.attrs.value("armor") as f32).floor(),
            toughness: st.attrs.value("armor_toughness") as f32,
            scale,
            shift,
        });
    }
    math
}

// Takes the parts of a hit from a player and returns the health it lost.
fn take(
    e: &mut GameEntity,
    src: &DamageSource,
    parts: &HitParts,
    guard: Option<&Guard>,
    fx: &mut Vec<Effect>,
) -> f32 {
    if src.is("minecraft:damages_helmet") {
        hurt_armor(e, src, parts.on_helmet(), 39..40, fx);
    }
    if !src.is("minecraft:bypasses_armor") {
        hurt_armor(e, src, parts.on_armor(), 36..40, fx);
    }
    let blocked = parts.blocked();
    if parts.base > 0.0
        && let Some(g) = guard.filter(|g| g.tries(src))
    {
        g.wear(e, blocked, fx);
    }
    if blocked > 0.0 {
        crate::stats::damage(e, "minecraft:damage_blocked_by_shield", blocked);
    }
    let resisted = parts.resisted();
    if resisted > 0.0 {
        crate::stats::damage(e, "minecraft:damage_resisted", resisted);
    }
    let absorbed = parts.absorbed();
    if absorbed > 0.0 {
        crate::stats::damage(e, "minecraft:damage_absorbed", absorbed);
    }
    let dealt = parts.dealt().max(0.0);
    let exhaustion = info::damage_info(src.kind).exhaustion;
    let Some(st) = state(e) else {
        return 0.0;
    };
    st.absorption = (st.absorption - absorbed).max(0.0);
    if dealt > 0.0 {
        st.health = (st.health - dealt).max(0.0);
        food::add_exhaustion(e, exhaustion, Tired::Damaged);
    }
    dealt
}

fn totem_slot(e: &GameEntity) -> Option<usize> {
    let p = e.player()?;
    [p.inventory.selected, 40]
        .into_iter()
        .find(|&s| item_info::death_effects(&p.inventory.slots[s]).is_some())
}

// Takes one totem from a slot and returns what it was.
fn spend_totem(e: &mut GameEntity, slot: usize, fx: &mut Vec<Effect>) -> ItemStack {
    let item = e
        .player()
        .map_or_else(ItemStack::empty, |p| p.inventory.slots[slot].clone());
    crate::stats::item(e, crate::stats::Kind::Used, item.item, 1);
    crate::advancements::fire(e, "minecraft:used_totem", || {
        vec![(
            "item",
            crate::advancements::Arg::Item(crate::advancements::ItemF::of(&item)),
        )]
    });
    crate::interact::vibrate(e, &item, GameEvent::ItemInteractFinish, fx);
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

// A totem in either hand saves the player once.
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
        Some(slot) => spend_totem(e, slot, fx),
        // A plugin saved a player without a totem.
        None => ItemStack::new(item_id("minecraft:totem_of_undying"), 1),
    };
    if let Some(st) = state(e) {
        st.health = 1.0;
    }
    let totem = magnetite_entity::entity_events::EffectCause::of(
        magnetite_entity::entity_events::cause::TOTEM,
    );
    for effect in item_info::death_effects(&item).unwrap_or_default() {
        super::consume::apply_consume_effect(e, effect, totem, tick, fx);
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

/// The extra sound of thorns.
pub(super) fn pricked(e: &GameEntity, src: &DamageSource, fx: &mut Vec<Effect>) {
    if super::is_silent(e) {
        return;
    }
    if let Some(packet) = thorns_sound(src, magnetite_entity::PLAYERS, e.pos, e.id.into()) {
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

/// Same as hurt.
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
    scare(e, fx);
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
    if damage == 0.0 && !src.note.pushes {
        return false;
    }
    let original = damage;
    let guard = Guard::raised(e, hit.tick);
    let math = hit_math(e, &src, guard.as_ref());
    let stopped = math.blocks(if damage > 0.0 { damage } else { 1.0 }) > 0.0;
    // Plugins never hear of a hit the last one protects from.
    if math.safe(damage) {
        if damage > 0.0
            && let Some(g) = guard.filter(|g| g.tries(&src))
        {
            g.wear(e, math.blocks(damage), fx);
        }
        *blocked |= stopped;
        return false;
    }
    // Sleeping players wake up when hurt.
    super::sleep::startle(e, fx);
    let asked = crate::plugin_events::damage(e.id, &src, damage, &math);
    crate::plugins::adopt_hit(e);
    let Some(mut parts) = asked else {
        return false;
    };
    // Native plugin event first.
    if let Some(n) = crate::native_plugins::current() {
        let name = info::damage_info(src.kind).name;
        let mut raw = parts.base as f32;
        if n.damage(e.id, &name, src.attacker, &mut raw).cancelled {
            return false;
        }
        if raw != parts.base as f32 {
            parts = math.parts(raw);
        }
    }
    *blocked = stopped && (parts.blocked() > 0.0 || parts.base == 0.0);
    damage = parts.size();
    let full = math.last.is_none();
    parts.tell_dealer(&src, 0.0, fx);
    let dealt = take(e, &src, &parts, guard.as_ref(), fx);
    let immunity = crate::plugin_player::max_no_damage(e);
    if let Some(st) = state(e) {
        st.last_hurt = damage;
        if full {
            st.invul = immunity;
            st.hurt_time = 10;
        }
    }
    let through = !*blocked || damage > 0.0;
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
    if full && *blocked {
        if let Some(g) = &guard {
            g.sound(e, fx);
        }
    } else if full {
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
        if let Some((xd, zd)) = src.came_from(e.pos) {
            let dir = zd.atan2(xd).to_degrees() as f32 - e.yaw;
            if let Some(p) = e.player_mut() {
                p.plugin.hurt_direction = dir;
            }
            super::send_self(e, &HurtAnimation { id, yaw: dir });
        }
    }
    if full && through && !src.is("minecraft:no_impact") {
        crate::player_events::motion_due(e);
    }
    if full
        && through
        && !src.is("minecraft:no_knockback")
        && let Some((xd, zd)) = src.came_from(e.pos)
    {
        let why = Push::damage(src.direct_entity());
        knockback(e, 0.4, -xd, -zd, why);
    }
    let dead = state(e).is_some_and(|s| s.health <= 0.0);
    if dead {
        if !try_totem(e, &src, hit.tick, fx) {
            super::death::die(e, &hit, full, fx);
        }
    } else if full {
        let pitch = super::voice_pitch(e);
        super::play(e, hurt_sound(&dinfo), pitch, fx);
        pricked(e, &src, fx);
    }
    if through && effects::has_effect(e, "infested") {
        infested_hurt(e, fx);
    }
    if crate::advancements::hit_counts(e, &src) {
        fx.push(Effect::HitLanded(Box::new(magnetite_entity::HitLanded {
            victim: id,
            src,
            dealt: original,
            taken: damage,
            blocked: *blocked,
        })));
    }
    if through {
        e.lava_hiss(&src, fx);
    }
    through
}

/// Pushes a player away from a direction.
pub(crate) fn knockback(e: &mut GameEntity, power: f64, dx: f64, dz: f64, why: Push) {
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
    let next = Vec3::new(
        v.x / 2.0 + d.x,
        if e.on_ground {
            0.4f64.min(v.y / 2.0 + power)
        } else {
            v.y
        },
        v.z / 2.0 + d.z,
    );
    if plugin_hooks::listening(plugin_hooks::ids::KNOCKBACK) {
        let Some(add) = entity_hooks::push(e, why, power, next - v) else {
            return;
        };
        e.vel = v + add;
    } else {
        e.vel = next;
    }
    e.needs_sync = true;
}

/// Game mode of a player entity.
pub(crate) fn mode_of(e: &GameEntity) -> GameMode {
    e.player().map_or(GameMode::Survival, |p| p.game_mode)
}

/// Applies hits an entity tick queued for players.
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

// Everyone behind a hit with their gear.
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

/// Same as apply_queued.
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
        hurt = magnetite_entity::dealers::with_dealers(dealers, || {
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
            crate::combat::disable_blocking(e, at, secs, tick, &mut fx);
        }
    }
    // A blocked bite tells the attacker.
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
    let close = src.direct_entity() == Some(at) && !src.is("minecraft:is_projectile");
    if blocked && hurt && close {
        let from = entities
            .get(at)
            .filter(|a| blocked_by_item(a))
            .map(|a| a.pos);
        if let Some(from) = from
            && let Some(e) = entities.get_mut(id)
        {
            push_guard(e, at, from);
        }
    }
    (fx, hurt)
}

// Attackers without their own answer to a raised item.
fn blocked_by_item(a: &GameEntity) -> bool {
    let own = ["minecraft:ravager", "minecraft:hoglin", "minecraft:zoglin"];
    a.kind.is_living() && !own.contains(&a.kind.name)
}

/// Pushes a player whose raised item took only a part of a hit.
pub(crate) fn push_guard(e: &mut GameEntity, by: i32, from: Vec3) {
    let why = Push::new(Some(by), "SHIELD_BLOCK");
    knockback(e, 0.5, e.pos.x - from.x, e.pos.z - from.z, why);
}

// Adds velocity to a player and tells its client.
pub(crate) fn push_player(e: &mut GameEntity, v: Vec3) {
    e.vel = e.vel + v;
    e.needs_sync = true;
    crate::player_events::motion_due(e);
}

/// Fades the velocity the server knows while the client moves its player.
pub(crate) fn fade_motion(e: &mut GameEntity) {
    let v = e.vel * 0.98;
    let flat = v.horizontal_distance_sqr() < 9.0e-6;
    e.vel = Vec3::new(
        if flat { 0.0 } else { v.x },
        if v.y.abs() < 0.003 { 0.0 } else { v.y },
        if flat { 0.0 } else { v.z },
    );
}
