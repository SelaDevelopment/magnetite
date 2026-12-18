// The player melee attack.

use super::weapon;
use crate::deeds::Tired;
use crate::game::GameEntity;
use magnetite_entity::enchant_fx::{self, EnchantContext, HitParties};
use magnetite_entity::entity_hooks::{self, Push};
use magnetite_entity::loot::{KillerGear, LootAttack, LootEntity, with_killer_gear};
use magnetite_entity::{
    Aabb, BlockView, DamageSource, Effect, Ext, GameOp, Missile, Rng, Store, Vec3, hit_cause, mth,
    sound_packet,
};
use magnetite_protocol::packets::play::{Animate, LevelParticles};
use magnetite_protocol::types::{ItemStack, MetaValue, Particle, ParticleOptions};

/// The entities an attack may touch.
pub(crate) struct Arena<'a> {
    /// All entities.
    pub entities: &'a Store<GameEntity>,
    /// Server tick.
    pub tick: u64,
    /// Blocks around the attack.
    pub blocks: &'a dyn BlockView,
    /// Ids of entities whose chunks are near an area.
    pub near: &'a dyn Fn(&Aabb) -> Vec<i32>,
    /// True for entities this arena may change.
    pub ours: &'a dyn Fn(i32) -> bool,
    /// Teams of the scoreboard.
    pub teams: Option<&'a magnetite_command::score::Scoreboard>,
    /// The bodies of ender dragons.
    pub dragons: &'a crate::dragons::Dragons,
}

impl Arena<'_> {
    // True when an entity other than the busy one may be borrowed.
    fn may_touch(&self, id: i32, busy: &[i32]) -> bool {
        !busy.contains(&id) && (self.ours)(id)
    }
}

fn play(at: Vec3, name: &str, seed: i64, fx: &mut Vec<Effect>) {
    if let Some(packet) = sound_packet(name, magnetite_entity::PLAYERS, at, 1.0, 1.0, seed) {
        fx.push(Effect::Sound { pos: at, packet });
    }
}

/// Sends particles to players near a point.
pub(crate) fn particles(name: &str, at: Vec3, count: i32, spread: Vec3, speed: f32) -> Effect {
    let particle = Particle::named(name, ParticleOptions::None);
    show_particles(particle, at, count, spread, speed)
}

/// Sends a particle of any kind to players near a point.
pub(crate) fn show_particles(
    particle: Particle,
    at: Vec3,
    count: i32,
    spread: Vec3,
    speed: f32,
) -> Effect {
    let packet = LevelParticles {
        particle,
        override_limiter: false,
        always_show: false,
        x: at.x,
        y: at.y,
        z: at.z,
        x_dist: spread.x as f32,
        y_dist: spread.y as f32,
        z_dist: spread.z as f32,
        x_max_speed: speed,
        y_max_speed: speed,
        z_max_speed: speed,
        count,
        randomization: 0,
    };
    Effect::Sound {
        pos: at,
        packet: crate::survival::encode(&packet),
    }
}

/// True for living entities.
pub(crate) fn is_living(e: &GameEntity) -> bool {
    if !e.kind.is_living() {
        return false;
    }
    if e.kind.name == "minecraft:armor_stand" {
        let idx = magnetite_data::entity_data::armor_stand::DATA_CLIENT_FLAGS.index;
        return !matches!(e.meta.get(idx), Some(MetaValue::Byte(b)) if b & 0x10 != 0);
    }
    true
}

/// Health of a mob or player.
pub(crate) fn health_of(e: &GameEntity) -> f32 {
    match e.player() {
        Some(p) => p.survival.health,
        None => e.mob().map_or(0.0, |m| m.health),
    }
}

/// Knockback resistance of a mob or player.
pub(crate) fn knockback_resistance(e: &GameEntity) -> f64 {
    match e.player() {
        Some(p) => p.survival.attrs.value("knockback_resistance"),
        None => e
            .mob_attribute("knockback_resistance")
            .map_or(0.0, |(_, v)| v),
    }
}

/// Final value of an attribute of a player or mob.
pub(crate) fn attribute(e: &GameEntity, name: &str) -> f64 {
    match e.player() {
        Some(p) => p.survival.attrs.value(name),
        None => e
            .mob_attribute(name)
            .map(|(_, v)| v)
            .or_else(|| e.kind.attribute(name))
            .unwrap_or(0.0),
    }
}

/// The gear of an attacker that loot and armor rules read while its hit runs.
pub(crate) fn gear_of(e: &GameEntity, me: &LootEntity) -> KillerGear {
    KillerGear {
        entity: me.clone(),
        luck: attribute(e, "luck") as f32,
        slots: magnetite_entity::loot::slots_used()
            .then(|| std::sync::Arc::new(crate::item_slots::snapshot(e))),
        player: e.is_player().then_some(e.uuid),
    }
}

/// Hurts a victim with the attacker gear known.
pub(crate) fn hurt_victim(
    (entities, tick): (&Store<GameEntity>, u64),
    (by, me): (&GameEntity, &LootEntity),
    victim: &mut GameEntity,
    src: DamageSource,
    amount: f32,
    fx: &mut Vec<Effect>,
) -> (bool, bool) {
    let gear = gear_of(by, me);
    let dealers = crate::plugin_events::dealers(entities, &src);
    if victim.is_player() {
        let hit = crate::survival::Hit {
            attacker: Some(crate::survival::Striker::causing(None, by)),
            src,
            amount,
            tick,
        };
        let mut blocked = false;
        let hurt = magnetite_entity::dealers::with_dealers(dealers, || {
            with_killer_gear(gear, || {
                crate::survival::damage::hurt_blocking(victim, hit, fx, &mut blocked)
            })
        });
        return (hurt, blocked);
    }
    (
        magnetite_entity::dealers::with_dealers(dealers, || {
            with_killer_gear(gear, || victim.hurt(&src, amount, tick, fx))
        }),
        false,
    )
}

/// Knockback a living victim takes away from an attacker's facing.
pub(crate) fn push_back(victim: &mut GameEntity, power: f64, yaw: f32, why: Push) {
    let r = f64::from(yaw * mth::DEG_TO_RAD);
    let (sin, cos) = (f64::from(mth::sin(r)), f64::from(mth::cos(r)));
    if victim.is_player() {
        crate::survival::knockback(victim, power, -sin, cos, why);
    } else {
        victim.knockback(power, sin, -cos, why);
    }
}

/// Extra knockback of a hit and the attacker slowing down.
pub(super) fn extra_knockback(p: &mut GameEntity, victim: &mut GameEntity, k: f32, living: bool) {
    if k <= 0.0 {
        return;
    }
    if living {
        let why = Push::new(Some(p.id), "ENTITY_ATTACK");
        push_back(victim, f64::from(k), p.yaw, why);
    } else {
        let r = f64::from(p.yaw * mth::DEG_TO_RAD);
        let (sin, cos) = (f64::from(mth::sin(r)), f64::from(mth::cos(r)));
        let add = Vec3::new(-sin * f64::from(k), 0.1, cos * f64::from(k));
        let why = Push::new(Some(p.id), "PUSH");
        if let Some(add) = entity_hooks::push(victim, why, f64::from(k), add) {
            victim.vel = victim.vel + add;
            victim.needs_sync = true;
        }
    }
    slow_down(p);
}

/// The push of a hit stops the run of the attacker.
pub(super) fn slow_down(p: &mut GameEntity) {
    p.vel = p.vel.multiply(0.6, 1.0, 0.6);
    crate::survival::set_sprinting(p, false);
}

// True on a ladder, vine or a ladder topped by an open trapdoor.
fn climbing(a: &Arena<'_>, p: &GameEntity) -> bool {
    use magnetite_block::state;
    if crate::survival::is_spectator(p) {
        return false;
    }
    let at = [
        mth::floor(p.pos.x),
        mth::floor(p.pos.y),
        mth::floor(p.pos.z),
    ];
    let b = a.blocks.block(at[0], at[1], at[2]);
    if weapon::fall_flying(p) && magnetite_block::ticking::in_tag(b, "minecraft:can_glide_through")
    {
        return false;
    }
    if magnetite_block::ticking::in_tag(b, "minecraft:climbable") {
        return true;
    }
    if !state::name(b).ends_with("_trapdoor") || !state::flag(b, "open") {
        return false;
    }
    let below = a.blocks.block(at[0], at[1] - 1, at[2]);
    state::is(below, "minecraft:ladder") && state::prop(below, "facing") == state::prop(b, "facing")
}

/// A riptide spin hit.
pub(crate) struct SpinHit {
    /// Damage in place of the attack damage attribute.
    pub damage: f32,
    /// The trident.
    pub weapon: ItemStack,
    /// Hand slot holding it.
    pub slot: &'static str,
}

/// Facts of the attacker a hit reads before it lands.
struct Swing {
    strength: f32,
    full: bool,
    sprinting: bool,
    ground: bool,
}

// Frames, paintings, knots and cushions hang on a block.
fn hangs(e: &GameEntity) -> bool {
    match e.ext() {
        Some(Ext::Frame(_) | Ext::Painting(_) | Ext::Knot) => true,
        Some(Ext::Missile(m)) => matches!(**m, Missile::Cushion(_)),
        _ => false,
    }
}

/// True when an entity answers hits without taking damage.
pub(crate) fn responds(e: &GameEntity) -> bool {
    let slot = magnetite_data::entity_data::interaction::DATA_RESPONSE_ID.index;
    e.kind.name == "minecraft:interaction"
        && matches!(e.meta.get(slot), Some(MetaValue::Boolean(true)))
}

/// A player's melee hit on an entity.
pub(crate) fn player_attack(
    a: &Arena<'_>,
    p: &mut GameEntity,
    target: i32,
    spin: Option<SpinHit>,
    fx: &mut Vec<Effect>,
) -> bool {
    let id = p.id;
    let (whole, part) = a.dragons.owner(target);
    if !a.may_touch(whole, &[id]) {
        return false;
    }
    // Safe because the target is ours and is not the attacker.
    let Some(victim) = (unsafe { a.entities.get_unchecked(whole) }) else {
        return false;
    };
    if victim.removed {
        return false;
    }
    // What hangs on a block breaks before the attack begins.
    let broke = hangs(victim) && crate::vehicles::attack(a.tick, p, victim, 0.0, fx);
    let hits = !broke && (is_living(victim) || victim.ext().is_some() || responds(victim));
    let refused = crate::life_events::attack_refused(id, target, victim, hits);
    if broke {
        publish(a, victim);
    }
    if broke || refused {
        return broke;
    }
    let mut rng = Rng::new(victim.rng.next_long() as u64);
    let (base_damage, weapon, slot) = match spin {
        Some(s) => (s.damage, s.weapon, s.slot),
        None => (
            crate::survival::attack_damage(p),
            super::main_hand(p),
            "mainhand",
        ),
    };
    let mut src = weapon::damage_source(&weapon, p);
    src.note.part = part;
    let me = super::loot_of(p);
    let them = super::loot_of(victim);
    let attack = super::melee_attack(&src, &me);
    let ctx = EnchantContext {
        this: Some(&them),
        attack: Some(&attack),
        origin: Some(victim.pos.to_array()),
        ..Default::default()
    };
    let strength = super::strength(p, 0.5);
    let enchanted = enchant_fx::modify_value("damage", &weapon, ctx, base_damage, &mut rng);
    let magic = strength * (enchanted - base_damage);
    let mut base = base_damage * (0.2 + strength * strength * 0.8);
    super::spend_strength(p, victim);
    let swing = Swing {
        strength,
        full: strength > 0.9,
        sprinting: p.player().is_some_and(|s| s.sprinting),
        ground: p
            .player()
            .map_or(p.on_ground, |s| s.survival.melee.ground_before),
    };
    let seed = rng.next_long();
    if crate::wind::player_hit(p, victim, swing.sprinting, fx) {
        publish(a, victim);
        return true;
    }
    let mut hit = false;
    if base > 0.0 || magic > 0.0 {
        let knock_attack = swing.sprinting && swing.full;
        if knock_attack {
            play(p.pos, "minecraft:entity.player.attack.knockback", seed, fx);
        }
        let smashes = weapon::smashes(&weapon, p, victim);
        if smashes {
            let per = enchant_fx::modify_value(
                "smash_damage_per_fallen_block",
                &weapon,
                ctx,
                0.0,
                &mut rng,
            );
            base += weapon::smash_bonus(p, per);
        }
        // A part of a dragon is no living thing.
        let living = part.is_none() && is_living(victim);
        let crit = swing.full
            && p.fall_distance > 0.0
            && !swing.ground
            && !climbing(a, p)
            && !p.in_water
            && !crate::survival::effects::has_effect(p, "blindness")
            && p.vehicle.is_none()
            && living
            && !swing.sprinting;
        if crit {
            base *= 1.5;
        }
        src.note.crit = crit;
        let total = base + magic;
        let sweep = swing.full && !crit && !knock_attack && swing.ground && sweeps(p, &weapon);
        let old_health = health_of(victim);
        let old_vel = victim.vel;
        victim.sulfur_aim_from(p);
        let (hurt, blocked) = if !super::allies::can_harm(a, p, victim) {
            (false, false)
        } else if victim.mob().is_none() && !victim.is_player() && victim.ext().is_some() {
            (crate::vehicles::attack(a.tick, p, victim, total, fx), false)
        } else {
            hurt_victim((a.entities, a.tick), (p, &me), victim, src, total, fx)
        };
        // A listener may have changed the weapon.
        crate::plugins::adopt_hit(p);
        // Only the weapon in the active hand disables.
        let active = p.player().is_none_or(|s| s.actions.using_hand().is_none());
        if blocked && active {
            let secs = weapon::weapon(&weapon).map_or(0.0, |w| w.disable_seconds);
            if secs > 0.0 {
                super::disable_blocking(victim, p.id, secs, a.tick, fx);
            }
        }
        if blocked && hurt {
            crate::survival::damage::push_guard(victim, p.id, p.pos);
        }
        if hurt {
            hit = true;
            let kb = attribute(p, "attack_knockback") as f32;
            let kb = enchant_fx::modify_value("knockback", &weapon, ctx, kb, &mut rng) / 2.0;
            let extra = kb + if knock_attack { 0.5 } else { 0.0 };
            if part.is_none() {
                extra_knockback(p, victim, extra, living);
            } else if extra > 0.0 {
                slow_down(p);
            }
            crate::player_events::melee_motion(victim, old_vel);
            if sweep {
                let s = SweepHit {
                    target: whole,
                    target_box: a.dragons.part(target).unwrap_or_else(|| victim.bbox()),
                    base,
                    src,
                    strength: swing.strength,
                };
                sweep_attack(a, p, &weapon, &me, &s, &mut rng, fx);
            }
            super::note_victim(p, living.then_some(target), a.tick);
            let landed = Landed {
                target,
                crit,
                sweep,
                full: swing.full,
                magic,
                seed,
            };
            visuals(p, &landed, fx);
            let held = (&weapon, slot, true, smashes);
            item_attack(a, p, victim, held, (&them, &attack), &mut rng, fx);
            if part.is_none() {
                hearts(p, victim, &src, old_health, fx);
            }
            crate::survival::add_exhaustion(p, 0.1, Tired::Attack);
        } else {
            play(p.pos, "minecraft:entity.player.attack.nodamage", seed, fx);
        }
    }
    post_piercing(p, &weapon, &me, &mut rng, fx);
    publish(a, victim);
    hit
}

/// Damage dealt statistics.
pub(super) fn hearts(
    p: &mut GameEntity,
    victim: &GameEntity,
    src: &DamageSource,
    old_health: f32,
    fx: &mut Vec<Effect>,
) {
    if !is_living(victim) {
        return;
    }
    let actual = old_health - health_of(victim);
    if actual > 0.0 {
        crate::stats::damage(p, "minecraft:damage_dealt", actual);
        hurt_entity_trigger(p, victim, src, actual);
    }
    if actual > 2.0 {
        let count = (f64::from(actual) * 0.5) as i32;
        let at = victim.pos + Vec3::new(0.0, half_height(victim), 0.0);
        fx.push(particles(
            "minecraft:damage_indicator",
            at,
            count,
            Vec3::new(0.1, 0.0, 0.1),
            0.2,
        ));
    }
}

fn half_height(e: &GameEntity) -> f64 {
    let b = e.bbox();
    (b.max.y - b.min.y) * 0.5
}

fn publish(a: &Arena<'_>, e: &GameEntity) {
    if let Some(pubs) = a.entities.published(e.id) {
        pubs.publish(&e.pub_state());
    }
}

// True when the held item sweeps at the player's speed.
fn sweeps(p: &GameEntity, weapon: &ItemStack) -> bool {
    let moved = p
        .player()
        .map_or(Vec3::ZERO, |s| s.survival.melee.known_movement);
    let speed = attribute(p, "movement_speed") as f32;
    let max = f64::from(speed) * 2.5;
    moved.horizontal_distance_sqr() < max * max
        && !weapon.is_empty()
        && magnetite_block::items::stack::in_tag("minecraft:item", "minecraft:swords", weapon.item)
}

struct SweepHit {
    target: i32,
    target_box: Aabb,
    base: f32,
    src: DamageSource,
    strength: f32,
}

// The sweep around a full strength sword hit.
fn sweep_attack(
    a: &Arena<'_>,
    p: &mut GameEntity,
    weapon: &ItemStack,
    me: &LootEntity,
    s: &SweepHit,
    rng: &mut Rng,
    fx: &mut Vec<Effect>,
) {
    play(
        p.pos,
        "minecraft:entity.player.attack.sweep",
        rng.next_long(),
        fx,
    );
    let ratio = attribute(p, "sweeping_damage_ratio") as f32;
    let damage = 1.0 + ratio * s.base;
    let swept = s.src.with_cause(hit_cause::SWEEP);
    let area = s.target_box.inflate(1.0, 0.25, 1.0);
    for id in (a.near)(&area) {
        if !a.may_touch(id, &[p.id, s.target]) {
            continue;
        }
        // Safe because the entity is ours and is neither the attacker nor the target.
        let Some(other) = (unsafe { a.entities.get_unchecked(id) }) else {
            continue;
        };
        if other.removed
            || !is_living(other)
            || !other.bbox().intersects(&area)
            || p.pos.distance_sqr(other.pos) >= 9.0
            || crate::survival::is_spectator(other)
            || super::allies::allied(a.teams, p, other)
        {
            continue;
        }
        let them = super::loot_of(other);
        let attack = super::melee_attack(&s.src, me);
        let ctx = EnchantContext {
            this: Some(&them),
            attack: Some(&attack),
            origin: Some(other.pos.to_array()),
            ..Default::default()
        };
        let amount = enchant_fx::modify_value("damage", weapon, ctx, damage, rng) * s.strength;
        let before = health_of(other);
        let (hurt, _) = hurt_victim((a.entities, a.tick), (p, me), other, swept, amount, fx);
        if hurt {
            let why = Push::new(Some(p.id), "SWEEP_ATTACK");
            push_back(other, 0.4000000059604645, p.yaw, why);
            let hit = HitParties {
                victim: &them,
                victim_pos: other.pos,
                attack: &attack,
                attacker: Some((p.id, p.pos)),
                direct: Some((p.id, p.pos)),
            };
            for f in enchant_fx::post_attack(&hit, Some(weapon), rng) {
                fx.push(Effect::Enchanted(Box::new(f)));
            }
            let lost = before - health_of(other);
            if lost > 0.0 {
                hurt_entity_trigger(p, other, &s.src, lost);
            }
        }
        publish(a, other);
    }
    let r = f64::from(p.yaw * mth::DEG_TO_RAD);
    let (dx, dz) = (-f64::from(mth::sin(r)), f64::from(mth::cos(r)));
    let at = Vec3::new(p.pos.x + dx, p.pos.y + half_height(p), p.pos.z + dz);
    fx.push(particles(
        "minecraft:sweep_attack",
        at,
        0,
        Vec3::new(dx, 0.0, dz),
        0.0,
    ));
}

/// Critical or magic sparks on a target for the attacker and its trackers.
pub(super) fn sparks(p: &GameEntity, target: i32, action: u8, fx: &mut Vec<Effect>) {
    let pk = Animate { id: target, action };
    crate::survival::send_self(p, &pk);
    fx.push(Effect::Tracking {
        id: p.id,
        packet: crate::survival::encode(&pk),
    });
}

// How a hit that landed looks.
#[derive(Clone, Copy)]
struct Landed {
    target: i32,
    crit: bool,
    sweep: bool,
    full: bool,
    magic: f32,
    seed: i64,
}

// Sounds and sparks of a hit that landed.
fn visuals(p: &GameEntity, l: &Landed, fx: &mut Vec<Effect>) {
    let Landed {
        target,
        crit,
        sweep,
        full,
        magic,
        seed,
    } = *l;
    if crit {
        play(p.pos, "minecraft:entity.player.attack.crit", seed, fx);
        sparks(p, target, 1, fx);
    }
    if !crit && !sweep {
        let name = if full {
            "minecraft:entity.player.attack.strong"
        } else {
            "minecraft:entity.player.attack.weak"
        };
        play(p.pos, name, seed, fx);
    }
    if magic > 0.0 {
        sparks(p, target, 2, fx);
    }
}

/// What the weapon does to the victim after a hit.
pub(super) fn item_attack(
    a: &Arena<'_>,
    p: &mut GameEntity,
    victim: &mut GameEntity,
    (weapon, slot, apply, smashes): (&ItemStack, &'static str, bool, bool),
    (them, attack): (&LootEntity, &LootAttack),
    rng: &mut Rng,
    fx: &mut Vec<Effect>,
) {
    let living = is_living(victim);
    let mut used = false;
    if living {
        if smashes {
            smash(a, p, victim, rng, fx);
        }
        if weapon::weapon(weapon).is_some() {
            used = true;
            if p.is_player() {
                crate::stats::item(p, crate::stats::Kind::Used, weapon.item, 1);
            }
        }
    }
    let hit = HitParties {
        victim: them,
        victim_pos: victim.pos,
        attack,
        attacker: Some((p.id, p.pos)),
        direct: Some((p.id, p.pos)),
    };
    if apply {
        for f in enchant_fx::post_attack(&hit, Some(weapon), rng) {
            fx.push(Effect::Enchanted(Box::new(f)));
        }
    }
    if living && used && !weapon.is_empty() {
        if smashes {
            p.fall_distance = 0.0;
        }
        if let Some(w) = weapon::weapon(weapon) {
            weapon::wear_slot(p, slot, w.damage_per_attack, rng, fx);
        }
    }
}

/// The smash of a falling mace.
pub(super) fn smash(
    a: &Arena<'_>,
    p: &mut GameEntity,
    victim: &mut GameEntity,
    rng: &mut Rng,
    fx: &mut Vec<Effect>,
) {
    p.vel.y = 0.009999999776482582;
    let pos = p.pos;
    if let Some(st) = crate::survival::state(p) {
        let impact = st.impulse_at.filter(|i| i.y <= pos.y).unwrap_or(pos);
        st.impulse_grace = st.impulse_grace.max(40);
        st.impulse_at = Some(impact);
    }
    crate::player_events::tell_motion(p);
    let fall = p.fall_distance;
    if victim.on_ground
        && p.is_player()
        && let Some(st) = crate::survival::state(p)
    {
        st.melee.smash_particles = true;
    }
    let sound = if !victim.on_ground {
        "minecraft:item.mace.smash_air"
    } else if fall > 5.0 {
        "minecraft:item.mace.smash_ground_heavy"
    } else {
        "minecraft:item.mace.smash_ground"
    };
    play(pos, sound, rng.next_long(), fx);
    fx.push(Effect::Game(GameOp::LevelEvent {
        event: 2013,
        pos: victim.on_pos(1.0e-5),
        data: 750,
    }));
    let area = victim.bbox().inflate(3.5, 3.5, 3.5);
    for id in (a.near)(&area) {
        if !a.may_touch(id, &[p.id, victim.id]) {
            continue;
        }
        // Safe because the entity is ours and is neither the attacker nor the victim.
        let Some(other) = (unsafe { a.entities.get_unchecked(id) }) else {
            continue;
        };
        let flying = other.player().is_some_and(|s| s.creative) && super::flying(other);
        // Vanilla spares pets of the victim here.
        let pet = super::allies::is_tame(other) && super::allies::owned_by(other, victim);
        if other.removed
            || !is_living(other)
            || crate::survival::is_spectator(other)
            || flying
            || pet
            || !other.bbox().intersects(&area)
            || victim.pos.distance_sqr(other.pos) > 3.5 * 3.5
            || super::allies::allied(a.teams, p, other)
        {
            continue;
        }
        let Some(push) = weapon::smash_push(fall, victim.pos, other) else {
            continue;
        };
        other.vel = other.vel + push;
        if other.is_player() {
            crate::player_events::tell_motion(other);
        } else {
            other.needs_sync = true;
            other.sync_velocity = true;
        }
        publish(a, other);
    }
}

/// Block particles where a player lands after smashing a grounded victim.
pub(crate) fn smash_landing(
    p: &mut GameEntity,
    view: &impl BlockView,
    fall: f64,
    fx: &mut Vec<Effect>,
) {
    let Some(st) = crate::survival::state(p) else {
        return;
    };
    if fall <= 0.0 || !std::mem::take(&mut st.melee.smash_particles) {
        return;
    }
    let on = p.on_pos(0.2);
    let state = view.block(on[0], on[1], on[2]);
    let at = Vec3::new(
        f64::from(on[0]) + 0.5,
        f64::from(on[1]) + 1.0,
        f64::from(on[2]) + 0.5,
    );
    let packet = LevelParticles {
        particle: Particle::named("minecraft:block", ParticleOptions::BlockState(state as i32)),
        override_limiter: false,
        always_show: false,
        x: at.x,
        y: at.y,
        z: at.z,
        x_dist: 0.3,
        y_dist: 0.3,
        z_dist: 0.3,
        x_max_speed: 0.15,
        y_max_speed: 0.15,
        z_max_speed: 0.15,
        count: (50.0 * fall).clamp(0.0, 200.0) as i32,
        randomization: 0,
    };
    fx.push(Effect::Sound {
        pos: at,
        packet: crate::survival::encode(&packet),
    });
}

/// Effects of a weapon after any attack.
pub(super) fn post_piercing(
    p: &GameEntity,
    weapon: &ItemStack,
    me: &LootEntity,
    rng: &mut Rng,
    fx: &mut Vec<Effect>,
) {
    let Some(weapon) = weapon::lunging(p, weapon) else {
        return;
    };
    for f in enchant_fx::entity_effects("post_piercing_attack", &weapon, "mainhand", me, p.pos, rng)
    {
        fx.push(Effect::Enchanted(Box::new(f)));
    }
}

/// Fires player_hurt_entity for a hit that cost the victim health.
pub(crate) fn hurt_entity_trigger(
    p: &mut GameEntity,
    victim: &GameEntity,
    src: &DamageSource,
    lost: f32,
) {
    use crate::advancements::{Arg, DmgF, EntF, Event};
    if !crate::advancements::listens(p, "minecraft:player_hurt_entity") {
        return;
    }
    let player = EntF::of(p);
    let args = vec![
        ("entity", Arg::Entity(EntF::of(victim))),
        (
            "damage",
            Arg::Dmg(DmgF {
                dealt: f64::from(lost),
                taken: f64::from(lost),
                kind: src.type_name().to_owned(),
                source: Some(p.id),
                direct: Some(p.id),
                source_f: Some(player.clone()),
                direct_f: Some(player),
                ..Default::default()
            }),
        ),
    ];
    crate::advancements::push(
        p,
        Event {
            trigger: "minecraft:player_hurt_entity",
            args,
        },
    );
}
