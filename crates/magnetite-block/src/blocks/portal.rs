// Nether portal frames, portal blocks and the end portal frame with eyes.

use super::util::*;
use crate::behaviour::{Behaviour, UseContext, UseResult};
use crate::items::egg::UNFINISHED;
use crate::level::{Dir, Level, Pos, flags, offset};
use crate::state::{self, flag, with, with_flag};
use magnetite_entity::birth::{SpawnReason, spawn_reason};
use magnetite_entity::pre_spawn::pre_spawn;

const MAX: i32 = 21;

fn step(pos: Pos, dir: Dir, n: i32) -> Pos {
    let s = dir.step();
    [pos[0] + s[0] * n, pos[1] + s[1] * n, pos[2] + s[2] * n]
}

fn frame(state: u32) -> bool {
    in_tag(state, "minecraft:nether_portal_frame")
}

fn empty(state: u32) -> bool {
    state::is_air(state)
        || in_tag(state, "minecraft:fire")
        || state::is(state, "minecraft:nether_portal")
}

/// A rectangle of portal space found by PortalShape logic.
pub struct Shape {
    axis: &'static str,
    right: Dir,
    count: i32,
    bottom_left: Pos,
    width: i32,
    height: i32,
}

impl Shape {
    fn valid(&self) -> bool {
        (2..=MAX).contains(&self.width) && (3..=MAX).contains(&self.height)
    }
    /// True when the frame is valid and every inner block is already a portal block.
    pub fn complete(&self) -> bool {
        self.valid() && self.count == self.width * self.height
    }
    // The frame without its corners.
    fn frame(&self) -> Vec<Pos> {
        let at = |w: i32, h: i32| step(step(self.bottom_left, Dir::Up, h), self.right, w);
        let mut out = Vec::new();
        for w in 0..self.width {
            out.extend([at(w, -1), at(w, self.height)]);
        }
        for h in 0..self.height {
            out.extend([at(-1, h), at(self.width, h)]);
        }
        out
    }
    // False when a plugin cancelled the portal.
    fn create(&self, level: &mut dyn Level) -> bool {
        let portal = with(
            state::default_of("minecraft:nether_portal"),
            "axis",
            self.axis,
        );
        let mut inner = Vec::new();
        for w in 0..self.width {
            for h in 0..self.height {
                inner.push(step(step(self.bottom_left, Dir::Up, h), self.right, w));
            }
        }
        if crate::plugin::listening(crate::plugin::kinds::WORLD_CHANGE) {
            let frame = self.frame().into_iter().map(|p| (p, level.block(p)));
            let blocks: Vec<_> = frame.chain(inner.iter().map(|p| (*p, portal))).collect();
            if crate::plugin::portal("FIRE", crate::plugin::lighter(), &blocks) {
                return false;
            }
        }
        for p in inner {
            crate::update::set_block(level, p, portal, flags::CLIENTS | flags::KNOWN_SHAPE);
        }
        true
    }
}

fn distance_until_edge(level: &dyn Level, pos: Pos, dir: Dir) -> i32 {
    for w in 0..=MAX {
        let p = step(pos, dir, w);
        let s = level.block(p);
        if !empty(s) {
            return if frame(s) { w } else { 0 };
        }
        if !frame(level.block(offset(p, Dir::Down))) {
            break;
        }
    }
    0
}

fn bottom_left(level: &dyn Level, mut pos: Pos, right: Dir) -> Option<Pos> {
    let min_y = (pos[1] - 21).max(level.dim_type().min_y);
    while pos[1] > min_y && empty(level.block(offset(pos, Dir::Down))) {
        pos = offset(pos, Dir::Down);
    }
    let left = right.opposite();
    let edge = distance_until_edge(level, pos, left) - 1;
    (edge >= 0).then(|| step(pos, left, edge))
}

/// Finds the portal rectangle around a position for an axis.
pub fn find_any(level: &dyn Level, pos: Pos, axis: &'static str) -> Shape {
    let right = if axis == "x" { Dir::West } else { Dir::South };
    let none = |p| Shape {
        axis,
        right,
        count: 0,
        bottom_left: p,
        width: 0,
        height: 0,
    };
    let Some(bl) = bottom_left(level, pos, right) else {
        return none(pos);
    };
    let width = distance_until_edge(level, bl, right);
    if !(2..=MAX).contains(&width) {
        return none(bl);
    }
    let mut count = 0;
    let mut height = 21;
    'rows: for h in 0..21 {
        let row = step(bl, Dir::Up, h);
        if !frame(level.block(step(row, right, -1))) || !frame(level.block(step(row, right, width)))
        {
            height = h;
            break;
        }
        for i in 0..width {
            let s = level.block(step(row, right, i));
            if !empty(s) {
                height = h;
                break 'rows;
            }
            if state::is(s, "minecraft:nether_portal") {
                count += 1;
            }
        }
    }
    let top = step(bl, Dir::Up, height);
    let top_ok = (0..width).all(|i| frame(level.block(step(top, right, i))));
    let height = if (3..=MAX).contains(&height) && top_ok {
        height
    } else {
        0
    };
    Shape {
        axis,
        right,
        count,
        bottom_left: bl,
        width,
        height,
    }
}

// The empty portal frame around a position.
fn waiting(level: &dyn Level, pos: Pos) -> Option<Shape> {
    let dim = level.dimension();
    if dim != "minecraft:overworld" && dim != "minecraft:the_nether" {
        return None;
    }
    ["x", "z"]
        .into_iter()
        .map(|axis| find_any(level, pos, axis))
        .find(|s| s.valid() && s.count == 0)
}

/// True when a position next to a frame block lies in an empty portal frame.
pub fn portal_waits(level: &dyn Level, pos: Pos) -> bool {
    Dir::ALL
        .into_iter()
        .any(|d| frame(level.block(offset(pos, d))))
        && waiting(level, pos).is_some()
}

/// Creates a portal when fire was placed in a valid empty frame.
pub fn light_portal(level: &mut dyn Level, pos: Pos) -> bool {
    waiting(level, pos).is_some_and(|s| s.create(level))
}

/// Nether portal blocks.
pub struct NetherPortal;

// True when a zombified piglin may spawn on top of the state.
fn piglin_floor(s: u32) -> bool {
    let n = state::name(s);
    let n = n.strip_prefix("minecraft:").unwrap_or(n);
    match n {
        "magma_block" | "soul_sand" | "carved_pumpkin" | "jack_o_lantern" | "redstone_lamp"
        | "mud" => true,
        "bedrock"
        | "glass"
        | "tinted_glass"
        | "moving_piston"
        | "repeater"
        | "barrier"
        | "chorus_flower"
        | "scaffolding"
        | "deepslate_copper_ore"
        | "ice"
        | "frosted_ice"
        | "brittle_ice"
        | "firefly_bush" => false,
        _ if n.ends_with("_trapdoor")
            || n.ends_with("stained_glass")
            || n.ends_with("_leaves")
            || n.ends_with("shulker_box") =>
        {
            false
        }
        _ => face_sturdy(s, Dir::Up) && magnetite_data::blocks::light_emission(s) < 14,
    }
}

/// Portal ticks in the overworld may spawn a zombified piglin below.
pub fn portal_random_tick(level: &mut dyn Level, mut pos: Pos) {
    let difficulty = level.rule("difficulty");
    if level.rule("spawn_mobs") == 0
        || level.rule("spawn_monsters") == 0
        || difficulty == 0
        || level.dimension() != "minecraft:overworld"
        || level.next_int(2000) >= difficulty
        || !level.player_near_for_spawning(pos)
    {
        return;
    }
    while state::is(level.block(pos), "minecraft:nether_portal") {
        pos[1] -= 1;
    }
    if !piglin_floor(level.block(pos)) {
        return;
    }
    let kind = "minecraft:zombified_piglin";
    if !pre_spawn(kind, offset(pos, Dir::Up), SpawnReason::NetherPortal, None).allowed() {
        return;
    }
    let mut data = magnetite_nbt::Compound::new();
    data.insert("PortalCooldown".into(), magnetite_nbt::Tag::Int(300));
    data.insert(UNFINISHED.into(), magnetite_nbt::Tag::from(true));
    spawn_reason(&mut data, SpawnReason::NetherPortal);
    let at = [
        pos[0] as f64 + 0.5,
        pos[1] as f64 + 1.0,
        pos[2] as f64 + 0.5,
    ];
    level.spawn_entity(kind, at, data);
}

impl Behaviour for NetherPortal {
    fn is_randomly_ticking(&self, _state: u32) -> bool {
        true
    }

    fn random_tick(&self, level: &mut dyn Level, _state: u32, pos: Pos) {
        portal_random_tick(level, pos);
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        dir: Dir,
        _npos: Pos,
        n: u32,
    ) -> u32 {
        let axis = if state::prop(state, "axis") == Some("z") {
            "z"
        } else {
            "x"
        };
        let wrong = axis != dir.axis() && dir.is_horizontal();
        if !wrong && !same_block(n, state) && !find_any(level, pos, axis).complete() {
            0
        } else {
            state
        }
    }
}

/// End portal frames take ender eyes and open the end portal.
pub struct EndPortalFrame;

fn ring_ok(level: &dyn Level, c: Pos) -> bool {
    let mut inward = true;
    let mut outward = true;
    for k in -1..=1 {
        for (d, off) in [
            (Dir::South, [k, 0, -2]),
            (Dir::North, [k, 0, 2]),
            (Dir::East, [-2, 0, k]),
            (Dir::West, [2, 0, k]),
        ] {
            let s = level.block([c[0] + off[0], c[1], c[2] + off[2]]);
            if !state::is(s, "minecraft:end_portal_frame") || !flag(s, "eye") {
                return false;
            }
            let f = facing(s);
            inward &= f == d;
            outward &= f == d.opposite();
        }
    }
    inward || outward
}

impl Behaviour for EndPortalFrame {
    fn placement_state(
        &self,
        _l: &dyn Level,
        ctx: &crate::behaviour::PlaceContext,
        default: u32,
    ) -> Option<u32> {
        let s = with_dir(default, "facing", ctx.horizontal_facing().opposite());
        Some(with_flag(s, "eye", false))
    }
}

/// Puts an eye of ender into an end portal frame.
pub(crate) fn insert_eye(
    level: &mut dyn Level,
    state: u32,
    pos: Pos,
    ctx: &mut UseContext,
) -> UseResult {
    if !state::is(state, "minecraft:end_portal_frame") || flag(state, "eye") {
        return UseResult::Pass;
    }
    let filled = with_flag(state, "eye", true);
    if crate::plugin::player_change_block(ctx.player, pos, filled) {
        return UseResult::Pass;
    }
    if crate::items::refused(level, ctx, pos, pos, filled) {
        return UseResult::Fail;
    }
    level.push_entities_up(pos, state, filled);
    crate::update::set_block(level, pos, filled, flags::CLIENTS);
    crate::update::update_neighbour_for_output_signal(level, pos, state::block_id(filled));
    ctx.item.count -= 1;
    level.level_event(1503, pos, 0);
    let mut offs = Vec::new();
    for k in -1..=1 {
        offs.extend([[k, -2], [k, 2], [-2, k], [2, k]]);
    }
    for o in offs {
        let c = [pos[0] - o[0], pos[1], pos[2] - o[1]];
        if ring_ok(level, c) {
            let portal = state::default_of("minecraft:end_portal");
            for dx in -1..=1 {
                for dz in -1..=1 {
                    let p = [c[0] + dx, c[1], c[2] + dz];
                    crate::update::destroy_block(level, p, true, flags::LIMIT);
                    crate::update::set_block(level, p, portal, flags::CLIENTS);
                }
            }
            level.level_event(1038, c, 0);
            break;
        }
    }
    UseResult::Success
}
