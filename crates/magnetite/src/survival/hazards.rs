// Falls, fire, lava, drowning, suffocation, the void and harmful blocks.

use super::damage::{hurt_simple, mode_of};
use super::{effects, food, is_dead, set_flag_bit, state};
use crate::game::GameEntity;
use crate::host::flag;
use magnetite_block::state as bstate;
use magnetite_command::GameMode;
use magnetite_data::blocks::{self, Fluid};
use magnetite_entity::{Aabb, BlockView, DamageSource, Effect, Vec3, mth, sound_packet};

fn sneaking(e: &GameEntity) -> bool {
    e.player().is_some_and(|p| {
        p.host.flags.load(std::sync::atomic::Ordering::Relaxed) & flag::SNEAKING != 0
    })
}

fn play(e: &GameEntity, name: &str, fx: &mut Vec<Effect>) {
    if let Some(packet) = sound_packet(
        name,
        magnetite_entity::PLAYERS,
        e.pos,
        1.0,
        1.0,
        e.id as i64 ^ 77,
    ) {
        fx.push(Effect::Sound { pos: e.pos, packet });
    }
}

/// Fall damage for a landing, vanilla causeFallDamage with the attribute values.
fn land(e: &mut GameEntity, view: &impl BlockView, distance: f64, tick: u64, fx: &mut Vec<Effect>) {
    crate::combat::smash_landing(e, view, distance, fx);
    // Like Player causeFallDamage, a player that may fly takes none unless a plugin asks for it.
    let may_fly = e.player().is_some_and(|p| {
        p.host.flags.load(std::sync::atomic::Ordering::Relaxed) & flag::ALLOW_FLIGHT != 0
    });
    if may_fly && !crate::plugin_player::flying_fall_damage(e) {
        return;
    }
    let y = e.pos.y;
    // A wind charge launch only counts the fall below where it started, like causeFallDamage.
    let distance = match state(e) {
        Some(st) if st.impulse_at.is_some() => {
            let d = distance.min(st.impulse_at.map_or(0.0, |p| p.y) - y);
            if d <= 0.0 || st.impulse_grace == 0 {
                st.impulse_at = None;
                st.impulse_grace = 0;
            }
            d
        }
        _ => distance,
    };
    let p = e.on_pos(0.2);
    let factor = magnetite_block::ticking::effects::fall_multiplier(
        view.block(p[0], p[1], p[2]),
        sneaking(e),
    );
    let (safe, mult) = state(e).map_or((3.0, 1.0), |s| {
        (
            s.attrs.value("safe_fall_distance"),
            s.attrs.value("fall_damage_multiplier"),
        )
    });
    let bonus =
        magnetite_block::ticking::effects::fall_distance_bonus(view.block(p[0], p[1], p[2]));
    let power = distance + bonus + 1.0e-6 - safe;
    let dmg = (power * factor as f64 * mult).floor() as i32;
    if dmg > 0 {
        if let Some(st) = state(e) {
            st.impulse_at = None;
            st.impulse_grace = 0;
        }
        let sound = if dmg > 4 {
            "minecraft:entity.generic.big_fall"
        } else {
            "minecraft:entity.generic.small_fall"
        };
        play(e, sound, fx);
        hurt_simple(e, &DamageSource::fall(), dmg as f32, tick, fx);
    }
}

// A player sliding down the side of a honey block earns slide_down_block.
fn honey_slide(e: &mut GameEntity, view: &impl BlockView) {
    if !crate::advancements::listens(e, "minecraft:slide_down_block") {
        return;
    }
    let b = e.bbox();
    let half = (b.max.x - b.min.x) / 2.0;
    for x in mth::floor(b.min.x)..=mth::floor(b.max.x) {
        for y in mth::floor(b.min.y)..=mth::floor(b.max.y) {
            for z in mth::floor(b.min.z)..=mth::floor(b.max.z) {
                if bstate::name(view.block(x, y, z)) != "minecraft:honey_block"
                    || e.pos.y > f64::from(y) + 0.9375 - 1.0e-7
                {
                    continue;
                }
                let dist_x = (f64::from(x) + 0.5 - e.pos.x).abs();
                let dist_z = (f64::from(z) + 0.5 - e.pos.z).abs();
                let reach = 0.4375 + half;
                if dist_x + 1.0e-7 > reach || dist_z + 1.0e-7 > reach {
                    crate::advancements::fire(e, "minecraft:slide_down_block", || {
                        vec![(
                            "block",
                            crate::advancements::Arg::Str("minecraft:honey_block".into()),
                        )]
                    });
                    return;
                }
            }
        }
    }
}

/// Movement driven work, fall distance, exhaustion from moving and jumping.
pub(crate) fn movement(e: &mut GameEntity, view: &impl BlockView, tick: u64, fx: &mut Vec<Effect>) {
    let pos = e.pos;
    let on_ground = e.on_ground;
    let sprinting = e.player().is_some_and(|p| p.sprinting);
    let mode = mode_of(e);
    let Some(st) = state(e) else {
        return;
    };
    st.impulse_grace = (st.impulse_grace - 1).max(0);
    let last = st.last_pos.replace(pos).unwrap_or(pos);
    let was_ground = std::mem::replace(&mut st.last_ground, on_ground);
    let d = pos - last;
    st.moved = (d.x.abs(), d.z.abs());
    if d.length_sqr() > 64.0 {
        // A teleport, so nothing counts.
        e.fall_distance = 0.0;
        crate::advancements::fall_abort(e);
        return;
    }
    if mode == GameMode::Spectator {
        e.fall_distance = 0.0;
        crate::advancements::fall_abort(e);
        return;
    }
    crate::stats::moved(e, d.x, d.y, d.z);
    let creative_flying = e.player().is_some_and(|p| {
        p.host.flags.load(std::sync::atomic::Ordering::Relaxed) & flag::FLYING != 0
    });
    if creative_flying {
        e.fall_distance = 0.0;
        crate::advancements::fall_abort(e);
        return;
    }
    // Fluids first, so water cancels the fall like vanilla.
    e.update_fluids(view);
    let hd = d.horizontal_distance_sqr().sqrt();
    if e.in_water {
        food::add_exhaustion(e, 0.01 * hd as f32);
    } else if on_ground && sprinting {
        food::add_exhaustion(e, 0.1 * hd as f32);
    }
    if was_ground && !on_ground && d.y > 0.0 {
        crate::stats::custom(e, "minecraft:jump", 1);
        food::add_exhaustion(e, if sprinting { 0.2 } else { 0.05 });
    }
    // Slow falling, levitation and climbing cancel the fall.
    let climbing = {
        let b = view.block(mth::floor(pos.x), mth::floor(pos.y), mth::floor(pos.z));
        let n = bstate::name(b);
        matches!(
            n,
            "minecraft:ladder"
                | "minecraft:vine"
                | "minecraft:scaffolding"
                | "minecraft:weeping_vines"
                | "minecraft:twisting_vines"
                | "minecraft:weeping_vines_plant"
                | "minecraft:twisting_vines_plant"
                | "minecraft:cave_vines"
                | "minecraft:cave_vines_plant"
        ) && !on_ground
    };
    if effects::has_effect(e, "slow_falling") || effects::has_effect(e, "levitation") || climbing {
        e.fall_distance = 0.0;
    }
    if !e.in_water && d.y < 0.0 {
        e.fall_distance -= d.y as f32 as f64;
    }
    if !on_ground && d.y < -0.08 {
        honey_slide(e, view);
    }
    let landed = on_ground.then_some(e.fall_distance);
    if (e.in_water || climbing)
        && let Some(st) = state(e)
        && st.impulse_grace == 0
    {
        st.impulse_at = None;
    }
    crate::gameevents::player_moved(e, view, d, landed, fx);
    if on_ground {
        let dist = e.fall_distance;
        if dist > 0.0 {
            land(e, view, dist, tick, fx);
        }
        e.fall_distance = 0.0;
        if let Some(st) = state(e)
            && st.impulse_grace == 0
        {
            st.impulse_at = None;
        }
    }
    crate::advancements::track_fall(e);
}

fn ignite(e: &mut GameEntity, seconds: f32) {
    if effects::has_effect(e, "fire_resistance") || mode_of(e) == GameMode::Spectator {
        return;
    }
    if let Some(st) = state(e) {
        // Whole ticks scaled up by the burning time, like igniteForSeconds and igniteForTicks.
        let burn = st.attrs.value("burning_time");
        let ticks = (f64::from((seconds * 20.0).floor() as i32) * burn).ceil() as i32;
        st.fire_ticks = st.fire_ticks.max(ticks);
    }
}

/// Sets the player on fire for a number of seconds, for fire sources outside this module.
pub(crate) fn ignite_for_seconds(e: &mut GameEntity, seconds: f32) {
    ignite(e, seconds);
}

// Sets the player on fire from a block through the combust event, skipped by Paper in lava.
fn ignite_from(e: &mut GameEntity, seconds: f32, block: [i32; 3], ask: bool) {
    if effects::has_effect(e, "fire_resistance") || mode_of(e) == GameMode::Spectator {
        return;
    }
    let seconds = if ask {
        use magnetite_entity::entity_events::{Burner, Who, combust};
        match combust(Who::of(e), seconds, Burner::Block(block)) {
            Some(s) => s,
            None => return,
        }
    } else {
        seconds
    };
    ignite(e, seconds);
}

fn full_block(state: u32) -> bool {
    blocks::collision_boxes(state) == [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]
}

fn eye_in_water(e: &GameEntity, view: &impl BlockView) -> bool {
    let eye = e.pos.y + e.eye_height();
    let (x, y, z) = (mth::floor(e.pos.x), mth::floor(eye), mth::floor(e.pos.z));
    let s = view.block(x, y, z);
    blocks::fluid(s) == Fluid::Water
        && !bstate::is(s, "minecraft:bubble_column")
        && eye < y as f64 + blocks::fluid_own_height(s) as f64
}

fn in_wall(e: &GameEntity, view: &impl BlockView) -> bool {
    let w = 0.6 * 0.8;
    let eye = Vec3::new(e.pos.x, e.pos.y + e.eye_height(), e.pos.z);
    let area = Aabb::new(
        Vec3::new(eye.x - w / 2.0, eye.y - 5.0e-7, eye.z - w / 2.0),
        Vec3::new(eye.x + w / 2.0, eye.y + 5.0e-7, eye.z + w / 2.0),
    );
    for x in mth::floor(area.min.x)..=mth::floor(area.max.x) {
        for y in mth::floor(area.min.y)..=mth::floor(area.max.y) {
            for z in mth::floor(area.min.z)..=mth::floor(area.max.z) {
                let s = view.block(x, y, z);
                if !blocks::is_air_state(s) && blocks::is_solid(s) && full_block(s) {
                    return true;
                }
            }
        }
    }
    false
}

// Armor in the freeze immune wearables tag, like isWearingFreezeImmuneWearables.
fn freeze_immune(e: &GameEntity) -> bool {
    e.player().is_some_and(|p| {
        (36..40).any(|i| {
            let s = &p.inventory.slots[i];
            !s.is_empty()
                && magnetite_block::items::stack::in_tag(
                    "minecraft:item",
                    "minecraft:freeze_immune_wearables",
                    s.item,
                )
        })
    })
}

// Harmful blocks the player overlaps or stands on.
fn contact(e: &mut GameEntity, view: &impl BlockView, tick: u64, fx: &mut Vec<Effect>) {
    let b = e.bbox().deflate(1.0e-5);
    let mut hits: Vec<(&'static str, u32, [i32; 3])> = Vec::new();
    for x in mth::floor(b.min.x)..=mth::floor(b.max.x) {
        for y in mth::floor(b.min.y)..=mth::floor(b.max.y) {
            for z in mth::floor(b.min.z)..=mth::floor(b.max.z) {
                let s = view.block(x, y, z);
                if blocks::is_air_state(s) {
                    continue;
                }
                let n = bstate::name(s);
                if matches!(
                    n,
                    "minecraft:fire"
                        | "minecraft:soul_fire"
                        | "minecraft:cactus"
                        | "minecraft:sweet_berry_bush"
                        | "minecraft:campfire"
                        | "minecraft:soul_campfire"
                        | "minecraft:wither_rose"
                        | "minecraft:powder_snow"
                ) {
                    hits.push((n, s, [x, y, z]));
                }
            }
        }
    }
    let mut powder = false;
    // Cactus, campfire, berry bush and magma use block reactions, so only fire and snow here.
    for (n, _s, at) in hits {
        match n {
            "minecraft:fire" | "minecraft:soul_fire" => ignite_from(e, 8.0, at, true),
            "minecraft:wither_rose" => {
                if super::rules::difficulty() != 0
                    && let Some(w) = effects::ActiveEffect::named("wither", 0, 40)
                {
                    let rose = magnetite_entity::entity_events::EffectCause::of(
                        magnetite_entity::entity_events::cause::WITHER_ROSE,
                    );
                    effects::add_effect(e, w, rose, tick, fx);
                }
            }
            "minecraft:powder_snow" => powder = true,
            _ => {}
        }
    }
    freezing(e, powder, tick, fx);
}

fn freezing(e: &mut GameEntity, in_powder: bool, tick: u64, fx: &mut Vec<Effect>) {
    use magnetite_entity::mob::frost::TICKS_TO_FREEZE;
    let effect = effects::has_effect(e, "freezing");
    let burning = state(e).is_some_and(|st| st.fire_ticks > 0);
    let can = !freeze_immune(e) && mode_of(e) != GameMode::Spectator && !burning;
    // Like Paper freezeLocked, the ticks stay where a plugin left them.
    let locked = crate::plugin_player::freeze_locked(e);
    let Some(st) = state(e) else {
        return;
    };
    if !locked {
        // The freezing effect and powder snow each add a tick, then a warm player thaws by two.
        let gain = i32::from(effect && can) + i32::from(in_powder && can);
        let mut t = st.frozen_ticks;
        if gain > 0 {
            t = (t + gain).min(TICKS_TO_FREEZE);
        }
        if !can || !in_powder && !effect {
            t = (t - 2).max(0);
        }
        st.frozen_ticks = t;
    }
    frost_speed_penalty(e);
    let full = state(e).is_some_and(|st| st.frozen_ticks >= TICKS_TO_FREEZE);
    if tick.is_multiple_of(40) && full && can {
        let damage = if effect { 1.5 } else { 1.0 };
        hurt_simple(e, &DamageSource::named("freeze"), damage, tick, fx);
    }
}

// Slows a freezing player by its share of a full freeze, like updateFrozenEffectMovementSpeedPenalty.
fn frost_speed_penalty(e: &mut GameEntity) {
    use magnetite_entity::mob::frost::{FROST_SPEED_ID, frost_slowdown};
    let Some(st) = state(e) else {
        return;
    };
    if st.frozen_ticks <= 0 {
        st.attrs.remove_modifier("movement_speed", FROST_SPEED_ID);
        return;
    }
    let amount = f64::from(frost_slowdown(st.frozen_ticks));
    if st.attrs.modifier("movement_speed", FROST_SPEED_ID) != Some(amount) {
        st.attrs.add_modifier(
            "movement_speed",
            magnetite_entity::Modifier {
                id: FROST_SPEED_ID.into(),
                amount,
                op: magnetite_entity::ADD_VALUE,
            },
        );
    }
}

/// Environment work, void, lava, fire, drowning, suffocation and harmful blocks.
pub(crate) fn environment(
    e: &mut GameEntity,
    view: &impl BlockView,
    tick: u64,
    raining: bool,
    fx: &mut Vec<Effect>,
) {
    if mode_of(e) == GameMode::Spectator {
        return;
    }
    if magnetite_entity::void_damage::below_world(e.dim, e.pos.y) {
        let amount = magnetite_entity::void_damage::amount(e.dim);
        hurt_simple(e, &DamageSource::out_of_world(), amount, tick, fx);
        if is_dead(e) {
            return;
        }
    }
    // Suffocation inside walls.
    if in_wall(e, view) {
        hurt_simple(e, &DamageSource::named("in_wall"), 1.0, tick, fx);
    }
    // Fire and lava.
    e.update_fluids(view);
    if e.in_lava {
        let burning = state(e).is_some_and(|st| st.fire_ticks > 0);
        let at = [
            mth::floor(e.pos.x),
            mth::floor(e.pos.y),
            mth::floor(e.pos.z),
        ];
        ignite_from(e, 15.0, at, !burning);
        hurt_simple(e, &DamageSource::named("lava"), 4.0, tick, fx);
    } else if (e.in_water || (raining && open_sky(e, view)))
        && let Some(st) = state(e)
    {
        st.fire_ticks = 0;
    }
    let mut burn = false;
    if let Some(st) = state(e)
        && st.fire_ticks > 0
    {
        st.fire_ticks -= 1;
        burn = st.fire_ticks % 20 == 0 && !e.in_lava;
    }
    if burn {
        hurt_simple(e, &DamageSource::named("on_fire"), 1.0, tick, fx);
    }
    let burning = state(e).is_some_and(|s| s.fire_ticks > 0);
    let shown = crate::plugin_player::shows_fire(e, burning);
    set_flag_bit(e, 0, shown);
    // Drowning and air supply.
    drowning(e, view, tick, fx);
    if is_dead(e) {
        return;
    }
    contact(e, view, tick, fx);
}

// Sets the air of a player like Paper setAirSupply, where a cancel keeps the old supply.
fn set_air(e: &mut GameEntity, air: i32) {
    let Some(old) = state(e).map(|st| st.air) else {
        return;
    };
    if old == air {
        return;
    }
    let air = if magnetite_entity::life_events::listening_air() {
        let who = magnetite_entity::entity_events::Who::of(e);
        match magnetite_entity::life_events::air(who, air) {
            Some(a) => a,
            None => return,
        }
    } else {
        air
    };
    if let Some(st) = state(e) {
        st.air = air;
    }
}

fn drowning(e: &mut GameEntity, view: &impl BlockView, tick: u64, fx: &mut Vec<Effect>) {
    // Creative and spectator abilities make the player invulnerable, so it never drowns.
    let invulnerable = matches!(mode_of(e), GameMode::Creative | GameMode::Spectator);
    let breathing =
        effects::has_effect(e, "water_breathing") || effects::has_effect(e, "conduit_power");
    let nautilus = effects::has_effect(e, "breath_of_the_nautilus");
    let in_water = eye_in_water(e, view);
    let bonus = state(e).map_or(0.0, |s| s.attrs.value("oxygen_bonus"));
    let can_drown = in_water && !invulnerable && !breathing && !nautilus;
    // Respiration adds oxygen bonus, which may keep the air for this tick like decreaseAirSupply.
    let keep = can_drown && bonus > 0.0 && e.rng.next_double() >= 1.0 / (bonus + 1.0);
    let id = e.id;
    // Like Paper maxAirTicks, plugins may raise or lower the air a player refills to.
    let max_air = crate::plugin_player::max_air(e);
    let Some(before) = state(e).map(|st| st.air) else {
        return;
    };
    let mut drown = false;
    if can_drown {
        set_air(e, if keep { before } else { before - 1 });
        if state(e).is_some_and(|st| st.air <= -20) {
            set_air(e, 0);
            drown = true;
        }
    } else if before < max_air && (!in_water || !nautilus || breathing) {
        set_air(e, (before + 4).min(max_air));
    }
    if drown {
        // Entity event 67 shows the drowning bubbles to the player and everyone tracking it.
        let event = magnetite_protocol::packets::play::EntityEvent {
            entity_id: id,
            event: 67,
        };
        fx.push(Effect::Tracking {
            id,
            packet: super::encode(&event),
        });
        super::send_self(e, &event);
        hurt_simple(e, &DamageSource::named("drown"), 2.0, tick, fx);
    }
}

// True when nothing solid or liquid stands above the head, so rain falls on the player.
fn open_sky(e: &GameEntity, view: &impl BlockView) -> bool {
    let (x, z) = (mth::floor(e.pos.x), mth::floor(e.pos.z));
    let top = mth::floor(e.pos.y + e.eye_height()) + 1;
    (top..top + 64).all(|y| {
        let s = view.block(x, y, z);
        !blocks::is_solid(s) && blocks::fluid(s) == Fluid::None
    })
}
