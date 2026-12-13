// Dispensers and droppers with the vanilla item behaviours.

use super::container::{Cont, item_name};
use super::hopper::{insert, insert_into_entity};
use super::{consumers, has_neighbor_signal};
use crate::behaviour::{Behaviour, PlaceContext, UseAction, UseContext, UseResult};
use crate::level::{Dir, EntityUse, Level, Pos, center, offset};
use crate::state::{self, block_id, default_of};
use crate::update::set_block;
use magnetite_data::blocks::{Fluid, fluid};
use magnetite_data::registries::ITEM;
use magnetite_entity::item_to_nbt;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::ItemStack;
use magnetite_world::BlockEntity;
use std::cell::Cell;

thread_local! {
    // Set once a dispense asked plugins, so fallbacks do not ask again, like the Paper flag.
    static ASKED: Cell<bool> = const { Cell::new(false) };
}

struct Dispenser {
    dropper: bool,
}

static DISPENSER: Dispenser = Dispenser { dropper: false };
static DROPPER: Dispenser = Dispenser { dropper: true };

pub(super) fn lookup(name: &str) -> Option<&'static dyn Behaviour> {
    match name {
        "dispenser" => Some(&DISPENSER),
        "dropper" => Some(&DROPPER),
        _ => None,
    }
}

fn facing(s: u32) -> Dir {
    state::prop(s, "facing")
        .and_then(Dir::from_name)
        .unwrap_or(Dir::North)
}

fn dispense_position(pos: Pos, dir: Dir, scale: f64, offset: [f64; 3]) -> [f64; 3] {
    let c = center(pos);
    let st = dir.step();
    [
        c[0] + scale * st[0] as f64 + offset[0],
        c[1] + scale * st[1] as f64 + offset[1],
        c[2] + scale * st[2] as f64 + offset[2],
    ]
}

fn triangle(level: &mut dyn Level, mean: f64, spread: f64) -> f64 {
    mean + spread * (level.next_double() - level.next_double())
}

fn doubles(v: [f64; 3]) -> Tag {
    Tag::List(v.iter().map(|&d| Tag::Double(d)).collect())
}

// Where a dispensed item appears and how it flies, like the start of spawnItem.
fn item_launch(level: &mut dyn Level, accuracy: i32, dir: Dir, mut p: [f64; 3]) -> [[f64; 3]; 2] {
    p[1] -= if dir.axis() == "y" { 0.125 } else { 0.15625 };
    let pow = level.next_double() * 0.1 + 0.2;
    let spread = 0.0172275 * accuracy as f64;
    let st = dir.step();
    let m = [
        triangle(level, st[0] as f64 * pow, spread),
        triangle(level, 0.2, spread),
        triangle(level, st[2] as f64 * pow, spread),
    ];
    [p, m]
}

fn spawn_item(level: &mut dyn Level, stack: &ItemStack, p: [f64; 3], m: [f64; 3]) {
    let mut data = Compound::new();
    data.insert("Item".into(), Tag::Compound(item_to_nbt(stack)));
    data.insert("Motion".into(), doubles(m));
    data.insert("PickupDelay".into(), Tag::Short(10));
    level.spawn_entity("minecraft:item", p, data);
}

fn spawn_item_at(level: &mut dyn Level, stack: ItemStack, accuracy: i32, dir: Dir, p: [f64; 3]) {
    let [p, m] = item_launch(level, accuracy, dir, p);
    spawn_item(level, &stack, p, m);
}

// True when plugins may still be asked about this dispense.
fn dispense_listening() -> bool {
    !ASKED.with(Cell::get) && crate::plugin::listening(crate::plugin::kinds::BLOCK_DISPENSE)
}

fn one_of(me: &Cont, slot: usize) -> ItemStack {
    let mut one = me.items[slot].clone();
    one.count = 1;
    one
}

// Item equality that ignores the order of component changes, which the bridge may not keep.
fn same_stack(a: &ItemStack, b: &ItemStack) -> bool {
    let (pa, pb) = (&a.components, &b.components);
    a.item == b.item
        && a.count == b.count
        && pa.added.len() == pb.added.len()
        && pa.removed.len() == pb.removed.len()
        && pa.added.iter().all(|c| pb.added.contains(c))
        && pa.removed.iter().all(|c| pb.removed.contains(c))
}

// Fires the dispense event for a one item copy of a slot. None when a listener cancelled it.
fn ask(pos: Pos, me: &Cont, slot: usize, v: [f64; 3]) -> Option<(ItemStack, [f64; 3])> {
    let one = one_of(me, slot);
    if !dispense_listening() {
        return Some((one, v));
    }
    ASKED.with(|a| a.set(true));
    crate::plugin::dispense(pos, &one, v).filter(|(item, _)| !item.is_empty())
}

// The vanilla behaviour of an item, items with the same key share one behaviour.
fn behaviour_key(item: &ItemStack) -> String {
    let name = item_name(item.item);
    let n = name.strip_prefix("minecraft:").unwrap_or(&name);
    if n.ends_with("_spawn_egg") {
        return "spawn_egg".into();
    }
    if matches!(
        n,
        "lava_bucket"
            | "water_bucket"
            | "powder_snow_bucket"
            | "salmon_bucket"
            | "cod_bucket"
            | "pufferfish_bucket"
            | "tropical_fish_bucket"
            | "axolotl_bucket"
            | "tadpole_bucket"
    ) {
        return "filled_bucket".into();
    }
    let named = projectile_config(n).is_some()
        || n.ends_with("_boat")
        || n.ends_with("_raft")
        || n.ends_with("minecart")
        || n.ends_with("shulker_box")
        || matches!(
            n,
            "firework_rocket"
                | "armor_stand"
                | "chest"
                | "sulfur_cube_bucket"
                | "bucket"
                | "flint_and_steel"
                | "bone_meal"
                | "tnt"
                | "wither_skeleton_skull"
                | "carved_pumpkin"
                | "glass_bottle"
                | "glowstone"
                | "shears"
                | "brush"
                | "honeycomb"
                | "potion"
        );
    if named {
        return n.to_owned();
    }
    if magnetite_entity::item_info::default_component(item, "equippable").is_some() {
        return "equip".into();
    }
    if crate::items::stack::in_tag(
        "minecraft:item",
        "minecraft:sulfur_cube_swallowable",
        item.item,
    ) {
        return "swallow".into();
    }
    "default".into()
}

// Dispenses a swapped item with its own behaviour and keeps the dispensed stack, like Paper.
fn chain(level: &mut dyn Level, pos: Pos, s: u32, me: &mut Cont, slot: usize, item: ItemStack) {
    let original = std::mem::replace(&mut me.items[slot], item);
    dispense(level, pos, s, me, slot);
    me.items[slot] = original;
}

// The Paper gate of a behaviour. None when cancelled or when the swapped item went elsewhere.
fn gate(
    level: &mut dyn Level,
    pos: Pos,
    s: u32,
    me: &mut Cont,
    slot: usize,
    v: [f64; 3],
) -> Option<([f64; 3], ItemStack, bool)> {
    let one = one_of(me, slot);
    if !dispense_listening() {
        return Some((v, one, true));
    }
    let (item, v) = ask(pos, me, slot, v)?;
    let same = same_stack(&item, &one);
    if !same && behaviour_key(&item) != behaviour_key(&one) {
        chain(level, pos, s, me, slot, item);
        return None;
    }
    Some((v, item, same))
}

fn target_vec(t: Pos) -> [f64; 3] {
    [t[0] as f64, t[1] as f64, t[2] as f64]
}

fn step_vec(dir: Dir) -> [f64; 3] {
    let st = dir.step();
    [st[0] as f64, st[1] as f64, st[2] as f64]
}

// True when a living entity stands in a block, the target of equipment like dispenseEquipment.
fn living_ahead(level: &dyn Level, target: Pos) -> bool {
    let min = target_vec(target);
    let max = [min[0] + 1.0, min[1] + 1.0, min[2] + 1.0];
    level
        .entities_in_box(min, max)
        .iter()
        .any(|e| e.living && !e.spectator)
}

// True when a bucket would take something from a block, without taking it.
fn can_pickup(s: u32) -> bool {
    if crate::ticking::fluid::is_liquid_block(s) {
        return state::int(s, "level") == 0;
    }
    state::is(s, "minecraft:bubble_column")
        || state::is(s, "minecraft:powder_snow")
        || state::has(s, "waterlogged") && state::flag(s, "waterlogged")
}

fn click(level: &mut dyn Level, pos: Pos, ok: bool, dir: Dir, animate: bool) {
    level.level_event(if ok { 1000 } else { 1001 }, pos, 0);
    if animate {
        level.level_event(2000, pos, dir.id() as i32);
    }
}

fn item_of(name: &str) -> ItemStack {
    ItemStack::new(ITEM.id(name).unwrap_or(0) as i32, 1)
}

// Velocity of a shot along an aim, like Projectile.shoot.
fn shoot(level: &mut dyn Level, aim: [f64; 3], power: f64, uncertainty: f64) -> [f64; 3] {
    let len = (aim[0] * aim[0] + aim[1] * aim[1] + aim[2] * aim[2]).sqrt();
    let unit = if len < 1.0e-5 {
        [0.0; 3]
    } else {
        aim.map(|c| c / len)
    };
    let spread = 0.0172275 * uncertainty;
    let mut v = [0.0; 3];
    for i in 0..3 {
        v[i] = (triangle(level, unit[i], spread)) * power;
    }
    v
}

fn projectile(
    level: &mut dyn Level,
    pos: Pos,
    dir: Dir,
    kind: &str,
    stack: &ItemStack,
    cfg: Launch,
    aim: [f64; 3],
) {
    let (scale, power, uncertainty, _) = cfg;
    let off = if scale == 0.7 {
        [0.0, 0.1, 0.0]
    } else {
        [0.0; 3]
    };
    let p = dispense_position(pos, dir, scale, off);
    let mut v = shoot(level, aim, power, uncertainty);
    // A fire charge flies off slowly along the spread direction, like FireChargeItem asProjectile.
    if kind == "minecraft:small_fireball" {
        let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        if len >= 1.0e-5 {
            v = v.map(|c| c / len * 0.1);
        }
    }
    let mut data = Compound::new();
    data.insert("Motion".into(), doubles(v));
    if !matches!(
        kind,
        "minecraft:arrow" | "minecraft:spectral_arrow" | "minecraft:snowball"
    ) {
        let mut one = stack.clone();
        one.count = 1;
        data.insert("Item".into(), Tag::Compound(item_to_nbt(&one)));
    }
    // A dispensed wind charge does not speed up, like WindChargeItem asProjectile.
    if kind == "minecraft:wind_charge" {
        data.insert("acceleration_power".into(), Tag::Double(0.0));
    }
    level.spawn_entity(kind, p, data);
}

fn waxed(name: &str) -> Option<&'static str> {
    if name.contains("waxed_") || !name.contains("copper") {
        return None;
    }
    let short = name.strip_prefix("minecraft:")?;
    let waxed = format!("minecraft:waxed_{short}");
    magnetite_data::blocks::by_name(&waxed).map(|b| b.name)
}

// Shrinks the dispensed stack and keeps a remainder, like consumeWithRemainder.
fn consume_with_remainder(
    level: &mut dyn Level,
    pos: Pos,
    dir: Dir,
    me: &mut Cont,
    slot: usize,
    rest: ItemStack,
) {
    me.items[slot].count -= 1;
    if me.items[slot].count <= 0 {
        me.items[slot] = rest;
        return;
    }
    let left = me.add_item(rest, None);
    if left.count > 0 {
        spawn_item_at(
            level,
            left,
            6,
            dir,
            dispense_position(pos, dir, 0.7, [0.0; 3]),
        );
        click(level, pos, true, dir, true);
    }
}

// Damages a dispensed tool, an empty slot when it breaks.
fn hurt_tool(level: &mut dyn Level, me: &mut Cont, slot: usize, amount: i32) {
    crate::items::stack::hurt(&mut me.items[slot], amount, &mut |b| level.next_int(b));
}

// Drops one item like DefaultDispenseItemBehavior.execute, minus the sound, with plugin hooks.
fn drop_one(level: &mut dyn Level, pos: Pos, s: u32, me: &mut Cont, slot: usize) {
    let dir = facing(s);
    let one = one_of(me, slot);
    let [p, m] = item_launch(level, 6, dir, dispense_position(pos, dir, 0.7, [0.0; 3]));
    let Some((item, m)) = ask(pos, me, slot, m) else {
        return;
    };
    if item.item != one.item {
        if behaviour_key(&item) == "default" {
            spawn_item(level, &item, p, m);
        } else {
            chain(level, pos, s, me, slot, item);
        }
        return;
    }
    me.items[slot].count -= 1;
    spawn_item(level, &item, p, m);
}

// True when a block pattern of one aisle is found around a position, like BlockPattern.find.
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

// True when a carved pumpkin at a position would finish a golem, like canSpawnGolem.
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

// True when a wither skull at a position would finish a wither, like canSpawnMob.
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

// Skull rotation for a dispenser facing, like RotationSegment.convertToSegment.
fn rotation_segment(dir: Dir) -> i32 {
    match dir {
        Dir::South => 0,
        Dir::West => 4,
        Dir::North => 8,
        _ => 12,
    }
}

// Places a block item in front and copies its components into the block entity.
fn place_with_data(level: &mut dyn Level, target: Pos, block: u32, item: &ItemStack) {
    set_block(level, target, block, 3);
    if let Some(be) = level.block_entity_mut(target) {
        crate::items::blockentity::apply_entity_data(be, item);
        crate::items::blockentity::apply_item(be, item);
    }
}

// Empties a filled bucket in front, like the filled bucket dispense behaviour.
fn empty_bucket(level: &mut dyn Level, target: Pos, n: &str, bucket: &ItemStack) -> bool {
    use crate::items::bucket::{Content, content_of, empty_contents, spawn_bucket_mob};
    if n == "sulfur_cube_bucket" {
        level.sound(
            center(target),
            "minecraft:item.bucket.empty_sulfur_cube",
            1.0,
            1.0,
        );
        spawn_bucket_mob(level, "minecraft:sulfur_cube", target, bucket);
        return true;
    }
    let (placed, mob) = {
        let Some(content) = ITEM
            .id(&format!("minecraft:{n}"))
            .and_then(|i| content_of(i as i32))
        else {
            return false;
        };
        let mob = match content {
            Content::Water(m) => m,
            _ => None,
        };
        (empty_contents(level, content, target, false, None), mob)
    };
    if placed && let Some(mob) = mob {
        // Like MobBucketItem checkExtraContent, the mob comes back with what the bucket kept.
        crate::items::bucket::spawn_mob(level, mob, target, bucket);
        crate::game_event(level, crate::GameEvent::EntityPlace, target, None, None);
    }
    placed
}

// True for blocks a flint and steel lights, like the canLight checks.
fn can_light(s: u32) -> bool {
    if !state::has(s, "lit") || state::flag(s, "lit") || state::flag(s, "waterlogged") {
        return false;
    }
    crate::ticking::in_tag(s, "minecraft:campfires")
        || crate::ticking::in_tag(s, "minecraft:candles")
        || state::name(s).ends_with("candle_cake")
}

// Resets a full beehive, like releaseBeesAndResetHoneyLevel.
fn reset_hive(level: &mut dyn Level, target: Pos, ts: u32) {
    set_block(level, target, state::with_int(ts, "honey_level", 0), 3);
    level.release_bees(target, None);
}

fn full_hive(ts: u32) -> bool {
    crate::ticking::in_tag(ts, "minecraft:beehives")
        && state::has(ts, "honey_level")
        && state::int(ts, "honey_level") >= 5
}

// Dispenses the stack in a slot like the vanilla behaviours. False after a cancel or swap.
fn pass(level: &mut dyn Level, pos: Pos, s: u32, me: &mut Cont, slot: usize, v: [f64; 3]) -> bool {
    if gate(level, pos, s, me, slot, v).is_some() {
        return true;
    }
    click(level, pos, true, facing(s), true);
    false
}

// Runs the gate of a behaviour that needs a living entity in front, only when one stands there.
fn pass_entity(level: &mut dyn Level, pos: Pos, s: u32, me: &mut Cont, slot: usize) -> bool {
    let target = offset(pos, facing(s));
    !dispense_listening() || !living_ahead(level, target) || pass(level, pos, s, me, slot, [0.0; 3])
}

fn dispense_other(level: &mut dyn Level, pos: Pos, s: u32, me: &mut Cont, slot: usize, n: &str) {
    let dir = facing(s);
    let target = offset(pos, dir);
    let ts = level.block(target);
    let item = me.items[slot].clone();
    let tc = [
        target[0] as f64 + 0.5,
        target[1] as f64,
        target[2] as f64 + 0.5,
    ];
    let shrink = |me: &mut Cont| me.items[slot].count -= 1;
    match n {
        "armor_stand" => {
            if !pass(level, pos, s, me, slot, [0.0; 3]) {
                return;
            }
            let mut data = Compound::new();
            data.insert(
                "Rotation".into(),
                Tag::List(vec![Tag::Float(dir_yaw(dir)), Tag::Float(0.0)]),
            );
            level.spawn_entity("minecraft:armor_stand", tc, data);
            shrink(me);
            click(level, pos, true, dir, true);
        }
        "chest" => {
            if !pass_entity(level, pos, s, me, slot) {
                return;
            }
            if level.use_on_entity(target, &item, EntityUse::Chest) {
                shrink(me);
            } else {
                drop_one(level, pos, s, me, slot);
            }
            click(level, pos, true, dir, true);
        }
        _ if n.ends_with("_boat") || n.ends_with("_raft") => {
            let width = 1.375;
            let just_outside = 0.5625 + width / 2.0;
            let c = center(pos);
            let st = dir.step();
            let (sx, sy, sz) = (
                c[0] + st[0] as f64 * just_outside,
                c[1] + st[1] as f64 * 1.125,
                c[2] + st[2] as f64 * just_outside,
            );
            let y_offset = if fluid(ts) == Fluid::Water {
                1.0
            } else if state::is_air(ts)
                && fluid(level.block(offset(target, Dir::Down))) == Fluid::Water
            {
                0.0
            } else {
                drop_one(level, pos, s, me, slot);
                click(level, pos, true, dir, true);
                return;
            };
            // Plugins may move the boat through the velocity, which holds its position.
            let Some((at, _, _)) = gate(level, pos, s, me, slot, [sx, sy + y_offset, sz]) else {
                click(level, pos, true, dir, true);
                return;
            };
            let mut data = Compound::new();
            data.insert(
                "Rotation".into(),
                Tag::List(vec![Tag::Float(dir_yaw(dir)), Tag::Float(0.0)]),
            );
            level.spawn_entity(&format!("minecraft:{n}"), at, data);
            shrink(me);
            click(level, pos, true, dir, true);
        }
        _ if n.ends_with("minecart") => {
            let c = center(pos);
            let st = dir.step();
            let sx = c[0] + st[0] as f64 * 1.125;
            let sz = c[2] + st[2] as f64 * 1.125;
            let sy = c[1].floor() + st[1] as f64;
            let rail = |b: u32| state::name(b).ends_with("rail");
            let slope =
                |b: u32| state::prop(b, "shape").is_some_and(|v| v.starts_with("ascending"));
            let y_offset = if rail(ts) {
                if slope(ts) { 0.6 } else { 0.1 }
            } else {
                let below = level.block(offset(target, Dir::Down));
                if !state::is_air(ts) || !rail(below) {
                    drop_one(level, pos, s, me, slot);
                    click(level, pos, true, dir, true);
                    return;
                }
                if dir != Dir::Down && slope(below) {
                    -0.4
                } else {
                    -0.9
                }
            };
            // Plugins may move the minecart through the velocity, which holds its position.
            let Some((at, _, _)) = gate(level, pos, s, me, slot, [sx, sy + y_offset, sz]) else {
                click(level, pos, true, dir, true);
                return;
            };
            level.spawn_entity(&format!("minecraft:{n}"), at, Compound::new());
            shrink(me);
            click(level, pos, true, dir, true);
        }
        "lava_bucket"
        | "water_bucket"
        | "powder_snow_bucket"
        | "salmon_bucket"
        | "cod_bucket"
        | "pufferfish_bucket"
        | "tropical_fish_bucket"
        | "axolotl_bucket"
        | "sulfur_cube_bucket"
        | "tadpole_bucket" => {
            if !pass(level, pos, s, me, slot, target_vec(target)) {
                return;
            }
            if empty_bucket(level, target, n, &item) {
                consume_with_remainder(level, pos, dir, me, slot, item_of("minecraft:bucket"));
            } else {
                // The inner default behaviour clicks once and the outer one again.
                drop_one(level, pos, s, me, slot);
                click(level, pos, true, dir, true);
            }
            click(level, pos, true, dir, true);
        }
        "bucket" => {
            // Paper asks only when the block would fill the bucket.
            if dispense_listening()
                && can_pickup(ts)
                && !pass(level, pos, s, me, slot, target_vec(target))
            {
                return;
            }
            match crate::items::bucket::pickup(level, target) {
                Some((filled, _)) => {
                    crate::game_event(level, crate::GameEvent::FluidPickup, target, None, None);
                    consume_with_remainder(level, pos, dir, me, slot, filled);
                }
                None => drop_one(level, pos, s, me, slot),
            }
            click(level, pos, true, dir, true);
        }
        "flint_and_steel" => {
            if !pass(level, pos, s, me, slot, [0.0; 3]) {
                return;
            }
            let mut ok = true;
            if level.use_on_entity(target, &item, EntityUse::Ignite) {
                // An explosive sulfur cube was lit, like tryIgniteExplosiveEntities.
            } else if crate::ticking::fire_can_be_placed_at(level, target) {
                // Like Paper, a cancelled ignite still wears the flint and steel.
                let cause = crate::plugin::cause::FLINT_AND_STEEL;
                if !crate::plugin::ignite(target, cause, Some(pos), None) {
                    let fire = crate::ticking::fire_state(level, target);
                    set_block(level, target, fire, 3);
                    crate::game_event(level, crate::GameEvent::BlockPlace, target, None, None);
                }
            } else if can_light(ts) {
                set_block(level, target, state::with_flag(ts, "lit", true), 3);
                crate::game_event(level, crate::GameEvent::BlockChange, target, None, None);
            } else if state::is(ts, "minecraft:tnt") {
                if consumers::prime_tnt(level, target) {
                    crate::update::remove_block(level, target, false);
                } else {
                    ok = false;
                }
            }
            if ok {
                hurt_tool(level, me, slot, 1);
            }
            click(level, pos, ok, dir, true);
        }
        "bone_meal" => {
            // Like Paper, a cancelled fertilize event still uses up the bone meal.
            let grew = crate::ticking::fertilize(level, target, -1, |l| {
                crate::ticking::bonemeal(l, target)
                    || crate::items::grow_water_plant(l, target, Dir::Up)
            }) != crate::ticking::Fertilized::No;
            if grew {
                shrink(me);
                level.level_event(1505, target, 15);
            }
            click(level, pos, grew, dir, true);
        }
        "tnt" => {
            if !pass(level, pos, s, me, slot, tc) {
                return;
            }
            let ok = level.rule("tnt_explodes") != 0;
            if ok {
                // A sulfur cube in front swallows the tnt, else it is primed.
                if !level.use_on_entity(target, &item, EntityUse::Swallow) {
                    consumers::spawn_primed_tnt(level, target, 80);
                    crate::game_event(level, crate::GameEvent::EntityPlace, target, None, None);
                }
                shrink(me);
            }
            click(level, pos, ok, dir, true);
        }
        "wither_skeleton_skull" => {
            if !pass(level, pos, s, me, slot, target_vec(target)) {
                return;
            }
            let ok = if state::is_air(ts) && can_spawn_wither(level, target) {
                let skull = state::with_int(
                    default_of("minecraft:wither_skeleton_skull"),
                    "rotation",
                    rotation_segment(dir),
                );
                let mut one = item.clone();
                one.count = 1;
                place_with_data(level, target, skull, &one);
                crate::game_event(level, crate::GameEvent::BlockPlace, target, None, None);
                shrink(me);
                true
            } else if level.use_on_entity(target, &item, EntityUse::Equip) {
                shrink(me);
                true
            } else {
                false
            };
            click(level, pos, ok, dir, true);
        }
        "carved_pumpkin" => {
            if !pass(level, pos, s, me, slot, target_vec(target)) {
                return;
            }
            let ok = if state::is_air(ts) && can_spawn_golem(level, target) {
                set_block(level, target, default_of("minecraft:carved_pumpkin"), 3);
                crate::game_event(level, crate::GameEvent::BlockPlace, target, None, None);
                shrink(me);
                true
            } else if level.use_on_entity(target, &item, EntityUse::Equip) {
                shrink(me);
                true
            } else {
                false
            };
            click(level, pos, ok, dir, true);
        }
        _ if n.ends_with("shulker_box") => {
            let below_air = state::is_air(level.block(offset(target, Dir::Down)));
            let face = if below_air { dir } else { Dir::Up };
            if !pass(level, pos, s, me, slot, target_vec(target)) {
                return;
            }
            let b = state::with(default_of(&format!("minecraft:{n}")), "facing", face.name());
            // The block item place check asks plugins with no player, like BlockItem.canPlace.
            let ok = (state::is_air(ts) || state::is_replaceable(ts))
                && crate::plugin::can_build(target, -1, b, true, 0);
            if ok {
                let mut one = item.clone();
                one.count = 1;
                place_with_data(level, target, b, &one);
                shrink(me);
            }
            click(level, pos, ok, dir, true);
        }
        "glass_bottle" => {
            if !pass(level, pos, s, me, slot, [0.0; 3]) {
                return;
            }
            let filled = if full_hive(ts) {
                reset_hive(level, target, ts);
                Some(item_of("minecraft:honey_bottle"))
            } else if fluid(ts) == Fluid::Water {
                Some(crate::blocks::water_potion_stack())
            } else {
                None
            };
            match filled {
                Some(f) => {
                    crate::game_event(level, crate::GameEvent::FluidPickup, pos, None, None);
                    consume_with_remainder(level, pos, dir, me, slot, f);
                    click(level, pos, true, dir, true);
                }
                None => {
                    // Vanilla keeps the failure click even though the bottle drops.
                    drop_one(level, pos, s, me, slot);
                    click(level, pos, false, dir, true);
                }
            }
        }
        "glowstone" => {
            if state::is(ts, "minecraft:respawn_anchor") {
                if !pass(level, pos, s, me, slot, [0.0; 3]) {
                    return;
                }
                let charges = state::int(ts, "charges");
                let ok = charges != 4;
                if ok {
                    let charged = state::with_int(ts, "charges", charges + 1);
                    set_block(level, target, charged, 3);
                    crate::game_event(
                        level,
                        crate::GameEvent::BlockChange,
                        target,
                        None,
                        Some(charged),
                    );
                    level.sound(
                        center(target),
                        "minecraft:block.respawn_anchor.charge",
                        1.0,
                        1.0,
                    );
                    shrink(me);
                }
                click(level, pos, ok, dir, true);
            } else {
                drop_one(level, pos, s, me, slot);
                click(level, pos, true, dir, true);
            }
        }
        "shears" => {
            if !pass(level, pos, s, me, slot, [0.0; 3]) {
                return;
            }
            let ok = if full_hive(ts) {
                level.sound(center(target), "minecraft:block.beehive.shear", 1.0, 1.0);
                let comb = ItemStack::new(ITEM.id("minecraft:honeycomb").unwrap_or(0) as i32, 3);
                crate::registry::pop_resource(level, target, comb);
                reset_hive(level, target, ts);
                true
            } else {
                level.use_on_entity(target, &item, EntityUse::Shear)
            };
            if ok {
                crate::game_event(level, crate::GameEvent::Shear, target, None, None);
            }
            if ok {
                hurt_tool(level, me, slot, 1);
            }
            click(level, pos, ok, dir, true);
        }
        "brush" => {
            if !pass(level, pos, s, me, slot, [0.0; 3]) {
                return;
            }
            let ok = level.use_on_entity(target, &item, EntityUse::Brush);
            if ok {
                hurt_tool(level, me, slot, 16);
            }
            click(level, pos, ok, dir, true);
        }
        "honeycomb" => match waxed(state::name(ts)) {
            Some(w) => {
                if !pass(level, pos, s, me, slot, [0.0; 3]) {
                    return;
                }
                let new = state::copy_props(ts, default_of(w));
                set_block(level, target, new, 3);
                level.level_event(3003, target, 0);
                level.sound(center(target), "minecraft:item.honeycomb.wax_on", 1.0, 1.0);
                shrink(me);
                click(level, pos, true, dir, true);
            }
            None => {
                drop_one(level, pos, s, me, slot);
                click(level, pos, true, dir, true);
            }
        },
        "potion" => {
            let mud = crate::blocks::is_water_potion(&item)
                && crate::ticking::in_tag(ts, "minecraft:convertible_to_mud");
            if mud {
                if !pass(level, pos, s, me, slot, [0.0; 3]) {
                    return;
                }
                let splash = magnetite_protocol::types::Particle {
                    kind: magnetite_data::registries::PARTICLE_TYPE
                        .id("minecraft:splash")
                        .unwrap_or(0) as i32,
                    options: magnetite_protocol::types::ParticleOptions::None,
                };
                for _ in 0..5 {
                    let at = [
                        pos[0] as f64 + level.next_double(),
                        pos[1] as f64 + 1.0,
                        pos[2] as f64 + level.next_double(),
                    ];
                    level.particles(splash.clone(), at, 1, [0.0; 3], 1.0);
                }
                level.sound(center(pos), "minecraft:item.bottle.empty", 1.0, 1.0);
                crate::game_event(level, crate::GameEvent::FluidPlace, target, None, None);
                set_block(level, target, default_of("minecraft:mud"), 3);
                let bottle = item_of("minecraft:glass_bottle");
                consume_with_remainder(level, pos, dir, me, slot, bottle);
            } else {
                // The inner default behaviour clicks once and the outer one again.
                drop_one(level, pos, s, me, slot);
                click(level, pos, true, dir, true);
            }
            click(level, pos, true, dir, true);
        }
        _ if n.ends_with("_spawn_egg") => {
            if !pass(level, pos, s, me, slot, [0.0; 3]) {
                return;
            }
            let kind = n.strip_suffix("_spawn_egg").unwrap_or(n);
            level.spawn_entity(&format!("minecraft:{kind}"), tc, Compound::new());
            crate::game_event(level, crate::GameEvent::EntityPlace, pos, None, None);
            shrink(me);
            click(level, pos, true, dir, true);
        }
        _ => {
            let equippable =
                magnetite_entity::item_info::default_component(&item, "equippable").is_some();
            let swallowable = !equippable
                && crate::items::stack::in_tag(
                    "minecraft:item",
                    "minecraft:sulfur_cube_swallowable",
                    item.item,
                );
            if (equippable || swallowable) && !pass_entity(level, pos, s, me, slot) {
                return;
            }
            let used = if equippable {
                level.use_on_entity(target, &item, EntityUse::Equip)
            } else {
                swallowable && level.use_on_entity(target, &item, EntityUse::Swallow)
            };
            if used {
                shrink(me);
            } else {
                drop_one(level, pos, s, me, slot);
            }
            click(level, pos, true, dir, true);
        }
    }
}

// Launch settings of a projectile, scale, power, uncertainty and sound event.
type Launch = (f64, f64, f64, i32);

// Entity and launch settings of a projectile item.
fn projectile_config(n: &str) -> Option<(&'static str, Launch)> {
    Some(match n {
        "arrow" | "tipped_arrow" => ("minecraft:arrow", (0.7, 1.1, 6.0, 1002)),
        "spectral_arrow" => ("minecraft:spectral_arrow", (0.7, 1.1, 6.0, 1002)),
        "egg" | "blue_egg" | "brown_egg" => ("minecraft:egg", (0.7, 1.1, 6.0, 1002)),
        "snowball" => ("minecraft:snowball", (0.7, 1.1, 6.0, 1002)),
        "experience_bottle" => ("minecraft:experience_bottle", (0.7, 1.375, 3.0, 1002)),
        "splash_potion" => ("minecraft:splash_potion", (0.7, 1.375, 3.0, 1002)),
        "lingering_potion" => ("minecraft:lingering_potion", (0.7, 1.375, 3.0, 1002)),
        "fire_charge" => ("minecraft:small_fireball", (1.0, 1.0, 6.6666665, 1018)),
        "wind_charge" => ("minecraft:wind_charge", (1.0, 1.0, 6.6666665, 1051)),
        _ => return None,
    })
}

fn dispense(level: &mut dyn Level, pos: Pos, s: u32, me: &mut Cont, slot: usize) {
    let dir = facing(s);
    let stack = me.items[slot].clone();
    let name = item_name(stack.item);
    let n = name.strip_prefix("minecraft:").unwrap_or(&name);
    // Plugins see the facing as the velocity and may aim the shot elsewhere, like Paper.
    let sound = if let Some((kind, cfg)) = projectile_config(n) {
        if let Some((aim, item, same)) = gate(level, pos, s, me, slot, step_vec(dir)) {
            projectile(level, pos, dir, kind, &item, cfg, aim);
            if same {
                me.items[slot].count -= 1;
            }
        }
        cfg.3
    } else if n == "firework_rocket" {
        if let Some((aim, item, same)) = gate(level, pos, s, me, slot, step_vec(dir)) {
            let p = dispense_position(pos, dir, 0.5, [0.0; 3]);
            let v = shoot(level, aim, 0.5, 1.0);
            let mut data = Compound::new();
            data.insert("Motion".into(), doubles(v));
            let mut one = item;
            one.count = 1;
            data.insert("Item".into(), Tag::Compound(item_to_nbt(&one)));
            level.spawn_entity("minecraft:firework_rocket", p, data);
            if same {
                me.items[slot].count -= 1;
            }
        }
        1004
    } else {
        dispense_other(level, pos, s, me, slot, n);
        return;
    };
    level.level_event(sound, pos, 0);
    level.level_event(2000, pos, dir.id() as i32);
}

fn dir_yaw(dir: Dir) -> f32 {
    match dir {
        Dir::South => 0.0,
        Dir::West => 90.0,
        Dir::North => 180.0,
        _ => 270.0,
    }
}

fn dispense_from(level: &mut dyn Level, s: u32, pos: Pos, dropper: bool) {
    let Some(mut me) = crate::container_loot::opened(level, pos) else {
        return;
    };
    ASKED.with(|a| a.set(false));
    let mut slot: Option<usize> = None;
    let mut odds = 1;
    for i in 0..me.size() {
        if me.items[i].count > 0 {
            let r = level.next_int(odds);
            odds += 1;
            if r == 0 {
                slot = Some(i);
            }
        }
    }
    let Some(slot) = slot else {
        level.level_event(1001, pos, 0);
        crate::game_event(level, crate::GameEvent::BlockActivate, pos, None, Some(s));
        return;
    };
    let dir = facing(s);
    if dropper {
        let target = offset(pos, dir);
        let mut one = me.items[slot].clone();
        one.count = 1;
        if Cont::at(level, target).is_some() {
            let rest = insert(level, Some(pos), target, one, Some(dir.opposite()));
            if rest.count <= 0 {
                me.items[slot].count -= 1;
            }
        } else if let Some(rest) = insert_into_entity(level, target, one) {
            if rest.count <= 0 {
                me.items[slot].count -= 1;
            }
        } else {
            drop_one(level, pos, s, &mut me, slot);
            click(level, pos, true, dir, true);
        }
    } else {
        dispense(level, pos, s, &mut me, slot);
    }
    if me.items[slot].count <= 0 {
        me.items[slot] = ItemStack::empty();
    }
    me.touch();
    me.store(level);
}

impl Behaviour for Dispenser {
    fn placement_state(&self, _level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        Some(state::with(
            default,
            "facing",
            ctx.nearest_looking_direction().opposite().name(),
        ))
    }

    fn neighbor_changed(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        _source: u32,
        _moved: bool,
    ) {
        let trigger =
            has_neighbor_signal(level, pos) || has_neighbor_signal(level, offset(pos, Dir::Up));
        let triggered = state::flag(s, "triggered");
        if trigger && !triggered {
            level.schedule_tick(pos, block_id(s), 4, 0);
            set_block(level, pos, state::with_flag(s, "triggered", true), 2);
        } else if !trigger && triggered {
            set_block(level, pos, state::with_flag(s, "triggered", false), 2);
        }
    }

    fn tick(&self, level: &mut dyn Level, s: u32, pos: Pos) {
        dispense_from(level, s, pos, self.dropper);
    }

    fn use_without_item(
        &self,
        _level: &mut dyn Level,
        _s: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        ctx.actions.push(UseAction::OpenMenu { pos });
        UseResult::Success
    }

    fn new_block_entity(&self, _s: u32) -> Option<BlockEntity> {
        let mut be = BlockEntity::new(if self.dropper {
            "minecraft:dropper"
        } else {
            "minecraft:dispenser"
        });
        be.data.insert("Items".into(), Tag::List(Vec::new()));
        Some(be)
    }
}
