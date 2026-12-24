// Death, death messages, drops and respawn.

use super::damage::Hit;
use super::{CombatEntry, PlayerState, Striker, rules, set_flag_bit, set_meta, state};
use crate::death_events::PlayerEnd;
use crate::game::{Game, GameEntity};
use crate::herds::scare;
use crate::life_events::Respawning;
use magnetite_command::GameMode;
use magnetite_data::entity_data::{entity, living_entity};
use magnetite_entity::enchant_fx::has_component;
use magnetite_entity::{
    Attributes, BLOCKS, DeathCry, Effect, GameOp, Gone, Kill, PLAYERS, Passing, Vec3, entity_rng,
    new_item, sound_packet,
};
use magnetite_protocol::packets::play::{
    EntityEvent, GameEvent, PlayerCombatKill, PlayerPosition, Respawn, SetChunkCacheRadius,
    SetPlayerInventory, SetSimulationDistance, SpawnInfo, SystemChat,
};
use magnetite_protocol::types::{ItemStack, MetaValue, PosMoveRot};
use magnetite_text::{ClickEvent, Component, HoverEvent};

const ANCHOR: &str = "minecraft:respawn_anchor";

/// Loot table of players.
pub(super) const PLAYER_TABLE: &str = "entities/player";

fn fall_message(victim: &Component, entries: &[CombatEntry], knock: usize) -> Component {
    let last = &entries[entries.len() - 1];
    let ke = &entries[knock];
    let is_fall =
        ke.src.is("minecraft:is_fall") || ke.src.is("minecraft:always_most_significant_fall");
    if is_fall {
        // The fall location language key.
        let at = ke.fall_location.unwrap_or("generic");
        return Component::translate(format!("death.fell.accident.{at}"), vec![victim.clone()]);
    }
    let killer = last.causer();
    let assist = ke
        .causer()
        .filter(|a| killer.is_none_or(|k| k.name != a.name));
    if let Some(a) = assist {
        return named_message("death.fell.assist", victim, a);
    }
    match killer {
        Some(k) => named_message("death.fell.finish", victim, k),
        None => Component::translate("death.fell.killer", vec![victim.clone()]),
    }
}

// A message that names who did it.
fn named_message(key: &str, victim: &Component, by: &Striker) -> Component {
    let mut args = vec![victim.clone(), by.name.clone()];
    match &by.weapon {
        Some(w) => {
            args.push(w.clone());
            Component::translate(format!("{key}.item"), args)
        }
        None => Component::translate(key, args),
    }
}

// A bed or anchor that blew up.
fn design_message(id: &str, victim: &Component) -> Component {
    const BUG: &str = "MCPE-28723";
    let link = Component::translate(format!("{id}.link"), vec![]);
    let mut link = magnetite_command::util::bracketed(link);
    let page = format!("https://bugs.mojang.com/browse/{BUG}");
    link.style.click = Some(Box::new(ClickEvent::OpenUrl(page)));
    link.style.hover = Some(Box::new(HoverEvent::Text(Component::text(BUG))));
    Component::translate(format!("{id}.message"), vec![victim.clone(), link])
}

// The hit whose striker takes the credit.
fn credited(entries: &[CombatEntry], tick: u64) -> Option<&CombatEntry> {
    const MEMORY: u64 = 100;
    let recent = || {
        entries
            .iter()
            .rev()
            .filter(move |c| tick.saturating_sub(c.tick) <= MEMORY && c.src.attacker.is_some())
    };
    recent()
        .find(|c| c.src.by_player)
        .or_else(|| recent().find(|c| !c.src.is("minecraft:no_anger")))
}

// The hit that decides a fall message.
pub(crate) fn most_significant_fall(entries: &[CombatEntry]) -> Option<usize> {
    let mut result = None;
    let mut best = 0.0f32;
    let mut alternative = None;
    let mut alt_damage = 0.0f32;
    for (i, en) in entries.iter().enumerate() {
        let fake = en.src.is("minecraft:always_most_significant_fall");
        let fd = if fake { f32::MAX } else { en.fall_distance };
        if (en.src.is("minecraft:is_fall") || fake) && fd > 0.0 && (result.is_none() || fd > best) {
            result = Some(i.saturating_sub(1));
            best = fd;
        }
        // A hit taken in a fall location is the fallback when no fall was long enough.
        if en.fall_location.is_some() && (alternative.is_none() || en.damage > alt_damage) {
            alternative = Some(i);
            alt_damage = en.damage;
        }
    }
    if best > 5.0 && result.is_some() {
        result
    } else {
        (alt_damage > 5.0).then_some(alternative).flatten()
    }
}

/// Death message.
pub(crate) fn death_message(victim: &Component, entries: &[CombatEntry], tick: u64) -> Component {
    let Some(last) = entries.last() else {
        return Component::translate("death.attack.generic", vec![victim.clone()]);
    };
    let info = super::info::damage_info(last.src.kind);
    if info.death_type == "fall_variants"
        && let Some(k) = most_significant_fall(entries)
    {
        return fall_message(victim, entries, k);
    }
    let id = format!("death.attack.{}", info.message_id);
    if info.death_type == "intentional_game_design" {
        return design_message(&id, victim);
    }
    if let Some(a) = &last.attacker {
        return named_message(&id, victim, a);
    }
    // Without a direct attacker a recent attacker still takes credit.
    match credited(entries, tick).and_then(|c| c.causer()) {
        Some(a) => {
            Component::translate(format!("{id}.player"), vec![victim.clone(), a.name.clone()])
        }
        None => Component::translate(id, vec![victim.clone()]),
    }
}

/// Experience a listener of the death event chose for the next life.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct NextLife {
    /// Level and progress stay.
    pub keep: bool,
    /// Points to start with.
    pub points: i32,
    pub level: i32,
    pub total: i32,
}

fn drop_stack(e: &GameEntity, stack: ItemStack, fx: &mut Vec<Effect>) {
    let mut rng = magnetite_entity::entity_rng();
    let f = rng.next_float() * 0.5;
    let angle = rng.next_float() * std::f32::consts::TAU;
    let vel = Vec3::new(-(angle.sin() * f) as f64, 0.2, (angle.cos() * f) as f64);
    let pos = Vec3::new(e.pos.x, e.pos.y + e.eye_height() - 0.3, e.pos.z);
    let item = new_item(0, pos, stack, Some(vel), 40, rng);
    fx.push(Effect::Spawn(Box::new(item)));
}

// What the loot table of players gives.
fn table_drops(e: &mut GameEntity, hit: &Hit, player: i32) -> Vec<ItemStack> {
    use magnetite_entity::loot::{LootContext, LootExtra, kill_attack, killer_gear};
    if !rules::mob_drops() || magnetite_entity::pack_loot_table(PLAYER_TABLE).is_none() {
        return Vec::new();
    }
    let this = crate::combat::loot_of(e);
    let gear = hit.src.attacker.and_then(killer_gear);
    let last = killer_gear(player);
    let mut attack = kill_attack(&hit.src, gear.as_ref());
    attack.player = last.as_ref().map(|g| g.entity.clone());
    let extra = LootExtra {
        luck: last.as_ref().map_or(0.0, |g| g.luck),
        ..Default::default()
    };
    let ctx = LootContext {
        killed_by_player: player >= 0,
        this: Some(&this),
        origin: Some(e.pos.to_array()),
        ..Default::default()
    };
    magnetite_entity::loot::roll_kill_loot(PLAYER_TABLE, &ctx, &extra, &attack, &mut e.rng)
}

/// Kills the player unless a listener saves it. A loud death plays its sound.
pub(crate) fn die(e: &mut GameEntity, hit: &Hit, loud: bool, fx: &mut Vec<Effect>) {
    let id = e.id;
    let mode = e.player().map_or(GameMode::Survival, |p| p.game_mode);
    let victim = crate::names::display_name(None, e);
    let player = crate::plugin_player::killer(e, hit.tick);
    let Some(entries) = state(e).map(|st| st.combat.clone()) else {
        return;
    };
    let credit = (player >= 0)
        .then_some(player)
        .or_else(|| credited(&entries, hit.tick)?.src.attacker);
    let message = death_message(&victim, &entries, hit.tick);
    let keep = mode == GameMode::Spectator || rules::keep_inventory();
    let vanilla_exp = if keep {
        0
    } else {
        state(e).map_or(0, |s| (s.xp_level * 7).min(100))
    };
    // The event gets the items vanilla would drop and decides the final list.
    let mut drops: Vec<ItemStack> = match e.player() {
        Some(p) if !keep => p
            .inventory
            .slots
            .iter()
            .chain(&p.menus.worn_extra)
            .filter(|s| !s.is_empty() && !has_component(s, "prevent_equipment_drop"))
            .cloned()
            .collect(),
        _ => Vec::new(),
    };
    if mode != GameMode::Spectator {
        drops.extend(table_drops(e, hit, player));
    }
    let quiet = super::is_silent(e);
    let body = Passing {
        drops,
        xp: vanilla_exp,
        cry: DeathCry {
            wanted: loud && !quiet,
            sound: Some("minecraft:entity.player.death".to_owned()),
            source: PLAYERS,
            volume: 1.0,
            pitch: super::voice_pitch(e),
        },
        revive: state(e).map_or(20.0, |st| f64::from(st.max_health())),
        saved: false,
    };
    let end = crate::death_events::player(
        id,
        &hit.src,
        PlayerEnd {
            body,
            keep_inventory: keep,
            show: rules::show_death_messages(),
            drop_exp: true,
            message: Some(message),
            screen: None,
            after: None,
            kept: Vec::new(),
            extra: Vec::new(),
        },
    );
    if end.body.saved {
        if let Some(st) = state(e)
            && st.health <= 0.0
        {
            st.health = (end.body.revive as f32).clamp(0.0, st.max_health());
        }
        return;
    }
    scare(e, fx);
    let seed = e.rng.next_long();
    if let Some(packet) = end.body.cry.packet(e.pos, seed) {
        fx.push(Effect::SoundExcept {
            pos: e.pos,
            packet,
            player: id,
        });
        super::damage::pricked(e, &hit.src, fx);
    }
    crate::stats::died(e);
    fx.push(Effect::Game(GameOp::PlayerDied {
        uuid: e.uuid,
        pos: e.pos,
    }));
    if let Some(n) = crate::native_plugins::current() {
        n.death(
            id,
            &super::info::damage_info(hit.src.kind).name,
            hit.src.attacker,
        );
    }
    // The dead player leaves combat and forgets its hits.
    let age = e.age;
    if let Some(st) = state(e) {
        super::recheck_combat(st, age, false);
        st.next_life = end.after;
    }
    if let Some(p) = e.player() {
        let screen = end.screen.as_ref().or(end.message.as_ref());
        p.link.send(&PlayerCombatKill {
            player_id: id,
            message: screen
                .filter(|_| end.show)
                .cloned()
                .unwrap_or_else(|| Component::text("")),
        });
        // The game event tells the client to skip the death screen wait.
        p.link.send(&GameEvent {
            event: 11,
            param: if rules::immediate_respawn() { 1.0 } else { 0.0 },
        });
    }
    let pos = e.pos;
    // The game shows the message to whom the team allows and credits the killer.
    let message = end.message.filter(|_| end.show).map(|message| {
        tracing::info!("{}", magnetite_command::lang::render(&message));
        super::encode(&SystemChat {
            message,
            overlay: false,
        })
    });
    fx.push(Effect::Killed(Box::new(Kill {
        victim: id,
        pos,
        src: hit.src,
        credit,
        drops: true,
        message,
    })));
    if !end.keep_inventory {
        if let Some(p) = e.player_mut() {
            let goes = |i: usize| !end.kept.contains(&i);
            let slots = p.inventory.slots.len();
            for (i, slot) in p.inventory.slots.iter_mut().enumerate() {
                if !slot.is_empty() && goes(i) {
                    *slot = ItemStack::empty();
                    p.host.inventory.lock()[i] = ItemStack::empty();
                }
            }
            for (i, worn) in p.menus.worn_extra.iter_mut().enumerate() {
                if goes(slots + i) {
                    *worn = ItemStack::empty();
                }
            }
        }
        for stack in end.extra {
            crate::containers::give(e, stack);
        }
    }
    for stack in end.body.drops {
        drop_stack(e, stack, fx);
    }
    // The death event carries the experience.
    let mut source = crate::gameevents::source_of(e);
    source.living = true;
    source.xp_reward = vanilla_exp;
    source.xp_drop = if end.drop_exp { end.body.xp } else { 0 };
    source.killer = hit.src.attacker;
    fx.push(Effect::GameEvent(Box::new(
        magnetite_entity::gameevent::Emission::new(
            magnetite_entity::gameevent::GameEvent::EntityDie,
            pos.to_array(),
        )
        .by(Some(source)),
    )));
    fx.push(Effect::Tracking {
        id,
        packet: super::encode(&EntityEvent {
            entity_id: id,
            event: 3,
        }),
    });
    e.dead = true;
    e.vel = Vec3::ZERO;
    e.needs_sync = true;
    set_meta(e, 6, MetaValue::Pose(7));
    set_flag_bit(e, 0, false);
    let dim = e.dim;
    if let Some(st) = state(e) {
        st.dead = true;
        st.death_time = 0;
        st.health = 0.0;
        st.fire_ticks = 0;
        st.frozen_ticks = 0;
        // A bed a plugin kept the player in is free again.
        if let Some(bed) = st.sleeping.take() {
            fx.push(Effect::Game(GameOp::LeaveBed { player: id, bed }));
        }
        st.last_death = Some((
            [
                pos.x.floor() as i32,
                pos.y.floor() as i32,
                pos.z.floor() as i32,
            ],
            dim,
        ));
    }
}

/// True once the body of a dead player is gone.
pub(crate) fn body_gone(e: &GameEntity) -> bool {
    e.player()
        .is_some_and(|p| p.survival.dead && p.survival.death_time >= 20)
}

/// Per tick work while dead.
pub(crate) fn dead_tick(e: &mut GameEntity, _fx: &mut [Effect]) {
    if let Some(st) = state(e) {
        st.death_time += 1;
    }
    e.vel = Vec3::ZERO;
}

/// Spawn info for the login and respawn packets.
pub(crate) fn spawn_info(
    game: &Game,
    mode: GameMode,
    last_death: Option<([i32; 3], u8)>,
) -> SpawnInfo {
    game.spawn_info_here(mode, -1, last_death, 0)
}

fn block_name(game: &Game, pos: [i32; 3]) -> Option<(&'static str, u32)> {
    let cell = game
        .chunks
        .get(&magnetite_world::ChunkPos::new(pos[0] >> 4, pos[2] >> 4))?;
    // Safe because the commit phase runs while no stage holds chunks.
    let chunk = unsafe { cell.get() };
    let s = chunk.block((pos[0] & 15) as usize, pos[1], (pos[2] & 15) as usize);
    Some((magnetite_data::blocks::block_of_state(s)?.name, s))
}

// Starts the next life and returns the points the player begins with.
fn reset_state(st: &mut PlayerState, keep: bool) -> i32 {
    let next = st.next_life.take();
    st.absorption = 0.0;
    st.food = 20;
    st.saturation = 5.0;
    st.exhaustion = 0.0;
    st.food_timer = 0;
    if !keep {
        st.score = 0;
    }
    if !next.map_or(keep, |n| n.keep) {
        st.xp_level = next.map_or(0, |n| n.level);
        st.xp_total = next.map_or(0, |n| n.total);
        st.xp_progress = 0.0;
    }
    st.effects.clear();
    // Bases survive death.
    let old = std::mem::replace(&mut st.attrs, Attributes::player());
    for a in old.all() {
        st.attrs.set_base(a.name, a.base);
    }
    st.health = st.attrs.value("max_health") as f32;
    st.air = 300;
    st.fire_ticks = 0;
    st.frozen_ticks = 0;
    st.invul = 0;
    st.last_hurt = 0.0;
    st.hurt_time = 0;
    st.dead = false;
    st.death_time = 0;
    st.last_pos = None;
    st.fell_from = None;
    st.sleeping = None;
    st.sleep_ticks = 0;
    st.combat.clear();
    st.last_victim = None;
    st.started = false;
    st.self_meta.clear();
    st.equip_sig = [-1; 8];
    st.equip_mods.clear();
    st.mirror = [0; 8];
    next.filter(|n| !n.keep).map_or(0, |n| n.points)
}

/// Respawns a dead player. Nothing happens for living players.
pub(crate) fn respawn_player(game: &mut Game, id: i32) {
    respawn_for(game, id, "DEATH");
}

/// Brings a dead player back and tells plugins the reason.
pub(crate) fn respawn_for(game: &mut Game, id: i32, reason: &'static str) {
    let dim = game.dim_of(id);
    game.with_dim(dim, |g| respawn_from_here(g, id, reason));
}

// Brings back a player who died in the active world.
fn respawn_from_here(game: &mut Game, id: i32, reason: &'static str) {
    if game.entities.get(id).is_some_and(|e| e.dead) {
        game.last_effects(id, true);
        // The body leaves its mount and its riders behind.
        crate::vehicles::part(game, id, Gone::Death);
    }
    if crate::dimension::respawn_elsewhere(game, id, reason) {
        return;
    }
    let from = game.dims.active;
    come_back(game, id, reason, from);
}

/// Puts a dead player from a world at the respawn point of the active one.
pub(crate) fn come_back(game: &mut Game, id: i32, reason: &'static str, from: u8) {
    let Some(e) = game.entities.get_mut(id) else {
        return;
    };
    if !e.dead {
        return;
    }
    let Some(spawn) = e.player().map(|p| p.survival.spawn.clone()) else {
        return;
    };
    let home = game.dims.active;
    let own = spawn.as_ref().and_then(|sp| game.own_spot(sp));
    let invalid = spawn.is_some() && own.is_none();
    let spot = own.unwrap_or_else(|| game.world_spot());
    let block = spawn
        .as_ref()
        .filter(|sp| !invalid && !sp.forced)
        .and_then(|sp| block_name(game, sp.pos));
    let anchor = block.is_some_and(|(n, _)| n == ANCHOR);
    let mut at = Respawning {
        dim: home,
        pos: spot.pos,
        yaw: spot.yaw,
        pitch: spot.pitch,
        bed: block.is_some() && !anchor,
        anchor,
        reason,
    };
    let depleted = spawn
        .as_ref()
        .filter(|sp| !invalid && block_name(game, sp.pos).is_some_and(|b| b.0 == ANCHOR))
        .map(|sp| sp.pos);
    if let Some(moved) = crate::plugin_events::respawn(id, &at) {
        at = moved;
    }
    // An anchor spends one charge when it respawns the player.
    if let Some(sp) = &spawn
        && !sp.forced
        && !invalid
        && let Some((ANCHOR, st)) = block_name(game, sp.pos)
    {
        let charges = magnetite_block::state::int(st, "charges");
        let next = magnetite_block::state::with_int(st, "charges", charges - 1);
        game.set_block_with_light(sp.pos, next);
    }
    if at.dim != home && game.worlds.contains(at.dim) {
        game.silent_move(id, at.dim);
    } else {
        at.dim = home;
    }
    place(game, id, &at, invalid);
    if let Some(anchor) = depleted {
        let name = "minecraft:block.respawn_anchor.deplete";
        let anchor = Vec3::from_array(anchor.map(f64::from));
        let seed = entity_rng().next_long();
        if let Some(p) = sound_packet(name, BLOCKS, anchor, 1.0, 1.0, seed)
            && let Some(v) = game.views.get(&id)
        {
            v.link.send_raw(p);
        }
    }
    if at.dim != from {
        crate::plugin_events::changed_world(id, from);
    }
    crate::life_events::respawned(id, &at);
    game.enter(home);
}

// Takes the arrows out of a player who starts over.
fn drop_arrows(e: &mut GameEntity) {
    let slot = living_entity::DATA_ARROW_COUNT_ID.index;
    set_meta(e, slot, MetaValue::Int(0));
    if let Some(n) = magnetite_entity::body_hooks::arrows(e, 0, 0, true) {
        set_meta(e, slot, MetaValue::Int(n));
    }
}

// Puts a dead player back into the active world.
fn place(game: &mut Game, id: i32, at: &Respawning, invalid: bool) {
    let pos = at.pos;
    let (last_death, mode) = match game.entities.get(id).and_then(|e| e.player()) {
        Some(p) => (p.survival.last_death, p.game_mode),
        None => return,
    };
    let keep = rules::keep_inventory() || mode == magnetite_command::GameMode::Spectator;
    let target = magnetite_world::ChunkPos::of_block(pos[0], pos[2]);
    game.ensure_chunk(target);
    let info = spawn_info(game, mode, last_death);
    let tick = game.tick;
    let Some(e) = game.entities.get_mut(id) else {
        return;
    };
    e.dead = false;
    e.pos = Vec3::from_array(pos);
    e.start_way();
    e.vel = Vec3::ZERO;
    e.fall_distance = 0.0;
    e.yaw = at.yaw;
    e.head_yaw = at.yaw;
    e.pitch = at.pitch;
    e.on_ground = false;
    e.needs_sync = true;
    set_meta(e, entity::DATA_POSE.index, MetaValue::Pose(0));
    set_flag_bit(e, 0, false);
    set_flag_bit(e, 5, false);
    set_flag_bit(e, 6, false);
    super::set_sprinting(e, false);
    let mut health = 20.0;
    let mut points = 0;
    if let Some(st) = state(e) {
        points = reset_state(st, keep);
        st.motion = Default::default();
        health = f64::from(st.health);
    }
    let mut fx = Vec::new();
    if points != 0 {
        super::give_experience_points(e, points, tick, &mut fx);
    }
    // The respawned client entity starts from default data.
    super::resend_self_meta(e);
    let Some(p) = e.player_mut() else {
        return;
    };
    p.next_teleport += 1;
    p.awaiting_teleport = Some(p.next_teleport);
    p.loading = crate::player_events::LOADING_TICKS;
    crate::gameevents::lose_armor(p);
    drop_arrows(e);
    // A vanilla respawn makes a new player entity.
    e.age = 0;
    e.birth.lived = 0;
    crate::advancements::reborn(e);
    let Some(p) = e.player_mut() else {
        return;
    };
    p.stats.tally.renew();
    p.plugin = crate::plugin_player::respawned(&p.plugin);
    let link = p.link.clone();
    let host = p.host.clone();
    let teleport_id = p.next_teleport;
    let inventory = p.inventory.slots.clone();
    host.state.lock()[crate::host::field::HEALTH] = health.to_bits() as i64;
    link.send(&Respawn {
        spawn: info,
        data_to_keep: 0,
    });
    if let Some(v) = game.views.get_mut(&id) {
        v.reset();
    }
    link.send(&host.abilities());
    link.send(&game.spawn_packet());
    link.send(&PlayerPosition {
        teleport_id,
        pos: PosMoveRot {
            x: pos[0],
            y: pos[1],
            z: pos[2],
            yaw: at.yaw,
            pitch: at.pitch,
            ..Default::default()
        },
        relative: 0,
    });
    link.send(&GameEvent {
        event: GameEvent::LEVEL_CHUNKS_LOAD_START,
        param: 0.0,
    });
    let send = crate::host_world_queries::send_of(game.dims.active, game.config.view_distance);
    if let Some(v) = game.views.get_mut(&id) {
        v.set_server_view(send);
    }
    link.send(&SetChunkCacheRadius {
        radius: send.min(host.state.lock()[crate::host::field::VIEW_DISTANCE].max(2) as i32),
    });
    link.send(&SetSimulationDistance {
        distance: game.player_sim_distance(id),
    });
    game.send_level_info(id, &link);
    game.send_permissions(id, &link);
    if invalid {
        link.send(&GameEvent {
            event: 0,
            param: 0.0,
        });
    }
    for (i, item) in inventory.into_iter().enumerate() {
        if !item.is_empty() {
            link.send(&SetPlayerInventory {
                slot: i as i32,
                item,
            });
        }
    }
    game.rehome(id);
    if let Some(e) = game.entities.get_mut(id) {
        if invalid {
            crate::life_events::lose_spawn(e);
        }
        let state = e.pub_state();
        if let Some(p) = game.entities.published(id) {
            p.publish(&state);
        }
    }
    game.apply_effects(fx);
    if game.config.hardcore {
        game.change_game_mode(id, GameMode::Spectator, "HARDCORE_DEATH");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn death_keeps_attribute_bases_but_not_modifiers() {
        let mut st = PlayerState::default();
        st.attrs.set_base("max_health", 40.0);
        let plate = magnetite_entity::Modifier {
            id: "plugin:plate".into(),
            amount: 2.0,
            op: 0,
        };
        st.attrs.add_permanent_modifier("armor", plate);
        reset_state(&mut st, false);
        assert_eq!(st.attrs.base("max_health"), 40.0);
        assert_eq!(st.attrs.value("armor"), 0.0);
        assert!(!st.attrs.is_permanent("armor", "plugin:plate"));
    }
}

#[cfg(test)]
#[path = "death_tests.rs"]
mod death_tests;
