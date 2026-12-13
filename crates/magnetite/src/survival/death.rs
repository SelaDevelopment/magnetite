// Death, death messages, drops and respawn.

use super::damage::Hit;
use super::{CombatEntry, PlayerState, rules, set_flag_bit, set_meta, state};
use crate::game::{Game, GameEntity};
use magnetite_command::GameMode;
use magnetite_data::entity_data::entity;
use magnetite_entity::{Attributes, Effect, Vec3, item_info, new_item};
use magnetite_protocol::packets::play::{
    EntityEvent, GameEvent, PlayerCombatKill, PlayerPosition, Respawn, SetChunkCacheRadius,
    SetDefaultSpawnPosition, SetPlayerInventory, SetSimulationDistance, SpawnInfo, SystemChat,
};
use magnetite_protocol::types::{BlockPos, GlobalPos, ItemStack, MetaValue, PosMoveRot};
use magnetite_text::Component;

const OVERWORLD: &str = "minecraft:overworld";

fn fall_message(victim: &Component, entries: &[CombatEntry], knock: usize) -> Component {
    let last = &entries[entries.len() - 1];
    let ke = &entries[knock];
    let is_fall =
        ke.src.is("minecraft:is_fall") || ke.src.is("minecraft:always_most_significant_fall");
    if is_fall {
        // The fall location language key, generic when the hit had none.
        let at = ke.fall_location.unwrap_or("generic");
        return Component::translate(format!("death.fell.accident.{at}"), vec![victim.clone()]);
    }
    let same = |a: &Option<Component>, b: &Option<Component>| a == b;
    if ke.attacker.is_some() && !same(&ke.attacker, &last.attacker) {
        let a = ke.attacker.clone().unwrap_or_else(|| Component::text(""));
        return Component::translate("death.fell.assist", vec![victim.clone(), a]);
    }
    match &last.attacker {
        Some(k) => Component::translate("death.fell.finish", vec![victim.clone(), k.clone()]),
        None => Component::translate("death.fell.killer", vec![victim.clone()]),
    }
}

// Vanilla getMostSignificantFall, the hit that decides a fall message.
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

/// Death message like the vanilla combat tracker.
pub(crate) fn death_message(name: &str, entries: &[CombatEntry]) -> Component {
    let victim = Component::text(name);
    let Some(last) = entries.last() else {
        return Component::translate("death.attack.generic", vec![victim]);
    };
    let info = super::info::damage_info(last.src.kind);
    if info.death_type == "fall_variants"
        && let Some(k) = most_significant_fall(entries)
    {
        return fall_message(&victim, entries, k);
    }
    let id = format!("death.attack.{}", info.message_id);
    if let Some(a) = &last.attacker {
        return Component::translate(id, vec![victim, a.clone()]);
    }
    // Without a direct attacker a recent attacker still takes credit.
    let credit = entries
        .iter()
        .rev()
        .find_map(|c| c.attacker.clone())
        .filter(|_| entries.iter().any(|c| c.attacker.is_some()));
    match credit {
        Some(a) => Component::translate(format!("{id}.player"), vec![victim, a]),
        None => Component::translate(id, vec![victim]),
    }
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

/// Kills the player, sends the death screen and drops loot.
pub(crate) fn die(e: &mut GameEntity, _hit: &Hit, fx: &mut Vec<Effect>) {
    let id = e.id;
    crate::stats::died(e, _hit.attacker.as_ref());
    if _hit.attacker.is_some() {
        crate::advancements::fire(e, "minecraft:entity_killed_player", Vec::new);
    }
    // Native plugin event first, the Java PlayerDeathEvent call goes after it.
    if let Some(n) = crate::native_plugins::current() {
        n.death(
            id,
            &super::info::damage_info(_hit.src.kind).name,
            _hit.src.attacker,
        );
    }
    let mode = e.player().map_or(GameMode::Survival, |p| p.game_mode);
    let (name, entries) = match state(e) {
        Some(st) => (st.name.clone(), st.combat.clone()),
        None => return,
    };
    let message = death_message(&name, &entries);
    // Like ServerPlayer die, the dead player leaves combat and forgets its hits.
    let age = e.age;
    if let Some(st) = state(e) {
        super::recheck_combat(st, age, false);
    }
    let show = rules::show_death_messages();
    let vanilla_exp = if mode == GameMode::Spectator || rules::keep_inventory() {
        0
    } else {
        state(e).map_or(0, |s| (s.xp_level * 7).min(100))
    };
    // Like Paper the event gets the items vanilla would drop and decides the final list.
    let vanilla_drops: Vec<ItemStack> = if mode != GameMode::Spectator && !rules::keep_inventory() {
        e.player().map_or_else(Vec::new, |p| {
            p.inventory
                .slots
                .iter()
                .chain(&p.menus.worn_extra)
                .filter(|s| {
                    !s.is_empty() && item_info::enchantment_level(s, "vanishing_curse") == 0
                })
                .cloned()
                .collect()
        })
    } else {
        Vec::new()
    };
    let verdict = crate::plugin_events::death(
        id,
        &message,
        vanilla_exp,
        rules::keep_inventory(),
        vanilla_drops,
    );
    let show = show && verdict.message.is_some();
    let message = verdict.message.clone().unwrap_or(message);
    if let Some(p) = e.player() {
        p.link.send(&PlayerCombatKill {
            player_id: id,
            message: if show {
                message.clone()
            } else {
                Component::text("")
            },
        });
        // The game event tells the client to skip the death screen wait.
        p.link.send(&GameEvent {
            event: 11,
            param: if rules::immediate_respawn() { 1.0 } else { 0.0 },
        });
    }
    if show {
        fx.push(Effect::Broadcast(super::encode(&SystemChat {
            message,
            overlay: false,
        })));
    }
    let pos = e.pos;
    let keep = verdict.keep_inventory;
    let mut reward = 0;
    if mode != GameMode::Spectator && !keep {
        if let Some(p) = e.player_mut() {
            for (i, slot) in p.inventory.slots.iter_mut().enumerate() {
                if !slot.is_empty() {
                    *slot = ItemStack::empty();
                    p.host.inventory.lock()[i] = ItemStack::empty();
                }
            }
            p.menus.worn_extra = Default::default();
        }
        reward = verdict.exp;
    }
    for stack in verdict.drops {
        drop_stack(e, stack, fx);
    }
    // The death event carries the experience, a sculk catalyst may take it instead.
    let mut source = crate::gameevents::source_of(e);
    source.living = true;
    source.xp_reward = vanilla_exp;
    source.xp_drop = reward;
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
        st.sleeping = None;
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

/// Per tick work while dead, the client waits for the respawn request.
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

// Position to stand on near a bed, like vanilla findStandUpPosition without the facing preference.
fn stand_up(game: &Game, bed: [i32; 3]) -> [f64; 3] {
    let free = |x: i32, y: i32, z: i32| {
        let solid = |p: [i32; 3]| {
            block_name(game, p).is_some_and(|(_, s)| magnetite_data::blocks::is_solid(s))
        };
        let air = |p: [i32; 3]| {
            block_name(game, p).is_some_and(|(_, s)| !magnetite_data::blocks::is_solid(s))
        };
        solid([x, y - 1, z]) && air([x, y, z]) && air([x, y + 1, z])
    };
    for (dx, dz) in [
        (0, 1),
        (0, -1),
        (1, 0),
        (-1, 0),
        (1, 1),
        (1, -1),
        (-1, 1),
        (-1, -1),
    ] {
        if free(bed[0] + dx, bed[1], bed[2] + dz) {
            return [
                (bed[0] + dx) as f64 + 0.5,
                bed[1] as f64,
                (bed[2] + dz) as f64 + 0.5,
            ];
        }
    }
    [
        bed[0] as f64 + 0.5,
        bed[1] as f64 + 0.6,
        bed[2] as f64 + 0.5,
    ]
}

// Where a respawning player appears and whether the saved point was invalid.
pub(crate) fn respawn_position(
    game: &Game,
    id: i32,
    spawn: &Option<super::SpawnPoint>,
) -> ([f64; 3], f32, bool) {
    if let Some((pos, rot)) = game.respawns.get(&id) {
        return (
            [pos[0] as f64 + 0.5, pos[1] as f64, pos[2] as f64 + 0.5],
            rot[0],
            false,
        );
    }
    if let Some(sp) = spawn {
        match block_name(game, sp.pos) {
            Some((n, _)) if n.ends_with("_bed") => {
                return (stand_up(game, sp.pos), sp.angle, false);
            }
            Some(("minecraft:respawn_anchor", s)) => {
                let charged = magnetite_block::state::int(s, "charges") > 0;
                if charged {
                    return (stand_up(game, sp.pos), sp.angle, false);
                }
            }
            _ => {}
        }
        if !sp.forced {
            return (game.spawn, 0.0, true);
        }
    }
    (game.spawn, 0.0, false)
}

fn reset_state(st: &mut PlayerState, keep: bool) {
    let fresh = PlayerState::default();
    let (level, progress, total, score) = (st.xp_level, st.xp_progress, st.xp_total, st.score);
    st.health = fresh.health;
    st.absorption = 0.0;
    st.food = 20;
    st.saturation = 5.0;
    st.exhaustion = 0.0;
    st.food_timer = 0;
    if keep {
        (st.xp_level, st.xp_progress, st.xp_total, st.score) = (level, progress, total, score);
    } else {
        (st.xp_level, st.xp_progress, st.xp_total, st.score) = (0, 0.0, 0, 0);
    }
    st.effects.clear();
    // Bases survive death like vanilla assignBaseValues, modifiers do not.
    let old = std::mem::replace(&mut st.attrs, Attributes::player());
    for a in old.all() {
        st.attrs.set_base(a.name, a.base);
    }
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
    st.started = false;
    st.self_meta.clear();
    st.equip_sig = [-1; 8];
    st.equip_mods.clear();
    st.mirror = [0; 8];
}

/// Respawns a dead player, called in the commit phase. Nothing happens for living players.
pub(crate) fn respawn_player(game: &mut Game, id: i32) {
    if crate::dimension::respawn_elsewhere(game, id) {
        return;
    }
    let Some(e) = game.entities.get_mut(id) else {
        return;
    };
    if !e.dead {
        return;
    }
    let (spawn, last_death, mode) = match e.player() {
        Some(p) => (p.survival.spawn.clone(), p.survival.last_death, p.game_mode),
        None => return,
    };
    let (mut pos, angle, invalid) = respawn_position(game, id, &spawn);
    if let Some(moved) = crate::plugin_events::respawn(id, pos, spawn.is_some() && !invalid) {
        pos = moved;
    }
    // An anchor spends one charge when it respawns the player.
    if let Some(sp) = &spawn
        && !game.respawns.contains_key(&id)
        && !invalid
        && let Some(("minecraft:respawn_anchor", st)) = block_name(game, sp.pos)
    {
        let charges = magnetite_block::state::int(st, "charges");
        let next = magnetite_block::state::with_int(st, "charges", charges - 1);
        game.set_block_with_light(sp.pos, next);
    }
    let keep = rules::keep_inventory();
    let target = magnetite_world::ChunkPos::of_block(pos[0], pos[2]);
    game.ensure_chunk(target);
    let info = spawn_info(game, mode, last_death);
    let world_spawn = game.spawn;
    let Some(e) = game.entities.get_mut(id) else {
        return;
    };
    e.dead = false;
    e.pos = Vec3::from_array(pos);
    e.old_pos = e.pos;
    e.vel = Vec3::ZERO;
    e.fall_distance = 0.0;
    e.yaw = angle;
    e.head_yaw = angle;
    e.pitch = 0.0;
    e.on_ground = false;
    e.needs_sync = true;
    set_meta(e, entity::DATA_POSE.index, MetaValue::Pose(0));
    set_flag_bit(e, 0, false);
    set_flag_bit(e, 5, false);
    set_flag_bit(e, 6, false);
    if let Some(st) = state(e) {
        reset_state(st, keep);
    }
    // The respawned client entity starts from default data, skin layers included.
    super::resend_self_meta(e);
    let Some(p) = e.player_mut() else {
        return;
    };
    p.next_teleport += 1;
    p.awaiting_teleport = Some(p.next_teleport);
    p.sprinting = false;
    // A vanilla respawn makes a new player entity.
    p.plugin = crate::plugin_player::respawned(&p.plugin);
    let link = p.link.clone();
    let host = p.host.clone();
    let teleport_id = p.next_teleport;
    let inventory = p.inventory.slots.clone();
    host.state.lock()[crate::host::field::HEALTH] = 20f64.to_bits() as i64;
    link.send(&Respawn {
        spawn: info,
        data_to_keep: 0,
    });
    if let Some(v) = game.views.get_mut(&id) {
        v.reset();
    }
    link.send(&host.abilities());
    link.send(&SetDefaultSpawnPosition {
        pos: GlobalPos {
            dimension: OVERWORLD.into(),
            pos: BlockPos {
                x: world_spawn[0] as i32,
                y: world_spawn[1] as i32,
                z: world_spawn[2] as i32,
            },
        },
        yaw: 0.0,
        pitch: 0.0,
    });
    link.send(&PlayerPosition {
        teleport_id,
        pos: PosMoveRot {
            x: pos[0],
            y: pos[1],
            z: pos[2],
            yaw: angle,
            pitch: 0.0,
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
    game.send_level_info(&link);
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
        let state = e.pub_state();
        if let Some(p) = game.entities.published(id) {
            p.publish(&state);
        }
    }
    if game.config.hardcore {
        game.set_game_mode(id, GameMode::Spectator);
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
