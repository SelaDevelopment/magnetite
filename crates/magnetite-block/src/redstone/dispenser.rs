// Dispensers and droppers running the dispense behaviours their items name.

mod kinds;

use super::container::Cont;
use super::has_neighbor_signal;
use crate::behaviour::{Behaviour, PlaceContext, UseAction, UseContext, UseResult};
use crate::level::{Dir, Level, Pos, center, offset};
use crate::state::{self, block_id};
use crate::update::set_block;
use magnetite_data::registries::ITEM;
use magnetite_entity::dispense::{DispenseSound, Draw, Kind, of_stack, polar_gaussian};
use magnetite_entity::item_to_nbt;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::ItemStack;
use magnetite_world::BlockEntity;
use std::cell::Cell;

thread_local! {
    // Set once a dispense asked plugins.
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

pub(super) fn dispense_position(pos: Pos, dir: Dir, scale: f64, offset: [f64; 3]) -> [f64; 3] {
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

// Where a dispensed item appears and how it flies.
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

/// Drops an item that can be picked up at once.
pub(crate) fn spawn_item(level: &mut dyn Level, stack: &ItemStack, p: [f64; 3], m: [f64; 3]) {
    let mut data = Compound::new();
    data.insert("Item".into(), Tag::Compound(item_to_nbt(stack)));
    data.insert("Motion".into(), doubles(m));
    data.insert("PickupDelay".into(), Tag::Short(0));
    level.spawn_entity("minecraft:item", p, data);
}

/// Throws an item to a side.
pub(crate) fn spawn_item_at(
    level: &mut dyn Level,
    stack: ItemStack,
    accuracy: i32,
    dir: Dir,
    p: [f64; 3],
) {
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

// Item equality that ignores the order of component changes.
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
fn ask(
    pos: Pos,
    me: &Cont,
    slot: usize,
    v: [f64; 3],
    wearer: Option<i32>,
) -> Option<(ItemStack, [f64; 3])> {
    let one = one_of(me, slot);
    if !dispense_listening() {
        return Some((one, v));
    }
    ASKED.with(|a| a.set(true));
    crate::plugin::dispense(pos, &one, v, wearer).filter(|(item, _)| !item.is_empty())
}

/// What one dispense behaviour did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// It acted and the slot holds what is left.
    Success,
    /// It did nothing and the next behaviour tries.
    Failure,
    /// It did nothing and no other behaviour tries.
    Stop,
}

// True when a swapped item only drops.
fn drops_plainly(item: &ItemStack) -> bool {
    let plain = magnetite_entity::dispense::registry_entry("minecraft:default").unwrap_or_default();
    of_stack(item) == plain
}

// Dispenses a swapped item with its own behaviour and keeps the dispensed stack.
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
    gate_for(level, pos, s, me, slot, (v, None))
}

// The gate with the entity that gets the item on.
fn gate_for(
    level: &mut dyn Level,
    pos: Pos,
    s: u32,
    me: &mut Cont,
    slot: usize,
    (v, wearer): ([f64; 3], Option<i32>),
) -> Option<([f64; 3], ItemStack, bool)> {
    let one = one_of(me, slot);
    if !dispense_listening() {
        return Some((v, one, true));
    }
    let (item, v) = ask(pos, me, slot, v, wearer)?;
    let same = same_stack(&item, &one);
    if !same && of_stack(&item) != of_stack(&one) {
        chain(level, pos, s, me, slot, item);
        return None;
    }
    Some((v, item, same))
}

// Asks plugins before a behaviour acts. False after a cancel or a swap that dispensed elsewhere.
fn pass(level: &mut dyn Level, pos: Pos, s: u32, me: &mut Cont, slot: usize, v: [f64; 3]) -> bool {
    gate(level, pos, s, me, slot, v).is_some()
}

// Runs the gate of a behaviour that needs a living entity in front.
fn pass_entity(level: &mut dyn Level, pos: Pos, s: u32, me: &mut Cont, slot: usize) -> bool {
    let target = offset(pos, facing(s));
    !dispense_listening() || !living_ahead(level, target) || pass(level, pos, s, me, slot, [0.0; 3])
}

fn target_vec(t: Pos) -> [f64; 3] {
    [t[0] as f64, t[1] as f64, t[2] as f64]
}

fn step_vec(dir: Dir) -> [f64; 3] {
    let st = dir.step();
    [st[0] as f64, st[1] as f64, st[2] as f64]
}

// True when a living entity stands in a block.
fn living_ahead(level: &dyn Level, target: Pos) -> bool {
    let min = target_vec(target);
    let max = [min[0] + 1.0, min[1] + 1.0, min[2] + 1.0];
    level
        .entities_in_box(min, max)
        .iter()
        .any(|e| e.living && !e.spectator)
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

// Velocity of a shot along an aim.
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

// Shrinks the dispensed stack and keeps a remainder.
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

// Damages a dispensed tool.
fn hurt_tool(level: &mut dyn Level, me: &mut Cont, slot: usize, amount: i32) {
    crate::items::stack::hurt(&mut me.items[slot], amount, level);
}

// Drops one item.
fn drop_one(level: &mut dyn Level, pos: Pos, s: u32, me: &mut Cont, slot: usize) {
    let dir = facing(s);
    let one = one_of(me, slot);
    let [p, m] = item_launch(level, 6, dir, dispense_position(pos, dir, 0.7, [0.0; 3]));
    let Some((item, m)) = ask(pos, me, slot, m, None) else {
        return;
    };
    if item.item != one.item {
        if drops_plainly(&item) {
            spawn_item(level, &item, p, m);
        } else {
            chain(level, pos, s, me, slot, item);
        }
        return;
    }
    me.items[slot].count -= 1;
    spawn_item(level, &item, p, m);
}

// Random draws of a level for the float providers of a sound.
struct LevelDraw<'a>(&'a mut dyn Level);

impl Draw for LevelDraw<'_> {
    fn float(&mut self) -> f32 {
        self.0.next_float()
    }

    fn gaussian(&mut self) -> f64 {
        let level = &mut *self.0;
        polar_gaussian(&mut || level.next_double())
    }
}

fn play(level: &mut dyn Level, at: [f64; 3], sound: &DispenseSound) {
    let volume = sound.volume.sample(&mut LevelDraw(&mut *level));
    let pitch = sound.pitch.sample(&mut LevelDraw(&mut *level));
    level.sound(at, &sound.sound, volume, pitch);
}

// The point half a block out of the front face.
fn front_edge(pos: Pos, dir: Dir) -> [f64; 3] {
    dispense_position(pos, dir, 0.5, [0.0; 3])
}

// The animation of a behaviour that stopped the list.
fn animate(level: &mut dyn Level, pos: Pos, dir: Dir, kind: &Kind) {
    if !matches!(kind, Kind::InsertIntoContainer) {
        level.level_event(2000, pos, dir.id() as i32);
    }
}

// The sound of a behaviour that succeeded.
fn success_sound(level: &mut dyn Level, pos: Pos, dir: Dir, kind: &Kind) {
    match kind {
        Kind::InsertIntoContainer => {}
        Kind::ShootProjectile(shot) => {
            let sound = shot.sound.clone().unwrap_or_else(DispenseSound::launch);
            play(level, front_edge(pos, dir), &sound);
        }
        Kind::FillBottle => {
            level.sound(front_edge(pos, dir), "minecraft:item.bottle.fill", 1.0, 1.0);
        }
        Kind::Ignite => {
            let pitch = level.next_float() * 0.4 + 0.8;
            let at = center(offset(pos, dir));
            level.sound(at, "minecraft:item.flintandsteel.use", 1.0, pitch);
        }
        _ => level.level_event(1000, pos, 0),
    }
}

// The sound of a behaviour that stopped the list without acting.
fn failure_sound(level: &mut dyn Level, pos: Pos, kind: &Kind) {
    if !matches!(kind, Kind::InsertIntoContainer) {
        level.level_event(1001, pos, 0);
    }
}

// Runs behaviours in order until one stops.
fn run(level: &mut dyn Level, pos: Pos, s: u32, me: &mut Cont, slot: usize, list: &[Kind]) {
    let dir = facing(s);
    for kind in list {
        let outcome = kinds::execute(level, pos, s, me, slot, kind);
        if outcome == Outcome::Failure {
            continue;
        }
        animate(level, pos, dir, kind);
        if outcome == Outcome::Success {
            success_sound(level, pos, dir, kind);
        } else {
            failure_sound(level, pos, kind);
        }
        return;
    }
    level.level_event(1001, pos, 0);
    level.level_event(2000, pos, dir.id() as i32);
}

// Dispenses a slot with the behaviours its item names.
fn dispense(level: &mut dyn Level, pos: Pos, s: u32, me: &mut Cont, slot: usize) {
    let list = of_stack(&me.items[slot]);
    run(level, pos, s, me, slot, &list);
}

// The behaviours of every dropper.
fn dropper_list() -> Vec<Kind> {
    magnetite_entity::dispense::registry_entry("minecraft:dropper")
        .unwrap_or_else(|| vec![Kind::InsertIntoContainer, Kind::DropItem])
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
        if crate::asks::failed_dispense(pos) {
            level.level_event(1001, pos, 0);
        }
        crate::game_event(level, crate::GameEvent::BlockActivate, pos, None, Some(s));
        return;
    };
    if crate::asks::pre_dispense(pos, &me.items[slot], slot) {
        return;
    }
    if dropper {
        run(level, pos, s, &mut me, slot, &dropper_list());
    } else {
        dispense(level, pos, s, &mut me, slot);
    }
    if me.items[slot].count <= 0 {
        me.items[slot] = ItemStack::empty();
    }
    me.touch();
    me.store(level);
}

/// Makes the dispenser or dropper at a position give one item now.
pub fn dispense_now(level: &mut dyn Level, pos: Pos, dropper: bool) -> bool {
    let s = level.block(pos);
    let wanted = if dropper {
        "minecraft:dropper"
    } else {
        "minecraft:dispenser"
    };
    let found = state::is(s, wanted);
    if found {
        dispense_from(level, s, pos, dropper);
    }
    found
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
