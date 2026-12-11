// Flowing water and lava, a port of FlowingFluid, WaterFluid and LavaFluid.

use super::util::{full_collision, in_tag, merged_face_occludes, set};
use crate::level::{Dir, Level, Pos, offset};
use crate::state::{self, default_of, is_air};
use magnetite_data::blocks::{BLOCKS, STATE_COUNT, collision_boxes};
use magnetite_data::blocks::{Fluid as DataFluid, fluid as data_fluid};
use magnetite_data::registries::FLUID;
use std::collections::HashMap;
use std::sync::OnceLock;

/// Kind of a flowing fluid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Water,
    Lava,
}

/// The fluid held by a block state, like vanilla FluidState.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FluidState {
    /// Water or lava.
    pub kind: Kind,
    /// Amount from one to eight.
    pub amount: i32,
    /// Source blocks are full and never drain.
    pub source: bool,
    /// Falling fluid.
    pub falling: bool,
}

// Per state facts, bit 0 and 1 kind, bit 2 liquid block, bits 3 and up the legacy level.
fn table() -> &'static [u8] {
    static T: OnceLock<Vec<u8>> = OnceLock::new();
    T.get_or_init(|| {
        let mut v = vec![0u8; STATE_COUNT as usize];
        for b in BLOCKS {
            let liquid = b.name == "minecraft:water" || b.name == "minecraft:lava";
            for s in 0..b.state_count {
                let id = b.first_state + s;
                let kind = match data_fluid(id) {
                    DataFluid::None => 0u8,
                    DataFluid::Water => 1,
                    DataFluid::Lava => 2,
                };
                if kind == 0 {
                    continue;
                }
                let mut e = kind;
                if liquid {
                    e |= 4 | ((crate::state::int(id, "level") as u8) << 3);
                }
                v[id as usize] = e;
            }
        }
        v
    })
}

/// Fluid of a block state, none for states without fluid.
pub fn fluid_of(state: u32) -> Option<FluidState> {
    let e = *table().get(state as usize)?;
    if e == 0 {
        return None;
    }
    let kind = if e & 3 == 1 { Kind::Water } else { Kind::Lava };
    if e & 4 == 0 {
        return Some(FluidState::source(kind));
    }
    let level = (e >> 3) as i32;
    Some(match level {
        0 => FluidState::source(kind),
        1..=7 => FluidState::flowing(kind, 8 - level, false),
        _ => FluidState::flowing(kind, 8, true),
    })
}

/// Fluid at a position.
pub fn fluid_at(level: &dyn Level, pos: Pos) -> Option<FluidState> {
    fluid_of(level.block(pos))
}

/// True when the block is a water or lava block and not a block that merely holds fluid.
pub fn is_liquid_block(state: u32) -> bool {
    table().get(state as usize).is_some_and(|e| e & 4 != 0)
}

impl FluidState {
    /// A source of a kind.
    pub fn source(kind: Kind) -> Self {
        Self {
            kind,
            amount: 8,
            source: true,
            falling: false,
        }
    }

    /// Flowing fluid with an amount.
    pub fn flowing(kind: Kind, amount: i32, falling: bool) -> Self {
        Self {
            kind,
            amount,
            source: false,
            falling,
        }
    }

    /// True for water.
    pub fn is_water(&self) -> bool {
        self.kind == Kind::Water
    }

    /// Registry id of the fluid type, flowing or still.
    pub fn type_id(&self) -> u32 {
        let name = match (self.kind, self.source) {
            (Kind::Water, true) => "minecraft:water",
            (Kind::Water, false) => "minecraft:flowing_water",
            (Kind::Lava, true) => "minecraft:lava",
            (Kind::Lava, false) => "minecraft:flowing_lava",
        };
        FLUID.id(name).unwrap_or(0)
    }

    /// Height of the fluid inside its own block.
    pub fn own_height(&self) -> f32 {
        self.amount as f32 / 9.0
    }

    /// Height with the same fluid above counted as full.
    pub fn height(&self, level: &dyn Level, pos: Pos) -> f32 {
        let above = fluid_at(level, offset(pos, Dir::Up));
        if above.is_some_and(|a| a.kind == self.kind) {
            1.0
        } else {
            self.own_height()
        }
    }

    /// The water or lava block with the legacy level of this fluid.
    pub fn legacy_block(&self) -> u32 {
        let base = default_of(match self.kind {
            Kind::Water => "minecraft:water",
            Kind::Lava => "minecraft:lava",
        });
        let lvl = if self.source {
            0
        } else {
            8 - self.amount.min(8) + if self.falling { 8 } else { 0 }
        };
        state::with_int(base, "level", lvl)
    }

    /// Ticks between spreading steps.
    pub fn tick_delay(&self, level: &dyn Level) -> i32 {
        match self.kind {
            Kind::Water => 5,
            Kind::Lava => {
                if fast_lava(level) {
                    10
                } else {
                    30
                }
            }
        }
    }
}

fn fast_lava(level: &dyn Level) -> bool {
    level
        .dim_type()
        .attribute_flag("minecraft:gameplay/fast_lava", false)
}

fn drop_off(f: Kind, level: &dyn Level) -> i32 {
    match f {
        Kind::Water => 1,
        Kind::Lava => {
            if fast_lava(level) {
                1
            } else {
                2
            }
        }
    }
}

fn slope_distance_limit(f: Kind, level: &dyn Level) -> i32 {
    match f {
        Kind::Water => 4,
        Kind::Lava => {
            if fast_lava(level) {
                4
            } else {
                2
            }
        }
    }
}

fn can_convert_to_source(f: Kind, level: &dyn Level) -> bool {
    match f {
        Kind::Water => level.rule("water_source_conversion") != 0,
        Kind::Lava => level.rule("lava_source_conversion") != 0,
    }
}

/// Blocks that take fluid into their own state, like waterloggable blocks.
fn is_container(state: u32) -> bool {
    state::has(state, "waterlogged")
        || super::util::is_any(state, &["kelp", "kelp_plant", "seagrass", "tall_seagrass"])
}

fn can_place_liquid(state: u32, kind: Option<Kind>) -> bool {
    state::has(state, "waterlogged") && kind == Some(Kind::Water)
}

fn can_hold_any(state: u32) -> bool {
    is_container(state) || in_tag(state, "minecraft:washed_away_by_fluids")
}

fn can_hold_specific(state: u32, kind: Option<Kind>) -> bool {
    if is_container(state) {
        can_place_liquid(state, kind)
    } else {
        true
    }
}

// Whether the fluid may pass between two neighbouring blocks, like canPassThroughWall.
fn pass_wall(source: u32, target: u32, dir: Dir) -> bool {
    let (ts, ss) = (collision_boxes(target), collision_boxes(source));
    if full_collision(target) || full_collision(source) {
        return false;
    }
    if ss.is_empty() && ts.is_empty() {
        return true;
    }
    !merged_face_occludes(source, target, dir)
}

fn is_source_of(f: Option<FluidState>, kind: Kind) -> bool {
    f.is_some_and(|f| f.kind == kind && f.source)
}

fn maybe_pass(kind: Kind, src: u32, dir: Dir, test: u32) -> bool {
    !is_source_of(fluid_of(test), kind) && can_hold_any(test) && pass_wall(src, test, dir)
}

fn is_water_hole(kind: Kind, top: u32, bottom: u32) -> bool {
    if !pass_wall(top, bottom, Dir::Down) {
        return false;
    }
    if fluid_of(bottom).is_some_and(|f| f.kind == kind) {
        return true;
    }
    can_hold_any(bottom) && can_hold_specific(bottom, Some(kind))
}

/// The fluid a position would hold from its neighbours, like getNewLiquid.
pub fn new_liquid(level: &dyn Level, kind: Kind, pos: Pos, state: u32) -> Option<FluidState> {
    let mut highest = 0;
    let mut sources = 0;
    for dir in Dir::HORIZONTAL {
        let np = offset(pos, dir);
        let ns = level.block(np);
        if let Some(f) = fluid_of(ns)
            && f.kind == kind
            && pass_wall(state, ns, dir)
        {
            if f.source {
                sources += 1;
            }
            highest = highest.max(f.amount);
        }
    }
    if sources >= 2 && can_convert_to_source(kind, level) {
        let bs = level.block(offset(pos, Dir::Down));
        if magnetite_data::blocks::is_solid(bs) || is_source_of(fluid_of(bs), kind) {
            return Some(FluidState::source(kind));
        }
    }
    let above = level.block(offset(pos, Dir::Up));
    if fluid_of(above).is_some_and(|f| f.kind == kind) && pass_wall(state, above, Dir::Up) {
        return Some(FluidState::flowing(kind, 8, true));
    }
    let amount = highest - drop_off(kind, level);
    (amount > 0).then(|| FluidState::flowing(kind, amount, false))
}

// Whether the old fluid at a position may be replaced by another fluid, none is the empty fluid.
fn can_be_replaced_with(
    level: &dyn Level,
    cur: Option<FluidState>,
    pos: Pos,
    other: Option<Kind>,
    dir: Dir,
) -> bool {
    let Some(cur) = cur else {
        return true;
    };
    match cur.kind {
        Kind::Water => dir == Dir::Down && other != Some(Kind::Water),
        Kind::Lava => cur.height(level, pos) >= 0.444_444_45 && other == Some(Kind::Water),
    }
}

// Places fluid into a block, like spreadTo.
fn spread_to(
    level: &mut dyn Level,
    kind: Kind,
    pos: Pos,
    state: u32,
    dir: Dir,
    target: Option<FluidState>,
) {
    if level.plugin_event(44, offset(pos, dir.opposite()), pos) {
        return;
    }
    if kind == Kind::Lava && dir == Dir::Down && fluid_of(state).is_some_and(|f| f.is_water()) {
        if is_liquid_block(state) {
            let form = crate::plugin::kinds::BLOCK_FORM;
            let stone = default_of("minecraft:stone");
            if !crate::plugin::set_if(level, form, pos, stone, crate::level::flags::ALL) {
                return;
            }
        }
        level.level_event(1501, pos, 0);
        return;
    }
    if is_container(state) {
        if let Some(t) = target {
            place_liquid(level, pos, state, t);
        }
        return;
    }
    if !is_air(state) {
        match kind {
            Kind::Water => super::util::drop_resources(level, pos, state),
            Kind::Lava => level.level_event(1501, pos, 0),
        }
    }
    set(level, pos, target.map_or(0, |t| t.legacy_block()));
}

/// Fills a waterloggable block with water, true when it changed.
pub fn place_liquid(level: &mut dyn Level, pos: Pos, state: u32, fluid: FluidState) -> bool {
    if !can_place_liquid(state, Some(fluid.kind)) || state::flag(state, "waterlogged") {
        return false;
    }
    let new = state::with_flag(state, "waterlogged", true);
    crate::update::set_block(level, pos, new, crate::level::flags::ALL);
    let d = FluidState::source(Kind::Water);
    level.schedule_fluid_tick(pos, d.type_id(), d.tick_delay(level));
    crate::blocks::dried_ghast_soaked(level, state, pos);
    true
}

struct Spread {
    origin: Pos,
    states: HashMap<(i32, i32), u32>,
    holes: HashMap<(i32, i32), bool>,
}

impl Spread {
    fn block(&mut self, level: &dyn Level, pos: Pos) -> u32 {
        let key = (pos[0] - self.origin[0], pos[2] - self.origin[2]);
        *self.states.entry(key).or_insert_with(|| level.block(pos))
    }

    fn is_hole(&mut self, level: &dyn Level, kind: Kind, pos: Pos) -> bool {
        let key = (pos[0] - self.origin[0], pos[2] - self.origin[2]);
        if let Some(&h) = self.holes.get(&key) {
            return h;
        }
        let state = self.block(level, pos);
        let bp = offset(pos, Dir::Down);
        let bs = level.block(bp);
        let h = is_water_hole(kind, state, bs);
        self.holes.insert(key, h);
        h
    }
}

#[allow(clippy::too_many_arguments)]
fn slope_distance(
    level: &dyn Level,
    kind: Kind,
    ctx: &mut Spread,
    pos: Pos,
    pass: i32,
    from: Dir,
    state: u32,
) -> i32 {
    let mut lowest = 1000;
    for dir in Dir::HORIZONTAL {
        if dir == from {
            continue;
        }
        let tp = offset(pos, dir);
        let ts = ctx.block(level, tp);
        if maybe_pass(kind, state, dir, ts) && can_hold_specific(ts, Some(kind)) {
            if ctx.is_hole(level, kind, tp) {
                return pass;
            }
            if pass < slope_distance_limit(kind, level) {
                let v = slope_distance(level, kind, ctx, tp, pass + 1, dir.opposite(), ts);
                lowest = lowest.min(v);
            }
        }
    }
    lowest
}

fn get_spread(
    level: &dyn Level,
    kind: Kind,
    pos: Pos,
    state: u32,
) -> Vec<(Dir, Option<FluidState>)> {
    let mut lowest = 1000;
    let mut result: Vec<(Dir, Option<FluidState>)> = Vec::new();
    let mut ctx = Spread {
        origin: pos,
        states: HashMap::new(),
        holes: HashMap::new(),
    };
    for dir in Dir::HORIZONTAL {
        let tp = offset(pos, dir);
        let ts = level.block(tp);
        if !maybe_pass(kind, state, dir, ts) {
            continue;
        }
        let nf = new_liquid(level, kind, tp, ts);
        if !can_hold_specific(ts, nf.map(|f| f.kind)) {
            continue;
        }
        let distance = if ctx.is_hole(level, kind, tp) {
            0
        } else {
            slope_distance(level, kind, &mut ctx, tp, 1, dir.opposite(), ts)
        };
        if distance < lowest {
            result.clear();
        }
        if distance <= lowest {
            if can_be_replaced_with(level, fluid_of(ts), tp, nf.map(|f| f.kind), dir) {
                result.push((dir, nf));
            }
            lowest = distance;
        }
    }
    result
}

fn source_neighbors(level: &dyn Level, kind: Kind, pos: Pos) -> i32 {
    Dir::HORIZONTAL
        .into_iter()
        .filter(|&d| is_source_of(fluid_at(level, offset(pos, d)), kind))
        .count() as i32
}

fn spread_to_sides(level: &mut dyn Level, f: FluidState, pos: Pos, state: u32) {
    let mut neighbor = f.amount - drop_off(f.kind, level);
    if f.falling {
        neighbor = 7;
    }
    if neighbor > 0 {
        let spreads = get_spread(level, f.kind, pos, state);
        for (dir, nf) in spreads {
            let np = offset(pos, dir);
            let ns = level.block(np);
            spread_to(level, f.kind, np, ns, dir, nf);
        }
    }
}

fn spread(level: &mut dyn Level, f: FluidState, pos: Pos, state: u32) {
    let bp = offset(pos, Dir::Down);
    let bs = level.block(bp);
    let bf = fluid_of(bs);
    if maybe_pass(f.kind, state, Dir::Down, bs) {
        let nb = new_liquid(level, f.kind, bp, bs);
        let other = nb.map(|n| n.kind);
        if can_be_replaced_with(level, bf, bp, other, Dir::Down) && can_hold_specific(bs, other) {
            spread_to(level, f.kind, bp, bs, Dir::Down, nb);
            if source_neighbors(level, f.kind, pos) >= 3 {
                spread_to_sides(level, f, pos, state);
            }
            return;
        }
    }
    if f.source || !is_water_hole(f.kind, state, bs) {
        spread_to_sides(level, f, pos, state);
    }
}

/// Runs a scheduled fluid tick of a fluid type at a position, like FlowingFluid.tick.
pub fn tick(level: &mut dyn Level, pos: Pos, type_id: u32) {
    let mut state = level.block(pos);
    let Some(mut f) = fluid_of(state) else {
        return;
    };
    if f.type_id() != type_id {
        return;
    }
    if !f.source {
        let new = new_liquid(level, f.kind, pos, state);
        let mut delay = f.tick_delay(level);
        if f.kind == Kind::Lava
            && let Some(n) = new
            && !f.falling
            && !n.falling
            && n.height(level, pos) > f.height(level, pos)
            && level.next_int(4) != 0
        {
            delay *= 4;
        }
        // Like Paper, the fluid level change event may cancel the step or change the block.
        let level_kind = crate::plugin::kinds::FLUID_LEVEL;
        match new {
            None => {
                let Some(to) = crate::plugin::change(level_kind, pos, 0) else {
                    return;
                };
                set(level, pos, to);
                return;
            }
            Some(n) if n != f => {
                f = n;
                let Some(to) = crate::plugin::change(level_kind, pos, f.legacy_block()) else {
                    return;
                };
                state = to;
                set(level, pos, state);
                level.schedule_fluid_tick(pos, f.type_id(), delay);
            }
            _ => {}
        }
    }
    spread(level, f, pos, state);
}

/// Direction of the flow at a position as a horizontal vector, like getFlow.
pub fn flow_vector(level: &dyn Level, pos: Pos) -> [f64; 3] {
    flow_at(&|p| level.block(p), pos)
}

/// Direction of the flow at a position over any block reader, like getFlow.
pub fn flow_at(block: &dyn Fn(Pos) -> u32, pos: Pos) -> [f64; 3] {
    let fluid = |p: Pos| fluid_of(block(p));
    let Some(me) = fluid(pos) else {
        return [0.0; 3];
    };
    let (mut fx, mut fz) = (0.0f64, 0.0f64);
    let affects = |f: Option<FluidState>| f.is_none_or(|f| f.kind == me.kind);
    for dir in Dir::HORIZONTAL {
        let np = offset(pos, dir);
        let nf = fluid(np);
        if !affects(nf) {
            continue;
        }
        let mut h = nf.map_or(0.0, |f| f.own_height());
        let mut distance = 0.0f32;
        if h == 0.0 {
            if !in_tag(block(np), "minecraft:blocks_fluid_flow") {
                let bf = fluid(offset(np, Dir::Down));
                if affects(bf) {
                    h = bf.map_or(0.0, |f| f.own_height());
                    if h > 0.0 {
                        distance = me.own_height() - (h - 0.888_888_9);
                    }
                }
            }
        } else if h > 0.0 {
            distance = me.own_height() - h;
        }
        if distance != 0.0 {
            let s = dir.step();
            fx += s[0] as f64 * distance as f64;
            fz += s[2] as f64 * distance as f64;
        }
    }
    let mut flow = [fx, 0.0, fz];
    let norm = |v: [f64; 3]| {
        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        if l < 1.0e-5 {
            [0.0; 3]
        } else {
            [v[0] / l, v[1] / l, v[2] / l]
        }
    };
    if me.falling {
        for dir in Dir::HORIZONTAL {
            let np = offset(pos, dir);
            if solid_face_of(block(np), me.kind, dir)
                || solid_face_of(block(offset(np, Dir::Up)), me.kind, dir)
            {
                let n = norm(flow);
                flow = [n[0], n[1] - 6.0, n[2]];
                break;
            }
        }
    }
    norm(flow)
}

// Like FlowingFluid isSolidFace for the state at a position.
fn solid_face_of(s: u32, kind: Kind, dir: Dir) -> bool {
    if fluid_of(s).is_some_and(|f| f.kind == kind) {
        return false;
    }
    if dir == Dir::Up {
        return true;
    }
    if super::util::is_any(s, &["ice", "packed_ice", "blue_ice", "frosted_ice"]) {
        return false;
    }
    super::util::face_sturdy(s, dir)
}

/// Schedules the fluid tick a shape update asks for when a block holds a source.
pub fn on_shape_update(level: &mut dyn Level, pos: Pos, state: u32) {
    if let Some(f) = fluid_of(state)
        && !is_liquid_block(state)
        && f.source
    {
        let d = f.tick_delay(level);
        level.schedule_fluid_tick(pos, f.type_id(), d);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::level::flags;
    use crate::ticking::testlevel::TestLevel;

    fn place(l: &mut TestLevel, pos: Pos, name: &str) {
        crate::update::set_block(l, pos, default_of(name), flags::ALL);
    }

    fn amount(l: &TestLevel, pos: Pos) -> i32 {
        fluid_at(l, pos).map_or(0, |f| f.amount)
    }

    #[test]
    fn water_spreads_seven_blocks_on_flat_ground() {
        let mut l = TestLevel::new();
        place(&mut l, [0, 1, 0], "minecraft:water");
        l.run(100);
        for d in 1..=7 {
            assert_eq!(amount(&l, [d, 1, 0]), 8 - d, "distance {d}");
            assert_eq!(amount(&l, [0, 1, -d]), 8 - d);
        }
        assert_eq!(amount(&l, [8, 1, 0]), 0);
        assert!(fluid_at(&l, [0, 1, 0]).unwrap().source);
    }

    #[test]
    fn water_falls_and_spreads_at_the_bottom() {
        let mut l = TestLevel::new();
        place(&mut l, [0, 5, 0], "minecraft:water");
        l.run(60);
        for y in 1..5 {
            assert!(fluid_at(&l, [0, y, 0]).is_some_and(|f| f.falling), "y {y}");
        }
        assert_eq!(amount(&l, [0, 1, 0]), 8);
    }

    #[test]
    fn lava_spreads_three_blocks() {
        let mut l = TestLevel::new();
        place(&mut l, [0, 1, 0], "minecraft:lava");
        l.run(200);
        assert_eq!(amount(&l, [3, 1, 0]), 2);
        assert_eq!(amount(&l, [4, 1, 0]), 0);
    }

    #[test]
    fn lava_source_next_to_water_becomes_obsidian() {
        let mut l = TestLevel::new();
        place(&mut l, [0, 1, 0], "minecraft:water");
        place(&mut l, [1, 1, 0], "minecraft:lava");
        l.run(10);
        assert!(state::is(l.block([1, 1, 0]), "obsidian"));
    }

    #[test]
    fn flowing_lava_meeting_water_becomes_cobblestone() {
        let mut l = TestLevel::new();
        place(&mut l, [0, 1, 0], "minecraft:lava");
        l.run(200);
        place(&mut l, [3, 1, 0], "minecraft:water");
        l.run(10);
        assert!(state::is(l.block([2, 1, 0]), "cobblestone"));
    }

    #[test]
    fn water_over_lava_makes_stone_below() {
        let mut l = TestLevel::new();
        l.put([0, 1, 0], "minecraft:lava");
        place(&mut l, [0, 2, 0], "minecraft:water");
        l.run(20);
        assert!(
            !state::is(l.block([0, 1, 0]), "lava")
                || fluid_at(&l, [0, 1, 0]).is_some_and(|f| f.is_water())
        );
    }

    #[test]
    fn two_sources_make_a_new_source() {
        let mut l = TestLevel::new();
        place(&mut l, [0, 1, 0], "minecraft:water");
        place(&mut l, [2, 1, 0], "minecraft:water");
        l.run(40);
        assert!(fluid_at(&l, [1, 1, 0]).is_some_and(|f| f.source));
    }

    #[test]
    fn water_flows_around_a_wall_towards_a_hole() {
        let mut l = TestLevel::new();
        l.put([3, 0, 0], "minecraft:air");
        place(&mut l, [0, 1, 0], "minecraft:water");
        l.run(120);
        assert!(fluid_at(&l, [3, 0, 0]).is_some(), "water entered the hole");
    }

    #[test]
    fn water_waterlogs_a_slab_and_stays() {
        let mut l = TestLevel::new();
        l.put_state([1, 1, 0], default_of("minecraft:oak_slab"));
        place(&mut l, [0, 1, 0], "minecraft:water");
        l.run(40);
        assert!(state::flag(l.block([1, 1, 0]), "waterlogged"));
    }

    #[test]
    fn water_breaks_torches() {
        let mut l = TestLevel::new();
        l.put([1, 1, 0], "minecraft:torch");
        place(&mut l, [0, 1, 0], "minecraft:water");
        l.run(40);
        assert!(state::is(l.block([1, 1, 0]), "water"));
        assert!(!l.items.is_empty());
    }

    #[test]
    fn bubble_column_rises_over_soul_sand() {
        let mut l = TestLevel::new();
        l.put([0, 1, 0], "minecraft:soul_sand");
        l.fill([0, 3, 0], [0, 5, 0], "minecraft:water");
        crate::update::set_block(&mut l, [0, 2, 0], default_of("minecraft:water"), flags::ALL);
        l.run(40);
        assert!(state::is(l.block([0, 3, 0]), "bubble_column"));
    }
}
