// Sponge and wet sponge, like vanilla SpongeBlock and WetSpongeBlock, with the Paper absorb event.

use crate::behaviour::{Behaviour, behaviour};
use crate::level::{Dir, Level, Pos, center, flags, offset};
use crate::state::{self, block_id, default_of};
use crate::ticking::util::{destroy, drop_resources, is_any};
use std::collections::{HashSet, VecDeque};

pub(super) struct Sponge;
pub(super) struct WetSponge;

pub(super) static SPONGE: Sponge = Sponge;
pub(super) static WET_SPONGE: WetSponge = WetSponge;

const MAX_DEPTH: i32 = 6;
const MAX_COUNT: usize = 65;

// What soaking does to one block.
#[derive(Clone, Copy)]
struct Soak {
    // The state the block becomes.
    state: u32,
    // Set flags of the change.
    flags: u32,
    // A water plant that drops its items.
    drops: bool,
    // A waterlogged block that was drained.
    drained: bool,
}

fn is_water(s: u32) -> bool {
    crate::ticking::fluid_of(s).is_some_and(|f| f.is_water())
}

fn water_plant(s: u32) -> bool {
    is_any(s, &["kelp", "kelp_plant", "seagrass", "tall_seagrass"])
}

// How a block soaks, none when the sponge skips it. Bucket pickups come first like vanilla.
fn soak(s: u32) -> Option<Soak> {
    if !is_water(s) {
        return None;
    }
    let to_air = |flags| Soak {
        state: 0,
        flags,
        drops: false,
        drained: false,
    };
    if crate::ticking::fluid::is_liquid_block(s) {
        // A source fills a bucket, flowing water is cleared like any liquid block.
        let fl = if state::int(s, "level") == 0 {
            flags::ALL_IMMEDIATE
        } else {
            flags::ALL
        };
        return Some(to_air(fl));
    }
    if state::is(s, "minecraft:bubble_column") {
        return Some(to_air(flags::ALL_IMMEDIATE));
    }
    if state::has(s, "waterlogged") && state::flag(s, "waterlogged") {
        return Some(Soak {
            state: state::with_flag(s, "waterlogged", false),
            flags: flags::ALL,
            drops: false,
            drained: true,
        });
    }
    water_plant(s).then_some(Soak {
        drops: true,
        ..to_air(flags::ALL)
    })
}

// Breadth first over the six directions like BlockPos.breadthFirstTraversal.
fn traverse(start: Pos, mut visit: impl FnMut(Pos) -> bool) -> usize {
    let mut queue = VecDeque::from([(start, 0)]);
    let mut seen = HashSet::new();
    let mut count = 0;
    while let Some((pos, depth)) = queue.pop_front() {
        if !seen.insert(pos) || !visit(pos) {
            continue;
        }
        count += 1;
        if count >= MAX_COUNT {
            return count;
        }
        if depth < MAX_DEPTH {
            queue.extend(Dir::ALL.into_iter().map(|d| (offset(pos, d), depth + 1)));
        }
    }
    count
}

// Applies one soak right away, like the vanilla search does while it walks.
fn apply(level: &mut dyn Level, pos: Pos, old: u32, k: Soak) {
    if k.drops {
        drop_resources(level, pos, old);
    }
    crate::update::set_block(level, pos, k.state, k.flags);
    if k.drained && !behaviour(old).can_survive(level, old, pos) {
        destroy(level, pos);
    }
}

// The vanilla search, true when it soaked anything.
fn soak_now(level: &mut dyn Level, start: Pos) -> bool {
    traverse(start, |pos| {
        if pos == start {
            return true;
        }
        let s = level.block(pos);
        let Some(k) = soak(s) else {
            return false;
        };
        apply(level, pos, s, k);
        true
    }) > 1
}

// The Paper search that asks plugins. True when it found anything and was not cancelled.
fn soak_asking(level: &mut dyn Level, start: Pos) -> bool {
    let mut found: Vec<(Pos, Soak)> = Vec::new();
    traverse(start, |pos| {
        if pos == start {
            return true;
        }
        let Some(k) = soak(level.block(pos)) else {
            return false;
        };
        found.push((pos, k));
        true
    });
    if found.is_empty() {
        return false;
    }
    let list: Vec<(Pos, u32)> = found.iter().map(|(p, k)| (*p, k.state)).collect();
    let kind = crate::plugin::kinds::SPONGE_ABSORB;
    let Some(kept) = crate::plugin::block_list(
        kind,
        |p| {
            p.pos(start);
        },
        &list,
    ) else {
        return false;
    };
    for (pos, to) in kept {
        let now = level.block(pos);
        // Plants still in water drop their items, other blocks are only replaced.
        if soak(now).is_some_and(|k| k.drops) {
            drop_resources(level, pos, now);
        }
        let fl = found
            .iter()
            .find(|(p, _)| *p == pos)
            .map_or(flags::ALL, |(_, k)| k.flags);
        crate::update::set_block(level, pos, to, fl);
    }
    true
}

fn try_absorb(level: &mut dyn Level, pos: Pos) {
    let soaked = if crate::plugin::listening(crate::plugin::kinds::SPONGE_ABSORB) {
        soak_asking(level, pos)
    } else {
        soak_now(level, pos)
    };
    if soaked {
        crate::update::set_block(level, pos, default_of("minecraft:wet_sponge"), 2);
        level.sound(center(pos), "minecraft:block.sponge.absorb", 1.0, 1.0);
    }
}

impl Behaviour for Sponge {
    fn on_place(&self, level: &mut dyn Level, s: u32, pos: Pos, old: u32, _moved: bool) {
        if block_id(old) != block_id(s) {
            try_absorb(level, pos);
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
        try_absorb(level, pos);
    }
}

impl Behaviour for WetSponge {
    fn on_place(&self, level: &mut dyn Level, _s: u32, pos: Pos, _old: u32, _moved: bool) {
        let evaporates = level
            .dim_type()
            .attribute_flag("minecraft:gameplay/water_evaporates", false);
        if evaporates {
            crate::update::set_block(level, pos, default_of("minecraft:sponge"), flags::ALL);
            level.level_event(2009, pos, 0);
            let pitch = (1.0 + level.next_float() * 0.2) * 0.7;
            level.sound(center(pos), "minecraft:block.wet_sponge.dries", 1.0, pitch);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ticking::testlevel::TestLevel;
    use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};

    fn pool(lvl: &mut TestLevel, r: i32) {
        for x in -r..=r {
            for z in -r..=r {
                lvl.put([x, 1, z], "water");
            }
        }
    }

    fn place_sponge(lvl: &mut TestLevel, pos: Pos) {
        crate::update::set_block(lvl, pos, default_of("minecraft:sponge"), flags::ALL);
    }

    fn water_left(lvl: &TestLevel) -> usize {
        lvl.blocks.values().filter(|&&s| is_water(s)).count()
    }

    #[test]
    fn absorbs_a_pool_and_turns_wet() {
        let mut lvl = TestLevel::new();
        pool(&mut lvl, 2);
        place_sponge(&mut lvl, [0, 1, 0]);
        assert!(state::is(lvl.block([0, 1, 0]), "minecraft:wet_sponge"));
        assert_eq!(water_left(&lvl), 0);
    }

    #[test]
    fn stops_after_sixty_four_blocks() {
        let mut lvl = TestLevel::new();
        pool(&mut lvl, 7);
        place_sponge(&mut lvl, [0, 1, 0]);
        assert!(state::is(lvl.block([0, 1, 0]), "minecraft:wet_sponge"));
        // The first drained neighbour updates the sponge and its nested search drains 64 more.
        assert_eq!(water_left(&lvl), 15 * 15 - 1 - 65);
    }

    #[test]
    fn drains_waterlogged_blocks_and_breaks_kelp() {
        let mut lvl = TestLevel::new();
        let slab = state::with_flag(default_of("minecraft:oak_slab"), "waterlogged", true);
        lvl.put_state([1, 1, 0], slab);
        lvl.put([-1, 1, 0], "seagrass");
        lvl.put([0, 1, 1], "kelp");
        place_sponge(&mut lvl, [0, 1, 0]);
        assert!(!state::flag(lvl.block([1, 1, 0]), "waterlogged"));
        assert!(state::is_air(lvl.block([-1, 1, 0])));
        assert!(state::is_air(lvl.block([0, 1, 1])));
        assert!(!lvl.items.is_empty(), "the kelp drops");
        assert!(state::is(lvl.block([0, 1, 0]), "minecraft:wet_sponge"));
    }

    #[test]
    fn a_dry_spot_keeps_the_sponge_dry() {
        let mut lvl = TestLevel::new();
        place_sponge(&mut lvl, [0, 1, 0]);
        assert!(state::is(lvl.block([0, 1, 0]), "minecraft:sponge"));
    }

    #[test]
    fn wet_sponge_dries_in_the_nether() {
        let mut lvl = TestLevel::new();
        lvl.dim = Some("minecraft:the_nether");
        crate::update::set_block(
            &mut lvl,
            [0, 1, 0],
            default_of("minecraft:wet_sponge"),
            flags::ALL,
        );
        assert!(state::is(lvl.block([0, 1, 0]), "minecraft:sponge"));
        assert!(lvl.events.iter().any(|e| e.0 == 2009));
        lvl.dim = None;
        crate::update::set_block(
            &mut lvl,
            [3, 1, 0],
            default_of("minecraft:wet_sponge"),
            flags::ALL,
        );
        assert!(state::is(lvl.block([3, 1, 0]), "minecraft:wet_sponge"));
    }

    #[test]
    fn a_cancelled_absorb_keeps_the_water_and_the_sponge_dry() {
        fake::listen();
        fake::answer(ids::SPONGE_ABSORB, vec![CANCELLED]);
        let mut lvl = TestLevel::new();
        pool(&mut lvl, 1);
        place_sponge(&mut lvl, [0, 1, 0]);
        fake::clear_answers();
        assert!(state::is(lvl.block([0, 1, 0]), "minecraft:sponge"));
        assert_eq!(water_left(&lvl), 8);
        let fired = fake::fired();
        let (_, payload) = fired
            .iter()
            .find(|(k, _)| *k == ids::SPONGE_ABSORB)
            .expect("an absorb event");
        let mut r = fake::read(payload);
        assert_eq!((r.int(), r.int(), r.int()), (Some(0), Some(1), Some(0)));
        assert_eq!(r.int(), Some(8));
    }

    #[test]
    fn a_trimmed_list_drains_only_the_kept_blocks() {
        fake::listen();
        fake::answer_with(ids::SPONGE_ABSORB, 0, |p| {
            p.int(1).pos([1, 1, 0]).int(0);
        });
        let mut lvl = TestLevel::new();
        lvl.put([1, 1, 0], "water");
        lvl.put([-1, 1, 0], "water");
        place_sponge(&mut lvl, [0, 1, 0]);
        fake::clear_answers();
        fake::fired();
        assert!(state::is_air(lvl.block([1, 1, 0])));
        assert!(is_water(lvl.block([-1, 1, 0])));
        assert!(state::is(lvl.block([0, 1, 0]), "minecraft:wet_sponge"));
    }
}
