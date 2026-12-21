// Torches.

use super::util::*;
use crate::behaviour::{Behaviour, PlaceContext, UseAction, UseContext, UseResult};
use crate::level::{Dir, Level, Pos, offset};
use crate::pattern::Build;
use crate::redstone::has_neighbor_signal;
use crate::state::{self, flag, with, with_flag, with_int};
use magnetite_nbt::{Compound, Tag};
use magnetite_world::BlockEntity;

/// Block entity of the block.
pub fn default_entity(state: u32) -> Option<BlockEntity> {
    magnetite_data::block_data::block_entity(state).map(BlockEntity::new)
}

/// Rotation segment of a yaw.
pub fn segment(yaw: f32) -> i32 {
    ((yaw * 16.0 / 360.0 + 0.5).floor() as i32) & 15
}

fn segment_of(dir: Dir) -> i32 {
    if dir.is_horizontal() {
        match dir {
            Dir::South => 0,
            Dir::West => 4,
            Dir::North => 8,
            _ => 12,
        }
    } else {
        0
    }
}

fn gone(level: &mut dyn Level, state: u32, pos: Pos, ok: bool) -> u32 {
    keep_water(level, state, pos);
    if ok { state } else { 0 }
}

/// Standing torches.
pub struct Torch;

impl Behaviour for Torch {
    fn can_survive(&self, level: &dyn Level, _s: u32, pos: Pos) -> bool {
        can_support_center(level, offset(pos, Dir::Down), Dir::Up)
    }
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        dir: Dir,
        _npos: Pos,
        _n: u32,
    ) -> u32 {
        if dir == Dir::Down && !self.can_survive(level, state, pos) {
            0
        } else {
            state
        }
    }
}

/// Picks the first horizontal look direction where the state survives.
fn horizontal_attach(
    level: &dyn Level,
    ctx: &PlaceContext,
    default: u32,
    key: &str,
    survive: impl Fn(u32) -> bool,
) -> Option<u32> {
    for d in ctx.nearest_looking_directions() {
        if d.is_horizontal() {
            let s = with_dir(default, key, d.opposite());
            if survive(s) {
                return Some(waterlog_from(level, ctx.pos, s));
            }
        }
    }
    None
}

/// Wall torches.
pub struct WallAttached;

impl WallAttached {
    fn ok(level: &dyn Level, state: u32, pos: Pos) -> bool {
        let f = facing(state);
        sturdy_at(level, offset(pos, f.opposite()), f)
    }
}

impl Behaviour for WallAttached {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        horizontal_attach(level, ctx, default, "facing", |s| {
            Self::ok(level, s, ctx.pos)
        })
    }
    fn can_survive(&self, level: &dyn Level, state: u32, pos: Pos) -> bool {
        Self::ok(level, state, pos)
    }
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        dir: Dir,
        _npos: Pos,
        _n: u32,
    ) -> u32 {
        if dir.opposite() == facing(state) && !Self::ok(level, state, pos) {
            gone(level, state, pos, false)
        } else {
            keep_water(level, state, pos);
            state
        }
    }
}

/// Ladders.
pub struct Ladder;

impl Behaviour for Ladder {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        if !ctx.replacing_clicked {
            let behind = level.block(offset(ctx.pos, ctx.face.opposite()));
            if same_block(behind, default) && facing(behind) == ctx.face {
                return None;
            }
        }
        horizontal_attach(level, ctx, default, "facing", |s| {
            WallAttached::ok(level, s, ctx.pos)
        })
    }
    fn can_survive(&self, level: &dyn Level, state: u32, pos: Pos) -> bool {
        WallAttached::ok(level, state, pos)
    }
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        dir: Dir,
        npos: Pos,
        n: u32,
    ) -> u32 {
        WallAttached.update_shape(level, state, pos, dir, npos, n)
    }
}

/// The state of a grindstone that needs no support.
pub fn face_attached(ctx: &PlaceContext, default: u32) -> Option<u32> {
    let d = ctx.nearest_looking_directions().into_iter().next()?;
    if d.is_horizontal() {
        let wall = with(default, "face", "wall");
        return Some(with_dir(wall, "facing", d.opposite()));
    }
    let face = if d == Dir::Up { "ceiling" } else { "floor" };
    let s = with(default, "face", face);
    Some(with_dir(s, "facing", ctx.horizontal_facing()))
}

/// Lanterns hang from or stand on a block.
pub struct Lantern;

impl Lantern {
    fn dir(state: u32) -> Dir {
        if flag(state, "hanging") {
            Dir::Down
        } else {
            Dir::Up
        }
    }
}

impl Behaviour for Lantern {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        for d in ctx.nearest_looking_directions() {
            if !d.is_horizontal() {
                let s = with_flag(default, "hanging", d == Dir::Up);
                if self.can_survive(level, s, ctx.pos) {
                    return Some(waterlog_from(level, ctx.pos, s));
                }
            }
        }
        None
    }
    fn can_survive(&self, level: &dyn Level, state: u32, pos: Pos) -> bool {
        let d = Self::dir(state).opposite();
        can_support_center(level, offset(pos, d), d.opposite())
    }
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        dir: Dir,
        _npos: Pos,
        _n: u32,
    ) -> u32 {
        keep_water(level, state, pos);
        if Self::dir(state).opposite() == dir && !self.can_survive(level, state, pos) {
            0
        } else {
            state
        }
    }
}

/// Chains take the axis of the clicked face.
pub struct Chain;

impl Behaviour for Chain {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        Some(waterlog_from(
            level,
            ctx.pos,
            with(default, "axis", ctx.face.axis()),
        ))
    }
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _dir: Dir,
        _npos: Pos,
        _n: u32,
    ) -> u32 {
        keep_water(level, state, pos);
        state
    }
}

// Signs.

fn empty_text() -> Tag {
    let mut t = Compound::new();
    t.insert(
        "messages".into(),
        Tag::List(vec![Tag::String(String::new()); 4]),
    );
    t.insert("color".into(), Tag::String("black".into()));
    t.insert("has_glowing_text".into(), Tag::Byte(0));
    Tag::Compound(t)
}

// The lines of a sign side.
fn sign_lines(data: &Compound, front: bool) -> &[Tag] {
    let key = if front { "front_text" } else { "back_text" };
    let text = data.get(key).and_then(Tag::as_compound);
    match text.and_then(|t| t.get("messages")) {
        Some(Tag::List(lines)) => lines,
        _ => &[],
    }
}

/// The click events on the lines of a sign side that do something on a sign.
pub fn sign_clicks(data: &Compound, front: bool) -> Vec<&Compound> {
    let event = |line: &'_ Tag| -> bool {
        let action = line
            .as_compound()
            .and_then(|c| c.get("click_event")?.as_compound()?.get("action")?.as_str());
        matches!(
            action.map(|a| a.strip_prefix("minecraft:").unwrap_or(a)),
            Some("run_command" | "show_dialog" | "custom")
        )
    };
    sign_lines(data, front)
        .iter()
        .filter(|line| event(line))
        .filter_map(|line| line.as_compound()?.get("click_event")?.as_compound())
        .collect()
}

/// True when the lines of a sign side are plain text that a player may edit.
pub fn sign_editable(data: &Compound, front: bool) -> bool {
    fn plain(line: &Tag) -> bool {
        match line {
            Tag::Compound(c) => c.get("text").is_some(),
            Tag::List(parts) => parts.first().is_none_or(plain),
            _ => true,
        }
    }
    sign_lines(data, front).iter().all(plain)
}

/// True when a sign side shows any text.
pub fn sign_written(data: &Compound, front: bool) -> bool {
    fn shows(line: &Tag) -> bool {
        match line {
            Tag::String(s) => !s.is_empty(),
            Tag::List(parts) => parts.iter().any(shows),
            Tag::Compound(c) => match c.get("text") {
                Some(text) => shows(text) || c.get("extra").is_some_and(shows),
                None => !c.is_empty(),
            },
            _ => false,
        }
    }
    sign_lines(data, front).iter().any(shows)
}

/// The player who edits a sign.
pub const SIGN_EDITOR: &str = "mm_editor";
/// How far from a sign its editor may stand.
pub const EDIT_RANGE: f64 = 8.5;

/// Default block entity of a sign with blank text on both sides.
pub fn sign_entity(state: u32) -> Option<BlockEntity> {
    let mut be = default_entity(state)?;
    be.data.insert("front_text".into(), empty_text());
    be.data.insert("back_text".into(), empty_text());
    be.data.insert("is_waxed".into(), Tag::Byte(0));
    Some(be)
}

fn yaw_of_sign(state: u32) -> f32 {
    if state::has(state, "rotation") {
        state::int(state, "rotation") as f32 * 22.5
    } else {
        match facing(state) {
            Dir::South => 0.0,
            Dir::West => 90.0,
            Dir::North => 180.0,
            _ => 270.0,
        }
    }
}

fn sign_center(state: u32, pos: Pos) -> [f64; 2] {
    let (mut x, mut z) = (pos[0] as f64 + 0.5, pos[2] as f64 + 0.5);
    if short(state).ends_with("_wall_sign") {
        let s = facing(state).step();
        x -= s[0] as f64 * 0.4375;
        z -= s[2] as f64 * 0.4375;
    }
    [x, z]
}

/// True when the player stands in front of the sign.
pub fn facing_front(state: u32, pos: Pos, player: [f64; 3]) -> bool {
    let c = sign_center(state, pos);
    let (xd, zd) = (player[0] - c[0], player[2] - c[1]);
    let sign_yaw = yaw_of_sign(state);
    let player_yaw = (zd.atan2(xd).to_degrees() as f32) - 90.0;
    let mut diff = (sign_yaw - player_yaw) % 360.0;
    if diff < 0.0 {
        diff += 360.0;
    }
    if diff > 180.0 {
        diff = 360.0 - diff;
    }
    diff <= 90.0
}

/// Signs of all four kinds share their placement and use handling.
pub struct Sign;

impl Behaviour for Sign {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let short_name = short(default);
        if short_name.ends_with("_wall_hanging_sign") {
            let (clockwise, ccw) = (|d: Dir| d.clockwise(), |d: Dir| d.counter_clockwise());
            for d in ctx.nearest_looking_directions() {
                if d.is_horizontal() && d.axis() != ctx.face.axis() {
                    let s = with_dir(default, "facing", d.opposite());
                    let f = d.opposite();
                    let ok = hanging_attach(level, s, offset(ctx.pos, clockwise(f)), ccw(f))
                        || hanging_attach(level, s, offset(ctx.pos, ccw(f)), clockwise(f));
                    if ok {
                        return Some(waterlog_from(level, ctx.pos, s));
                    }
                }
            }
            return None;
        }
        if short_name.ends_with("_wall_sign") {
            return horizontal_attach(level, ctx, default, "facing", |s| {
                self.can_survive(level, s, ctx.pos)
            });
        }
        if short_name.ends_with("_hanging_sign") {
            let above = offset(ctx.pos, Dir::Up);
            let a = level.block(above);
            let is_hanging = in_tag(a, "minecraft:all_hanging_signs");
            let dir = Dir::from_yaw(ctx.yaw);
            let mut middle = !face_covers_part(a, Dir::Down, 0, 0, 16, 16) || ctx.sneaking;
            if is_hanging && !ctx.sneaking {
                if state::has(a, "facing") {
                    if facing(a).axis() == dir.axis() {
                        middle = false;
                    }
                } else if state::has(a, "rotation") {
                    let r = state::int(a, "rotation");
                    if r % 4 == 0 && (if r % 8 == 0 { "z" } else { "x" }) == dir.axis() {
                        middle = false;
                    }
                }
            }
            let rot = if !middle {
                segment_of(dir.opposite())
            } else {
                segment(ctx.yaw + 180.0)
            };
            let s = with_flag(default, "attached", middle);
            let s = with_int(s, "rotation", rot);
            return Some(waterlog_from(level, ctx.pos, s));
        }
        let s = with_int(default, "rotation", segment(ctx.yaw + 180.0));
        Some(waterlog_from(level, ctx.pos, s))
    }
    fn can_survive(&self, level: &dyn Level, state: u32, pos: Pos) -> bool {
        let n = short(state);
        if n.ends_with("_wall_hanging_sign") {
            return true;
        }
        if n.ends_with("_hanging_sign") {
            return face_center_sturdy(level.block(offset(pos, Dir::Up)), Dir::Down);
        }
        if n.ends_with("_wall_sign") {
            return magnetite_data::blocks::is_solid(
                level.block(offset(pos, facing(state).opposite())),
            );
        }
        magnetite_data::blocks::is_solid(level.block(offset(pos, Dir::Down)))
    }
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        dir: Dir,
        _npos: Pos,
        _n: u32,
    ) -> u32 {
        keep_water(level, state, pos);
        let n = short(state);
        let broken = if n.ends_with("_wall_hanging_sign") {
            false
        } else if n.ends_with("_hanging_sign") {
            dir == Dir::Up
        } else if n.ends_with("_wall_sign") {
            dir.opposite() == facing(state)
        } else {
            dir == Dir::Down
        };
        if broken && !self.can_survive(level, state, pos) {
            0
        } else {
            state
        }
    }
    fn new_block_entity(&self, state: u32) -> Option<BlockEntity> {
        sign_entity(state)
    }
    fn use_without_item(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        let Some(be) = level.block_entity(pos) else {
            return UseResult::Pass;
        };
        let waxed = be.data.get("is_waxed").and_then(Tag::as_i64).unwrap_or(0) != 0;
        let front = facing_front(state, pos, ctx.eye);
        let clicked = !sign_clicks(&be.data, front).is_empty();
        let editable = sign_editable(&be.data, front);
        if clicked {
            ctx.actions.push(UseAction::ClickSign { pos, front });
        }
        if waxed {
            let hanging = short(state).contains("hanging");
            let s = if hanging {
                "minecraft:block.hanging_sign.waxed_interact_fail"
            } else {
                "minecraft:block.sign.waxed_interact_fail"
            };
            play(level, pos, s, 1.0, 1.0);
            return UseResult::Success;
        }
        if !clicked {
            if !editable || !ctx.may_build {
                return UseResult::Pass;
            }
            ctx.actions.push(UseAction::EditSign {
                pos,
                front,
                placed: false,
            });
        }
        UseResult::Success
    }
}

fn hanging_attach(level: &dyn Level, state: u32, at: Pos, face: Dir) -> bool {
    let a = level.block(at);
    if in_tag(a, "minecraft:wall_hanging_signs") {
        facing(a).axis() == facing(state).axis()
    } else {
        face_sturdy(a, face)
    }
}

/// Standing banners.
pub struct Banner;

impl Behaviour for Banner {
    fn placement_state(&self, _l: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        Some(with_int(default, "rotation", segment(ctx.yaw + 180.0)))
    }
    fn can_survive(&self, level: &dyn Level, _s: u32, pos: Pos) -> bool {
        magnetite_data::blocks::is_solid(level.block(offset(pos, Dir::Down)))
    }
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        dir: Dir,
        _npos: Pos,
        _n: u32,
    ) -> u32 {
        if dir == Dir::Down && !self.can_survive(level, state, pos) {
            0
        } else {
            state
        }
    }
    fn new_block_entity(&self, state: u32) -> Option<BlockEntity> {
        default_entity(state)
    }
}

/// Wall banners.
pub struct WallBanner;

impl WallBanner {
    fn ok(level: &dyn Level, state: u32, pos: Pos) -> bool {
        magnetite_data::blocks::is_solid(level.block(offset(pos, facing(state).opposite())))
    }
}

impl Behaviour for WallBanner {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        horizontal_attach(level, ctx, default, "facing", |s| {
            Self::ok(level, s, ctx.pos)
        })
    }
    fn can_survive(&self, level: &dyn Level, state: u32, pos: Pos) -> bool {
        Self::ok(level, state, pos)
    }
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        dir: Dir,
        _npos: Pos,
        _n: u32,
    ) -> u32 {
        if dir == facing(state).opposite() && !Self::ok(level, state, pos) {
            0
        } else {
            state
        }
    }
    fn new_block_entity(&self, state: u32) -> Option<BlockEntity> {
        default_entity(state)
    }
}

/// Skulls and heads.
pub struct Skull;

impl Behaviour for Skull {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let mut s = with_flag(default, "powered", has_neighbor_signal(level, ctx.pos));
        if state::has(s, "rotation") {
            s = with_int(s, "rotation", segment(ctx.yaw));
            return Some(s);
        }
        for d in ctx.nearest_looking_directions() {
            if d.is_horizontal() {
                let n = level.block(offset(ctx.pos, d));
                let blocked = !behaviour_replaceable(n, ctx);
                if blocked {
                    return Some(with_dir(s, "facing", d.opposite()));
                }
            }
        }
        None
    }
    fn neighbor_changed(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _source: u32,
        _moved: bool,
    ) {
        let signal = has_neighbor_signal(level, pos);
        if signal != flag(state, "powered") && crate::plugin::switches_fully(pos, signal) {
            set_quiet(level, pos, with_flag(state, "powered", signal));
        }
    }
    fn placed_by(&self, level: &mut dyn Level, state: u32, pos: Pos, _player: Option<i32>) {
        if Build::Wither.is_head(state) {
            level.skull_placed(pos);
        }
    }
    fn new_block_entity(&self, state: u32) -> Option<BlockEntity> {
        default_entity(state)
    }
}

fn behaviour_replaceable(state: u32, ctx: &PlaceContext) -> bool {
    crate::behaviour::behaviour(state).can_be_replaced(state, ctx)
}

// Candles, cakes and campfires.

fn extinguish(level: &mut dyn Level, state: u32, pos: Pos, by: Option<i32>) {
    crate::update::set_block(
        level,
        pos,
        with_flag(state, "lit", false),
        crate::level::flags::ALL | crate::level::flags::IMMEDIATE,
    );
    play(level, pos, "minecraft:block.candle.extinguish", 1.0, 1.0);
    crate::game_event(level, crate::GameEvent::BlockChange, pos, by, None);
}

/// Water puts out what burns at a block. The closure sees the new state and may refuse it.
pub fn douse(
    level: &mut dyn Level,
    pos: Pos,
    by: Option<i32>,
    refuses: &mut dyn FnMut(u32) -> bool,
) {
    let s = level.block(pos);
    if in_tag(s, "minecraft:fire") {
        if !refuses(0) {
            crate::update::destroy_block_by(level, pos, false, by, 512);
        }
        return;
    }
    let candle = magnetite_data::block_data::is_a(s, "AbstractCandleBlock");
    let campfire = in_tag(s, "minecraft:campfires");
    if !(candle || campfire) || !flag(s, "lit") {
        return;
    }
    let out = with_flag(s, "lit", false);
    if refuses(out) {
        return;
    }
    if candle {
        extinguish(level, s, pos, None);
        return;
    }
    level.level_event(1009, pos, 0);
    crate::game_event(level, crate::GameEvent::BlockChange, pos, by, None);
    set(level, pos, out);
}

/// A wind burst puts out a lit candle or candle cake.
pub fn wind_extinguish(level: &mut dyn Level, pos: Pos) -> bool {
    let s = level.block(pos);
    let candle = magnetite_data::block_data::is_a(s, "AbstractCandleBlock");
    if candle && flag(s, "lit") {
        extinguish(level, s, pos, None);
    }
    candle
}

/// Candles.
pub struct Candle;

impl Behaviour for Candle {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let old = level.block(ctx.pos);
        if same_block(old, default) {
            return Some(with_int(
                old,
                "candles",
                (state::int(old, "candles") % 4) + 1,
            ));
        }
        Some(waterlog_from(level, ctx.pos, default))
    }
    fn can_be_replaced(&self, state: u32, ctx: &PlaceContext) -> bool {
        if !ctx.sneaking
            && magnetite_data::block_data::item(state) == Some(item_name(&ctx.item))
            && state::int(state, "candles") < 4
        {
            return true;
        }
        state::is_replaceable(state)
            && magnetite_data::block_data::item(state) != Some(item_name(&ctx.item))
    }
    fn can_survive(&self, level: &dyn Level, _s: u32, pos: Pos) -> bool {
        let below = level.block(offset(pos, Dir::Down));
        face_center_sturdy(below, Dir::Up)
    }
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        dir: Dir,
        _npos: Pos,
        _n: u32,
    ) -> u32 {
        keep_water(level, state, pos);
        if dir == Dir::Down && !self.can_survive(level, state, pos) {
            0
        } else {
            state
        }
    }
    fn use_item_on(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        if ctx.item.count <= 0 && ctx.may_build && flag(state, "lit") {
            extinguish(level, state, pos, Some(ctx.player));
            return UseResult::Success;
        }
        UseResult::TryEmptyHand
    }
    fn projectile_hit(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _hit: [f64; 3],
        _face: Dir,
        shot: &crate::Shot<'_>,
    ) {
        if !flag(state, "waterlogged") {
            light_candle(level, state, pos, shot);
        }
    }
}

// A burning projectile lights a candle or candle cake.
fn light_candle(level: &mut dyn Level, state: u32, pos: Pos, shot: &crate::Shot<'_>) {
    if shot.burning && !flag(state, "lit") && shot.lights(pos) {
        set_lit(level, state, pos);
    }
}

fn set_lit(level: &mut dyn Level, state: u32, pos: Pos) {
    let fl = crate::level::flags::ALL | crate::level::flags::IMMEDIATE;
    crate::update::set_block(level, pos, with_flag(state, "lit", true), fl);
}

fn eat_cake(level: &mut dyn Level, pos: Pos, state: u32, ctx: &mut UseContext) -> UseResult {
    if ctx.clicker.sated {
        return UseResult::Pass;
    }
    let bites = state::int(state, "bites");
    let left = if bites < 6 {
        with_int(state, "bites", bites + 1)
    } else {
        0
    };
    if crate::plugin::player_change_block(ctx.player, pos, left) {
        ctx.actions.push(UseAction::Resync);
        return UseResult::Pass;
    }
    ctx.actions
        .push(UseAction::Stat("minecraft:eat_cake_slice"));
    ctx.actions.push(UseAction::Eat {
        nutrition: 2,
        saturation: 0.1,
    });
    crate::game_event(level, crate::GameEvent::Eat, pos, Some(ctx.player), None);
    if bites < 6 {
        set(level, pos, left);
    } else {
        crate::update::set_block(
            level,
            pos,
            0,
            crate::level::flags::CLIENTS | crate::level::flags::NEIGHBORS,
        );
        crate::game_event(
            level,
            crate::GameEvent::BlockDestroy,
            pos,
            Some(ctx.player),
            None,
        );
    }
    UseResult::Success
}

/// Cakes.
pub struct Cake;

impl Behaviour for Cake {
    fn can_survive(&self, level: &dyn Level, _s: u32, pos: Pos) -> bool {
        magnetite_data::blocks::is_solid(level.block(offset(pos, Dir::Down)))
    }
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        dir: Dir,
        _npos: Pos,
        _n: u32,
    ) -> u32 {
        if dir == Dir::Down && !self.can_survive(level, state, pos) {
            0
        } else {
            state
        }
    }
    fn use_item_on(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        let name = item_name(&ctx.item);
        if name.ends_with("candle") && state::int(state, "bites") == 0 {
            let s = block_default(&format!("{name}_cake"));
            if s != 0 {
                if !ctx.creative {
                    ctx.item.count -= 1;
                }
                play(level, pos, "minecraft:block.cake.add_candle", 1.0, 1.0);
                set(level, pos, s);
                crate::game_event(
                    level,
                    crate::GameEvent::BlockChange,
                    pos,
                    Some(ctx.player),
                    None,
                );
                return UseResult::Success;
            }
        }
        UseResult::TryEmptyHand
    }
    fn use_without_item(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        eat_cake(level, pos, state, ctx)
    }
}

/// Cakes with a candle on top.
pub struct CandleCake;

impl Behaviour for CandleCake {
    fn projectile_hit(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _hit: [f64; 3],
        _face: Dir,
        shot: &crate::Shot<'_>,
    ) {
        light_candle(level, state, pos, shot);
    }
    fn can_survive(&self, level: &dyn Level, _s: u32, pos: Pos) -> bool {
        magnetite_data::blocks::is_solid(level.block(offset(pos, Dir::Down)))
    }
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        dir: Dir,
        _npos: Pos,
        _n: u32,
    ) -> u32 {
        if dir == Dir::Down && !self.can_survive(level, state, pos) {
            0
        } else {
            state
        }
    }
    fn analog_output(&self, _l: &dyn Level, _s: u32, _pos: Pos) -> Option<i32> {
        Some(14)
    }
    fn use_item_on(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        // These light the candle instead.
        if matches!(
            item_name(&ctx.item),
            "minecraft:flint_and_steel" | "minecraft:fire_charge"
        ) {
            return UseResult::Pass;
        }
        if ctx.hit[1] - pos[1] as f64 > 0.5 && ctx.item.count <= 0 && flag(state, "lit") {
            extinguish(level, state, pos, Some(ctx.player));
            return UseResult::Success;
        }
        UseResult::TryEmptyHand
    }
    fn use_without_item(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        let cake = block_default("minecraft:cake");
        let r = eat_cake(level, pos, cake, ctx);
        if !r.consumes() {
            return r;
        }
        // The candle drops and the cake is gone.
        let be = level.block_entity(pos).cloned();
        for item in crate::registry::drops(level, state, pos, be.as_ref()) {
            crate::registry::pop_resource(level, pos, item);
        }
        r
    }
}

/// Campfires.
pub struct Campfire;

impl Behaviour for Campfire {
    fn projectile_hit(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _hit: [f64; 3],
        _face: Dir,
        shot: &crate::Shot<'_>,
    ) {
        let dark = !flag(state, "lit") && !flag(state, "waterlogged");
        if shot.burning && shot.may_interact && dark && shot.lights(pos) {
            set_lit(level, state, pos);
        }
    }
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let wet = water_at(level, ctx.pos);
        let below = level.block(offset(ctx.pos, Dir::Down));
        let mut s = with_flag(default, "waterlogged", wet);
        s = with_flag(s, "signal_fire", is_any(below, &["hay_block"]));
        s = with_flag(s, "lit", !wet);
        Some(with_dir(s, "facing", ctx.horizontal_facing()))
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
        keep_water(level, state, pos);
        if dir == Dir::Down {
            with_flag(state, "signal_fire", is_any(n, &["hay_block"]))
        } else {
            state
        }
    }
    fn new_block_entity(&self, state: u32) -> Option<BlockEntity> {
        default_entity(state)
    }
    fn use_item_on(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        if let Some(recipe) = magnetite_inventory::furnace::campfire_recipe(&ctx.item)
            && let Some(be) = level.block_entity_mut(pos)
        {
            let mut fire = magnetite_inventory::furnace::Campfire::load(&be.data);
            // A full campfire takes the click anyway.
            let Some(slot) = fire.place(&ctx.item) else {
                return UseResult::Consume;
            };
            let ticks = fire.totals[slot];
            let mut one = ctx.item.clone();
            one.count = 1;
            fire.totals[slot] = crate::asks::cook_start(pos, &one, recipe, ticks);
            fire.save(&mut be.data);
            if !ctx.creative {
                ctx.item.count -= 1;
            }
            let player = Some(ctx.player);
            crate::game_event(
                level,
                crate::GameEvent::BlockChange,
                pos,
                player,
                Some(state),
            );
            ctx.actions
                .push(UseAction::Stat("minecraft:interact_with_campfire"));
            return UseResult::Success;
        }
        if flag(state, "lit") && in_item_tag(item_name(&ctx.item), "minecraft:douses_campfires") {
            level.level_event(1009, pos, 0);
            crate::game_event(
                level,
                crate::GameEvent::BlockChange,
                pos,
                Some(ctx.player),
                None,
            );
            set(level, pos, with_flag(state, "lit", false));
            crate::items::hurt_held(level, ctx, 1);
            return UseResult::Success;
        }
        UseResult::TryEmptyHand
    }
}

/// Lecterns.
pub struct Lectern;

fn update_below(level: &mut dyn Level, pos: Pos, state: u32) {
    crate::update::update_neighbors_at(level, offset(pos, Dir::Down), state::block_id(state));
}

// Turns the signal of a lectern on or off when plugins let it.
fn power_lectern(level: &mut dyn Level, pos: Pos, s: u32, on: bool) {
    if flag(s, "powered") != on && !crate::plugin::switches_fully(pos, on) {
        return;
    }
    set(level, pos, with_flag(s, "powered", on));
    update_below(level, pos, s);
}

/// Pulses a lectern whose page changed.
pub fn lectern_turned(level: &mut dyn Level, pos: Pos) {
    let s = level.block(pos);
    if !state::is(s, "minecraft:lectern") {
        return;
    }
    power_lectern(level, pos, s, true);
    level.schedule_tick(pos, state::block_id(s), 2, 0);
    level.level_event(1043, pos, 0);
}

fn lectern_pages(be: &BlockEntity) -> i32 {
    let comps = be
        .data
        .get("Book")
        .and_then(Tag::as_compound)
        .and_then(|b| b.get("components"))
        .and_then(Tag::as_compound);
    let Some(c) = comps else { return 1 };
    for key in [
        "minecraft:written_book_content",
        "minecraft:writable_book_content",
    ] {
        if let Some(Tag::List(p)) = c
            .get(key)
            .and_then(Tag::as_compound)
            .and_then(|x| x.get("pages"))
        {
            return p.len() as i32;
        }
    }
    1
}

impl Behaviour for Lectern {
    fn placement_state(&self, _l: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        Some(with_dir(
            default,
            "facing",
            ctx.horizontal_facing().opposite(),
        ))
    }
    fn is_signal_source(&self, _s: u32) -> bool {
        true
    }
    fn signal(&self, _l: &dyn Level, state: u32, _p: Pos, _d: Dir) -> i32 {
        if flag(state, "powered") { 15 } else { 0 }
    }
    fn direct_signal(&self, _l: &dyn Level, state: u32, _p: Pos, dir: Dir) -> i32 {
        if dir == Dir::Up && flag(state, "powered") {
            15
        } else {
            0
        }
    }
    fn analog_output(&self, level: &dyn Level, state: u32, pos: Pos) -> Option<i32> {
        if !flag(state, "has_book") {
            return Some(0);
        }
        let be = level.block_entity(pos)?;
        let pages = lectern_pages(be);
        let page = be.data.get("Page").and_then(Tag::as_i64).unwrap_or(0) as f32;
        let progress = if pages > 1 {
            page / (pages as f32 - 1.0)
        } else {
            1.0
        };
        let book = be.data.get("Book").and_then(Tag::as_compound);
        let readable = book
            .and_then(magnetite_entity::item_from_nbt)
            .is_some_and(|b| {
                [
                    "minecraft:written_book_content",
                    "minecraft:writable_book_content",
                ]
                .iter()
                .any(|c| crate::items::stack::has_component(&b, c))
            });
        Some((progress * 14.0).floor() as i32 + i32::from(readable))
    }
    fn tick(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        power_lectern(level, pos, state, false);
    }
    fn affect_neighbors_after_removal(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _m: bool,
    ) {
        if flag(state, "powered") {
            update_below(level, pos, state);
        }
    }
    fn pre_remove(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        if flag(state, "has_book") {
            let face = facing(state);
            let book = level
                .block_entity(pos)
                .and_then(|b| b.data.get("Book"))
                .and_then(Tag::as_compound)
                .and_then(magnetite_entity::item_from_nbt);
            if let Some(item) = book {
                let s = face.step();
                let p = [
                    pos[0] as f64 + 0.5 + 0.25 * s[0] as f64,
                    pos[1] as f64 + 1.0 + 0.0625,
                    pos[2] as f64 + 0.5 + 0.25 * s[2] as f64,
                ];
                level.spawn_item(p, item);
            }
        }
    }
    fn use_item_on(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        if flag(state, "has_book") {
            return UseResult::TryEmptyHand;
        }
        let name = item_name(&ctx.item);
        if in_item_tag(name, "minecraft:lectern_books") {
            let mut book = ctx.item.clone();
            book.count = 1;
            let Some(book) = crate::asks::lectern_insert(ctx.player, pos, &book) else {
                return UseResult::Pass;
            };
            if let Some(be) = level.block_entity_mut(pos) {
                be.data.insert(
                    "Book".into(),
                    Tag::Compound(magnetite_entity::item_to_nbt(&book)),
                );
                be.data.insert("Page".into(), Tag::Int(0));
            }
            level.texts_changed(pos, Some(ctx.player));
            if !ctx.creative {
                ctx.item.count -= 1;
            }
            let with_book = with_flag(with_flag(state, "powered", false), "has_book", true);
            set(level, pos, with_book);
            crate::game_event(
                level,
                crate::GameEvent::BlockChange,
                pos,
                Some(ctx.player),
                Some(with_book),
            );
            update_below(level, pos, state);
            play(level, pos, "minecraft:item.book.put", 1.0, 1.0);
            return UseResult::Success;
        }
        if ctx.item.count <= 0 && ctx.hand == 0 {
            UseResult::Pass
        } else {
            UseResult::TryEmptyHand
        }
    }
    fn use_without_item(
        &self,
        _level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        if flag(state, "has_book") {
            ctx.actions.push(UseAction::OpenMenu { pos });
            UseResult::Success
        } else {
            UseResult::Consume
        }
    }
    fn new_block_entity(&self, state: u32) -> Option<BlockEntity> {
        default_entity(state)
    }
}

/// True when an item belongs to an item tag.
pub fn in_item_tag(name: &str, tag: &str) -> bool {
    let id = magnetite_data::registries::ITEM.id(name);
    let Some(id) = id else { return false };
    magnetite_data::network::tags()
        .get("minecraft:item")
        .and_then(|t| t.get(tag))
        .is_some_and(|v| v.contains(&(id as i32)))
}
