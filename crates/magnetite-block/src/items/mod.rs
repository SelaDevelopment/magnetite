// Using items on blocks.

pub mod blockentity;
pub(crate) mod bottle;
#[cfg(test)]
mod bottle_tests;
pub mod brush;
pub mod bucket;
mod clone_item;
pub mod debug_stick;
pub mod egg;
mod fire;
mod signs;
pub mod stack;
#[cfg(test)]
mod tests;
pub(crate) mod transform;

pub use clone_item::clone_item;

use crate::behaviour::{UseAction, UseContext, UseResult};
use crate::level::{Level, Pos};
use magnetite_data::item_components;
use magnetite_entity::player_hooks;

/// Block side item uses that vanilla does in the block itself.
pub fn use_on_pre(level: &mut dyn Level, state: u32, pos: Pos, ctx: &mut UseContext) -> UseResult {
    if ctx.item.is_empty() {
        return UseResult::Pass;
    }
    if magnetite_data::block_data::is_a(state, "SignBlock") {
        return signs::apply(level, state, pos, ctx);
    }
    UseResult::Pass
}

/// Uses the held item on a block after the block itself passed.
pub fn use_on(level: &mut dyn Level, state: u32, pos: Pos, ctx: &mut UseContext) -> UseResult {
    if ctx.item.is_empty() {
        return UseResult::Pass;
    }
    if let Some(name) = stack::entry_of(&ctx.item, "minecraft:block_transformer") {
        let r = transform::apply(level, state, pos, ctx, &name);
        if r != UseResult::Pass {
            return r;
        }
    }
    let Some(info) = item_components::info(ctx.item.item) else {
        return UseResult::Pass;
    };
    match info.class.as_str() {
        "ShearsItem" => fire::shears(level, state, pos, ctx),
        "FlintAndSteelItem" => fire::flint_and_steel(level, state, pos, ctx),
        "FireChargeItem" => fire::fire_charge(level, state, pos, ctx),
        "HoneycombItem" => fire::honeycomb(level, state, pos, ctx),
        "BrushItem" => UseResult::Consume,
        "PotionItem" | "SplashPotionItem" | "LingeringPotionItem" => {
            bottle::pour(level, state, pos, ctx)
        }
        "DebugStickItem" => debug_stick::cycle(level, state, pos, ctx),
        "BoneMealItem" => bone_meal(level, state, pos, ctx),
        "CompassItem" => compass(level, state, pos, ctx),
        "EnderEyeItem" => crate::blocks::portal::insert_eye(level, state, pos, ctx),
        "BucketItem" | "MobBucketItem" | "SolidBucketItem" => {
            bucket::use_on(level, state, pos, ctx)
        }
        _ => UseResult::Pass,
    }
}

/// Asks about a block the held item is about to change. True when plugins refuse it.
pub(crate) fn refused(
    level: &mut dyn Level,
    ctx: &mut UseContext,
    clicked: Pos,
    at: Pos,
    state: u32,
) -> bool {
    let no = level.refuses_item((ctx.player, ctx.hand), &ctx.item, clicked, at, state);
    if no {
        ctx.actions.push(crate::behaviour::UseAction::Resync);
    }
    no
}

/// A compass used on a lodestone tracks it.
fn compass(level: &mut dyn Level, state: u32, pos: Pos, ctx: &mut UseContext) -> UseResult {
    use magnetite_protocol::types::{BlockPos, ComponentValue, GlobalPos, LodestoneTracker};
    if !crate::state::is(state, "lodestone") {
        return UseResult::Pass;
    }
    let c = [
        pos[0] as f64 + 0.5,
        pos[1] as f64 + 0.5,
        pos[2] as f64 + 0.5,
    ];
    level.sound(c, "minecraft:item.lodestone_compass.lock", 1.0, 1.0);
    let tracker = ComponentValue::Lodestone(LodestoneTracker {
        target: Some(GlobalPos {
            dimension: level.dimension().to_owned(),
            pos: BlockPos {
                x: pos[0],
                y: pos[1],
                z: pos[2],
            },
        }),
        tracked: true,
    });
    if !ctx.creative && ctx.item.count == 1 {
        stack::set_component(&mut ctx.item, "lodestone_tracker", tracker);
    } else {
        // A stack of compasses gives one tracking compass and keeps the rest.
        let mut one = ctx.item.clone();
        one.count = 1;
        stack::set_component(&mut one, "lodestone_tracker", tracker);
        consume_held(ctx, 1);
        ctx.actions.push(crate::behaviour::UseAction::Give(one));
    }
    UseResult::Success
}

/// Bone meal grows crops and spreads plants through the ticking module.
fn bone_meal(level: &mut dyn Level, state: u32, pos: Pos, ctx: &mut UseContext) -> UseResult {
    use crate::ticking::Fertilized;
    let face = ctx.face;
    let target = crate::level::offset(pos, face);
    let mut at = pos;
    let grew = crate::ticking::fertilize(level, pos, ctx.player, |l| {
        if crate::ticking::bonemeal(l, pos) {
            return true;
        }
        at = target;
        crate::ticking::face_sturdy(state, face) && grow_water_plant(l, target, face)
    });
    match grew {
        Fertilized::No => return UseResult::Pass,
        // A cancelled fertilize event gives the bone meal back.
        Fertilized::Cancelled => {}
        Fertilized::Grew => consume_held(ctx, 1),
    }
    level.level_event(1505, at, 15);
    UseResult::Success
}

/// Bone meal applied to a block face with no player. True when it grew and was not cancelled.
pub fn apply_bone_meal(level: &mut dyn Level, pos: Pos, face: crate::level::Dir) -> bool {
    use crate::ticking::Fertilized;
    let state = level.block(pos);
    let target = crate::level::offset(pos, face);
    let mut at = pos;
    let grew = crate::ticking::fertilize(level, pos, -1, |l| {
        if crate::ticking::bonemeal(l, pos) {
            return true;
        }
        at = target;
        crate::ticking::face_sturdy(state, face) && grow_water_plant(l, target, face)
    });
    if grew != Fertilized::Grew {
        return false;
    }
    level.level_event(1505, at, 15);
    true
}

// True for a full water source block.
fn is_source(s: u32) -> bool {
    crate::state::is(s, "water") && crate::state::int(s, "level") == 0
}

// Random block of a block tag in its default state.
// True in biomes where bone meal under water grows corals.
fn grows_corals(biome: &str) -> bool {
    let tag = "minecraft:produces_corals_from_bonemeal";
    magnetite_data::biomes::id_of(biome)
        .is_some_and(|id| stack::in_tag("minecraft:worldgen/biome", tag, id as i32))
}

fn tag_block(level: &mut dyn Level, tag: &str) -> Option<u32> {
    let ids = magnetite_data::network::tags()
        .get("minecraft:block")?
        .get(tag)?;
    if ids.is_empty() {
        return None;
    }
    let id = ids[level.next_int(ids.len() as i32) as usize];
    let name = magnetite_data::registries::BLOCK.name(id as u32)?;
    Some(crate::state::default_of(name))
}

/// Scatters seagrass and corals around a water source.
pub(crate) fn grow_water_plant(level: &mut dyn Level, pos: Pos, face: crate::level::Dir) -> bool {
    if !is_source(level.block(pos)) {
        return false;
    }
    'tries: for i in 0..128 {
        let mut at = pos;
        for _ in 0..i / 16 {
            at = [
                at[0] + level.next_int(3) - 1,
                at[1] + (level.next_int(3) - 1) * level.next_int(3) / 2,
                at[2] + level.next_int(3) - 1,
            ];
            let full = magnetite_data::blocks::collision_boxes(level.block(at))
                == [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]];
            if full {
                continue 'tries;
            }
        }
        let mut place = crate::state::default_of("minecraft:seagrass");
        if level.biome(at).is_some_and(|b| grows_corals(&b)) {
            if i == 0 && face.is_horizontal() {
                place = tag_block(level, "minecraft:wall_corals").unwrap_or(place);
                if crate::state::has(place, "facing") {
                    place = crate::state::with(place, "facing", face.name());
                }
            } else if level.next_int(4) == 0 {
                place = tag_block(level, "minecraft:underwater_bonemeals").unwrap_or(place);
            }
        }
        if crate::state::has(place, "facing")
            && crate::ticking::in_tag(place, "minecraft:wall_corals")
        {
            for _ in 0..4 {
                if crate::behaviour(place).can_survive(level, place, at) {
                    break;
                }
                let dir = crate::level::Dir::PLANE[level.next_int(4) as usize];
                place = crate::state::with(place, "facing", dir.name());
            }
        }
        if !crate::behaviour(place).can_survive(level, place, at) {
            continue;
        }
        let here = level.block(at);
        if is_source(here) {
            crate::set_block(level, at, place, crate::level::flags::ALL);
        } else if crate::state::is(here, "seagrass")
            && crate::state::is(
                level.block(crate::level::offset(at, crate::level::Dir::Up)),
                "water",
            )
            && level.next_int(10) == 0
        {
            crate::ticking::bonemeal(level, at);
        }
    }
    true
}

/// Hurts the held item of a use.
pub(crate) fn hurt_held(level: &mut dyn Level, ctx: &mut UseContext, amount: i32) {
    if ctx.creative {
        return;
    }
    let (item, hand) = (ctx.item.item, ctx.hand);
    if wear_item(level, ctx.player, &mut ctx.item, amount) {
        ctx.actions.push(UseAction::Broke { item, hand });
    }
}

/// The trigger of a placed block or fluid.
pub const PLACED: &str = "minecraft:placed_block";
/// The trigger of an item used on a block.
pub const USED_ON: &str = "minecraft:item_used_on_block";

/// Counts what a player did to a block with an item for advancements.
pub fn count_use(
    level: &mut dyn Level,
    trigger: &'static str,
    player: i32,
    pos: Pos,
    item: &magnetite_protocol::types::ItemStack,
) {
    let place = magnetite_entity::TArg::Tool(pos, level.block(pos), item.clone());
    let who = crate::Audience::Player(player);
    level.trigger(who, trigger, vec![("location", place)]);
}

/// Wears an item of a player and counts the change for advancements. True when it broke.
pub fn wear_item(
    level: &mut dyn Level,
    player: i32,
    item: &mut magnetite_protocol::types::ItemStack,
    amount: i32,
) -> bool {
    let before = item.clone();
    let mut rng = magnetite_entity::Rng::new(level.next_int(i32::MAX) as u64);
    let worn = player_hooks::wear(player, item, amount, &mut rng);
    if worn.change != 0 {
        let who = crate::Audience::Player(player);
        level.trigger(who, player_hooks::WEAR_TRIGGER, worn.facts(before));
    }
    worn.broke
}

/// Takes items from the held stack.
pub(crate) fn consume_held(ctx: &mut UseContext, n: i32) {
    if !ctx.creative {
        ctx.item.count -= n;
    }
}
