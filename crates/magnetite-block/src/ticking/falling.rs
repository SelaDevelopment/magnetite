// Sand, gravel, concrete powder, anvils, the dragon egg and scaffolding.

use super::fluid::{fluid_of, is_liquid_block};
use super::util::{bid, face_sturdy, in_tag, set};
use crate::behaviour::{Behaviour, PlaceContext, UseContext, UseResult};
use crate::level::{Dir, Level, Pos, flags, offset};
use crate::state::{self, default_of, is_air};
use magnetite_nbt::{Compound, Tag};

/// Entity type name of a falling block.
pub const FALLING_BLOCK: &str = "minecraft:falling_block";

enum Kind {
    Plain,
    Concrete,
    Anvil,
    DragonEgg,
}

struct Falling(Kind);

static PLAIN: Falling = Falling(Kind::Plain);
static CONCRETE: Falling = Falling(Kind::Concrete);
static ANVIL: Falling = Falling(Kind::Anvil);
static EGG: Falling = Falling(Kind::DragonEgg);
static SCAFFOLDING: Scaffolding = Scaffolding;
static BRUSHABLE: Brushable = Brushable;

// Suspicious sand and gravel fall like sand and let their brush progress decay.
struct Brushable;

impl Behaviour for Brushable {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        PLAIN.placement_state(level, ctx, default)
    }
    fn on_place(&self, level: &mut dyn Level, state: u32, pos: Pos, old: u32, moved: bool) {
        PLAIN.on_place(level, state, pos, old, moved)
    }
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        dir: Dir,
        neighbor_pos: Pos,
        neighbor: u32,
    ) -> u32 {
        PLAIN.update_shape(level, state, pos, dir, neighbor_pos, neighbor)
    }
    fn tick(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        let now = level.game_time();
        crate::items::brush::check_reset(level, state, pos, now);
        PLAIN.tick(level, state, pos);
    }
    fn new_block_entity(&self, _state: u32) -> Option<magnetite_world::BlockEntity> {
        Some(magnetite_world::BlockEntity::new(
            "minecraft:brushable_block",
        ))
    }
}

pub(crate) fn lookup(short: &str) -> Option<&'static dyn Behaviour> {
    match short {
        "sand" | "red_sand" | "gravel" => Some(&PLAIN),
        "anvil" | "chipped_anvil" | "damaged_anvil" => Some(&ANVIL),
        "dragon_egg" => Some(&EGG),
        "suspicious_sand" | "suspicious_gravel" => Some(&BRUSHABLE),
        "scaffolding" => Some(&SCAFFOLDING),
        s if s.ends_with("_concrete_powder") => Some(&CONCRETE),
        _ => None,
    }
}

/// True when a falling block may move into the state.
pub fn is_free(state: u32) -> bool {
    is_air(state)
        || in_tag(state, "minecraft:fire")
        || is_liquid_block(state)
        || state::is_replaceable(state)
}

/// Saved form of a block state as used by falling blocks.
pub fn state_to_nbt(state: u32) -> Compound {
    let info = state::info(state);
    let mut c = Compound::new();
    c.insert("Name".into(), Tag::String(info.name.to_owned()));
    if !info.properties.is_empty() {
        let mut props = Compound::new();
        for (k, _) in info.properties {
            if let Some(v) = state::prop(state, k) {
                props.insert((*k).to_owned(), Tag::String(v.to_owned()));
            }
        }
        c.insert("Properties".into(), Tag::Compound(props));
    }
    c
}

/// The anvil state after one more fall.
pub fn damaged_anvil(state: u32) -> Option<u32> {
    let next = if state::is(state, "anvil") {
        "minecraft:chipped_anvil"
    } else if state::is(state, "chipped_anvil") {
        "minecraft:damaged_anvil"
    } else {
        return None;
    };
    let facing = state::prop(state, "facing").unwrap_or("north");
    Some(state::with(default_of(next), "facing", facing))
}

/// Spawns a falling block for a state at a position and replaces the block with its fluid.
pub fn fall(level: &mut dyn Level, pos: Pos, state: u32) {
    fall_with(level, pos, state, Compound::new());
}

/// Makes a block fall with extra entity data such as the anvil damage settings.
pub fn fall_with(level: &mut dyn Level, pos: Pos, state: u32, mut extra: Compound) {
    let shown = if state::has(state, "waterlogged") {
        state::with_flag(state, "waterlogged", false)
    } else {
        state
    };
    let rest = fluid_of(state).map_or(0, |f| f.legacy_block());
    // The new falling block entity must be allowed to take the block.
    let feet = [pos[0] as f64 + 0.5, pos[1] as f64, pos[2] as f64 + 0.5];
    let who = crate::plugin::Who {
        id: -1,
        kind: FALLING_BLOCK,
        pos: feet,
    };
    if crate::plugin::entity_change_block(who, pos, rest) {
        return;
    }
    set(level, pos, rest);
    if let Some(be) = level.block_entity(pos) {
        extra.insert("TileEntityData".into(), Tag::Compound(be.data.clone()));
    }
    extra.insert("BlockState".into(), Tag::Compound(state_to_nbt(shown)));
    extra.insert("Time".into(), Tag::Int(0));
    extra.insert("DropItem".into(), Tag::Byte(1));
    level.spawn_entity(
        FALLING_BLOCK,
        [pos[0] as f64 + 0.5, pos[1] as f64, pos[2] as f64 + 0.5],
        extra,
    );
}

fn concrete_of(state: u32) -> u32 {
    let n = state::name(state);
    default_of(n.trim_end_matches("_powder"))
}

fn can_solidify(state: u32) -> bool {
    fluid_of(state).is_some_and(|f| f.is_water())
}

fn touches_liquid(level: &dyn Level, pos: Pos) -> bool {
    let mut test = pos;
    for dir in Dir::ALL {
        let mut bs = level.block(test);
        if dir != Dir::Down || can_solidify(bs) {
            test = offset(pos, dir);
            bs = level.block(test);
            if can_solidify(bs) && !face_sturdy(bs, dir.opposite()) {
                return true;
            }
        }
    }
    false
}

fn should_solidify(level: &dyn Level, pos: Pos, replaced: u32) -> bool {
    can_solidify(replaced) || touches_liquid(level, pos)
}

/// A falling block reached the ground.
pub fn falling_block_landed(level: &mut dyn Level, pos: Pos, state: u32, replaced: u32) {
    if in_tag(state, "minecraft:concrete_powders") {
        if should_solidify(level, pos, replaced) {
            let form = crate::plugin::kinds::BLOCK_FORM;
            crate::plugin::set_if(level, form, pos, concrete_of(state), flags::ALL);
        }
    } else if in_tag(state, "minecraft:anvil") {
        level.level_event(1031, pos, 0);
    }
}

/// A falling block broke instead of landing.
pub fn falling_block_broke(level: &mut dyn Level, pos: Pos, state: u32) {
    if in_tag(state, "minecraft:anvil") {
        level.level_event(1029, pos, 0);
    } else if let Some(event) = super::spread::stalactite_landing_event(state) {
        level.level_event(event, pos, 0);
    }
}

/// What became of a falling block that touched the ground.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Landing {
    /// Placed as a block.
    Placed,
    /// Broke into its item.
    Broke,
    /// Broke for nothing.
    Gone,
    /// A piston is moving there.
    Wait,
}

/// Lands a falling block. Only one that drops its item makes the sound of breaking.
pub fn land(
    level: &mut dyn Level,
    pos: Pos,
    by: crate::plugin::Who<'_>,
    state: u32,
    stuck_in_water: bool,
    cancel_drop: bool,
    drops: bool,
) -> Landing {
    let current = level.block(pos);
    if state::is(current, "moving_piston") {
        return Landing::Wait;
    }
    let concrete = in_tag(state, "minecraft:concrete_powders");
    if cancel_drop {
        falling_block_broke(level, pos, state);
        return Landing::Gone;
    }
    let may_replace = state::is_replaceable(current) || is_air(current);
    let below = level.block(offset(pos, Dir::Down));
    let continue_falling = is_free(below) && (!concrete || !stuck_in_water);
    let survives = behaviour_survives(level, state, pos) && !continue_falling;
    if may_replace && survives {
        let mut placed = state;
        let source = fluid_of(current).is_some_and(|f| f.is_water() && f.source);
        if source && state::has(state, "waterlogged") {
            placed = state::with_flag(state, "waterlogged", true);
        }
        // A forbidden landing breaks the block without a drop.
        if !by.kind.is_empty() && crate::plugin::entity_change_block(by, pos, placed) {
            return Landing::Gone;
        }
        if crate::update::set_block(level, pos, placed, flags::ALL) {
            falling_block_landed(level, pos, placed, current);
            return Landing::Placed;
        }
    }
    if drops {
        falling_block_broke(level, pos, state);
    }
    Landing::Broke
}

fn behaviour_survives(level: &dyn Level, state: u32, pos: Pos) -> bool {
    crate::behaviour(state).can_survive(level, state, pos)
}

impl Falling {
    fn delay(&self) -> i32 {
        if matches!(self.0, Kind::DragonEgg) {
            5
        } else {
            2
        }
    }

    fn teleport(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        for _ in 0..1000 {
            let dx = level.next_int(16) - level.next_int(16);
            let dy = level.next_int(8) - level.next_int(8);
            let dz = level.next_int(16) - level.next_int(16);
            let test = [pos[0] + dx, pos[1] + dy, pos[2] + dz];
            if is_air(level.block(test))
                && !is_air(level.block(offset(test, Dir::Down)))
                && level.dim_type().holds_height(test[1])
                && level.is_loaded(test)
                && level.in_border(test)
            {
                // The egg asks the block from to event before it moves.
                if level.plugin_event(44, pos, test) {
                    return;
                }
                let packed = ((dx + 16) & 0xFF) << 16 | ((dy + 8) & 0xFF) << 8 | ((dz + 16) & 0xFF);
                level.level_event(2015, pos, packed);
                crate::update::set_block(level, test, state, flags::CLIENTS);
                crate::update::set_block(level, pos, 0, flags::ALL);
                return;
            }
        }
    }
}

impl Behaviour for Falling {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        match self.0 {
            Kind::Concrete => {
                let replaced = level.block(ctx.pos);
                // The block form event may keep the powder.
                let form = crate::plugin::kinds::BLOCK_FORM;
                Some(if should_solidify(level, ctx.pos, replaced) {
                    crate::plugin::change(form, ctx.pos, concrete_of(default)).unwrap_or(default)
                } else {
                    default
                })
            }
            Kind::Anvil => Some(state::with(
                default,
                "facing",
                ctx.horizontal_facing().clockwise().name(),
            )),
            _ => Some(default),
        }
    }

    fn on_place(&self, level: &mut dyn Level, state: u32, pos: Pos, _old: u32, _moved: bool) {
        level.schedule_tick(pos, bid(state), self.delay(), 0);
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _dir: Dir,
        _neighbor_pos: Pos,
        _neighbor: u32,
    ) -> u32 {
        if matches!(self.0, Kind::Concrete)
            && touches_liquid(level, pos)
            && let Some(hard) =
                crate::plugin::change(crate::plugin::kinds::BLOCK_FORM, pos, concrete_of(state))
        {
            return hard;
        }
        level.schedule_tick(pos, bid(state), self.delay(), 0);
        state
    }

    fn tick(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        if is_free(level.block(offset(pos, Dir::Down))) && pos[1] >= level.dim_type().min_y {
            let mut extra = Compound::new();
            if matches!(self.0, Kind::Anvil) {
                extra.insert("HurtEntities".into(), Tag::Byte(1));
                extra.insert("FallHurtAmount".into(), Tag::Float(2.0));
                extra.insert("FallHurtMax".into(), Tag::Int(40));
            }
            fall_with(level, pos, state, extra);
        }
    }

    fn use_without_item(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        if matches!(self.0, Kind::DragonEgg) {
            self.teleport(level, state, pos);
            return UseResult::Success;
        }
        if matches!(self.0, Kind::Anvil) {
            ctx.actions
                .push(crate::behaviour::UseAction::OpenMenu { pos });
            return UseResult::Success;
        }
        UseResult::Pass
    }

    fn attack(&self, level: &mut dyn Level, state: u32, pos: Pos, _player: i32) {
        if matches!(self.0, Kind::DragonEgg) {
            self.teleport(level, state, pos);
        }
    }
}

/// Scaffolding with its stability distance.
struct Scaffolding;

/// Steps from a scaffolding block to the nearest one that stands on the ground.
pub fn scaffold_distance(level: &dyn Level, pos: Pos) -> i32 {
    let below = offset(pos, Dir::Down);
    let bs = level.block(below);
    let mut distance = 7;
    if state::is(bs, "scaffolding") {
        distance = state::int(bs, "distance");
    } else if face_sturdy(bs, Dir::Up) {
        return 0;
    }
    for dir in Dir::HORIZONTAL {
        let rs = level.block(offset(pos, dir));
        if state::is(rs, "scaffolding") {
            distance = distance.min(state::int(rs, "distance") + 1);
            if distance == 1 {
                break;
            }
        }
    }
    distance
}

fn scaffold_bottom(level: &dyn Level, pos: Pos, distance: i32) -> bool {
    distance > 0 && !state::is(level.block(offset(pos, Dir::Down)), "scaffolding")
}

impl Behaviour for Scaffolding {
    fn can_be_replaced(&self, _state: u32, ctx: &PlaceContext) -> bool {
        crate::items::stack::item_name(ctx.item.item) == "minecraft:scaffolding"
    }

    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let distance = scaffold_distance(level, ctx.pos);
        let water = fluid_of(level.block(ctx.pos)).is_some_and(|f| f.is_water() && f.source);
        let s = state::with_flag(default, "waterlogged", water);
        let s = state::with_int(s, "distance", distance);
        Some(state::with_flag(
            s,
            "bottom",
            scaffold_bottom(level, ctx.pos, distance),
        ))
    }

    fn on_place(&self, level: &mut dyn Level, _state: u32, pos: Pos, _old: u32, _moved: bool) {
        level.schedule_tick(pos, bkid!("minecraft:scaffolding"), 1, 0);
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _dir: Dir,
        _neighbor_pos: Pos,
        _neighbor: u32,
    ) -> u32 {
        super::fluid::on_shape_update(level, pos, state);
        if state::flag(state, "waterlogged") {
            let d = super::fluid::FluidState::source(super::fluid::Kind::Water);
            level.schedule_fluid_tick(pos, d.type_id(), 5);
        }
        level.schedule_tick(pos, bkid!("minecraft:scaffolding"), 1, 0);
        state
    }

    fn tick(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        let distance = scaffold_distance(level, pos);
        let new = state::with_int(state, "distance", distance);
        let new = state::with_flag(new, "bottom", scaffold_bottom(level, pos, distance));
        // Plugins may keep scaffolding that lost its support.
        let rest = fluid_of(state).map_or(0, |f| f.legacy_block());
        if distance == 7 && crate::plugin::fades(pos, rest) {
            if state::int(state, "distance") == 7 {
                fall(level, pos, new);
            } else {
                super::util::destroy(level, pos);
            }
        } else if state != new {
            set(level, pos, new);
        }
    }

    fn can_survive(&self, level: &dyn Level, _state: u32, pos: Pos) -> bool {
        scaffold_distance(level, pos) < 7
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ticking::testlevel::TestLevel;

    #[test]
    fn sand_falls_when_unsupported() {
        let mut l = TestLevel::new();
        let pos = [0, 5, 0];
        crate::update::set_block(&mut l, pos, default_of("minecraft:sand"), flags::ALL);
        l.run(3);
        assert!(is_air(l.block(pos)));
        assert_eq!(l.spawned.len(), 1);
        assert_eq!(l.spawned[0].0, FALLING_BLOCK);
    }

    #[test]
    fn a_dragon_egg_stays_inside_the_world_border() {
        let egg = default_of("minecraft:dragon_egg");
        let pos = [0, 1, 0];
        for reach in [2, 0] {
            let mut l = TestLevel::new();
            l.border = Some(reach);
            l.put(pos, "minecraft:dragon_egg");
            for _ in 0..20 {
                let at = *l.blocks.iter().find(|b| *b.1 == egg).expect("the egg").0;
                Falling(Kind::DragonEgg).teleport(&mut l, egg, at);
            }
            let mut eggs = l.blocks.iter().filter(|b| *b.1 == egg).map(|b| *b.0);
            let at = eggs.next().expect("the egg");
            assert!(at[0].abs() <= reach && at[2].abs() <= reach);
            assert!(eggs.next().is_none(), "only one egg");
        }
    }

    #[test]
    fn sand_on_ground_stays() {
        let mut l = TestLevel::new();
        let pos = [0, 1, 0];
        crate::update::set_block(&mut l, pos, default_of("minecraft:sand"), flags::ALL);
        l.run(3);
        assert!(state::is(l.block(pos), "sand"));
        assert!(l.spawned.is_empty());
    }

    #[test]
    fn concrete_powder_hardens_in_water() {
        let mut l = TestLevel::new();
        l.put([1, 1, 0], "minecraft:water");
        let pos = [0, 1, 0];
        l.put(pos, "minecraft:white_concrete_powder");
        let s = l.block(pos);
        let water = l.block([1, 1, 0]);
        let new = crate::behaviour(s).update_shape(&mut l, s, pos, Dir::East, [1, 1, 0], water);
        assert!(state::is(new, "white_concrete"));
    }

    #[test]
    fn landing_places_block() {
        let mut l = TestLevel::new();
        let pos = [0, 1, 0];
        let sand = default_of("minecraft:sand");
        let who = crate::plugin::Who {
            id: -1,
            kind: "",
            pos: [0.5, 1.0, 0.5],
        };
        let landed = land(&mut l, pos, who, sand, false, false, true);
        assert_eq!(landed, Landing::Placed);
        assert_eq!(l.block(pos), sand);
    }

    #[test]
    fn an_anvil_breaks_aloud_only_when_it_drops() {
        let who = crate::plugin::Who {
            id: -1,
            kind: "",
            pos: [0.5, 1.0, 0.5],
        };
        let anvil = default_of("minecraft:anvil");
        // Columns are the lost block and the drop and the sound and what became of it.
        for (lost, drops, aloud, end) in [
            (false, true, true, Landing::Broke),
            (false, false, false, Landing::Broke),
            (true, false, true, Landing::Gone),
        ] {
            let mut l = TestLevel::new();
            l.put([0, 1, 0], "minecraft:stone");
            let landed = land(&mut l, [0, 1, 0], who, anvil, false, lost, drops);
            assert_eq!(landed, end);
            assert_eq!(l.events.iter().any(|e| e.0 == 1029), aloud);
        }
    }
}
