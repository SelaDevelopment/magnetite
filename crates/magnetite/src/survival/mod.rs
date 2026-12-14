// Health, hunger, experience, damage, death and respawn.

pub(crate) mod consume;
pub(crate) mod damage;
pub(crate) mod death;
pub(crate) mod effects;
pub(crate) mod equip;
pub(crate) mod food;
pub(crate) mod hazards;
pub(crate) mod info;
pub(crate) mod persist;
pub(crate) mod rules;
pub(crate) mod sleep;
pub(crate) mod xp;

pub(crate) mod command;
pub(crate) mod orb;

pub(crate) use consume::consume;
pub(crate) use damage::knockback_from as knockback;
pub(crate) use damage::{Hit, Striker, apply_queued as hurt_queued, hurt};
pub(crate) use death::{respawn_player, respawn_position};
pub(crate) use effects::{ActiveEffect, add_effect, dig_speed_factor};
pub(crate) use equip::attack_damage;
pub(crate) use food::add_exhaustion;
pub(crate) use persist::{load, save};
pub(crate) use sleep::{SleepStatus, global_tick, set_spawn, sleep, wake, wake_up};
pub(crate) use xp::give_experience_points;

use crate::game::GameEntity;
use crate::packets::PlayerCtx;
use magnetite_command::GameMode;
use magnetite_entity::{Attributes, Effect, Vec3};
use magnetite_protocol::packets::play::{SetEntityData, SetExperience, SetHealth};
use magnetite_protocol::types::{DataValue, MetaValue};
use std::sync::Arc;

/// A respawn point set by a bed or anchor.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SpawnPoint {
    /// Block position of the bed or anchor.
    pub pos: [i32; 3],
    /// Angle the player faces on respawn.
    pub angle: f32,
    /// Set by a command, kept even without a bed.
    pub forced: bool,
    /// Dimension index of the block.
    pub dim: u8,
}

/// One recorded hit, for death messages.
#[derive(Debug, Clone)]
pub(crate) struct CombatEntry {
    pub src: magnetite_entity::DamageSource,
    pub attacker: Option<Striker>,
    pub fall_distance: f32,
    pub tick: u64,
    /// Health the hit took.
    pub damage: f32,
    /// Where a fall began, none for no special place.
    pub fall_location: Option<&'static str>,
}

impl CombatEntry {
    /// Who caused the hit, none when only a thing such as an arrow dealt it.
    pub fn causer(&self) -> Option<&Striker> {
        self.attacker.as_ref().filter(|a| a.causer)
    }
}

/// Combat state of a player in its own ticks lived.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct CombatStatus {
    pub last_damage: u32,
    pub start: u32,
    pub end: u32,
    pub in_combat: bool,
    pub taking_damage: bool,
}

/// Ends the combat and forgets the hits once the damage stopped long enough.
pub(crate) fn recheck_combat(st: &mut PlayerState, age: u32, alive: bool) {
    let c = &mut st.tracker;
    let reset = if c.in_combat { 300 } else { 100 };
    if c.taking_damage && (!alive || age.saturating_sub(c.last_damage) > reset) {
        c.taking_damage = false;
        c.in_combat = false;
        c.end = age;
        st.combat.clear();
    }
}

/// Values last sent to the client, to send only changes.
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct Sent {
    pub health: f32,
    pub food: i32,
    pub saturation: f32,
    pub xp: (f32, i32, i32),
}

/// Survival state of one player.
#[derive(Debug)]
pub(crate) struct PlayerState {
    pub health: f32,
    pub absorption: f32,
    pub food: i32,
    pub saturation: f32,
    pub exhaustion: f32,
    pub food_timer: i32,
    pub xp_level: i32,
    pub xp_progress: f32,
    pub xp_total: i32,
    pub score: i32,
    pub effects: Vec<ActiveEffect>,
    pub attrs: Attributes,
    pub air: i32,
    pub fire_ticks: i32,
    pub frozen_ticks: i32,
    pub invul: i32,
    pub last_hurt: f32,
    pub hurt_time: i32,
    pub dead: bool,
    pub death_time: i32,
    pub last_pos: Option<Vec3>,
    pub last_ground: bool,
    pub fell_from: Option<f64>,
    pub spawn: Option<SpawnPoint>,
    pub sleeping: Option<[i32; 3]>,
    pub sleep_ticks: i32,
    /// Block and world of the last death, for the recovery compass.
    pub last_death: Option<([i32; 3], u8)>,
    pub combat: Vec<CombatEntry>,
    /// Whether the player is in combat and since when.
    pub tracker: CombatStatus,
    pub sent: Sent,
    pub started: bool,
    pub self_meta: Vec<u8>,
    pub xp_delay: i32,
    pub mirror: [i64; 8],
    pub name: String,
    /// How the team of the player shows its name.
    pub look: Option<Arc<crate::names::Look>>,
    pub totem_cooldown: i32,
    pub moved: (f64, f64),
    pub last_levelup: i64,
    pub equip_sig: [i32; 8],
    pub equip_mods: Vec<(String, String)>,
    pub warden: crate::gameevents::PlayerSculk,
    /// Where a wind charge launched the player, falls below it only count.
    pub impulse_at: Option<Vec3>,
    /// Ticks the launch rule survives touching the ground.
    pub impulse_grace: i32,
    /// Attack strength and worn enchantment state.
    pub melee: crate::combat::Melee,
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            health: 20.0,
            absorption: 0.0,
            food: 20,
            saturation: 5.0,
            exhaustion: 0.0,
            food_timer: 0,
            xp_level: 0,
            xp_progress: 0.0,
            xp_total: 0,
            score: 0,
            effects: Vec::new(),
            attrs: Attributes::player(),
            air: 300,
            fire_ticks: 0,
            frozen_ticks: 0,
            invul: 0,
            last_hurt: 0.0,
            hurt_time: 0,
            dead: false,
            death_time: 0,
            last_pos: None,
            last_ground: true,
            fell_from: None,
            spawn: None,
            sleeping: None,
            sleep_ticks: 0,
            last_death: None,
            combat: Vec::new(),
            tracker: CombatStatus::default(),
            sent: Sent::default(),
            started: false,
            self_meta: Vec::new(),
            xp_delay: 0,
            mirror: [0; 8],
            name: String::new(),
            look: None,
            totem_cooldown: 0,
            moved: (0.0, 0.0),
            last_levelup: -1000,
            equip_sig: [-1; 8],
            equip_mods: Vec::new(),
            warden: Default::default(),
            impulse_at: None,
            impulse_grace: 0,
            melee: Default::default(),
        }
    }
}

impl PlayerState {
    /// Maximum health from the attributes.
    pub fn max_health(&self) -> f32 {
        self.attrs.value("max_health") as f32
    }

    /// Maximum absorption from the attributes.
    pub fn max_absorption(&self) -> f32 {
        self.attrs.value("max_absorption") as f32
    }
}

/// Survival state of a player entity.
pub(crate) fn state(e: &mut GameEntity) -> Option<&mut PlayerState> {
    e.player_mut().map(|p| &mut p.survival)
}

/// True when the player takes no damage from ordinary sources.
pub(crate) fn is_invulnerable_mode(e: &GameEntity) -> bool {
    e.player()
        .is_some_and(|p| matches!(p.game_mode, GameMode::Creative | GameMode::Spectator))
}

/// True for spectators.
pub(crate) fn is_spectator(e: &GameEntity) -> bool {
    e.player()
        .is_some_and(|p| p.game_mode == GameMode::Spectator)
}

/// True for dead players waiting to respawn.
pub(crate) fn is_dead(e: &GameEntity) -> bool {
    e.player().is_some_and(|p| p.survival.dead)
}

/// Sets a synched value and queues it for the player's own client, which is never tracked.
pub(crate) fn set_meta(e: &mut GameEntity, index: u8, value: MetaValue) {
    if e.meta.get(index) == Some(&value) {
        return;
    }
    e.meta.set(index, value);
    if let Some(st) = state(e)
        && !st.self_meta.contains(&index)
    {
        st.self_meta.push(index);
    }
}

/// Queues every metadata value for the own client, which restarts from defaults on respawn.
pub(crate) fn resend_self_meta(e: &mut GameEntity) {
    let all: Vec<u8> = e.meta.values().iter().map(|v| v.index).collect();
    if let Some(st) = state(e) {
        st.self_meta = all;
    }
}

/// Sets or clears bits of the shared entity flags byte.
pub(crate) fn set_flag_bit(e: &mut GameEntity, bit: u8, on: bool) {
    let cur = match e.meta.get(0) {
        Some(MetaValue::Byte(b)) => *b,
        _ => 0,
    };
    let next = if on {
        cur | (1 << bit)
    } else {
        cur & !(1 << bit)
    };
    set_meta(e, 0, MetaValue::Byte(next));
}

/// Sends queued meta changes to the player's own client.
fn flush_self_meta(e: &mut GameEntity) {
    let id = e.id;
    let Some(st) = state(e) else {
        return;
    };
    if st.self_meta.is_empty() {
        return;
    }
    let idx = std::mem::take(&mut st.self_meta);
    let values: Vec<DataValue> = idx
        .into_iter()
        .filter_map(|i| {
            e.meta.get(i).map(|v| DataValue {
                index: i,
                value: v.clone(),
            })
        })
        .collect();
    if values.is_empty() {
        return;
    }
    if let Some(p) = e.player() {
        p.link.send(&SetEntityData { id, values });
    }
}

/// Handles the respawn and statistics requests.
pub(crate) fn packet(ctx: &mut PlayerCtx<'_, '_, '_>, id: i32, body: &[u8]) {
    use magnetite_data::packets::play::serverbound as sb;
    use magnetite_protocol::packets::play::{ClientCommand, ClientCommandKind};
    if id != sb::CLIENT_COMMAND {
        return;
    }
    let Ok(cmd) = <ClientCommand as magnetite_protocol::Decode>::decode(&mut &body[..]) else {
        return;
    };
    if matches!(cmd.action, ClientCommandKind::PerformRespawn)
        && ctx.player.player().is_some_and(|p| p.travel.won_game)
    {
        crate::dimension::request(crate::dimension::Request::CreditsDone(ctx.id));
        return;
    }
    if matches!(cmd.action, ClientCommandKind::PerformRespawn) && is_dead(ctx.player) {
        ctx.out.effects.push(Effect::Respawn(ctx.id));
    }
    if matches!(cmd.action, ClientCommandKind::RequestStats) {
        crate::stats::send(ctx.player);
    }
}

/// Per tick survival work for one player, after its packets.
pub(crate) fn player_tick(ctx: &mut PlayerCtx<'_, '_, '_>) {
    let tick = ctx.shared.tick;
    if !state(ctx.player).is_some_and(|s| s.started) {
        start(ctx.player);
    }
    adopt_plugin_writes(ctx.player);
    crate::gameevents::player_tick(ctx.player);
    if is_dead(ctx.player) {
        death::dead_tick(ctx.player, &mut ctx.out.effects);
        sync(ctx.player);
        return;
    }
    {
        let view = crate::entities::LeaseView::new(ctx.lease, ctx.shared);
        crate::gameevents::equip_events(ctx.player, &mut ctx.out.effects);
        equip::sync(ctx.player);
        hazards::movement(ctx.player, &view, tick, &mut ctx.out.effects);
        effects::tick(ctx.player, tick, &mut ctx.out.effects);
        hazards::environment(
            ctx.player,
            &view,
            tick,
            ctx.shared.world.raining,
            &mut ctx.out.effects,
        );
        if !is_dead(ctx.player) {
            crate::player_pose::tick(ctx.player, &view);
        }
        crate::combat::player_tick(ctx.player, &view, &mut ctx.out.effects);
        shoulder_sounds(ctx.player, &view, &mut ctx.out.effects);
    }
    if is_dead(ctx.player) {
        sync(ctx.player);
        return;
    }
    food::tick(ctx.player, tick, &mut ctx.out.effects);
    let age = ctx.player.age;
    if age.is_multiple_of(20)
        && let Some(st) = state(ctx.player)
    {
        recheck_combat(st, age, true);
    }
    crate::stats::tick(ctx.player);
    crate::spectate::tick(ctx);
    damage::tick_cooldowns(ctx.player);
    sleep::tick(ctx.player);
    sync(ctx.player);
}

// Parrots riding the shoulders now and then speak or copy a mob nearby.
fn shoulder_sounds(
    e: &mut GameEntity,
    view: &crate::entities::LeaseView<'_, '_>,
    fx: &mut Vec<Effect>,
) {
    use magnetite_entity::Level;
    use magnetite_entity::mob::parrot;
    use magnetite_nbt::Tag;
    let Some(p) = e.player() else {
        return;
    };
    let shoulders = p.plugin.shoulders.clone();
    for tag in shoulders.iter().flatten() {
        let silent = tag.get("Silent").and_then(Tag::as_i64).unwrap_or(0) != 0;
        if tag.is_empty() || silent || e.rng.next_int(200) != 0 {
            continue;
        }
        let id = tag.get("id").and_then(Tag::as_str).unwrap_or("");
        if id.strip_prefix("minecraft:").unwrap_or(id) != "parrot" {
            continue;
        }
        let loud = e.is_alive() && !e.is_silent();
        let (body, pos) = (e.bbox(), e.pos);
        let source = magnetite_entity::PLAYERS;
        let heard = match view.level_rng() {
            Some(r) => {
                parrot::imitate_nearby_mobs(view, loud, body, pos, source, &mut r.borrow_mut(), fx)
            }
            None => parrot::imitate_nearby_mobs(view, loud, body, pos, source, &mut e.rng, fx),
        };
        if heard {
            continue;
        }
        let sound = parrot::parrot_ambient(view.difficulty(), &mut e.rng);
        let pitch = parrot::parrot_pitch(&mut e.rng);
        let seed = e.rng.next_long();
        if let Some(packet) = magnetite_entity::sound_packet(&sound, source, pos, 1.0, pitch, seed)
        {
            fx.push(Effect::Sound { pos, packet });
        }
    }
}

// Fresh clients get the full state once.
fn start(e: &mut GameEntity) {
    let id = e.id;
    let Some(p) = e.player() else {
        return;
    };
    let link = p.link.clone();
    let name = link.profile.name.clone();
    let Some(st) = state(e) else {
        return;
    };
    st.started = true;
    st.name = name.clone();
    damage::remember_name(id, &name);
    link.send(&st.attrs.full_packet(id));
    for fx in &st.effects {
        link.send(&fx.packet(id));
    }
    st.sent = Sent::default();
    st.sent.health = -1.0;
    st.sent.xp.1 = -1;
}

// Plugins write health, food and experience in the shared record, which wins when it changed.
fn adopt_plugin_writes(e: &mut GameEntity) {
    use crate::host::field;
    let Some(p) = e.player_mut() else {
        return;
    };
    let rec = p.host.state.lock();
    let st = &mut p.survival;
    let f = |v: i64| f64::from_bits(v as u64) as f32;
    let cur = [
        rec[field::HEALTH],
        rec[field::FOOD],
        rec[field::SATURATION],
        rec[field::EXHAUSTION],
        rec[field::LEVEL],
        rec[field::EXP],
        rec[field::TOTAL_EXP],
    ];
    if st.mirror[..7] == cur {
        return;
    }
    // Zero everywhere means the mirror was never written.
    if st.mirror == [0; 8] {
        st.mirror[..7].copy_from_slice(&cur);
        return;
    }
    if st.mirror[0] != cur[0] {
        st.health = f(cur[0]).clamp(0.0, st.max_health());
    }
    if st.mirror[1] != cur[1] {
        st.food = cur[1].clamp(0, 20) as i32;
    }
    if st.mirror[2] != cur[2] {
        st.saturation = f(cur[2]).max(0.0);
    }
    if st.mirror[3] != cur[3] {
        st.exhaustion = f(cur[3]).max(0.0);
    }
    if st.mirror[4] != cur[4] {
        st.xp_level = cur[4] as i32;
    }
    if st.mirror[5] != cur[5] {
        st.xp_progress = f(cur[5]).clamp(0.0, 1.0);
    }
    if st.mirror[6] != cur[6] {
        st.xp_total = cur[6] as i32;
    }
}

// Pushes changed values to the client, the entity data and the plugin record.
pub(crate) fn sync(e: &mut GameEntity) {
    use crate::host::field;
    use magnetite_data::entity_data::{entity, living_entity, player};
    crate::scores::read_values(e);
    let (health, absorption, air, frozen) = {
        let Some(st) = state(e) else {
            return;
        };
        st.health = st.health.min(st.max_health());
        (st.health, st.absorption, st.air, st.frozen_ticks)
    };
    set_meta(
        e,
        living_entity::DATA_HEALTH_ID.index,
        MetaValue::Float(health),
    );
    set_meta(
        e,
        player::DATA_PLAYER_ABSORPTION_ID.index,
        MetaValue::Float(absorption),
    );
    set_meta(e, entity::DATA_AIR_SUPPLY_ID.index, MetaValue::Int(air));
    set_meta(e, entity::DATA_TICKS_FROZEN.index, MetaValue::Int(frozen));
    let id = e.id;
    // The client sees health on the plugin scale.
    let scale = crate::plugin_player::health_scale(e);
    let Some(p) = e.player_mut() else {
        return;
    };
    let st = &mut p.survival;
    if let Some(pk) = st.attrs.dirty_packet(id) {
        p.link.send(&pk);
    }
    let now = Sent {
        health: st.health,
        food: st.food,
        saturation: st.saturation,
        xp: (st.xp_progress, st.xp_level, st.xp_total),
    };
    if (now.health, now.food, now.saturation) != (st.sent.health, st.sent.food, st.sent.saturation)
    {
        p.link.send(&SetHealth {
            health: scale.map_or(now.health, |s| {
                (f64::from(now.health) * s / f64::from(st.max_health())) as f32
            }),
            food: now.food,
            saturation: now.saturation,
        });
    }
    if now.xp != st.sent.xp {
        p.link.send(&SetExperience {
            progress: now.xp.0,
            level: now.xp.1,
            total: now.xp.2,
        });
    }
    // The first sync after a start only remembers the level.
    let level_change = (st.started && st.sent.xp.1 >= 0 && st.sent.xp.1 != now.xp.1)
        .then_some((st.sent.xp.1, now.xp.1));
    st.sent = now;
    let g = |v: f32| (v as f64).to_bits() as i64;
    let rec = [
        g(st.health),
        st.food as i64,
        g(st.saturation),
        g(st.exhaustion),
        st.xp_level as i64,
        g(st.xp_progress),
        st.xp_total as i64,
    ];
    let max = st.max_health();
    if st.mirror[..7] != rec || st.mirror[7] != g(max) {
        st.mirror[..7].copy_from_slice(&rec);
        st.mirror[7] = g(max);
        let mut r = p.host.state.lock();
        r[field::HEALTH] = rec[0];
        r[field::MAX_HEALTH] = g(max);
        r[field::FOOD] = rec[1];
        r[field::SATURATION] = rec[2];
        r[field::EXHAUSTION] = rec[3];
        r[field::LEVEL] = rec[4];
        r[field::EXP] = rec[5];
        r[field::TOTAL_EXP] = rec[6];
    }
    flush_self_meta(e);
    // Fired once the record holds the new level, so listeners read it.
    if let Some((old, new)) = level_change {
        crate::player_events::level_change(id, old, new);
    }
}

/// Sends a packet to the player's own client.
pub(crate) fn send_self<P: magnetite_protocol::Packet>(e: &GameEntity, p: &P) {
    if let Some(sim) = e.player() {
        sim.link.send(p);
    }
}

/// Encoded packet bytes for effects.
pub(crate) fn encode<P: magnetite_protocol::Packet>(p: &P) -> Arc<Vec<u8>> {
    Arc::new(p.to_bytes())
}
