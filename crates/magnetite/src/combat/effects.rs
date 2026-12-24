// Enchantment entity effects carried out in the commit phase.

use crate::deeds::Tired;
use crate::game::{Game, GameEntity};
use magnetite_block::flags;
use magnetite_command::particle::particle_of_json;
use magnetite_command::util::holder_name;
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::enchant_fx::{Fired, level_field};
use magnetite_entity::gameevent::{Emission, GameEvent, Source};
use magnetite_entity::pre_spawn::pre_spawn;
use magnetite_entity::{
    Aabb, BlockView, DamageSource, Effect, EffectApply, EffectSpec, Rng, Vec3, mth, sound_packet,
};
use magnetite_protocol::packets::play::ExplosionBlockParticle;
use serde_json::Value;

/// Java Math round of a float.
pub(crate) fn java_round(x: f32) -> i32 {
    if x.is_nan() {
        return 0;
    }
    (x + 0.5).floor() as i32
}

fn short(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

// A random float between two bounds.
fn between(rng: &mut Rng, min: f32, max: f32) -> f32 {
    rng.next_float() * (max - min) + min
}

// A float provider such as a constant or a uniform range.
fn float_provider(v: Option<&Value>, rng: &mut Rng) -> f32 {
    match v {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0) as f32,
        Some(Value::Object(o)) => {
            let f = |k: &str| o.get(k).and_then(Value::as_f64).unwrap_or(0.0) as f32;
            match o.get("type").and_then(Value::as_str).map_or("", short) {
                "constant" => f("value"),
                "uniform" => between(rng, f("min_inclusive"), f("max_exclusive")),
                "clamped" => float_provider(o.get("source"), rng)
                    .max(f("min_inclusive"))
                    .min(f("max_inclusive")),
                "trapezoid" => {
                    let (min, max, plateau) = (f("min"), f("max"), f("plateau"));
                    let range = max - min;
                    let width = (range - plateau) / 2.0;
                    min + rng.next_float() * (range - width) + rng.next_float() * width
                }
                _ => 0.0,
            }
        }
        _ => 0.0,
    }
}

fn names(kind: &str, v: Option<&Value>) -> Vec<String> {
    v.map(|v| magnetite_entity::loot::holder_set(kind, v))
        .unwrap_or_default()
}

/// Carries out an entity effect that fired.
pub(crate) fn apply(game: &mut Game, f: Fired) {
    let seed = game
        .entities
        .get_mut(f.target)
        .map_or(game.tick, |e| e.rng.next_long() as u64);
    let mut rng = Rng::new(seed);
    run(game, &f.effect, &f, &mut rng);
}

fn run(game: &mut Game, effect: &Value, f: &Fired, rng: &mut Rng) {
    let lv = |k: &str| level_field(effect, k, f.level);
    match effect.get("type").and_then(Value::as_str).map_or("", short) {
        "all_of" => {
            for e in effect
                .get("effects")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                run(game, e, f, rng);
            }
        }
        "apply_mob_effect" => mob_effect(game, effect, f, rng),
        "ignite" => {
            let seconds = lv("duration");
            if let Some(seconds) = combust_by(game, f.target, f.owner, seconds) {
                ignite(game, f.target, seconds);
            }
        }
        "damage_entity" => {
            let amount = between(rng, lv("min_damage"), lv("max_damage"));
            let kind = effect
                .get("damage_type")
                .and_then(Value::as_str)
                .unwrap_or("minecraft:generic");
            let mut src = DamageSource::named(kind);
            if let Some(o) = f.owner {
                let (pos, player) = game
                    .entities
                    .get(o)
                    .map_or((f.pos, false), |e| (e.pos, e.is_player()));
                src = src.caused_by(o, pos, player);
            }
            game.hurt_entity(f.target, src, amount);
        }
        "change_item_damage" => {
            let (Some(owner), Some(slot)) = (f.owner, f.slot) else {
                return;
            };
            let amount = lv("amount") as i32;
            let mut fx = Vec::new();
            if let Some(e) = game.entities.get_mut(owner) {
                super::weapon::wear_slot(e, slot, amount, rng, &mut fx);
            }
            game.apply_effects(fx);
        }
        "apply_exhaustion" => {
            if let Some(e) = game.entities.get_mut(f.target) {
                crate::survival::add_exhaustion(e, lv("amount"), Tired::Enchantment);
            }
        }
        "apply_impulse" => impulse(game, effect, f),
        "play_sound" => sound(game, effect, f, rng),
        "spawn_particles" => particles(game, effect, f, rng),
        "replace_disk" => replace_disk(game, effect, f, rng),
        "replace_block" | "set_block_properties" => replace_block(game, effect, f, rng),
        "explode" => explode(game, effect, f),
        "summon_entity" => summon(game, effect, f, rng),
        "run_function" => {
            if let Some(func) = effect.get("function").and_then(Value::as_str) {
                game.run_entity_command(f.target, &format!("function {func}"));
            }
        }
        _ => {}
    }
}

// Summons one of the entities. Lightning strikes in the name of the player behind it.
fn summon(game: &mut Game, effect: &Value, f: &Fired, rng: &mut Rng) {
    let kinds = names("entity_type", effect.get("entity"));
    if kinds.is_empty() {
        return;
    }
    let pick = &kinds[rng.next_int(kinds.len() as i32) as usize];
    let bolt = pick == "minecraft:lightning_bolt";
    let trident = magnetite_data::registries::ITEM.name(f.item as u32) == Some("minecraft:trident");
    let reason = if bolt && trident {
        SpawnReason::Trident
    } else {
        SpawnReason::Enchantment
    };
    let at = f.pos.to_array();
    if !pre_spawn(pick, at.map(|v| v.floor() as i32), reason, None).allowed() {
        return;
    }
    let Some(id) = game.spawn_kind(pick, at, reason) else {
        return;
    };
    let caller = f.owner.filter(|o| game.views.contains_key(o));
    let (yaw, pitch) = game
        .entities
        .get(f.target)
        .map_or((0.0, 0.0), |e| (e.yaw, e.pitch));
    let mut fx = Vec::new();
    if let Some(e) = game.entities.get_mut(id) {
        e.first_voice(&mut fx);
        (e.yaw, e.pitch) = (yaw, pitch);
        if let Some(t) = e.thing_mut().filter(|_| bolt && caller.is_some()) {
            t.owner = caller;
            t.owner_is_player = true;
        }
    }
    game.apply_effects(fx);
    if effect.get("join_team").and_then(Value::as_bool) == Some(true) {
        join_team(game, id, f.target);
    }
}

// Puts an entity on the team of another one.
fn join_team(game: &mut Game, id: i32, leader: i32) {
    let holder = |id: i32| game.command_target(id).map(|t| holder_name(&t));
    let (Some(one), Some(leader)) = (holder(id), holder(leader)) else {
        return;
    };
    let board = &mut game.world.cmd.scoreboard;
    let team = board.team_of(&leader).map(|t| t.name.clone());
    if let Some(team) = team {
        board.join_team(&one, &team);
    }
}

// A random effect of the set for a random time.
fn mob_effect(game: &mut Game, effect: &Value, f: &Fired, rng: &mut Rng) {
    let alive = game
        .entities
        .get(f.target)
        .is_some_and(super::attack::is_living);
    let list = names("mob_effect", effect.get("to_apply"));
    if !alive || list.is_empty() {
        return;
    }
    let pick = &list[rng.next_int(list.len() as i32) as usize];
    let Some(id) = magnetite_data::registries::MOB_EFFECT.id(pick) else {
        return;
    };
    let lv = |k: &str| level_field(effect, k, f.level);
    let ticks = java_round(between(rng, lv("min_duration"), lv("max_duration")) * 20.0);
    let amplifier = java_round(between(rng, lv("min_amplifier"), lv("max_amplifier"))).max(0);
    crate::vehicles::potions::apply_effect(
        game,
        EffectApply {
            target: f.target,
            spec: EffectSpec {
                effect: id as i32,
                amplifier,
                duration: ticks,
                ambient: false,
                visible: true,
                icon: true,
                hidden: None,
            },
            scale: 1.0,
            source: f.owner,
            origin: None,
            cause: magnetite_entity::entity_events::cause::ATTACK,
        },
    );
}

// The combust event of the ignite enchantment effect. None when cancelled.
fn combust_by(game: &mut Game, target: i32, owner: Option<i32>, seconds: f32) -> Option<f32> {
    use magnetite_entity::entity_events::{Burner, Who, combust, listening_combust};
    if !listening_combust() {
        return Some(seconds);
    }
    let victim = Who::of(game.entities.get(target)?);
    let by = match owner.and_then(|o| game.entities.get(o)) {
        Some(o) => Burner::Entity(Who::of(o)),
        None => Burner::Nothing,
    };
    combust(victim, seconds, by)
}

/// Sets an entity on fire for some seconds.
pub(crate) fn ignite(game: &mut Game, target: i32, seconds: f32) {
    let Some(e) = game.entities.get_mut(target) else {
        return;
    };
    if e.mob().is_some() {
        e.ignite(mth::floor(f64::from(seconds * 20.0)));
        return;
    }
    if e.stand_ignite(mth::floor(f64::from(seconds * 20.0))) {
        return;
    }
    if let Some(burns) = e.burn_ticks() {
        let ticks = mth::floor(f64::from(seconds * 20.0));
        e.set_burn(ticks.max(burns));
        return;
    }
    crate::vehicles::potions::ignite(game, target, seconds);
}

/// Adds the tick of fire of a lightning strike.
pub(crate) fn singe(game: &mut Game, target: i32) {
    let Some(e) = game.entities.get_mut(target) else {
        return;
    };
    if let Some(st) = crate::survival::state(e) {
        st.fire_ticks += 1;
        if st.fire_ticks == 0 {
            crate::survival::hazards::ignite_for_seconds(e, 8.0);
        }
    } else {
        e.singe();
    }
}

// A push along the entity's facing.
fn impulse(game: &mut Game, effect: &Value, f: &Fired) {
    let vec = |k: &str| {
        let a = effect.get(k).and_then(Value::as_array);
        let c = |i: usize| {
            a.and_then(|a| a.get(i))
                .and_then(Value::as_f64)
                .unwrap_or(0.0)
        };
        Vec3::new(c(0), c(1), c(2))
    };
    let (dir, scale) = (vec("direction"), vec("coordinate_scale"));
    let magnitude = f64::from(level_field(effect, "magnitude", f.level));
    let Some(e) = game.entities.get_mut(f.target) else {
        return;
    };
    let (yaw, pitch) = (
        f64::from(e.yaw * mth::DEG_TO_RAD),
        f64::from(e.pitch * mth::DEG_TO_RAD),
    );
    let (ys, yc, ps, pc) = (yaw.sin(), yaw.cos(), pitch.sin(), pitch.cos());
    let y1 = dir.y * pc - dir.z * ps;
    let z1 = dir.y * ps + dir.z * pc;
    let turned = Vec3::new(dir.x * yc - z1 * ys, y1, dir.x * ys + z1 * yc);
    let push = Vec3::new(turned.x * scale.x, turned.y * scale.y, turned.z * scale.z) * magnitude;
    e.vel = e.vel + push;
    if e.is_player() {
        crate::player_events::tell_motion(e);
        if let Some(st) = crate::survival::state(e) {
            st.impulse_grace = st.impulse_grace.max(10);
        }
    } else {
        e.sync_velocity = true;
        e.needs_sync = true;
    }
}

fn silent(e: &GameEntity) -> bool {
    matches!(
        e.meta
            .get(magnetite_data::entity_data::entity::DATA_SILENT.index),
        Some(magnetite_protocol::types::MetaValue::Boolean(true))
    )
}

// A sound picked by level.
fn sound(game: &mut Game, effect: &Value, f: &Fired, rng: &mut Rng) {
    let Some(e) = game.entities.get(f.target) else {
        return;
    };
    if silent(e) {
        return;
    }
    let source = if e.is_player() {
        magnetite_entity::PLAYERS
    } else {
        5
    };
    let list: Vec<&str> = match effect.get("sound") {
        Some(Value::String(s)) => vec![s.as_str()],
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|v| {
                v.as_str()
                    .or_else(|| v.get("sound_id").and_then(Value::as_str))
            })
            .collect(),
        Some(Value::Object(o)) => o
            .get("sound_id")
            .and_then(Value::as_str)
            .into_iter()
            .collect(),
        _ => Vec::new(),
    };
    if list.is_empty() {
        return;
    }
    let name = list[(f.level - 1).clamp(0, list.len() as i32 - 1) as usize];
    let volume = float_provider(effect.get("volume"), rng);
    let pitch = float_provider(effect.get("pitch"), rng);
    if let Some(packet) = sound_packet(name, source, f.pos, volume, pitch, rng.next_long()) {
        game.apply_effects(vec![Effect::Sound { pos: f.pos, packet }]);
    }
}

// A weighted particle of the blocks an explosion reaches.
fn block_particle(v: &Value) -> Option<ExplosionBlockParticle> {
    let info = v.get("data").unwrap_or(v);
    let num = |k: &str| info.get(k).and_then(Value::as_f64).unwrap_or(1.0) as f32;
    Some(ExplosionBlockParticle {
        particle: particle_of_json(info.get("particle")?)?,
        scaling: num("scaling"),
        speed: num("speed"),
        weight: v.get("weight").and_then(Value::as_i64).unwrap_or(1) as i32,
    })
}

// One particle around the entity.
fn particles(game: &mut Game, effect: &Value, f: &Fired, rng: &mut Rng) {
    let Some(particle) = effect.get("particle").and_then(particle_of_json) else {
        return;
    };
    let Some(e) = game.entities.get(f.target) else {
        return;
    };
    let b = e.bbox();
    let (w, h) = ((b.max.x - b.min.x) as f32, (b.max.y - b.min.y) as f32);
    let moved = crate::deeds::movement(e);
    let coord = |src: Option<&Value>, pos: f64, center: f64, span: f32, rng: &mut Rng| {
        let src = src.and_then(Value::as_object);
        let kind = src
            .and_then(|s| s.get("type"))
            .and_then(Value::as_str)
            .unwrap_or("entity_position");
        let num = |k: &str, d: f64| {
            src.and_then(|s| s.get(k))
                .and_then(Value::as_f64)
                .unwrap_or(d)
        };
        let scaled = f64::from(span) * num("scale", 1.0);
        let base = if kind == "in_bounding_box" {
            center + (rng.next_double() - 0.5) * scaled
        } else {
            pos
        };
        base + num("offset", 0.0)
    };
    let velocity = |src: Option<&Value>, movement: f64, rng: &mut Rng| {
        let scale = src
            .and_then(|s| s.get("movement_scale"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        movement * scale + f64::from(float_provider(src.and_then(|s| s.get("base")), rng))
    };
    let (hp, vp) = (
        effect.get("horizontal_position"),
        effect.get("vertical_position"),
    );
    let x = coord(hp, f.pos.x, f.pos.x, w, rng);
    let y = coord(vp, f.pos.y, f.pos.y + f64::from(h / 2.0), h, rng);
    let z = coord(hp, f.pos.z, f.pos.z, w, rng);
    let (hv, vv) = (
        effect.get("horizontal_velocity"),
        effect.get("vertical_velocity"),
    );
    let dx = velocity(hv, moved.x, rng);
    let dy = velocity(vv, moved.y, rng);
    let dz = velocity(hv, moved.z, rng);
    let speed = float_provider(effect.get("speed"), rng);
    let (at, spread) = (Vec3::new(x, y, z), Vec3::new(dx, dy, dz));
    let fx = super::attack::show_particles(particle, at, 0, spread, speed);
    game.apply_effects(vec![fx]);
}

// A block state from an enchantment block state provider or a plain state.
fn state_of(v: Option<&Value>, rng: &mut Rng) -> Option<u32> {
    let o = v?.as_object()?;
    if let Some(inner) = o.get("state") {
        return state_of(Some(inner), rng);
    }
    if let Some(list) = o.get("entries").and_then(Value::as_array) {
        let total: i64 = list
            .iter()
            .map(|e| e.get("weight").and_then(Value::as_i64).unwrap_or(1))
            .sum();
        let mut pick = i64::from(rng.next_int(total.max(1) as i32));
        for e in list {
            pick -= e.get("weight").and_then(Value::as_i64).unwrap_or(1);
            if pick < 0 {
                return state_of(e.get("data"), rng);
            }
        }
        return None;
    }
    let name = o
        .get("Name")
        .or_else(|| o.get("id"))
        .or_else(|| o.get("name"))
        .and_then(Value::as_str)?;
    let block = magnetite_data::blocks::by_name(name)?;
    let props: Vec<(String, String)> = o
        .get("Properties")
        .or_else(|| o.get("properties"))
        .and_then(Value::as_object)
        .map(|p| {
            p.iter()
                .map(|(k, v)| {
                    let s = v.as_str().map_or_else(|| v.to_string(), str::to_owned);
                    (k.clone(), s)
                })
                .collect()
        })
        .unwrap_or_default();
    let refs: Vec<(&str, &str)> = props
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    block.state_with(&refs)
}

fn offset_of(v: Option<&Value>) -> [i32; 3] {
    let a = v.and_then(Value::as_array);
    let c = |i: usize| {
        a.and_then(|a| a.get(i))
            .and_then(Value::as_i64)
            .unwrap_or(0) as i32
    };
    [c(0), c(1), c(2)]
}

// True when no living entity stands in a block.
fn unobstructed(game: &mut Game, pos: [i32; 3]) -> bool {
    let cell = Aabb::new(
        Vec3::new(pos[0] as f64, pos[1] as f64, pos[2] as f64),
        Vec3::new(
            pos[0] as f64 + 1.0,
            pos[1] as f64 + 1.0,
            pos[2] as f64 + 1.0,
        ),
    );
    !game.ids_in(&cell).into_iter().any(|id| {
        game.entities.get(id).is_some_and(|e| {
            super::attack::is_living(e)
                && !crate::survival::is_spectator(e)
                && e.bbox().intersects(&cell)
        })
    })
}

// A worldgen block predicate at a block.
fn block_test(game: &mut Game, p: Option<&Value>, pos: [i32; 3], depth: u32) -> bool {
    let Some(p) = p else {
        return true;
    };
    if depth > 16 {
        return false;
    }
    let off = offset_of(p.get("offset"));
    let at = [pos[0] + off[0], pos[1] + off[1], pos[2] + off[2]];
    let state = crate::explosion::Reader(&game.chunks).block(at[0], at[1], at[2]);
    let list = |k: &str| {
        p.get(k)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    match p.get("type").and_then(Value::as_str).map_or("", short) {
        "all_of" => list("predicates")
            .iter()
            .all(|q| block_test(game, Some(q), pos, depth + 1)),
        "any_of" => list("predicates")
            .iter()
            .any(|q| block_test(game, Some(q), pos, depth + 1)),
        "not" => !block_test(game, p.get("predicate"), pos, depth + 1),
        "true" => true,
        "matching_blocks" => names("block", p.get("blocks"))
            .iter()
            .any(|b| magnetite_block::state::is(state, b)),
        "matching_block_tag" => p.get("tag").and_then(Value::as_str).is_some_and(|t| {
            names(
                "block",
                Some(&Value::String(format!("#{}", t.trim_start_matches('#')))),
            )
            .iter()
            .any(|b| magnetite_block::state::is(state, b))
        }),
        "matching_fluids" => {
            let fluids = names("fluid", p.get("fluids"));
            let water =
                magnetite_data::blocks::fluid(state) == magnetite_data::blocks::Fluid::Water;
            let lava = magnetite_data::blocks::fluid(state) == magnetite_data::blocks::Fluid::Lava;
            let kind = fluids.iter().any(|f| match short(f) {
                "water" => water,
                "lava" => lava,
                "empty" => !water && !lava,
                _ => false,
            });
            let wants = p
                .get("state")
                .map(magnetite_worldgen::feature::block_states::fluid_wants)
                .unwrap_or_default();
            kind && magnetite_worldgen::feature::block_states::fluid_matches(state, &wants)
        }
        "replaceable" => magnetite_block::state::is_replaceable(state),
        "solid" => magnetite_data::blocks::is_solid(state),
        "unobstructed" => unobstructed(game, at),
        _ => false,
    }
}

// Places a block and tells listeners.
fn place(game: &mut Game, effect: &Value, f: &Fired, pos: [i32; 3], state: u32, forms: bool) {
    let event = effect
        .get("trigger_game_event")
        .and_then(Value::as_str)
        .and_then(|n| GameEvent::from_name(short(n)));
    let placed = if forms {
        game.form_block(f.target, pos, state)
    } else {
        game.with_level(|lvl| magnetite_block::set_block(lvl, pos, state, flags::ALL))
    };
    if placed && let Some(ev) = event {
        let at = [
            pos[0] as f64 + 0.5,
            pos[1] as f64 + 0.5,
            pos[2] as f64 + 0.5,
        ];
        game.queue_game_event(Emission::new(ev, at).by(Some(Source::by_id(f.target))));
    }
}

// Blocks in a disk around the entity.
fn replace_disk(game: &mut Game, effect: &Value, f: &Fired, rng: &mut Rng) {
    let mob = game.ent(f.target).is_some_and(|e| e.mob().is_some());
    if mob && !game.world_info().rules.is_none_or(|r| r.mob_griefing) {
        return;
    }
    let off = offset_of(effect.get("offset"));
    let center = [
        mth::floor(f.pos.x) + off[0],
        mth::floor(f.pos.y) + off[1],
        mth::floor(f.pos.z) + off[2],
    ];
    let dist = level_field(effect, "radius", f.level) as i32;
    let height = level_field(effect, "height", f.level) as i32;
    let top = (height - 1).min(0);
    for z in -dist..=dist {
        for y in 0..=top {
            for x in -dist..=dist {
                let pos = [center[0] + x, center[1] + y, center[2] + z];
                let dx = pos[0] as f64 + 0.5 - f.pos.x;
                let dz = pos[2] as f64 + 0.5 - f.pos.z;
                if dx * dx + dz * dz >= f64::from(dist * dist) {
                    continue;
                }
                if !block_test(game, effect.get("predicate"), pos, 0) {
                    continue;
                }
                if let Some(state) = state_of(effect.get("block_state"), rng) {
                    place(game, effect, f, pos, state, true);
                }
            }
        }
    }
}

// One block at the entity.
fn replace_block(game: &mut Game, effect: &Value, f: &Fired, rng: &mut Rng) {
    let off = offset_of(effect.get("offset"));
    let pos = [
        mth::floor(f.pos.x) + off[0],
        mth::floor(f.pos.y) + off[1],
        mth::floor(f.pos.z) + off[2],
    ];
    if let Some(props) = effect.get("properties").and_then(Value::as_object) {
        let old = crate::explosion::Reader(&game.chunks).block(pos[0], pos[1], pos[2]);
        let mut new = old;
        for (k, v) in props {
            if magnetite_block::state::has(new, k) {
                let s = v.as_str().map_or_else(|| v.to_string(), str::to_owned);
                new = magnetite_block::state::with(new, k, &s);
            }
        }
        if new != old {
            place(game, effect, f, pos, new, false);
        }
        return;
    }
    if block_test(game, effect.get("predicate"), pos, 0)
        && let Some(state) = state_of(effect.get("block_state"), rng)
    {
        place(game, effect, f, pos, state, true);
    }
}

// Block ids of a block holder set.
fn block_ids(v: &Value) -> Vec<u32> {
    names("block", Some(v))
        .iter()
        .filter_map(|n| magnetite_data::blocks::by_name(n))
        .map(|b| magnetite_block::state::block_id(b.default_state))
        .collect()
}

// An explosion of an enchantment like wind burst.
fn explode(game: &mut Game, effect: &Value, f: &Fired) {
    use magnetite_entity::ExplosionInteraction as I;
    let off = effect.get("offset").and_then(Value::as_array);
    let c = |i: usize| {
        off.and_then(|a| a.get(i))
            .and_then(Value::as_f64)
            .unwrap_or(0.0)
    };
    let pos = f.pos + Vec3::new(c(0), c(1), c(2));
    let radius = level_field(effect, "radius", f.level).max(0.0);
    let knockback = effect
        .get("knockback_multiplier")
        .map(|_| level_field(effect, "knockback_multiplier", f.level));
    let particle = |k: &str| effect.get(k).and_then(particle_of_json);
    let blocks = effect.get("block_particles").and_then(Value::as_array);
    let sound = effect
        .get("sound")
        .and_then(|s| {
            s.as_str()
                .or_else(|| s.get("sound_id").and_then(Value::as_str))
        })
        .and_then(magnetite_entity::sound_id)
        .unwrap_or(0);
    let to_user = effect
        .get("attribute_to_user")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let owner = to_user.then_some(f.target);
    let user = game.entities.get(f.target).map(|e| (e.pos, e.is_player()));
    // A damage source by the user or by the position alone.
    let damage = effect
        .get("damage_type")
        .and_then(Value::as_str)
        .map(|t| match (owner, user) {
            (Some(o), Some((at, player))) => {
                DamageSource::explosion(DamageSource::kind_of(t), Some(o), player, at)
            }
            _ => DamageSource::explosion(DamageSource::kind_of(t), None, false, pos),
        });
    let interaction = match effect
        .get("block_interaction")
        .and_then(Value::as_str)
        .unwrap_or("none")
    {
        "block" => I::Block,
        "mob" => I::Mob,
        "tnt" => I::Tnt,
        "trigger" => I::Trigger,
        _ => I::None,
    };
    game.wind_burst(crate::wind::Burst {
        pos,
        source: owner.unwrap_or(-1),
        owner,
        breeze: false,
        size: None,
        custom: Some(crate::wind::BurstSpec {
            radius,
            knockback,
            sound,
            small: particle("small_particle"),
            large: particle("large_particle"),
            blocks: blocks
                .into_iter()
                .flatten()
                .filter_map(block_particle)
                .collect(),
            damage,
            immune: effect.get("immune_blocks").map(block_ids),
            interaction,
            fire: effect
                .get("create_fire")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        }),
    });
}
