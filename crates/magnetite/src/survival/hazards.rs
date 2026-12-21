// Falls, fire, lava, drowning, suffocation, the void and harmful blocks.

use super::damage::{hurt_simple, mode_of};
use super::{effects, food, is_dead, set_flag_bit, state};
use crate::advancements::{Arg, LocF};
use crate::deeds::Tired;
use crate::dimension::{PortalKind, portal_kind};
use crate::game::GameEntity;
use crate::host::flag;
use magnetite_block::ticking::in_tag;
use magnetite_command::GameMode;
use magnetite_data::blocks::{self, Fluid};
use magnetite_entity::entity_events::{EffectCause, cause};
use magnetite_entity::{Aabb, BlockView, DamageSource, Effect, Fall, Vec3, hangs_at};

// What a fall of a player does where it ends.
fn land(e: &mut GameEntity, view: &impl BlockView, distance: f64, tick: u64, fx: &mut Vec<Effect>) {
    if let Some(fall) = e.fall_on(view, distance, fx) {
        let hurt = take_fall(e, view, fall, tick, fx);
        e.leave_honey(view, fall, hurt, fx);
    }
}

/// A fall hurts a player and its riders. True when it hurt the player.
pub(crate) fn take_fall(
    e: &mut GameEntity,
    view: &impl BlockView,
    mut fall: Fall,
    tick: u64,
    fx: &mut Vec<Effect>,
) -> bool {
    // A player that may fly takes none unless a plugin asks for it.
    let may_fly = e.player().is_some_and(|p| {
        p.host.flags.load(std::sync::atomic::Ordering::Relaxed) & flag::ALLOW_FLIGHT != 0
    });
    if may_fly && !crate::plugin_player::flying_fall_damage(e) {
        return false;
    }
    let y = e.pos.y;
    let distance = fall.landing.distance;
    if distance >= 2.0 {
        let cm = (distance * 100.0).round() as i32;
        crate::stats::custom(e, "minecraft:fall_one_cm", cm);
    }
    // A wind charge launch only counts the fall below where it started.
    fall.landing.distance = match state(e) {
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
    e.pass_fall(fall, fx);
    let mult = state(e).map_or(1.0, |s| s.attrs.value("fall_damage_multiplier"));
    let dmg = fall.landing.damage(safe_fall(e), mult);
    if dmg <= 0 {
        return false;
    }
    if let Some(st) = state(e) {
        st.impulse_at = None;
        st.impulse_grace = 0;
    }
    e.hurt_sounds(view, dmg, fx);
    hurt_simple(e, &fall.landing.source(fall.at), dmg as f32, tick, fx);
    true
}

// How far a player falls without harm.
fn safe_fall(e: &mut GameEntity) -> f64 {
    state(e).map_or(3.0, |s| s.attrs.value("safe_fall_distance"))
}

const HONEY: &str = "minecraft:honey_block";

/// A player slides down the side of a honey block. True when it does.
pub(crate) fn slide(e: &mut GameEntity, at: [i32; 3], second: bool, fx: &mut Vec<Effect>) -> bool {
    let fell = state(e).map_or(0.0, |st| st.fell);
    if e.on_ground || fell >= -0.08 || !hangs_at(e.pos, e.size().width, at) {
        return false;
    }
    if second && crate::advancements::listens(e, "minecraft:slide_down_block") {
        crate::advancements::fire(e, "minecraft:slide_down_block", || {
            let place = LocF {
                pos: at,
                state: magnetite_block::state::default_of(HONEY),
                tool: None,
            };
            vec![
                ("blocks", Arg::Str(HONEY.into())),
                ("state", Arg::Loc(place)),
            ]
        });
    }
    e.fall_distance = 0.0;
    if e.rng.next_int(5) == 0 {
        super::play(e, "minecraft:block.honey_block.slide", 1.0, fx);
    }
    if e.rng.next_int(5) == 0 {
        e.broadcast_status(53, fx);
    }
    true
}

// What a falling player passes on the way down.
#[derive(Default)]
struct Passed {
    // Something that starts the fall anew.
    hold: bool,
    water: bool,
}

fn way_down(e: &GameEntity, view: &impl BlockView, quick_portals: bool) -> Passed {
    let mut found = Passed::default();
    let way = e.way();
    way.cells(|c, leg| {
        let s = view.block(c[0], c[1], c[2]);
        if s == 0 {
            return;
        }
        let portal = match portal_kind(s) {
            Some(PortalKind::Nether) => quick_portals,
            Some(_) => true,
            None => false,
        };
        found.hold |= portal || in_tag(s, "minecraft:fall_damage_resetting") && way.passes(leg, c);
        found.water |= blocks::fluid(s) == Fluid::Water && way.meets(leg, &surface(s, c));
    });
    found
}

// The box the fluid of a block fills.
fn surface(s: u32, c: [i32; 3]) -> Aabb {
    let low = Vec3::from_array(c.map(f64::from));
    let high = f64::from(blocks::fluid_own_height(s));
    Aabb::new(low, low + Vec3::new(1.0, high, 1.0))
}

/// Movement driven work, fall distance, exhaustion from moving and jumping.
pub(crate) fn movement(
    e: &mut GameEntity,
    view: &impl BlockView,
    tick: u64,
    quick_portals: bool,
    fx: &mut Vec<Effect>,
) {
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
    st.fell = 0.0;
    (e.old_pos, e.wish) = (last, d);
    e.update_fluids(view);
    super::steps::walked(e, view, d);
    if mode == GameMode::Spectator {
        e.fall_distance = 0.0;
        crate::advancements::track_fall(e);
        return;
    }
    let creative_flying = e.player().is_some_and(|p| {
        p.host.flags.load(std::sync::atomic::Ordering::Relaxed) & flag::FLYING != 0
    });
    if creative_flying {
        e.fall_distance = 0.0;
        crate::advancements::track_fall(e);
        return;
    }
    if was_ground && !on_ground && d.y > 0.0 {
        crate::stats::custom(e, "minecraft:jump", 1);
        let (amount, why) = if sprinting {
            (0.2, Tired::JumpSprint)
        } else {
            (0.05, Tired::Jump)
        };
        food::add_exhaustion(e, amount, why);
    }
    // Slow falling, levitation and climbing cancel the fall.
    let climbing = !on_ground && super::steps::climbs(e, view);
    if effects::has_effect(e, "slow_falling") || effects::has_effect(e, "levitation") || climbing {
        e.fall_distance = 0.0;
    }
    if !e.in_water && d.y < 0.0 {
        let passed = way_down(e, view, quick_portals);
        if passed.hold {
            e.fall_distance = 0.0;
        }
        e.fall_distance -= d.y;
        if passed.water {
            e.fall_distance = 0.0;
        }
    }
    if e.in_lava && d != Vec3::ZERO {
        e.fall_distance *= 0.5;
    }
    if let Some(st) = state(e) {
        st.fell = d.y;
    }
    if on_ground && e.fall_distance > 0.0 {
        let (fall, safe) = (e.fall_distance, safe_fall(e));
        crate::combat::smash_landing(e, view, fall, fx);
        e.kick_up_dust(view, fall, safe, fx);
    }
    let landed = on_ground.then(|| e.count_landing(e.fall_distance, tick));
    if (e.in_water || climbing)
        && let Some(st) = state(e)
        && st.impulse_grace == 0
    {
        st.impulse_at = None;
    }
    crate::gameevents::player_moved(e, view, d, landed, fx);
    if let Some(dist) = landed {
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

// Ticks a player stands in fire before it catches on.
const CATCHES_AFTER: i32 = 20;

fn ignite(e: &mut GameEntity, seconds: f32) {
    if mode_of(e) == GameMode::Spectator {
        return;
    }
    if let Some(st) = state(e) {
        // Whole ticks scaled up by the burning time.
        let burn = st.attrs.value("burning_time");
        let ticks = (f64::from((seconds * 20.0).floor() as i32) * burn).ceil() as i32;
        st.fire_ticks = st.fire_ticks.max(ticks);
    }
    thaw(e);
}

/// Fire and lava warm everyone who touches them. The last cold leaves with a hiss.
pub(crate) fn warm(e: &mut GameEntity, fx: &mut Vec<Effect>) {
    let before = frozen(e);
    if e.is_player() {
        thaw(e);
    } else if e.mob().is_some() {
        e.thaw();
    }
    if before > 0 && frozen(e) <= 0 {
        e.hiss_out(fx);
    }
}

// Ticks of cold on a player or mob.
fn frozen(e: &GameEntity) -> i32 {
    match (e.player(), e.mob()) {
        (Some(p), _) => p.survival.frozen_ticks,
        (_, Some(_)) => e.ticks_frozen(),
        _ => 0,
    }
}

// Fire takes all cold away unless a plugin holds it.
fn thaw(e: &mut GameEntity) {
    if !crate::plugin_player::freeze_locked(e)
        && let Some(st) = state(e)
    {
        st.frozen_ticks = 0;
    }
}

/// Sets the player on fire for a number of seconds.
pub(crate) fn ignite_for_seconds(e: &mut GameEntity, seconds: f32) {
    ignite(e, seconds);
}

// Sets the player on fire from a block through the combust event. False when a plugin stops it.
fn ignite_from(e: &mut GameEntity, seconds: f32, block: [i32; 3], ask: bool) -> bool {
    let seconds = if ask {
        use magnetite_entity::entity_events::{Burner, Who, combust};
        match combust(Who::of(e), seconds, Burner::Block(block)) {
            Some(s) => s,
            None => return false,
        }
    } else {
        seconds
    };
    ignite(e, seconds);
    true
}

/// Lets fire work on a player that stands in it. It catches on after a second.
pub(crate) fn touch_fire(e: &mut GameEntity, at: [i32; 3], tick: u64) {
    if mode_of(e) == GameMode::Spectator {
        return;
    }
    let longer = 1 + e.rng.next_int(2);
    let Some(st) = state(e) else {
        return;
    };
    // Several burning blocks count once.
    if st.fire_touched == Some(tick) {
        return;
    }
    if !recent(st.fire_touched, tick) && st.fire_ticks <= 0 {
        st.fire_ticks = -CATCHES_AFTER;
    }
    st.fire_touched = Some(tick);
    st.fire_ticks += if st.fire_ticks < 0 { 1 } else { longer };
    if st.fire_ticks >= 0
        && !ignite_from(e, 8.0, at, true)
        && let Some(st) = state(e)
    {
        st.fire_ticks -= 1;
    }
}

// True when the player stood in fire in this tick or the one before.
fn recent(touched: Option<u64>, tick: u64) -> bool {
    touched.is_some_and(|t| t + 1 >= tick)
}

/// Sets a player in lava on fire. Only one that does not burn yet asks plugins.
pub(crate) fn touch_lava(e: &mut GameEntity, at: [i32; 3]) {
    if let Some(burns) = state(e).map(|st| st.fire_ticks > 0) {
        ignite_from(e, 15.0, at, !burns);
    }
}

// Armor in the freeze immune wearables tag.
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

fn freezing(e: &mut GameEntity, in_powder: bool, tick: u64, fx: &mut Vec<Effect>) {
    use magnetite_entity::mob::frost::TICKS_TO_FREEZE;
    let effect = effects::has_effect(e, "freezing");
    let burning = state(e).is_some_and(|st| st.fire_ticks > 0);
    let can = !freeze_immune(e) && mode_of(e) != GameMode::Spectator && !burning;
    // The ticks stay where a plugin left them.
    let locked = crate::plugin_player::freeze_locked(e);
    let power = effects::effect_of(e, "freezing").map_or(0, |f| f.amplifier);
    let frosts = effect && !magnetite_entity::body_hooks::effect(e, "minecraft:freezing", power);
    let Some(st) = state(e) else {
        return;
    };
    if !locked {
        // The freezing effect and powder snow each add a tick.
        let gain = i32::from(frosts && can) + i32::from(in_powder && can);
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

// Slows a freezing player by its share of a full freeze.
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

// Burns a player down by one tick and hurts once every second.
fn burn_down(e: &mut GameEntity, tick: u64, fx: &mut Vec<Effect>) {
    let Some(st) = state(e) else {
        return;
    };
    let left = st.fire_ticks;
    if left <= 0 {
        // A player away from fire has a second again.
        if !recent(st.fire_touched, tick) {
            st.fire_ticks = -CATCHES_AFTER;
        }
        return;
    }
    if left % 20 == 0 && !e.in_lava {
        hurt_simple(e, &DamageSource::named("on_fire"), 1.0, tick, fx);
    }
    if let Some(st) = state(e).filter(|st| st.fire_ticks > 0) {
        st.fire_ticks -= 1;
    }
}

/// Environment work, void, lava, fire, drowning, suffocation and harmful blocks.
pub(crate) fn environment(
    e: &mut GameEntity,
    view: &impl BlockView,
    tick: u64,
    rained_on: bool,
    fx: &mut Vec<Effect>,
) {
    // Blocks say each tick whether the player stands in powder snow.
    let powder = state(e).is_some_and(|st| {
        st.in_powder = std::mem::take(&mut st.snowed);
        st.in_powder
    });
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
    let walled = e.in_wall(view, crate::host_level::suffocating);
    if let Some(st) = state(e) {
        st.walled = walled;
    }
    if walled {
        hurt_simple(e, &DamageSource::named("in_wall"), 1.0, tick, fx);
    }
    // Fire and lava.
    e.update_fluids(view);
    burn_down(e, tick, fx);
    if e.in_lava {
        let at = e.lava_contact(view);
        warm(e, fx);
        touch_lava(e, at);
        let lava = DamageSource::named("lava").by_block(at);
        hurt_simple(e, &lava, 4.0, tick, fx);
    } else if e.in_water || rained_on {
        crate::vehicles::put_out(e, fx);
    }
    let burning = state(e).is_some_and(|s| s.fire_ticks > 0);
    let shown = crate::plugin_player::shows_fire(e, burning);
    set_flag_bit(e, 0, shown);
    // Drowning and air supply.
    drowning(e, view, tick, fx);
    if !e.eyes_in_water(view) && super::equip::wears(e, "minecraft:turtle_helmet") {
        turtle_breath(e, tick, fx);
    }
    if is_dead(e) {
        return;
    }
    freezing(e, powder, tick, fx);
}

// Sets the air of a player.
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
    // Creative and spectator abilities make the player invulnerable.
    let invulnerable = matches!(mode_of(e), GameMode::Creative | GameMode::Spectator);
    let breathing =
        effects::has_effect(e, "water_breathing") || effects::has_effect(e, "conduit_power");
    let nautilus = effects::has_effect(e, "breath_of_the_nautilus");
    // Bubbles give air.
    let in_water = e.under_water(view);
    let bonus = state(e).map_or(0.0, |s| s.attrs.value("oxygen_bonus"));
    let can_drown = in_water && !invulnerable && !breathing && !nautilus;
    // Respiration adds oxygen bonus.
    let keep = can_drown && bonus > 0.0 && e.rng.next_double() >= 1.0 / (bonus + 1.0);
    let id = e.id;
    // Plugins may raise or lower the air a player refills to.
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

// A turtle helmet stores water breathing while the head is dry.
fn turtle_breath(e: &mut GameEntity, tick: u64, fx: &mut Vec<Effect>) {
    if let Some(mut breath) = effects::ActiveEffect::named("water_breathing", 0, 200) {
        breath.visible = false;
        let why = EffectCause::of(cause::TURTLE_HELMET);
        effects::add_effect(e, breath, why, tick, fx);
    }
}

#[cfg(test)]
#[path = "hazards_tests.rs"]
mod tests;
