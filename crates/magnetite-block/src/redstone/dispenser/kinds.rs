// The dispense behaviour types.

use super::super::consumers;
use super::super::container::Cont;
use super::super::hopper::{insert, insert_into_entity};
use super::{
    Outcome, consume_with_remainder, dir_yaw, dispense_listening, dispense_position, drop_one,
    facing, gate, gate_for, hurt_tool, item_of, pass, pass_entity, shoot, step_vec, target_vec,
};
use crate::asks::{Holder, Primer};
use crate::behaviour::{PlaceContext, behaviour};
use crate::items::bucket::{self, Content};
use crate::items::transform;
use crate::level::{BeesOut, Dir, EntityUse, Level, Pos, center, flags, offset};
use crate::state::{self, default_of};
use crate::update::set_block;
use magnetite_data::blocks::{Fluid, fluid};
use magnetite_data::registries::ITEM;
use magnetite_entity::birth::{SpawnReason, spawn_reason};
use magnetite_entity::dispense::{Kind, Shoot, projectile_data, projectile_entity};
use magnetite_entity::pre_spawn::pre_spawn;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ComponentValue, ItemStack, VarInt};

// Where one dispense acts.
struct At {
    pos: Pos,
    s: u32,
    dir: Dir,
    target: Pos,
}

/// Runs one behaviour on a slot and says how it went.
pub(super) fn execute(
    level: &mut dyn Level,
    pos: Pos,
    s: u32,
    me: &mut Cont,
    slot: usize,
    kind: &Kind,
) -> Outcome {
    let dir = facing(s);
    let at = At {
        pos,
        s,
        dir,
        target: offset(pos, dir),
    };
    match kind {
        Kind::BrushArmadillo => brush_armadillo(level, &at, me, slot),
        Kind::ChargeRespawnAnchor => charge_respawn_anchor(level, &at, me, slot),
        Kind::ConvertToMud => convert_to_mud(level, &at, me, slot),
        Kind::DropItem => {
            drop_one(level, at.pos, at.s, me, slot);
            Outcome::Success
        }
        Kind::EmptyBucket => empty_bucket(level, &at, me, slot),
        Kind::Equip => equip(level, &at, me, slot),
        Kind::EquipChest => equip_chest(level, &at, me, slot),
        Kind::EquipSulfurCube => equip_sulfur_cube(level, &at, me, slot),
        Kind::FillBottle => fill_bottle(level, &at, me, slot),
        Kind::FillBucket => fill_bucket(level, &at, me, slot),
        Kind::GrowPlant => grow_plant(level, &at, me, slot),
        Kind::Ignite => ignite(level, &at, me, slot),
        Kind::InsertIntoContainer => insert_into_container(level, &at, me, slot),
        Kind::PlaceArmorStand => place_armor_stand(level, &at, me, slot),
        Kind::PlaceBoat => place_boat(level, &at, me, slot),
        Kind::PlaceMinecart => place_minecart(level, &at, me, slot),
        Kind::PlaceBlock => place_block(level, &at, me, slot),
        Kind::Shear => shear(level, &at, me, slot),
        Kind::ShootProjectile(shot) => shoot_projectile(level, &at, me, slot, shot),
        Kind::SpawnGolemFromCarvedPumpkin => spawn_golem(level, &at, me, slot),
        Kind::SpawnMob => spawn_mob(level, &at, me, slot),
        Kind::SpawnTnt => spawn_tnt(level, &at, me, slot),
        Kind::SpawnWitherFromWitherSkeletonSkull => spawn_wither(level, &at, me, slot),
        Kind::TransformBlock(transformer) => transform_block(level, &at, me, slot, transformer),
    }
}

fn shrink(me: &mut Cont, slot: usize) {
    me.items[slot].count -= 1;
}

fn bottom_center(t: Pos) -> [f64; 3] {
    [t[0] as f64 + 0.5, t[1] as f64, t[2] as f64 + 0.5]
}

fn is_item(stack: &ItemStack, name: &str) -> bool {
    ITEM.id(name).is_some_and(|i| i as i32 == stack.item)
}

fn rotation(dir: Dir) -> Compound {
    let mut data = Compound::new();
    data.insert(
        "Rotation".into(),
        Tag::List(vec![Tag::Float(dir_yaw(dir)), Tag::Float(0.0)]),
    );
    data
}

// The entity type a stack names in its entity data.
fn entity_type(item: &ItemStack) -> Option<&'static str> {
    match crate::items::stack::patched(item, "minecraft:entity_data") {
        Some(ComponentValue::TypedData(d)) => u32::try_from(d.kind)
            .ok()
            .and_then(magnetite_data::entities::by_id)
            .map(|k| k.name),
        _ => magnetite_entity::item_info::default_component(item, "entity_data")
            .and_then(|v| v["id"].as_str())
            .and_then(magnetite_data::entities::by_name)
            .map(|k| k.name),
    }
}

// True when a block pattern of one aisle is found around a position.
fn pattern_found(
    level: &dyn Level,
    origin: Pos,
    rows: &[&str],
    test: &dyn Fn(char, u32) -> bool,
) -> bool {
    let rows: Vec<Vec<char>> = rows.iter().map(|r| r.chars().collect()).collect();
    let height = rows.len() as i32;
    let width = rows[0].len() as i32;
    let size = width.max(height);
    for dx in 0..size {
        for dy in 0..size {
            for dz in 0..size {
                let base = [origin[0] + dx, origin[1] + dy, origin[2] + dz];
                for fwd in Dir::ALL {
                    for up in Dir::ALL {
                        if up == fwd || up == fwd.opposite() {
                            continue;
                        }
                        let (f, u) = (fwd.step(), up.step());
                        let r = [
                            f[1] * u[2] - f[2] * u[1],
                            f[2] * u[0] - f[0] * u[2],
                            f[0] * u[1] - f[1] * u[0],
                        ];
                        let all = (0..width).all(|x| {
                            (0..height).all(|y| {
                                let p = [
                                    base[0] - u[0] * y + r[0] * x,
                                    base[1] - u[1] * y + r[1] * x,
                                    base[2] - u[2] * y + r[2] * x,
                                ];
                                test(rows[y as usize][x as usize], level.block(p))
                            })
                        });
                        if all {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}

// True when a carved pumpkin at a position would finish a golem.
fn can_spawn_golem(level: &dyn Level, pos: Pos) -> bool {
    let snow = |c: char, s: u32| c == ' ' || state::is(s, "minecraft:snow_block");
    let iron = |c: char, s: u32| match c {
        '#' => state::is(s, "minecraft:iron_block"),
        '~' => state::is_air(s),
        _ => true,
    };
    let copper = |c: char, s: u32| c == ' ' || crate::ticking::in_tag(s, "minecraft:copper");
    pattern_found(level, pos, &[" ", "#", "#"], &snow)
        || pattern_found(level, pos, &["~ ~", "###", "~#~"], &iron)
        || pattern_found(level, pos, &[" ", "#"], &copper)
}

// True when a wither skull at a position would finish a wither.
fn can_spawn_wither(level: &dyn Level, pos: Pos) -> bool {
    let min_y = level.dim_type().min_y;
    if pos[1] < min_y + 2 || level.rule("difficulty") == 0 {
        return false;
    }
    let base = |c: char, s: u32| match c {
        '#' => crate::ticking::in_tag(s, "minecraft:wither_summon_base_blocks"),
        '~' => state::is_air(s),
        _ => true,
    };
    pattern_found(level, pos, &["   ", "###", "~#~"], &base)
}

// Skull rotation for a dispenser facing.
fn rotation_segment(dir: Dir) -> i32 {
    match dir {
        Dir::South => 0,
        Dir::West => 4,
        Dir::North => 8,
        _ => 12,
    }
}

// Places a block item in front and copies its components into the block entity.
fn place_with_data(level: &mut dyn Level, target: Pos, block: u32, item: &ItemStack, flag: u32) {
    set_block(level, target, block, flag);
    if let Some(be) = level.block_entity_mut(target) {
        crate::items::blockentity::apply_entity_data(be, item);
        crate::items::blockentity::apply_item(be, item);
    }
}

// True when a bucket would take something from a block.
fn can_pickup(s: u32) -> bool {
    if crate::ticking::fluid::is_liquid_block(s) {
        return state::int(s, "level") == 0;
    }
    state::is(s, "minecraft:bubble_column")
        || state::is(s, "minecraft:powder_snow")
        || state::has(s, "waterlogged") && state::flag(s, "waterlogged")
}

// True for blocks a flint and steel lights.
fn can_light(s: u32) -> bool {
    if !state::has(s, "lit") || state::flag(s, "lit") || state::flag(s, "waterlogged") {
        return false;
    }
    crate::ticking::in_tag(s, "minecraft:campfires")
        || crate::ticking::in_tag(s, "minecraft:candles")
        || state::name(s).ends_with("candle_cake")
}

// Resets a full beehive.
fn reset_hive(level: &mut dyn Level, target: Pos, ts: u32) {
    set_block(level, target, state::with_int(ts, "honey_level", 0), 3);
    level.release_bees(target, BeesOut::Dispensed);
}

fn full_hive(ts: u32) -> bool {
    crate::ticking::in_tag(ts, "minecraft:beehives")
        && state::has(ts, "honey_level")
        && state::int(ts, "honey_level") >= 5
}

// True for a stack holding a potion of water.
fn holds_water(item: &ItemStack) -> bool {
    let water = magnetite_data::registries::POTION
        .id("minecraft:water")
        .map(|w| VarInt(w as i32));
    item.components.added.iter().any(|c| {
        matches!(&c.value, ComponentValue::PotionContents(p) if p.potion.is_some() && p.potion == water)
    })
}

fn brush_armadillo(level: &mut dyn Level, at: &At, me: &mut Cont, slot: usize) -> Outcome {
    if !pass(level, at.pos, at.s, me, slot, [0.0; 3]) {
        return Outcome::Success;
    }
    let item = me.items[slot].clone();
    if !level.use_on_entity(at.pos, at.target, &item, EntityUse::Brush) {
        return Outcome::Failure;
    }
    hurt_tool(level, me, slot, 16);
    Outcome::Success
}

fn charge_respawn_anchor(level: &mut dyn Level, at: &At, me: &mut Cont, slot: usize) -> Outcome {
    let ts = level.block(at.target);
    if !state::is(ts, "minecraft:respawn_anchor") {
        return Outcome::Failure;
    }
    if !pass(level, at.pos, at.s, me, slot, [0.0; 3]) {
        return Outcome::Success;
    }
    let charges = state::int(ts, "charges");
    if charges == 4 {
        return Outcome::Stop;
    }
    let charged = state::with_int(ts, "charges", charges + 1);
    set_block(level, at.target, charged, 3);
    crate::game_event(
        level,
        crate::GameEvent::BlockChange,
        at.target,
        None,
        Some(charged),
    );
    level.sound(
        center(at.target),
        "minecraft:block.respawn_anchor.charge",
        1.0,
        1.0,
    );
    shrink(me, slot);
    Outcome::Success
}

fn convert_to_mud(level: &mut dyn Level, at: &At, me: &mut Cont, slot: usize) -> Outcome {
    let ts = level.block(at.target);
    if !holds_water(&me.items[slot]) || !crate::ticking::in_tag(ts, "minecraft:convertible_to_mud")
    {
        return Outcome::Failure;
    }
    if !pass(level, at.pos, at.s, me, slot, [0.0; 3]) {
        return Outcome::Success;
    }
    let splash = magnetite_protocol::types::Particle {
        kind: magnetite_data::registries::PARTICLE_TYPE
            .id("minecraft:splash")
            .unwrap_or(0) as i32,
        options: magnetite_protocol::types::ParticleOptions::None,
    };
    let pos = at.pos;
    for _ in 0..5 {
        let p = [
            pos[0] as f64 + level.next_double(),
            pos[1] as f64 + 1.0,
            pos[2] as f64 + level.next_double(),
        ];
        level.particles(splash.clone(), p, 1, [0.0; 3], 1.0);
    }
    level.sound(center(pos), "minecraft:item.bottle.empty", 1.0, 1.0);
    crate::game_event(level, crate::GameEvent::FluidPlace, pos, None, None);
    set_block(level, at.target, default_of("minecraft:mud"), 3);
    let bottle = item_of("minecraft:glass_bottle");
    consume_with_remainder(level, pos, at.dir, me, slot, bottle);
    Outcome::Success
}

// Empties a filled bucket in front.
fn empty_contents(level: &mut dyn Level, target: Pos, item: &ItemStack, content: Content) -> bool {
    if let Content::Mob(mob) = content {
        level.sound(
            center(target),
            "minecraft:item.bucket.empty_sulfur_cube",
            1.0,
            1.0,
        );
        bucket::spawn_bucket_mob(level, mob, target, item);
        return true;
    }
    let mob = match content {
        Content::Water(m) => m,
        _ => None,
    };
    let placed = bucket::empty_contents(level, content, target, false, None);
    if placed && let Some(mob) = mob {
        // The mob comes back with what the bucket kept.
        bucket::spawn_mob(level, mob, target, item);
        crate::game_event(level, crate::GameEvent::EntityPlace, target, None, None);
    }
    placed
}

fn empty_bucket(level: &mut dyn Level, at: &At, me: &mut Cont, slot: usize) -> Outcome {
    let item = me.items[slot].clone();
    let Some(content) = bucket::content_of(item.item).filter(|c| *c != Content::Empty) else {
        return Outcome::Failure;
    };
    if !pass(level, at.pos, at.s, me, slot, target_vec(at.target)) {
        return Outcome::Success;
    }
    if !empty_contents(level, at.target, &item, content) {
        return Outcome::Failure;
    }
    let empty = item_of("minecraft:bucket");
    consume_with_remainder(level, at.pos, at.dir, me, slot, empty);
    Outcome::Success
}

fn equip(level: &mut dyn Level, at: &At, me: &mut Cont, slot: usize) -> Outcome {
    let item = me.items[slot].clone();
    let Some(wearer) = level.entity_to_use_on(at.target, &item, EntityUse::Equip) else {
        return Outcome::Failure;
    };
    let aim = ([0.0; 3], Some(wearer));
    if gate_for(level, at.pos, at.s, me, slot, aim).is_none() {
        return Outcome::Success;
    }
    if !level.use_on_entity(at.pos, at.target, &item, EntityUse::Equip) {
        return Outcome::Failure;
    }
    shrink(me, slot);
    Outcome::Success
}

fn equip_chest(level: &mut dyn Level, at: &At, me: &mut Cont, slot: usize) -> Outcome {
    // Only a chest fits the chest slot of a horse.
    if !is_item(&me.items[slot], "minecraft:chest") {
        return Outcome::Failure;
    }
    if !pass_entity(level, at.pos, at.s, me, slot) {
        return Outcome::Success;
    }
    let item = me.items[slot].clone();
    if !level.use_on_entity(at.pos, at.target, &item, EntityUse::Chest) {
        return Outcome::Failure;
    }
    shrink(me, slot);
    Outcome::Success
}

fn equip_sulfur_cube(level: &mut dyn Level, at: &At, me: &mut Cont, slot: usize) -> Outcome {
    let swallowable = crate::items::stack::in_tag(
        "minecraft:item",
        "minecraft:sulfur_cube_swallowable",
        me.items[slot].item,
    );
    if !swallowable {
        return Outcome::Failure;
    }
    if !pass_entity(level, at.pos, at.s, me, slot) {
        return Outcome::Success;
    }
    let item = me.items[slot].clone();
    if !level.use_on_entity(at.pos, at.target, &item, EntityUse::Swallow) {
        return Outcome::Failure;
    }
    shrink(me, slot);
    Outcome::Success
}

fn fill_bottle(level: &mut dyn Level, at: &At, me: &mut Cont, slot: usize) -> Outcome {
    if !pass(level, at.pos, at.s, me, slot, [0.0; 3]) {
        return Outcome::Success;
    }
    let ts = level.block(at.target);
    let filled = if full_hive(ts) {
        reset_hive(level, at.target, ts);
        item_of("minecraft:honey_bottle")
    } else if fluid(ts) == Fluid::Water {
        crate::blocks::water_potion_stack()
    } else {
        return Outcome::Failure;
    };
    crate::game_event(level, crate::GameEvent::FluidPickup, at.pos, None, None);
    consume_with_remainder(level, at.pos, at.dir, me, slot, filled);
    Outcome::Success
}

fn fill_bucket(level: &mut dyn Level, at: &At, me: &mut Cont, slot: usize) -> Outcome {
    let ts = level.block(at.target);
    // Paper asks only when the block would fill the bucket.
    if dispense_listening()
        && can_pickup(ts)
        && !pass(level, at.pos, at.s, me, slot, target_vec(at.target))
    {
        return Outcome::Success;
    }
    let Some((filled, sound)) = bucket::pickup(level, at.target) else {
        return Outcome::Failure;
    };
    level.sound(center(at.target), &format!("minecraft:{sound}"), 1.0, 1.0);
    crate::game_event(level, crate::GameEvent::FluidPickup, at.target, None, None);
    let rest = ItemStack::new(filled.item, 1);
    consume_with_remainder(level, at.pos, at.dir, me, slot, rest);
    Outcome::Success
}

fn grow_plant(level: &mut dyn Level, at: &At, me: &mut Cont, slot: usize) -> Outcome {
    let target = at.target;
    // A cancelled fertilize event still uses up the bone meal.
    let grew = crate::ticking::fertilize(level, target, -1, |l| {
        crate::ticking::bonemeal(l, target) || crate::items::grow_water_plant(l, target, Dir::Up)
    }) != crate::ticking::Fertilized::No;
    if !grew {
        return Outcome::Failure;
    }
    shrink(me, slot);
    level.level_event(1505, target, 15);
    Outcome::Success
}

fn ignite(level: &mut dyn Level, at: &At, me: &mut Cont, slot: usize) -> Outcome {
    if !pass(level, at.pos, at.s, me, slot, [0.0; 3]) {
        return Outcome::Success;
    }
    let item = me.items[slot].clone();
    let target = at.target;
    let ts = level.block(target);
    let lit = if level.use_on_entity(at.pos, target, &item, EntityUse::Ignite) {
        // An explosive sulfur cube was lit.
        true
    } else if crate::ticking::fire_can_be_placed_at(level, target) {
        // A cancelled ignite still wears the flint and steel.
        let cause = crate::plugin::cause::FLINT_AND_STEEL;
        if !crate::plugin::ignite(target, cause, Some(at.pos), None) {
            let fire = crate::ticking::fire_state(level, target);
            set_block(level, target, fire, 3);
            crate::game_event(level, crate::GameEvent::BlockPlace, target, None, None);
        }
        true
    } else if can_light(ts) {
        set_block(level, target, state::with_flag(ts, "lit", true), 3);
        crate::game_event(level, crate::GameEvent::BlockChange, target, None, None);
        true
    } else if state::is(ts, "minecraft:tnt")
        && consumers::prime_tnt(level, target, Primer::Dispenser(at.pos))
    {
        crate::update::remove_block(level, target, false);
        true
    } else {
        false
    };
    if !lit {
        return Outcome::Failure;
    }
    hurt_tool(level, me, slot, 1);
    Outcome::Success
}

fn insert_into_container(level: &mut dyn Level, at: &At, me: &mut Cont, slot: usize) -> Outcome {
    let mut one = me.items[slot].clone();
    one.count = 1;
    let from = Holder::Block(at.pos);
    let rest = if Cont::at(level, at.target).is_some() {
        let to = Holder::Block(at.target);
        let Some(one) = level.plugin_move_item(from, to, true, &one) else {
            return Outcome::Stop;
        };
        insert(level, Some(at.pos), at.target, one, Some(at.dir.opposite()))
    } else {
        match insert_into_entity(level, from, at.target, one) {
            Some(rest) => rest,
            None => return Outcome::Failure,
        }
    };
    if rest.count > 0 {
        return Outcome::Stop;
    }
    shrink(me, slot);
    Outcome::Success
}

fn place_armor_stand(level: &mut dyn Level, at: &At, me: &mut Cont, slot: usize) -> Outcome {
    if !pass(level, at.pos, at.s, me, slot, [0.0; 3]) {
        return Outcome::Success;
    }
    let kind = "minecraft:armor_stand";
    if !pre_spawn(kind, at.target, SpawnReason::Default, None).allowed() {
        return Outcome::Success;
    }
    let tc = bottom_center(at.target);
    level.spawn_entity(kind, tc, rotation(at.dir));
    level.sound(tc, "minecraft:entity.armor_stand.place", 0.75, 0.8);
    shrink(me, slot);
    Outcome::Success
}

fn place_boat(level: &mut dyn Level, at: &At, me: &mut Cont, slot: usize) -> Outcome {
    let boat =
        entity_type(&me.items[slot]).filter(|k| k.ends_with("_boat") || k.ends_with("_raft"));
    let Some(kind) = boat else {
        return Outcome::Failure;
    };
    let width = magnetite_data::entities::by_name(kind).map_or(1.375, |e| f64::from(e.width));
    let just_outside = 0.5625 + width / 2.0;
    let c = center(at.pos);
    let st = at.dir.step();
    let (sx, sy, sz) = (
        c[0] + st[0] as f64 * just_outside,
        c[1] + st[1] as f64 * 1.125,
        c[2] + st[2] as f64 * just_outside,
    );
    let ts = level.block(at.target);
    let y_offset = if fluid(ts) == Fluid::Water {
        1.0
    } else if state::is_air(ts) && fluid(level.block(offset(at.target, Dir::Down))) == Fluid::Water
    {
        0.0
    } else {
        return Outcome::Failure;
    };
    // Plugins may move the boat through the velocity.
    let Some((p, _, _)) = gate(level, at.pos, at.s, me, slot, [sx, sy + y_offset, sz]) else {
        return Outcome::Success;
    };
    level.spawn_entity(kind, p, rotation(at.dir));
    shrink(me, slot);
    Outcome::Success
}

fn place_minecart(level: &mut dyn Level, at: &At, me: &mut Cont, slot: usize) -> Outcome {
    let Some(kind) = entity_type(&me.items[slot]).filter(|k| k.ends_with("minecart")) else {
        return Outcome::Failure;
    };
    let c = center(at.pos);
    let st = at.dir.step();
    let sx = c[0] + st[0] as f64 * 1.125;
    let sz = c[2] + st[2] as f64 * 1.125;
    let sy = c[1].floor() + st[1] as f64;
    let rail = |b: u32| state::name(b).ends_with("rail");
    let slope = |b: u32| state::prop(b, "shape").is_some_and(|v| v.starts_with("ascending"));
    let ts = level.block(at.target);
    let y_offset = if rail(ts) {
        if slope(ts) { 0.6 } else { 0.1 }
    } else {
        let below = level.block(offset(at.target, Dir::Down));
        if !state::is_air(ts) || !rail(below) {
            return Outcome::Failure;
        }
        if at.dir != Dir::Down && slope(below) {
            -0.4
        } else {
            -0.9
        }
    };
    // Plugins may move the minecart through the velocity.
    let Some((p, _, _)) = gate(level, at.pos, at.s, me, slot, [sx, sy + y_offset, sz]) else {
        return Outcome::Success;
    };
    level.spawn_entity(kind, p, Compound::new());
    shrink(me, slot);
    Outcome::Success
}

// Entities that stop a block placing.
fn blocks_building(kind: &magnetite_data::entities::EntityTypeInfo) -> bool {
    if kind.category != "misc" {
        return true;
    }
    let n = kind.name.strip_prefix("minecraft:").unwrap_or(kind.name);
    matches!(
        n,
        "player" | "armor_stand" | "end_crystal" | "falling_block" | "tnt"
    ) || n.ends_with("boat")
        || n.ends_with("raft")
        || n.ends_with("minecart")
}

// True when an entity stands where a block would collide.
fn obstructed(level: &dyn Level, state: u32, pos: Pos) -> bool {
    let p = target_vec(pos);
    let boxes: Vec<[f64; 6]> = magnetite_data::blocks::collision_boxes(state)
        .iter()
        .map(|b| {
            [
                p[0] + b[0],
                p[1] + b[1],
                p[2] + b[2],
                p[0] + b[3],
                p[1] + b[4],
                p[2] + b[5],
            ]
        })
        .collect();
    if boxes.is_empty() {
        return false;
    }
    let (mut min, mut max) = ([f64::MAX; 3], [f64::MIN; 3]);
    for b in &boxes {
        for i in 0..3 {
            min[i] = min[i].min(b[i]);
            max[i] = max[i].max(b[i + 3]);
        }
    }
    level.entities_in_box(min, max).iter().any(|e| {
        let Some(kind) = magnetite_data::entities::by_name(&e.kind) else {
            return false;
        };
        if e.spectator || !blocks_building(kind) {
            return false;
        }
        let half = f64::from(kind.width) / 2.0;
        let lo = [e.pos[0] - half, e.pos[1], e.pos[2] - half];
        let hi = [
            e.pos[0] + half,
            e.pos[1] + f64::from(kind.height),
            e.pos[2] + half,
        ];
        boxes
            .iter()
            .any(|b| (0..3).all(|i| b[i] < hi[i] && b[i + 3] > lo[i]))
    })
}

// Standing or wall variant of a block item.
fn standing_or_wall(
    level: &dyn Level,
    ctx: &PlaceContext,
    standing: u32,
    wall: u32,
    attach: Dir,
) -> Option<u32> {
    let wall_state = behaviour(wall).placement_state(level, ctx, wall);
    for dir in ctx.nearest_looking_directions() {
        if dir == attach.opposite() {
            continue;
        }
        let possible = if dir == attach {
            behaviour(standing).placement_state(level, ctx, standing)
        } else {
            wall_state
        };
        if let Some(s) = possible
            && behaviour(s).can_survive(level, s, ctx.pos)
        {
            return Some(s);
        }
    }
    None
}

// Places the block of a block item in front.
fn place_block(level: &mut dyn Level, at: &At, me: &mut Cont, slot: usize) -> Outcome {
    let Some(info) = magnetite_data::item_components::info(me.items[slot].item) else {
        return Outcome::Failure;
    };
    // Game master blocks need a player who may use them.
    let Some(block) = info
        .block
        .as_deref()
        .filter(|_| info.class != "GameMasterBlockItem")
    else {
        return Outcome::Failure;
    };
    let target = at.target;
    let below_air = state::is_air(level.block(offset(target, Dir::Down)));
    let face = if below_air { at.dir } else { Dir::Up };
    if !pass(level, at.pos, at.s, me, slot, target_vec(target)) {
        return Outcome::Success;
    }
    let mut one = me.items[slot].clone();
    one.count = 1;
    // The context always looks down and faces along the dispenser.
    let yaw = if at.dir.axis() == "y" {
        180.0
    } else {
        dir_yaw(at.dir)
    };
    let ctx = PlaceContext {
        pos: target,
        clicked: target,
        face,
        hit: bottom_center(target),
        yaw,
        pitch: 90.0,
        sneaking: false,
        replacing_clicked: true,
        item: one.clone(),
        player: None,
    };
    let existing = level.block(target);
    if !level.in_build_height(target[1]) || !behaviour(existing).can_be_replaced(existing, &ctx) {
        return Outcome::Failure;
    }
    let default = default_of(block);
    let (state, survives) = match (&info.wall_block, &info.attachment) {
        (Some(wall), attach) => {
            let attach = attach
                .as_deref()
                .and_then(Dir::from_name)
                .unwrap_or(Dir::Down);
            let s = standing_or_wall(&*level, &ctx, default, default_of(wall), attach);
            (s, true)
        }
        _ => {
            let s = behaviour(default).placement_state(&*level, &ctx, default);
            let ok = s.is_some_and(|s| behaviour(s).can_survive(&*level, s, target));
            (s, ok)
        }
    };
    let Some(state) = state else {
        return Outcome::Failure;
    };
    let buildable = survives && !obstructed(&*level, state, target);
    // The block item place check asks plugins with no player.
    if !crate::plugin::can_build(target, -1, state, buildable, 0) {
        return Outcome::Failure;
    }
    place_with_data(level, target, state, &one, flags::ALL_IMMEDIATE);
    let mut placed = level.block(target);
    if let Some(ComponentValue::BlockState(props)) =
        crate::items::stack::patched(&one, "minecraft:block_state")
    {
        let mut changed = placed;
        for (k, v) in props {
            changed = state::with(changed, k, v);
        }
        if changed != placed {
            set_block(level, target, changed, flags::CLIENTS);
            placed = changed;
        }
    }
    behaviour(placed).placed_by(level, placed, target, None);
    let sound = magnetite_data::block_data::sound(placed);
    level.sound(
        center(target),
        sound.place,
        (sound.volume + 1.0) / 2.0,
        sound.pitch * 0.8,
    );
    crate::game_event(
        level,
        crate::GameEvent::BlockPlace,
        target,
        None,
        Some(placed),
    );
    shrink(me, slot);
    Outcome::Success
}

fn shear(level: &mut dyn Level, at: &At, me: &mut Cont, slot: usize) -> Outcome {
    if !pass(level, at.pos, at.s, me, slot, [0.0; 3]) {
        return Outcome::Success;
    }
    let target = at.target;
    let ts = level.block(target);
    let item = me.items[slot].clone();
    let sheared = if full_hive(ts) {
        level.sound(center(target), "minecraft:block.beehive.shear", 1.0, 1.0);
        for drop in crate::blocks::honeycomb(level, ts, target, &item, None) {
            crate::registry::pop_resource(level, target, drop);
        }
        reset_hive(level, target, ts);
        true
    } else {
        level.use_on_entity(at.pos, target, &item, EntityUse::Shear)
    };
    if !sheared {
        return Outcome::Failure;
    }
    crate::game_event(level, crate::GameEvent::Shear, target, None, None);
    hurt_tool(level, me, slot, 1);
    Outcome::Success
}

// Spawns the projectile an item flies as.
fn projectile(
    level: &mut dyn Level,
    at: &At,
    kind: &str,
    item: &ItemStack,
    shot: &Shoot,
    aim: [f64; 3],
) {
    let p = dispense_position(at.pos, at.dir, shot.scale, shot.offset);
    let mut v = shoot(
        level,
        aim,
        f64::from(shot.power),
        f64::from(shot.uncertainty),
    );
    // A fire charge flies off slowly along the spread direction.
    if kind == "minecraft:small_fireball" {
        let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        if len >= 1.0e-5 {
            v = v.map(|c| c / len * 0.1);
        }
    }
    level.spawn_entity(kind, p, projectile_data(kind, item, v));
}

fn shoot_projectile(
    level: &mut dyn Level,
    at: &At,
    me: &mut Cont,
    slot: usize,
    shot: &Shoot,
) -> Outcome {
    // Only items that fly as an entity shoot.
    let Some(kind) = projectile_entity(&me.items[slot]) else {
        return Outcome::Failure;
    };
    // Plugins see the facing as the velocity and may aim the shot elsewhere.
    let Some((aim, item, same)) = gate(level, at.pos, at.s, me, slot, step_vec(at.dir)) else {
        return Outcome::Success;
    };
    let kind = projectile_entity(&item).unwrap_or(kind);
    projectile(level, at, kind, &item, shot, aim);
    if same {
        shrink(me, slot);
    }
    Outcome::Success
}

fn spawn_golem(level: &mut dyn Level, at: &At, me: &mut Cont, slot: usize) -> Outcome {
    if !pass(level, at.pos, at.s, me, slot, target_vec(at.target)) {
        return Outcome::Success;
    }
    let target = at.target;
    if !state::is_air(level.block(target)) || !can_spawn_golem(level, target) {
        return Outcome::Failure;
    }
    set_block(level, target, default_of("minecraft:carved_pumpkin"), 3);
    crate::game_event(level, crate::GameEvent::BlockPlace, target, None, None);
    shrink(me, slot);
    Outcome::Success
}

fn spawn_mob(level: &mut dyn Level, at: &At, me: &mut Cont, slot: usize) -> Outcome {
    let Some(kind) = entity_type(&me.items[slot]) else {
        return Outcome::Failure;
    };
    if !pass(level, at.pos, at.s, me, slot, [0.0; 3]) {
        return Outcome::Success;
    }
    if !pre_spawn(kind, at.target, SpawnReason::DispenseEgg, None).allowed() {
        return Outcome::Failure;
    }
    let mut data = Compound::new();
    spawn_reason(&mut data, SpawnReason::DispenseEgg);
    level.spawn_entity(kind, bottom_center(at.target), data);
    crate::game_event(level, crate::GameEvent::EntityPlace, at.pos, None, None);
    shrink(me, slot);
    Outcome::Success
}

fn spawn_tnt(level: &mut dyn Level, at: &At, me: &mut Cont, slot: usize) -> Outcome {
    if !pass(level, at.pos, at.s, me, slot, bottom_center(at.target)) {
        return Outcome::Success;
    }
    if level.rule("tnt_explodes") == 0 {
        return Outcome::Failure;
    }
    consumers::spawn_primed_tnt(level, at.target, 80);
    crate::game_event(level, crate::GameEvent::EntityPlace, at.target, None, None);
    shrink(me, slot);
    Outcome::Success
}

fn spawn_wither(level: &mut dyn Level, at: &At, me: &mut Cont, slot: usize) -> Outcome {
    if !pass(level, at.pos, at.s, me, slot, target_vec(at.target)) {
        return Outcome::Success;
    }
    let target = at.target;
    // Only a wither skeleton skull finishes a wither.
    let skull = is_item(&me.items[slot], "minecraft:wither_skeleton_skull");
    if !skull || !state::is_air(level.block(target)) || !can_spawn_wither(level, target) {
        return Outcome::Failure;
    }
    let placed = state::with_int(
        default_of("minecraft:wither_skeleton_skull"),
        "rotation",
        rotation_segment(at.dir),
    );
    let mut one = me.items[slot].clone();
    one.count = 1;
    place_with_data(level, target, placed, &one, 3);
    crate::game_event(level, crate::GameEvent::BlockPlace, target, None, None);
    shrink(me, slot);
    Outcome::Success
}

fn transform_block(
    level: &mut dyn Level,
    at: &At,
    me: &mut Cont,
    slot: usize,
    transformer: &serde_json::Value,
) -> Outcome {
    let Some(table) = transform::table(transformer) else {
        return Outcome::Failure;
    };
    // The dispenser clicks the face of the block that looks back at it.
    let face = at.dir.opposite();
    if !transform::would_transform(&*level, at.target, face, &table) {
        return Outcome::Failure;
    }
    if !pass(level, at.pos, at.s, me, slot, [0.0; 3]) {
        return Outcome::Success;
    }
    let old = level.block(at.target);
    let user = transform::User {
        player: None,
        creative: false,
        item: &mut me.items[slot],
    };
    if !transform::transform(level, old, at.target, face, &table, user) {
        return Outcome::Failure;
    }
    Outcome::Success
}
