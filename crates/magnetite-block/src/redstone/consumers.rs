// Lamps, note blocks, tnt, bells, crafters and copper bulbs.

use super::data::{instrument, instrument_works_above};
use super::has_neighbor_signal;
use crate::asks::Primer;
use crate::behaviour::{Behaviour, PlaceContext, Shot, UseAction, UseContext, UseResult};
use crate::level::{Dir, EntityRef, Level, Pos, center, offset};
use crate::plugin::Who;
use crate::state::{self, block_id};
use crate::ticking;
use crate::update::{remove_block, set_block};
use magnetite_nbt::{Compound, Tag};
use magnetite_world::BlockEntity;
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

fn dir_of(s: u32, key: &str) -> Dir {
    state::prop(s, key)
        .and_then(Dir::from_name)
        .unwrap_or(Dir::North)
}

// Redstone lamp.
struct Lamp;

impl Behaviour for Lamp {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        Some(state::with_flag(
            default,
            "lit",
            has_neighbor_signal(level, ctx.pos),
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
        let lit = state::flag(s, "lit");
        if lit != has_neighbor_signal(level, pos) {
            if lit {
                level.schedule_tick(pos, block_id(s), 4, 0);
            } else if crate::plugin::switches_fully(pos, true) {
                set_block(level, pos, state::with_flag(s, "lit", true), 2);
            }
        }
    }

    fn tick(&self, level: &mut dyn Level, s: u32, pos: Pos) {
        if state::flag(s, "lit")
            && !has_neighbor_signal(level, pos)
            && crate::plugin::switches_fully(pos, false)
        {
            set_block(level, pos, state::with_flag(s, "lit", false), 2);
        }
    }
}

// Note block.
struct Note;

fn set_instrument(level: &dyn Level, pos: Pos, s: u32) -> u32 {
    let above = instrument(level.block(offset(pos, Dir::Up)));
    if instrument_works_above(above) {
        return state::with(s, "instrument", above);
    }
    let below = instrument(level.block(offset(pos, Dir::Down)));
    let below = if instrument_works_above(below) {
        "harp"
    } else {
        below
    };
    state::with(s, "instrument", below)
}

fn play_note(level: &mut dyn Level, s: u32, pos: Pos, by: Option<i32>) {
    let inst = state::prop(s, "instrument").unwrap_or("harp");
    if instrument_works_above(inst) || state::is_air(level.block(offset(pos, Dir::Up))) {
        level.block_event(pos, block_id(s), 0, 0);
        // Allays, sensors and wardens hear the note through the game event.
        crate::game_event(level, crate::GameEvent::NoteBlockPlay, pos, by, None);
    }
}

// Sound of the head above a note block.
fn head_sound(level: &dyn Level, pos: Pos) -> Option<String> {
    let head = level.block_entity(offset(pos, Dir::Up))?;
    let sound = head.data.get("note_block_sound")?.as_str()?;
    Some(sound.to_owned())
}

fn note_sound(level: &dyn Level, pos: Pos, inst: &str) -> Option<String> {
    let name = match inst {
        "zombie" => "imitate.zombie",
        "skeleton" => "imitate.skeleton",
        "creeper" => "imitate.creeper",
        "dragon" => "imitate.ender_dragon",
        "wither_skeleton" => "imitate.wither_skeleton",
        "piglin" => "imitate.piglin",
        "custom_head" => return head_sound(level, pos),
        other => other,
    };
    Some(format!("minecraft:block.note_block.{name}"))
}

impl Behaviour for Note {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        Some(set_instrument(level, ctx.pos, default))
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        dir: Dir,
        _np: Pos,
        _n: u32,
    ) -> u32 {
        if dir.axis() == "y" {
            set_instrument(level, pos, s)
        } else {
            s
        }
    }

    fn neighbor_changed(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        _source: u32,
        _moved: bool,
    ) {
        let signal = has_neighbor_signal(level, pos);
        if signal != state::flag(s, "powered") && crate::plugin::switches_fully(pos, signal) {
            if signal {
                play_note(level, s, pos, None);
            }
            set_block(level, pos, state::with_flag(s, "powered", signal), 3);
        }
    }

    fn use_item_on(
        &self,
        _level: &mut dyn Level,
        _s: u32,
        _pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        // Heads go on top instead.
        let head = crate::items::stack::in_tag(
            "minecraft:item",
            "minecraft:noteblock_top_instruments",
            ctx.item.item,
        );
        if ctx.item.count > 0 && head && ctx.face == Dir::Up {
            UseResult::Pass
        } else {
            UseResult::TryEmptyHand
        }
    }

    fn use_without_item(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        let note = (state::int(s, "note") + 1) % 25;
        let new = state::with_int(s, "note", note);
        set_block(level, pos, new, 3);
        play_note(level, new, pos, Some(ctx.player));
        UseResult::Success
    }

    fn attack(&self, level: &mut dyn Level, s: u32, pos: Pos, player: i32) {
        play_note(level, s, pos, Some(player));
    }

    fn triggered_event(&self, level: &mut dyn Level, s: u32, pos: Pos, _b0: u8, _b1: u8) -> bool {
        let mut inst = state::prop(s, "instrument").unwrap_or("harp");
        let mut note = state::int(s, "note");
        // Plugins hear the note here.
        let asked;
        if crate::plugin::listening(crate::plugin::kinds::NOTE_PLAY) {
            let Some(answer) = crate::plugin::note_play(pos, inst, note) else {
                return false;
            };
            asked = answer;
            inst = &asked.0;
            note = asked.1.clamp(0, 24);
        }
        let pitch = if instrument_works_above(inst) {
            1.0
        } else {
            2f32.powf((note - 12) as f32 / 12.0)
        };
        let Some(sound) = note_sound(level, pos, inst) else {
            return false;
        };
        level.record_sound(center(pos), &sound, 3.0, pitch);
        true
    }
}

// Tnt.
struct Tnt;

/// Spawns a primed tnt entity with a fuse.
pub fn spawn_primed_tnt(level: &mut dyn Level, pos: Pos, fuse: i16) {
    spawn_owned_tnt(level, pos, fuse, None);
}

// Saved form of a uuid.
fn uuid_ints(uuid: u128) -> Tag {
    Tag::IntArray(
        [96, 64, 32, 0]
            .map(|shift| (uuid >> shift) as u32 as i32)
            .to_vec(),
    )
}

// Primed tnt that remembers who lit it.
fn spawn_owned_tnt(level: &mut dyn Level, pos: Pos, fuse: i16, owner: Option<u128>) {
    let at = [pos[0] as f64 + 0.5, pos[1] as f64, pos[2] as f64 + 0.5];
    let data = lit_tnt(level, fuse, owner);
    level.spawn_entity("minecraft:tnt", at, data);
    level.sound(at, "minecraft:entity.tnt.primed", 1.0, 1.0);
}

/// Saved form of tnt that hops up after it was lit.
pub fn lit_tnt(level: &mut dyn Level, fuse: i16, owner: Option<u128>) -> Compound {
    let turn = level.next_double() * std::f64::consts::TAU;
    let hop = [-turn.sin() * 0.02, f64::from(0.2f32), -turn.cos() * 0.02];
    let mut data = Compound::new();
    data.insert("Motion".into(), Tag::List(hop.map(Tag::Double).to_vec()));
    data.insert("fuse".into(), Tag::Short(fuse));
    if let Some(u) = owner {
        data.insert("owner".into(), uuid_ints(u));
    }
    data
}

/// Primes the tnt block at a position without removing it.
pub fn prime_tnt(level: &mut dyn Level, pos: Pos, primer: Primer) -> bool {
    prime_tnt_by(level, pos, primer, None)
}

/// Primes the tnt block for an entity that lit it.
pub fn prime_tnt_by(
    level: &mut dyn Level,
    pos: Pos,
    primer: Primer,
    by: Option<(i32, u128)>,
) -> bool {
    if level.rule("tnt_explodes") == 0 || crate::asks::tnt_prime(pos, primer) {
        return false;
    }
    spawn_owned_tnt(level, pos, 80, by.map(|b| b.1));
    crate::game_event(
        level,
        crate::GameEvent::PrimeFuse,
        pos,
        by.map(|b| b.0),
        None,
    );
    true
}

impl Behaviour for Tnt {
    fn on_place(&self, level: &mut dyn Level, s: u32, pos: Pos, old: u32, _moved: bool) {
        if block_id(old) != block_id(s)
            && has_neighbor_signal(level, pos)
            && prime_tnt(level, pos, Primer::Redstone)
        {
            remove_block(level, pos, false);
        }
    }

    fn neighbor_changed(
        &self,
        level: &mut dyn Level,
        _s: u32,
        pos: Pos,
        _source: u32,
        _moved: bool,
    ) {
        if has_neighbor_signal(level, pos) && prime_tnt(level, pos, Primer::Redstone) {
            remove_block(level, pos, false);
        }
    }

    fn player_will_destroy(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        player: i32,
        creative: bool,
    ) {
        if !creative && state::flag(s, "unstable") {
            prime_tnt(level, pos, Primer::Break(player));
        }
    }

    fn use_item_on(
        &self,
        level: &mut dyn Level,
        _s: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        let name = super::container::item_name(ctx.item.item);
        let fire_charge = name == "minecraft:fire_charge";
        if name != "minecraft:flint_and_steel" && !fire_charge {
            return UseResult::TryEmptyHand;
        }
        let lighter = level.player_facts(ctx.player).map(|f| (ctx.player, f.uuid));
        if prime_tnt_by(level, pos, Primer::Player(ctx.player), lighter) {
            set_block(level, pos, 0, 11);
            if fire_charge && !ctx.creative {
                ctx.item.count -= 1;
            }
        } else if level.rule("tnt_explodes") == 0 {
            ctx.actions.push(crate::behaviour::UseAction::Overlay(
                "block.minecraft.tnt.disabled",
                Vec::new(),
            ));
            return UseResult::Pass;
        }
        UseResult::Success
    }

    fn projectile_hit(
        &self,
        level: &mut dyn Level,
        _s: u32,
        pos: Pos,
        _hit: [f64; 3],
        _face: Dir,
        shot: &Shot<'_>,
    ) {
        // A burning projectile lights it for its living owner.
        if !shot.burning || !shot.may_interact || shot.adventure {
            return;
        }
        if prime_tnt_by(
            level,
            pos,
            Primer::Projectile(shot.owner.map(|o| o.0)),
            shot.owner,
        ) {
            remove_block(level, pos, false);
        }
    }
}

// Bell.
struct Bell;

fn bell_connected(s: u32) -> Dir {
    match state::prop(s, "attachment") {
        Some("floor") => Dir::Up,
        Some("ceiling") => Dir::Down,
        _ => dir_of(s, "facing").opposite(),
    }
}

fn can_attach(level: &dyn Level, pos: Pos, dir: Dir) -> bool {
    super::face_sturdy(level, offset(pos, dir), dir.opposite())
}

/// Rings a bell for the entity that hit it.
pub fn ring_bell(level: &mut dyn Level, pos: Pos, dir: Option<Dir>, by: Option<i32>) -> bool {
    let s = level.block(pos);
    if !state::is(s, "minecraft:bell") {
        return false;
    }
    let dir = dir.unwrap_or_else(|| dir_of(s, "facing"));
    if crate::asks::bell_ring(pos, dir, by) {
        return false;
    }
    level.block_event(pos, block_id(s), 1, dir.id() as u8);
    level.sound(center(pos), "minecraft:block.bell.use", 2.0, 1.0);
    crate::game_event(level, crate::GameEvent::BlockChange, pos, by, None);
    let now = level.game_time();
    let mut rung = rung_bells();
    rung.retain(|_, at| (0..BELL_SHAKE).contains(&(now - *at)));
    rung.insert((level.dimension().to_owned(), pos), now);
    true
}

/// Ticks a bell shakes after a ring.
const BELL_SHAKE: i64 = 50;

// Game time of the last ring of every bell that still shakes.
type Rung = HashMap<(String, Pos), i64>;

fn rung_bells() -> MutexGuard<'static, Rung> {
    static R: OnceLock<Mutex<Rung>> = OnceLock::new();
    R.get_or_init(Default::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// Ticks the bell at a position has shaken since its last ring.
pub fn bell_shaking(level: &dyn Level, pos: Pos) -> Option<i32> {
    if !state::is(level.block(pos), "minecraft:bell") {
        return None;
    }
    let at = *rung_bells().get(&(level.dimension().to_owned(), pos))?;
    let ticks = level.game_time() - at;
    (0..BELL_SHAKE).contains(&ticks).then_some(ticks as i32)
}

fn proper_hit(s: u32, face: Dir, click_y: f64) -> bool {
    if face.axis() == "y" || click_y > 0.8123999834060669 {
        return false;
    }
    let facing = dir_of(s, "facing");
    match state::prop(s, "attachment") {
        Some("floor") => facing.axis() == face.axis(),
        Some("single_wall") | Some("double_wall") => facing.axis() != face.axis(),
        Some("ceiling") => true,
        _ => false,
    }
}

impl Behaviour for Bell {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let face = ctx.face;
        let pos = ctx.pos;
        if face.axis() == "y" {
            let att = if face == Dir::Down {
                "ceiling"
            } else {
                "floor"
            };
            let s = state::with(
                state::with(default, "attachment", att),
                "facing",
                ctx.horizontal_facing().name(),
            );
            return self.can_survive(level, s, pos).then_some(s);
        }
        let sturdy = |p: Pos, d: Dir| super::face_sturdy(level, p, d);
        let double = (face.axis() == "x"
            && sturdy(offset(pos, Dir::West), Dir::East)
            && sturdy(offset(pos, Dir::East), Dir::West))
            || (face.axis() == "z"
                && sturdy(offset(pos, Dir::North), Dir::South)
                && sturdy(offset(pos, Dir::South), Dir::North));
        let mut s = state::with(
            state::with(default, "facing", face.opposite().name()),
            "attachment",
            if double { "double_wall" } else { "single_wall" },
        );
        if self.can_survive(level, s, pos) {
            return Some(s);
        }
        let below = super::face_sturdy(level, offset(pos, Dir::Down), Dir::Up);
        s = state::with(s, "attachment", if below { "floor" } else { "ceiling" });
        self.can_survive(level, s, pos).then_some(s)
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        dir: Dir,
        _np: Pos,
        n: u32,
    ) -> u32 {
        let att = state::prop(s, "attachment").unwrap_or("floor");
        let connected = bell_connected(s).opposite();
        if connected == dir && !self.can_survive(level, s, pos) && att != "double_wall" {
            return 0;
        }
        if dir.axis() == dir_of(s, "facing").axis() {
            if att == "double_wall" && !ticking::face_sturdy(n, dir.opposite()) {
                return state::with(
                    state::with(s, "attachment", "single_wall"),
                    "facing",
                    dir.opposite().name(),
                );
            }
            if att == "single_wall"
                && connected.opposite() == dir
                && ticking::face_sturdy(n, dir_of(s, "facing").opposite())
            {
                return state::with(s, "attachment", "double_wall");
            }
        }
        s
    }

    fn can_survive(&self, level: &dyn Level, s: u32, pos: Pos) -> bool {
        let c = bell_connected(s).opposite();
        if c == Dir::Up {
            super::face_center(level, offset(pos, Dir::Up), Dir::Down)
        } else {
            can_attach(level, pos, c)
        }
    }

    fn neighbor_changed(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        _source: u32,
        _moved: bool,
    ) {
        let signal = has_neighbor_signal(level, pos);
        if signal != state::flag(s, "powered") && crate::plugin::switches_fully(pos, signal) {
            if signal {
                ring_bell(level, pos, None, None);
            }
            set_block(level, pos, state::with_flag(s, "powered", signal), 3);
        }
    }

    fn use_without_item(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        if proper_hit(s, ctx.face, ctx.hit[1] - pos[1] as f64) {
            if ring_bell(level, pos, Some(ctx.face), Some(ctx.player)) {
                ctx.actions.push(UseAction::Stat("minecraft:bell_ring"));
            }
            UseResult::Success
        } else {
            UseResult::Pass
        }
    }

    fn projectile_hit(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        hit: [f64; 3],
        face: Dir,
        shot: &Shot<'_>,
    ) {
        if proper_hit(s, face, hit[1] - pos[1] as f64) {
            let owner = shot.owner.map(|o| o.0);
            let owner = owner.filter(|id| level.player_facts(*id).is_some());
            if ring_bell(level, pos, Some(face), owner)
                && let Some(id) = owner
            {
                level.award_stat(id, "minecraft:bell_ring");
            }
        }
    }

    fn triggered_event(
        &self,
        _level: &mut dyn Level,
        _s: u32,
        _pos: Pos,
        _b0: u8,
        _b1: u8,
    ) -> bool {
        true
    }

    fn new_block_entity(&self, _s: u32) -> Option<BlockEntity> {
        Some(BlockEntity::new("minecraft:bell"))
    }
}

// Crafter.
struct Crafter;

/// Function that crafts for a crafter at a position.
pub type CrafterFn = fn(&mut dyn Level, Pos, u32);

static CRAFTER: OnceLock<CrafterFn> = OnceLock::new();

/// Sets the function that runs when a crafter fires.
pub fn set_crafter_hook(f: CrafterFn) {
    let _ = CRAFTER.set(f);
}

/// Direction a crafter outputs to.
pub fn crafter_front(s: u32) -> Dir {
    state::prop(s, "orientation")
        .and_then(|o| o.split('_').next())
        .and_then(Dir::from_name)
        .unwrap_or(Dir::North)
}

fn set_crafter_triggered(level: &mut dyn Level, pos: Pos, on: bool) {
    if let Some(be) = level.block_entity_mut(pos) {
        be.data.insert("triggered".into(), Tag::Int(i32::from(on)));
    }
}

/// Redstone signal of a crafter from its filled and disabled slots.
pub fn crafter_signal(level: &dyn Level, pos: Pos) -> i32 {
    let Some(be) = level.block_entity(pos) else {
        return 0;
    };
    let items = super::container::read_items(be, 9);
    let disabled: Vec<i64> = match be.data.get("disabled_slots") {
        Some(Tag::IntArray(v)) => v.iter().map(|&x| x as i64).collect(),
        _ => Vec::new(),
    };
    (0..9)
        .filter(|&i| items[i].count > 0 || disabled.contains(&(i as i64)))
        .count() as i32
}

pub(super) fn tick_crafter(level: &mut dyn Level, pos: Pos) {
    let s = level.block(pos);
    if !state::is(s, "minecraft:crafter") {
        return;
    }
    let left = level
        .block_entity(pos)
        .and_then(|b| b.data.get("crafting_ticks_remaining"))
        .and_then(Tag::as_i64)
        .unwrap_or(0) as i32;
    let remaining = left.saturating_sub(1);
    if remaining >= 0 {
        if let Some(be) = level.block_entity_mut(pos) {
            be.data
                .insert("crafting_ticks_remaining".into(), Tag::Int(remaining));
        }
        if remaining == 0 {
            set_block(level, pos, state::with_flag(s, "crafting", false), 3);
        }
    }
}

/// Tells a crafter that a craft started.
pub fn crafter_start_crafting(level: &mut dyn Level, pos: Pos) {
    let s = level.block(pos);
    if let Some(be) = level.block_entity_mut(pos) {
        be.data
            .insert("crafting_ticks_remaining".into(), Tag::Int(6));
    }
    set_block(level, pos, state::with_flag(s, "crafting", true), 2);
}

impl Behaviour for Crafter {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let front = ctx.nearest_looking_direction().opposite();
        let top = match front {
            Dir::Down => ctx.horizontal_facing().opposite(),
            Dir::Up => ctx.horizontal_facing(),
            _ => Dir::Up,
        };
        let s = state::with(
            default,
            "orientation",
            &format!("{}_{}", front.name(), top.name()),
        );
        Some(state::with_flag(
            s,
            "triggered",
            has_neighbor_signal(level, ctx.pos),
        ))
    }

    fn placed_by(&self, level: &mut dyn Level, s: u32, pos: Pos, _player: Option<i32>) {
        if state::flag(s, "triggered") {
            level.schedule_tick(pos, block_id(s), 4, 0);
        }
    }

    fn neighbor_changed(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        _source: u32,
        _moved: bool,
    ) {
        let should = has_neighbor_signal(level, pos);
        let triggered = state::flag(s, "triggered");
        if should && !triggered {
            level.schedule_tick(pos, block_id(s), 4, 0);
            set_block(level, pos, state::with_flag(s, "triggered", true), 2);
            set_crafter_triggered(level, pos, true);
        } else if !should && triggered {
            let new = state::with_flag(state::with_flag(s, "triggered", false), "crafting", false);
            set_block(level, pos, new, 2);
            set_crafter_triggered(level, pos, false);
        }
    }

    fn tick(&self, level: &mut dyn Level, s: u32, pos: Pos) {
        match CRAFTER.get() {
            Some(f) => f(level, pos, s),
            None => level.level_event(1050, pos, 0),
        }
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

    fn analog_output(&self, level: &dyn Level, _s: u32, pos: Pos) -> Option<i32> {
        Some(crafter_signal(level, pos))
    }

    fn new_block_entity(&self, s: u32) -> Option<BlockEntity> {
        let mut be = BlockEntity::new("minecraft:crafter");
        be.data.insert("Items".into(), Tag::List(Vec::new()));
        be.data
            .insert("crafting_ticks_remaining".into(), Tag::Int(0));
        be.data
            .insert("disabled_slots".into(), Tag::IntArray(Vec::new()));
        be.data.insert(
            "triggered".into(),
            Tag::Int(i32::from(state::flag(s, "triggered"))),
        );
        Some(be)
    }
}

// Copper bulb.
struct Bulb;

impl Bulb {
    fn check_and_flip(&self, level: &mut dyn Level, s: u32, pos: Pos) {
        let signal = has_neighbor_signal(level, pos);
        if signal != state::flag(s, "powered") && crate::plugin::switches_fully(pos, signal) {
            let mut new = s;
            if !state::flag(s, "powered") {
                new = state::with_flag(new, "lit", !state::flag(new, "lit"));
                let sound = if state::flag(new, "lit") {
                    "minecraft:block.copper_bulb.turn_on"
                } else {
                    "minecraft:block.copper_bulb.turn_off"
                };
                level.sound(center(pos), sound, 1.0, 1.0);
            }
            set_block(level, pos, state::with_flag(new, "powered", signal), 3);
        }
    }
}

impl Behaviour for Bulb {
    fn on_place(&self, level: &mut dyn Level, s: u32, pos: Pos, old: u32, _moved: bool) {
        if block_id(old) != block_id(s) {
            self.check_and_flip(level, s, pos);
        }
    }

    fn neighbor_changed(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        _source: u32,
        _moved: bool,
    ) {
        self.check_and_flip(level, s, pos);
    }

    fn analog_output(&self, level: &dyn Level, _s: u32, pos: Pos) -> Option<i32> {
        Some(if state::flag(level.block(pos), "lit") {
            15
        } else {
            0
        })
    }

    fn is_randomly_ticking(&self, s: u32) -> bool {
        weathering(s).is_some_and(|b| b.is_randomly_ticking(s))
    }

    fn random_tick(&self, level: &mut dyn Level, s: u32, pos: Pos) {
        if let Some(b) = weathering(s) {
            b.random_tick(level, s, pos);
        }
    }
}

// Oxidation of copper blocks lives with the ticking blocks.
pub(super) fn weathering(s: u32) -> Option<&'static dyn Behaviour> {
    crate::ticking::lookup(state::name(s))
}

// Redstone ore.
struct Ore;

// Lights ore when plugins let the entity change it.
fn light_ore(level: &mut dyn Level, s: u32, pos: Pos, by: Who<'_>) {
    let lit = state::with_flag(s, "lit", true);
    if s != lit && !crate::plugin::entity_change_block(by, pos, lit) {
        set_block(level, pos, lit, 3);
    }
}

/// An entity stepped on redstone ore.
pub fn step_on_ore(level: &mut dyn Level, pos: Pos, by: &EntityRef) {
    let s = level.block(pos);
    if state::name(s).ends_with("redstone_ore") && !crate::plugin::trigger(by, pos) {
        light_ore(level, s, pos, by.into());
    }
}

impl Behaviour for Ore {
    fn attack(&self, level: &mut dyn Level, s: u32, pos: Pos, player: i32) {
        light_ore(level, s, pos, Who::player(player, pos));
    }

    fn use_item_on(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        light_ore(level, s, pos, Who::player(ctx.player, pos));
        // Only a block that fits next to it goes on.
        if ctx.places_block(level, pos) {
            UseResult::Pass
        } else {
            UseResult::Success
        }
    }

    fn is_randomly_ticking(&self, s: u32) -> bool {
        state::flag(s, "lit")
    }

    fn random_tick(&self, level: &mut dyn Level, s: u32, pos: Pos) {
        if state::flag(s, "lit") {
            let dark = state::with_flag(s, "lit", false);
            crate::plugin::set_if(level, crate::plugin::kinds::BLOCK_FADE, pos, dark, 3);
        }
    }
}

static ORE: Ore = Ore;
static LAMP: Lamp = Lamp;
static NOTE: Note = Note;
static TNT: Tnt = Tnt;
static BELL: Bell = Bell;
static CRAFTER_BLOCK: Crafter = Crafter;
static BULB: Bulb = Bulb;

pub(super) fn lookup(name: &str) -> Option<&'static dyn Behaviour> {
    if name.ends_with("copper_bulb") {
        return Some(&BULB);
    }
    if name.ends_with("redstone_ore") {
        return Some(&ORE);
    }
    match name {
        "redstone_lamp" => Some(&LAMP),
        "note_block" => Some(&NOTE),
        "tnt" => Some(&TNT),
        "bell" => Some(&BELL),
        "crafter" => Some(&CRAFTER_BLOCK),
        _ => None,
    }
}
