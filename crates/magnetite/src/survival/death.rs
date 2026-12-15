// Death, death messages, drops and respawn.

use super::damage::Hit;
use super::{CombatEntry, PlayerState, Striker, rules, set_flag_bit, set_meta, state};
use crate::game::{Game, GameEntity};
use crate::life_events::Respawning;
use magnetite_command::GameMode;
use magnetite_data::entity_data::{entity, living_entity};
use magnetite_entity::{Attributes, Effect, GameOp, Kill, Vec3, item_info, new_item};
use magnetite_protocol::packets::play::{
    EntityEvent, GameEvent, PlayerCombatKill, PlayerPosition, Respawn, SetChunkCacheRadius,
    SetDefaultSpawnPosition, SetPlayerInventory, SetSimulationDistance, SpawnInfo, SystemChat,
};
use magnetite_protocol::types::{BlockPos, GlobalPos, ItemStack, MetaValue, PosMoveRot};
use magnetite_text::{ClickEvent, Component, HoverEvent};

const OVERWORLD: &str = "minecraft:overworld";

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

/// Kills the player, sends the death screen and drops loot.
pub(crate) fn die(e: &mut GameEntity, hit: &Hit, fx: &mut Vec<Effect>) {
    let id = e.id;
    crate::stats::died(e);
    fx.push(Effect::Game(GameOp::PlayerDied {
        uuid: e.uuid,
        pos: e.pos,
    }));
    // Native plugin event first.
    if let Some(n) = crate::native_plugins::current() {
        n.death(
            id,
            &super::info::damage_info(hit.src.kind).name,
            hit.src.attacker,
        );
    }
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
    // The dead player leaves combat and forgets its hits.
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
    // The event gets the items vanilla would drop and decides the final list.
    let mut vanilla_drops: Vec<ItemStack> =
        if mode != GameMode::Spectator && !rules::keep_inventory() {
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
    if mode != GameMode::Spectator {
        vanilla_drops.extend(table_drops(e, hit, player));
    }
    let verdict = crate::plugin_events::death(
        id,
        &hit.src,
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
    let pos = e.pos;
    // The game shows the message to whom the team allows and credits the killer.
    let message = show.then(|| {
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
    // The death event carries the experience.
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

// Position to stand on near a bed.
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

// Whether a player fits at a block and the one above.
fn roomy(game: &Game, [x, y, z]: [i32; 3]) -> bool {
    use magnetite_data::blocks::{Fluid, fluid, is_solid};
    [y, y + 1].into_iter().all(|y| {
        block_name(game, [x, y, z]).is_none_or(|(_, s)| !is_solid(s) && fluid(s) == Fluid::None)
    })
}

// Where a respawning player appears and whether the saved point was invalid.
pub(crate) fn respawn_position(
    game: &Game,
    spawn: &Option<super::SpawnPoint>,
) -> ([f64; 3], f32, bool) {
    if let Some(sp) = spawn {
        // The point lies in a world the player does not respawn in.
        if sp.dim != game.dims.active {
            return (game.spawn, 0.0, true);
        }
        match block_name(game, sp.pos) {
            Some((n, _)) if n.ends_with("_bed") => {
                return (stand_up(game, sp.pos), sp.angle, false);
            }
            Some(("minecraft:respawn_anchor", s)) => {
                let charged = magnetite_block::state::int(s, "charges") > 0;
                if charged || sp.forced {
                    return (stand_up(game, sp.pos), sp.angle, false);
                }
            }
            _ => {}
        }
        if sp.forced && roomy(game, sp.pos) {
            let [x, y, z] = sp.pos.map(f64::from);
            return ([x + 0.5, y + 0.1, z + 0.5], sp.angle, false);
        }
        return (game.spawn, 0.0, true);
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
    // Bases survive death.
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

/// Respawns a dead player. Nothing happens for living players.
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
    let Some(spawn) = e.player().map(|p| p.survival.spawn.clone()) else {
        return;
    };
    let (pos, angle, invalid) = respawn_position(game, &spawn);
    let home = game.dims.active;
    let block = spawn
        .as_ref()
        .filter(|sp| !invalid && !sp.forced)
        .and_then(|sp| block_name(game, sp.pos));
    let anchor = block.is_some_and(|(n, _)| n == "minecraft:respawn_anchor");
    let mut at = Respawning {
        dim: home,
        pos,
        yaw: angle,
        pitch: 0.0,
        bed: block.is_some() && !anchor,
        anchor,
        reason: "DEATH",
    };
    if let Some(moved) = crate::plugin_events::respawn(id, &at) {
        at = moved;
    }
    // An anchor spends one charge when it respawns the player.
    if let Some(sp) = &spawn
        && !sp.forced
        && !invalid
        && let Some(("minecraft:respawn_anchor", st)) = block_name(game, sp.pos)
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
    crate::life_events::respawned(id, &at);
    game.enter(home);
}

// Takes the arrows out of a player who starts over.
fn drop_arrows(e: &mut GameEntity) {
    let slot = living_entity::DATA_ARROW_COUNT_ID.index;
    let stuck = match e.meta.get(slot) {
        Some(MetaValue::Int(n)) => *n,
        _ => 0,
    };
    if stuck > 0
        && let Some(n) = magnetite_entity::body_hooks::arrows(e, stuck, 0, true)
    {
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
    e.yaw = at.yaw;
    e.head_yaw = at.yaw;
    e.pitch = at.pitch;
    e.on_ground = false;
    e.needs_sync = true;
    set_meta(e, entity::DATA_POSE.index, MetaValue::Pose(0));
    set_flag_bit(e, 0, false);
    set_flag_bit(e, 5, false);
    set_flag_bit(e, 6, false);
    if let Some(st) = state(e) {
        reset_state(st, keep);
    }
    // The respawned client entity starts from default data.
    super::resend_self_meta(e);
    let Some(p) = e.player_mut() else {
        return;
    };
    p.next_teleport += 1;
    p.awaiting_teleport = Some(p.next_teleport);
    p.loading = crate::player_events::LOADING_TICKS;
    p.sprinting = false;
    drop_arrows(e);
    let Some(p) = e.player_mut() else {
        return;
    };
    // A vanilla respawn makes a new player entity.
    p.stats.tally.renew();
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
        if invalid {
            crate::life_events::lose_spawn(e);
        }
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
