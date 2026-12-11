// Pistons, sticky pistons, piston heads and moving blocks.

use super::data::{Push, push_reaction};
use super::{has_signal, java_hash_order};
use crate::behaviour::{Behaviour, PlaceContext, UseContext, UseResult, behaviour};
use crate::level::{Dir, Level, Pos, flags, offset};
use crate::state::{self, block_id, default_of};
use crate::update::{
    neighbor_changed, remove_block, set_block, update_neighbors_at, update_neighbour_shapes,
    update_or_destroy,
};
use magnetite_nbt::{Compound, Tag};
use magnetite_world::BlockEntity;

struct Base {
    sticky: bool,
}
struct Head;
struct Moving;

static PISTON: Base = Base { sticky: false };
static STICKY: Base = Base { sticky: true };

pub(super) fn lookup(name: &str) -> Option<&'static dyn Behaviour> {
    match name {
        "piston" => Some(&PISTON),
        "sticky_piston" => Some(&STICKY),
        "piston_head" => Some(&Head),
        "moving_piston" => Some(&Moving),
        _ => None,
    }
}

fn facing(s: u32) -> Dir {
    state::prop(s, "facing")
        .and_then(Dir::from_name)
        .unwrap_or(Dir::North)
}

fn rel(pos: Pos, dir: Dir, n: i32) -> Pos {
    let s = dir.step();
    [pos[0] + s[0] * n, pos[1] + s[1] * n, pos[2] + s[2] * n]
}

fn is_piston(s: u32) -> bool {
    matches!(
        state::name(s),
        "minecraft:piston" | "minecraft:sticky_piston"
    )
}

fn is_moving(s: u32) -> bool {
    state::is(s, "minecraft:moving_piston")
}

/// True when a piston can move the block, like vanilla isPushable.
pub fn is_pushable(
    level: &dyn Level,
    pos: Pos,
    s: u32,
    dir: Dir,
    allow_destroyable: bool,
    connection: Dir,
) -> bool {
    let ty = level.dim_type();
    let (min_y, max_y) = (ty.min_y, ty.max_y());
    if pos[1] < min_y || pos[1] > max_y {
        return false;
    }
    if state::is_air(s) {
        return true;
    }
    if dir == Dir::Down && pos[1] == min_y {
        return false;
    }
    if dir == Dir::Up && pos[1] == max_y {
        return false;
    }
    if !is_piston(s) {
        if magnetite_data::block_data::destroy_time(s) < 0.0 {
            return false;
        }
        match push_reaction(s) {
            Push::Immovable => return false,
            Push::Popped => return allow_destroyable,
            Push::Push => return dir == connection,
            _ => {}
        }
    } else if state::flag(s, "extended") {
        return false;
    }
    magnetite_data::block_data::block_entity(s).is_none()
}

fn is_sticky_block(s: u32) -> bool {
    matches!(
        state::name(s),
        "minecraft:slime_block" | "minecraft:honey_block"
    )
}

fn can_stick(a: u32, b: u32) -> bool {
    let honey = |s| state::is(s, "minecraft:honey_block");
    let slime = |s| state::is(s, "minecraft:slime_block");
    if (honey(a) && slime(b)) || (slime(a) && honey(b)) {
        return false;
    }
    is_sticky_block(a) || is_sticky_block(b)
}

/// Finds the blocks a piston moves, like vanilla PistonStructureResolver.
pub struct Resolver<'a> {
    level: &'a dyn Level,
    piston: Pos,
    extending: bool,
    start: Pos,
    push_dir: Dir,
    piston_dir: Dir,
    /// Blocks to push in move order.
    pub to_push: Vec<Pos>,
    /// Blocks the push breaks.
    pub to_destroy: Vec<Pos>,
}

impl<'a> Resolver<'a> {
    /// Resolver for a piston at a position.
    pub fn new(level: &'a dyn Level, piston: Pos, dir: Dir, extending: bool) -> Self {
        let (push_dir, start) = if extending {
            (dir, offset(piston, dir))
        } else {
            (dir.opposite(), rel(piston, dir, 2))
        };
        Self {
            level,
            piston,
            extending,
            start,
            push_dir,
            piston_dir: dir,
            to_push: Vec::new(),
            to_destroy: Vec::new(),
        }
    }

    /// True when the push is possible.
    pub fn resolve(&mut self) -> bool {
        self.to_push.clear();
        self.to_destroy.clear();
        let next = self.level.block(self.start);
        if !is_pushable(
            self.level,
            self.start,
            next,
            self.push_dir,
            false,
            self.piston_dir,
        ) {
            if self.extending && push_reaction(next) == Push::Popped {
                self.to_destroy.push(self.start);
                return true;
            }
            return false;
        }
        if !self.add_block_line(self.start, self.push_dir) {
            return false;
        }
        let mut i = 0;
        while i < self.to_push.len() {
            let p = self.to_push[i];
            if is_sticky_block(self.level.block(p)) && !self.add_branching(p) {
                return false;
            }
            i += 1;
        }
        true
    }

    fn add_block_line(&mut self, start: Pos, dir: Dir) -> bool {
        let mut next = self.level.block(start);
        if state::is_air(next) {
            return true;
        }
        if !is_pushable(self.level, start, next, self.push_dir, false, dir) {
            return true;
        }
        if start == self.piston || self.to_push.contains(&start) {
            return true;
        }
        let mut count = 1;
        if count + self.to_push.len() > 12 {
            return false;
        }
        while is_sticky_block(next) {
            let p = rel(start, self.push_dir.opposite(), count as i32);
            let prev = next;
            next = self.level.block(p);
            if state::is_air(next)
                || !can_stick(prev, next)
                || !is_pushable(
                    self.level,
                    p,
                    next,
                    self.push_dir,
                    false,
                    self.push_dir.opposite(),
                )
                || p == self.piston
            {
                break;
            }
            count += 1;
            if count + self.to_push.len() > 12 {
                return false;
            }
        }
        let mut added = 0;
        for i in (0..count).rev() {
            self.to_push
                .push(rel(start, self.push_dir.opposite(), i as i32));
            added += 1;
        }
        let mut i = 1;
        loop {
            let p = rel(start, self.push_dir, i);
            if let Some(collision) = self.to_push.iter().position(|&x| x == p) {
                self.reorder(added, collision);
                for j in 0..=(collision + added) {
                    let bp = self.to_push[j];
                    if is_sticky_block(self.level.block(bp)) && !self.add_branching(bp) {
                        return false;
                    }
                }
                return true;
            }
            next = self.level.block(p);
            if state::is_air(next) {
                return true;
            }
            if !is_pushable(self.level, p, next, self.push_dir, true, self.push_dir)
                || p == self.piston
            {
                return false;
            }
            if push_reaction(next) == Push::Popped {
                self.to_destroy.push(p);
                return true;
            }
            if self.to_push.len() >= 12 {
                return false;
            }
            self.to_push.push(p);
            added += 1;
            i += 1;
        }
    }

    fn reorder(&mut self, added: usize, collision: usize) {
        let len = self.to_push.len();
        let head: Vec<Pos> = self.to_push[..collision].to_vec();
        let last: Vec<Pos> = self.to_push[len - added..].to_vec();
        let mid: Vec<Pos> = self.to_push[collision..len - added].to_vec();
        self.to_push = head;
        self.to_push.extend(last);
        self.to_push.extend(mid);
    }

    fn add_branching(&mut self, from: Pos) -> bool {
        let from_state = self.level.block(from);
        for d in Dir::ALL {
            if d.axis() != self.push_dir.axis() {
                let n = offset(from, d);
                let ns = self.level.block(n);
                if can_stick(ns, from_state) && !self.add_block_line(n, d) {
                    return false;
                }
            }
        }
        true
    }
}

fn neighbor_signal(level: &dyn Level, pos: Pos, push_dir: Dir) -> bool {
    for d in Dir::ALL {
        if d != push_dir && has_signal(level, offset(pos, d), d) {
            return true;
        }
    }
    if has_signal(level, pos, Dir::Down) {
        return true;
    }
    let above = offset(pos, Dir::Up);
    for d in Dir::ALL {
        if d != Dir::Down && has_signal(level, offset(above, d), d) {
            return true;
        }
    }
    false
}

// Moving block entity data.

// Vanilla 26.3 block state codec, the id alone for a default state or an id with properties.
fn state_to_nbt(s: u32) -> Tag {
    let info = state::info(s);
    if s == info.default_state {
        return Tag::String(state::name(s).into());
    }
    let mut c = Compound::new();
    c.insert("id".into(), Tag::String(state::name(s).into()));
    let mut props = Compound::new();
    for (k, _) in info.properties {
        if let Some(v) = state::prop(s, k) {
            props.insert((*k).into(), Tag::String(v.into()));
        }
    }
    if !props.is_empty() {
        c.insert("properties".into(), Tag::Compound(props));
    }
    Tag::Compound(c)
}

fn state_from_nbt(c: &Compound) -> u32 {
    let Some(name) = c.get("id").or_else(|| c.get("Name")).and_then(Tag::as_str) else {
        return 0;
    };
    let Some(info) = magnetite_data::blocks::by_name(name) else {
        return 0;
    };
    let mut values: Vec<(String, String)> = Vec::new();
    if let Some(Tag::Compound(p)) = c.get("properties").or_else(|| c.get("Properties")) {
        for (k, v) in p {
            if let Some(v) = v.as_str() {
                values.push((k.clone(), v.to_owned()));
            }
        }
    }
    let refs: Vec<(&str, &str)> = values
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    info.state_with(&refs).unwrap_or(info.default_state)
}

struct Moving3 {
    moved: u32,
    dir: Dir,
    extending: bool,
    source: bool,
    progress_o: f32,
    progress: f32,
}

fn new_moving_be(moved: u32, dir: Dir, extending: bool, source: bool) -> BlockEntity {
    let mut be = BlockEntity::new("minecraft:piston");
    be.data.insert("blockState".into(), state_to_nbt(moved));
    be.data.insert("facing".into(), Tag::Int(dir.id() as i32));
    be.data.insert("progress".into(), Tag::Float(0.0));
    be.data.insert("ProgressNext".into(), Tag::Float(0.0));
    be.data
        .insert("extending".into(), Tag::Byte(extending as i8));
    be.data.insert("source".into(), Tag::Byte(source as i8));
    be
}

fn read_moving(level: &dyn Level, pos: Pos) -> Option<Moving3> {
    let be = level.block_entity(pos)?;
    if be.kind != "minecraft:piston" {
        return None;
    }
    let d = &be.data;
    let f = |k: &str| match d.get(k) {
        Some(Tag::Float(v)) => Some(*v),
        _ => None,
    };
    let b = |k: &str| d.get(k).and_then(Tag::as_i64).unwrap_or(0) != 0;
    let progress_o = f("progress").unwrap_or(0.0);
    Some(Moving3 {
        moved: match d.get("blockState") {
            Some(Tag::Compound(c)) => state_from_nbt(c),
            Some(Tag::String(s)) => magnetite_data::blocks::default_state(s).unwrap_or(0),
            _ => 0,
        },
        dir: Dir::from_id(d.get("facing").and_then(Tag::as_i64).unwrap_or(0) as i32)
            .unwrap_or(Dir::Down),
        extending: b("extending"),
        source: b("source"),
        progress_o,
        progress: f("ProgressNext").unwrap_or(progress_o),
    })
}

fn write_progress(level: &mut dyn Level, pos: Pos, progress_o: f32, progress: f32) {
    if let Some(be) = level.block_entity_mut(pos) {
        be.data.insert("progress".into(), Tag::Float(progress_o));
        be.data.insert("ProgressNext".into(), Tag::Float(progress));
    }
}

fn set_last_ticked(level: &mut dyn Level, pos: Pos, time: i64) {
    if let Some(be) = level.block_entity_mut(pos) {
        be.data.insert("LastTicked".into(), Tag::Long(time));
    }
}

fn last_ticked(level: &dyn Level, pos: Pos) -> i64 {
    level
        .block_entity(pos)
        .and_then(|b| b.data.get("LastTicked"))
        .and_then(Tag::as_i64)
        .unwrap_or(-1)
}

// Like vanilla Block.updateFromNeighbourShapes.
fn update_from_neighbour_shapes(level: &mut dyn Level, s: u32, pos: Pos) -> u32 {
    let mut new = s;
    for d in Dir::SHAPE_ORDER {
        let n = offset(pos, d);
        let ns = level.block(n);
        new = behaviour(new).update_shape(level, new, pos, d, n, ns);
    }
    new
}

fn final_tick(level: &mut dyn Level, pos: Pos) {
    let Some(m) = read_moving(level, pos) else {
        return;
    };
    if m.progress_o >= 1.0 {
        return;
    }
    level.remove_block_entity(pos);
    if is_moving(level.block(pos)) {
        let new = if m.source {
            0
        } else {
            update_from_neighbour_shapes(level, m.moved, pos)
        };
        set_block(level, pos, new, flags::ALL);
        neighbor_changed(level, pos, block_id(new));
    }
}

pub(super) fn tick_moving(level: &mut dyn Level, pos: Pos) {
    let Some(m) = read_moving(level, pos) else {
        return;
    };
    let now = level.game_time();
    set_last_ticked(level, pos, now);
    let progress_o = m.progress;
    if progress_o >= 1.0 {
        level.remove_block_entity(pos);
        if is_moving(level.block(pos)) {
            let new = update_from_neighbour_shapes(level, m.moved, pos);
            if state::is_air(new) {
                set_block(level, pos, m.moved, 340);
                update_or_destroy(level, m.moved, new, pos, 3, flags::LIMIT);
            } else {
                let new = if state::flag(new, "waterlogged") {
                    state::with_flag(new, "waterlogged", false)
                } else {
                    new
                };
                set_block(level, pos, new, 67);
                neighbor_changed(level, pos, block_id(new));
            }
        }
    } else {
        let new_progress = m.progress + 0.5;
        move_entities(level, pos, &m, new_progress);
        write_progress(level, pos, progress_o, new_progress.min(1.0));
    }
}

fn extended_progress(m: &Moving3, progress: f32) -> f32 {
    if m.extending {
        progress - 1.0
    } else {
        1.0 - progress
    }
}

fn movement_direction(m: &Moving3) -> Dir {
    if m.extending { m.dir } else { m.dir.opposite() }
}

fn move_entities(level: &mut dyn Level, pos: Pos, m: &Moving3, new_progress: f32) {
    let movement = movement_direction(m);
    let delta = (new_progress - m.progress) as f64;
    let related = if !m.extending && m.source && is_piston(m.moved) {
        let head = default_of("minecraft:piston_head");
        let head = state::with(head, "facing", facing(m.moved).name());
        let head = state::with(
            head,
            "type",
            if state::is(m.moved, "minecraft:sticky_piston") {
                "sticky"
            } else {
                "normal"
            },
        );
        state::with_flag(head, "short", m.progress > 0.25)
    } else {
        m.moved
    };
    let ext = extended_progress(m, m.progress) as f64;
    let step = m.dir.step();
    // Boxes moved by the position and the current progress, like moveByPositionAndProgress.
    let moved = |b: [f64; 6]| {
        let mut o = [0.0; 6];
        for i in 0..3 {
            let shift = pos[i] as f64 + ext * step[i] as f64;
            o[i] = b[i] + shift;
            o[i + 3] = b[i + 3] + shift;
        }
        o
    };
    let boxes: Vec<[f64; 6]> = magnetite_data::blocks::collision_boxes(related)
        .iter()
        .map(|b| moved(*b))
        .collect();
    // Entities standing on a honey block move along with it.
    let sticky =
        (state::is(m.moved, "minecraft:honey_block") && movement.is_horizontal()).then(|| {
            let top = magnetite_data::blocks::collision_boxes(m.moved)
                .iter()
                .map(|b| b[4])
                .fold(0.0, f64::max);
            moved([0.0, top, 0.0, 1.0, 1.500_001, 1.0])
        });
    if boxes.is_empty() && sticky.is_none() {
        return;
    }
    level.piston_push(crate::level::PistonPush {
        pos,
        boxes,
        dir: movement,
        delta,
        bounce: state::is(m.moved, "minecraft:slime_block"),
        fix_base: !m.extending && m.source,
        sticky,
    });
}

impl Base {
    fn check_if_extend(&self, level: &mut dyn Level, pos: Pos, s: u32) {
        let dir = facing(s);
        let extend = neighbor_signal(level, pos, dir);
        let id = block_id(s);
        if extend && !state::flag(s, "extended") {
            let mut r = Resolver::new(level, pos, dir, true);
            if r.resolve() {
                level.block_event(pos, id, 0, dir.id() as u8);
            }
        } else if !extend && state::flag(s, "extended") {
            let pushed_pos = rel(pos, dir, 2);
            let pushed = level.block(pushed_pos);
            let mut event = 1;
            if is_moving(pushed)
                && facing(pushed) == dir
                && let Some(m) = read_moving(level, pushed_pos)
                && m.extending
                && (m.progress_o < 0.5 || level.game_time() == last_ticked(level, pushed_pos))
            {
                event = 2;
            }
            level.block_event(pos, id, event, dir.id() as u8);
        }
    }

    fn move_blocks(&self, level: &mut dyn Level, piston: Pos, dir: Dir, extending: bool) -> bool {
        let arm = offset(piston, dir);
        if !extending && state::is(level.block(arm), "minecraft:piston_head") {
            set_block(level, arm, 0, 276);
        }
        let (to_push, to_destroy) = {
            let mut r = Resolver::new(level, piston, dir, extending);
            if !r.resolve() {
                return false;
            }
            (r.to_push.clone(), r.to_destroy.clone())
        };
        if level.plugin_piston(piston, dir, extending, &to_push) {
            return false;
        }
        let mut delete_after: Vec<(Pos, u32)> = Vec::new();
        let mut to_push_states = Vec::new();
        for &p in &to_push {
            let s = level.block(p);
            to_push_states.push(s);
            delete_after.push((p, s));
        }
        let move_dir = if extending { dir } else { dir.opposite() };
        let mut updated: Vec<u32> = Vec::new();
        for &p in to_destroy.iter().rev() {
            let s = level.block(p);
            crate::update::drop_resources(level, s, p);
            set_block(level, p, 0, 18);
            updated.push(s);
        }
        let moving = default_of("minecraft:moving_piston");
        for i in (0..to_push.len()).rev() {
            let p = to_push[i];
            let old = level.block(p);
            let target = offset(p, move_dir);
            delete_after.retain(|&(q, _)| q != target);
            let actual = state::with(moving, "facing", dir.name());
            set_block(level, target, actual, 324);
            level.set_block_entity(
                target,
                new_moving_be(to_push_states[i], dir, extending, false),
            );
            updated.push(old);
        }
        if extending {
            let kind = if self.sticky { "sticky" } else { "normal" };
            let head = state::with(
                state::with(default_of("minecraft:piston_head"), "facing", dir.name()),
                "type",
                kind,
            );
            let mp = state::with(state::with(moving, "facing", dir.name()), "type", kind);
            delete_after.retain(|&(q, _)| q != arm);
            set_block(level, arm, mp, 324);
            level.set_block_entity(arm, new_moving_be(head, dir, true, true));
        }
        let ordered = java_hash_order(delete_after.iter().map(|&(p, _)| p).collect());
        for &p in &ordered {
            set_block(level, p, 0, 82);
        }
        for &p in &ordered {
            let old = delete_after
                .iter()
                .find(|&&(q, _)| q == p)
                .map_or(0, |&(_, s)| s);
            behaviour(old).update_indirect_neighbour_shapes(level, old, p, 2, flags::LIMIT);
            update_neighbour_shapes(level, p, 0, 2, flags::LIMIT);
        }
        let mut idx = 0;
        for &p in to_destroy.iter().rev() {
            let s = updated[idx];
            idx += 1;
            behaviour(s).affect_neighbors_after_removal(level, s, p, false);
            behaviour(s).update_indirect_neighbour_shapes(level, s, p, 2, flags::LIMIT);
            update_neighbors_at(level, p, block_id(s));
        }
        for &p in to_push.iter().rev() {
            let s = updated[idx];
            idx += 1;
            update_neighbors_at(level, p, block_id(s));
        }
        if extending {
            update_neighbors_at(level, arm, block_id(default_of("minecraft:piston_head")));
        }
        true
    }
}

impl Behaviour for Base {
    fn placement_state(&self, _level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        Some(state::with(
            default,
            "facing",
            ctx.nearest_looking_direction().opposite().name(),
        ))
    }

    fn placed_by(&self, level: &mut dyn Level, s: u32, pos: Pos, _player: Option<i32>) {
        self.check_if_extend(level, pos, s);
    }

    fn neighbor_changed(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        _source: u32,
        _moved: bool,
    ) {
        self.check_if_extend(level, pos, s);
    }

    fn on_place(&self, level: &mut dyn Level, s: u32, pos: Pos, old: u32, _moved: bool) {
        if block_id(old) != block_id(s) && level.block_entity(pos).is_none() {
            self.check_if_extend(level, pos, s);
        }
    }

    fn triggered_event(&self, level: &mut dyn Level, s: u32, pos: Pos, b0: u8, b1: u8) -> bool {
        let dir = facing(s);
        let extended = state::with_flag(s, "extended", true);
        let extend = neighbor_signal(level, pos, dir);
        if extend && (b0 == 1 || b0 == 2) {
            set_block(level, pos, extended, 2);
            return false;
        }
        if !extend && b0 == 0 {
            return false;
        }
        let center = [
            pos[0] as f64 + 0.5,
            pos[1] as f64 + 0.5,
            pos[2] as f64 + 0.5,
        ];
        if b0 == 0 {
            if !self.move_blocks(level, pos, dir, true) {
                return false;
            }
            set_block(level, pos, extended, 67);
            let pitch = level.next_float() * 0.25 + 0.6;
            level.sound(center, "minecraft:block.piston.extend", 0.5, pitch);
            crate::game_event(
                level,
                crate::GameEvent::BlockActivate,
                pos,
                None,
                Some(extended),
            );
        } else if b0 == 1 || b0 == 2 {
            let arm = offset(pos, dir);
            if read_moving(level, arm).is_some() {
                final_tick(level, arm);
            }
            let kind = if self.sticky { "sticky" } else { "normal" };
            let moving = state::with(
                state::with(default_of("minecraft:moving_piston"), "facing", dir.name()),
                "type",
                kind,
            );
            set_block(level, pos, moving, 276);
            let base = state::with(
                default_of(state::name(s)),
                "facing",
                Dir::from_id((b1 & 7) as i32).unwrap_or(dir).name(),
            );
            level.set_block_entity(pos, new_moving_be(base, dir, false, true));
            update_neighbors_at(level, pos, block_id(moving));
            update_neighbour_shapes(level, pos, moving, 2, flags::LIMIT);
            if self.sticky {
                let two = rel(pos, dir, 2);
                let moving_state = level.block(two);
                let mut piston_piece = false;
                if is_moving(moving_state)
                    && let Some(m) = read_moving(level, two)
                    && m.dir == dir
                    && m.extending
                {
                    final_tick(level, two);
                    piston_piece = true;
                }
                if !piston_piece {
                    if b0 != 1
                        || state::is_air(moving_state)
                        || !is_pushable(level, two, moving_state, dir.opposite(), false, dir)
                        || (push_reaction(moving_state) != Push::PushPull
                            && !is_piston(moving_state))
                    {
                        remove_block(level, arm, false);
                    } else {
                        self.move_blocks(level, pos, dir, false);
                    }
                }
            } else {
                remove_block(level, arm, false);
            }
            let pitch = level.next_float() * 0.15 + 0.6;
            level.sound(center, "minecraft:block.piston.contract", 0.5, pitch);
            crate::game_event(
                level,
                crate::GameEvent::BlockDeactivate,
                pos,
                None,
                Some(moving),
            );
        }
        true
    }
}

fn head_fits_base(arm: u32, base: u32) -> bool {
    let want = if state::prop(arm, "type") == Some("normal") {
        "minecraft:piston"
    } else {
        "minecraft:sticky_piston"
    };
    state::is(base, want) && state::flag(base, "extended") && facing(base) == facing(arm)
}

impl Behaviour for Head {
    fn update_shape(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        dir: Dir,
        _np: Pos,
        _n: u32,
    ) -> u32 {
        if dir.opposite() == facing(s) && !self.can_survive(level, s, pos) {
            0
        } else {
            s
        }
    }

    fn can_survive(&self, level: &dyn Level, s: u32, pos: Pos) -> bool {
        let base = level.block(offset(pos, facing(s).opposite()));
        head_fits_base(s, base) || (is_moving(base) && facing(base) == facing(s))
    }

    fn player_will_destroy(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        _player: i32,
        creative: bool,
    ) {
        if creative {
            let base = offset(pos, facing(s).opposite());
            if head_fits_base(s, level.block(base)) {
                crate::update::destroy_block(level, base, false, flags::LIMIT);
            }
        }
    }

    fn affect_neighbors_after_removal(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        _moved: bool,
    ) {
        let base = offset(pos, facing(s).opposite());
        if head_fits_base(s, level.block(base)) {
            crate::update::destroy_block(level, base, true, flags::LIMIT);
        }
    }

    fn neighbor_changed(&self, level: &mut dyn Level, s: u32, pos: Pos, source: u32, _moved: bool) {
        if self.can_survive(level, s, pos) {
            neighbor_changed(level, offset(pos, facing(s).opposite()), source);
        }
    }
}

impl Behaviour for Moving {
    fn use_without_item(
        &self,
        level: &mut dyn Level,
        _s: u32,
        pos: Pos,
        _ctx: &mut UseContext,
    ) -> UseResult {
        if level.block_entity(pos).is_none() {
            remove_block(level, pos, false);
            UseResult::Consume
        } else {
            UseResult::Pass
        }
    }
}
