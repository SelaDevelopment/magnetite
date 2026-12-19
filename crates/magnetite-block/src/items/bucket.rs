// Buckets, picking up and placing water.

use crate::asks::set_cauldron;
use crate::behaviour::{UseAction, UseContext, UseResult};
use crate::level::{Dir, Level, Pos, center, flags, offset};
use crate::ray::{Outlines, Wet, ray};
use crate::state::{self, default_of, is_air};
use crate::ticking::{FluidKind, FluidState, fluid_of, place_liquid};
use magnetite_data::blocks::{collision_boxes, is_solid};
use magnetite_data::registries::ITEM;
use magnetite_entity::birth::{SpawnReason, spawn_reason};
use magnetite_entity::{Vec3, mth, player_hooks};
use magnetite_protocol::types::ItemStack;

/// What a bucket item holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Content {
    /// Nothing.
    Empty,
    /// Water.
    Water(Option<&'static str>),
    Lava,
    PowderSnow,
    /// A mob without any fluid.
    Mob(&'static str),
}

/// Content of a bucket item by registry id.
pub fn content_of(item: i32) -> Option<Content> {
    let name = ITEM.name(u32::try_from(item).ok()?)?;
    Some(match name.strip_prefix("minecraft:").unwrap_or(name) {
        "bucket" => Content::Empty,
        "water_bucket" => Content::Water(None),
        "lava_bucket" => Content::Lava,
        "powder_snow_bucket" => Content::PowderSnow,
        "cod_bucket" => Content::Water(Some("minecraft:cod")),
        "salmon_bucket" => Content::Water(Some("minecraft:salmon")),
        "tropical_fish_bucket" => Content::Water(Some("minecraft:tropical_fish")),
        "pufferfish_bucket" => Content::Water(Some("minecraft:pufferfish")),
        "axolotl_bucket" => Content::Water(Some("minecraft:axolotl")),
        "tadpole_bucket" => Content::Water(Some("minecraft:tadpole")),
        "sulfur_cube_bucket" => Content::Mob("minecraft:sulfur_cube"),
        _ => return None,
    })
}

fn item(name: &str) -> ItemStack {
    ItemStack::new(ITEM.id(name).unwrap_or(0) as i32, 1)
}

fn is_container(s: u32) -> bool {
    state::has(s, "waterlogged")
        || crate::ticking::util::is_any(s, &["kelp", "kelp_plant", "seagrass", "tall_seagrass"])
}

// The liquid container that accepts water.
fn accepts_water(s: u32) -> bool {
    state::has(s, "waterlogged")
}

fn replaceable_by_fluid(s: u32) -> bool {
    state::is_replaceable(s) || !is_solid(s)
}

fn play_empty(level: &mut dyn Level, by: Option<i32>, pos: Pos, content: Content) {
    let name = match content {
        Content::Lava => "item.bucket.empty_lava",
        Content::PowderSnow => "item.bucket.empty_powder_snow",
        Content::Mob(_) => "item.bucket.empty_sulfur_cube",
        Content::Water(Some(mob)) => magnetite_entity::mob::fish_bucket::empty_sound(mob),
        _ => "item.bucket.empty",
    };
    level.sound_by(by, center(pos), name, 1.0, 1.0);
}

/// Puts the fluid of a filled bucket into the world.
pub fn empty_contents(
    level: &mut dyn Level,
    content: Content,
    pos: Pos,
    sneaking: bool,
    hit_neighbor: Option<Pos>,
) -> bool {
    empty_contents_by(level, content, pos, sneaking, hit_neighbor, None)
}

/// The player use behind an emptying bucket.
#[derive(Debug, Clone, Copy)]
struct EmptyBy<'a> {
    player: i32,
    clicked: Pos,
    face: Dir,
    hand: u8,
    held: &'a ItemStack,
    // The item the hand keeps after a listener changed it.
    left: &'a std::cell::RefCell<Option<ItemStack>>,
}

impl EmptyBy<'_> {
    // The bucket empty event for the block the fluid goes to. True when a listener cancelled it.
    fn cancelled(&self, pos: Pos) -> bool {
        if !player_hooks::bucket_listening(false) {
            return false;
        }
        let at = player_hooks::BucketAt {
            block: pos,
            clicked: self.clicked,
            face: self.face.id() as i32,
        };
        let empty = item("bucket");
        match player_hooks::bucket(false, self.player, at, self.hand, self.held, &empty) {
            Some(s) => {
                *self.left.borrow_mut() = (s != empty).then_some(s);
                false
            }
            None => true,
        }
    }
}

// Vanilla emptyContents with the player that emptied it.
fn empty_contents_by(
    level: &mut dyn Level,
    content: Content,
    pos: Pos,
    sneaking: bool,
    hit_neighbor: Option<Pos>,
    use_by: Option<EmptyBy<'_>>,
) -> bool {
    let by = use_by.map(|u| u.player);
    let placed_ok = |level: &mut dyn Level, pos: Pos| {
        crate::game_event(level, crate::GameEvent::FluidPlace, pos, by, None);
    };
    let vetoed = |pos: Pos| use_by.is_some_and(|u| u.cancelled(pos));
    let kind = match content {
        Content::Water(_) => FluidKind::Water,
        Content::Lava => FluidKind::Lava,
        Content::PowderSnow => {
            if level.is_loaded(pos) && is_air(level.block(pos)) {
                if vetoed(pos) {
                    return false;
                }
                crate::ticking::util::set(level, pos, default_of("minecraft:powder_snow"));
                let sound = "item.bucket.empty_powder_snow";
                level.sound_by(by, center(pos), sound, 1.0, 1.0);
                placed_ok(level, pos);
                return true;
            }
            return false;
        }
        Content::Empty => return false,
        // A bucket without fluid only makes its sound.
        Content::Mob(_) => {
            if vetoed(pos) {
                return false;
            }
            play_empty(level, by, pos, content);
            return true;
        }
    };
    let s = level.block(pos);
    let may_replace = replaceable_by_fluid(s);
    let place_liquid_ok = may_replace || (accepts_water(s) && kind == FluidKind::Water);
    let can_place_inside = is_air(s) || place_liquid_ok && (!sneaking || hit_neighbor.is_none());
    if !can_place_inside {
        return hit_neighbor
            .is_some_and(|n| empty_contents_by(level, content, n, sneaking, None, use_by));
    }
    if vetoed(pos) {
        return false;
    }
    if level
        .dim_type()
        .attribute_flag("minecraft:gameplay/water_evaporates", false)
        && kind == FluidKind::Water
    {
        let pitch = 2.6 + (level.next_float() - level.next_float()) * 0.8;
        level.sound_by(by, center(pos), "block.fire.extinguish", 0.5, pitch);
        return true;
    }
    if is_container(s) && kind == FluidKind::Water {
        place_liquid(level, pos, s, FluidState::source(FluidKind::Water));
        play_empty(level, by, pos, content);
        placed_ok(level, pos);
        return true;
    }
    if may_replace && !crate::ticking::fluid::is_liquid_block(s) {
        crate::update::destroy_block(level, pos, true, flags::LIMIT);
    }
    let placed = FluidState::source(kind).legacy_block();
    let changed = crate::update::set_block(level, pos, placed, flags::ALL_IMMEDIATE);
    if !changed && !fluid_of(s).is_some_and(|f| f.source) {
        return false;
    }
    play_empty(level, by, pos, content);
    placed_ok(level, pos);
    true
}

// The bucket a pickup would give without changing the block.
fn pickup_result(level: &dyn Level, pos: Pos) -> Option<ItemStack> {
    let s = level.block(pos);
    if crate::ticking::fluid::is_liquid_block(s) {
        if state::int(s, "level") != 0 {
            return None;
        }
        return Some(if state::is(s, "lava") {
            item("lava_bucket")
        } else {
            item("water_bucket")
        });
    }
    if state::is(s, "bubble_column") {
        return Some(item("water_bucket"));
    }
    if state::is(s, "powder_snow") {
        return Some(item("powder_snow_bucket"));
    }
    (accepts_water(s) && state::flag(s, "waterlogged")).then(|| item("water_bucket"))
}

/// Takes the fluid or powder snow at a position into a bucket.
pub fn pickup(level: &mut dyn Level, pos: Pos) -> Option<(ItemStack, &'static str)> {
    let s = level.block(pos);
    if crate::ticking::fluid::is_liquid_block(s) {
        if state::int(s, "level") != 0 {
            return None;
        }
        crate::update::set_block(level, pos, 0, flags::ALL_IMMEDIATE);
        return Some(if state::is(s, "lava") {
            (item("lava_bucket"), "item.bucket.fill_lava")
        } else {
            (item("water_bucket"), "item.bucket.fill")
        });
    }
    if state::is(s, "bubble_column") {
        crate::update::set_block(level, pos, 0, flags::ALL_IMMEDIATE);
        return Some((item("water_bucket"), "item.bucket.fill"));
    }
    if state::is(s, "powder_snow") {
        crate::update::set_block(level, pos, 0, flags::ALL_IMMEDIATE);
        return Some((item("powder_snow_bucket"), "item.bucket.fill_powder_snow"));
    }
    if accepts_water(s) && state::flag(s, "waterlogged") {
        let dry = state::with_flag(s, "waterlogged", false);
        crate::update::set_block(level, pos, dry, flags::ALL);
        if !crate::behaviour(dry).can_survive(level, dry, pos) {
            crate::ticking::util::destroy(level, pos);
        }
        return Some((item("water_bucket"), "item.bucket.fill"));
    }
    None
}

// Replaces one bucket of the held stack with the result.
fn swap_held(ctx: &mut UseContext, result: ItemStack) {
    if ctx.creative {
        // Creative keeps the stack.
        if ctx.item.item != result.item
            && !result.is_empty()
            && content_of(result.item) != Some(Content::Empty)
        {
            ctx.actions.push(UseAction::Give(result));
        }
        return;
    }
    ctx.item.count -= 1;
    if ctx.item.count <= 0 {
        ctx.item = result;
    } else {
        ctx.actions.push(UseAction::Give(result));
    }
}

/// Lets out the fish, axolotl or tadpole a water bucket holds.
pub fn spawn_mob(level: &mut dyn Level, name: &str, pos: Pos, bucket: &ItemStack) {
    let mut data = {
        let mut roll = |bound: i32| level.next_int(bound);
        magnetite_entity::mob::fish_bucket::fish_bucket_spawn_data(name, bucket, &mut roll)
    };
    spawn_reason(&mut data, SpawnReason::Bucket);
    let lift = super::egg::stand_offset(level, pos, name, false);
    level.spawn_entity(
        name,
        [
            pos[0] as f64 + 0.5,
            pos[1] as f64 + lift,
            pos[2] as f64 + 0.5,
        ],
        data,
    );
}

/// Lets out the mob a fluidless bucket holds with the state the bucket kept.
pub fn spawn_bucket_mob(level: &mut dyn Level, name: &str, pos: Pos, bucket: &ItemStack) {
    let mut data = magnetite_entity::mob::sulfur_bucket::sulfur_bucket_spawn_data(bucket);
    spawn_reason(&mut data, SpawnReason::Bucket);
    let lift = super::egg::stand_offset(level, pos, name, false);
    level.spawn_entity(
        name,
        [
            pos[0] as f64 + 0.5,
            pos[1] as f64 + lift,
            pos[2] as f64 + 0.5,
        ],
        data,
    );
}

// Blocks by their outline or only by what stops a body.
struct Seen<'a>(&'a dyn Level, bool);

impl Outlines for Seen<'_> {
    fn state(&self, pos: Pos) -> u32 {
        self.0.block(pos)
    }
    fn outline(&self, state: u32, pos: Pos) -> Vec<[f64; 6]> {
        if self.1 {
            return collision_boxes(state).to_vec();
        }
        self.0.outline(state, pos)
    }
}

// Eye of a player and the end of its reach.
fn sight(ctx: &UseContext) -> (Vec3, Vec3) {
    let from = Vec3::from_array(ctx.eye);
    let to = from + mth::view_vector(ctx.yaw, ctx.pitch) * ctx.reach;
    (from, to)
}

fn look(seen: &Seen<'_>, ctx: &UseContext, wet: Wet) -> Option<(Pos, Dir)> {
    let (from, to) = sight(ctx);
    ray(seen, from, to, wet).map(|h| (h.cell, h.face))
}

/// The block a player with an item in hand looks at.
pub fn raycast(level: &dyn Level, ctx: &UseContext, sources: bool) -> Option<(Pos, Dir)> {
    let wet = if sources { Wet::Sources } else { Wet::None };
    look(&Seen(level, false), ctx, wet)
}

/// The first block in the view of a player that stops a body and where the look meets it.
pub fn raycast_solid(level: &dyn Level, ctx: &UseContext) -> Option<(Pos, Dir, Vec3)> {
    let (from, to) = sight(ctx);
    let h = ray(&Seen(level, true), from, to, Wet::None)?;
    Some((h.cell, h.face, h.point(from, to)))
}

/// Uses a bucket held in the air.
pub fn use_item(level: &mut dyn Level, ctx: &mut UseContext) -> UseResult {
    let Some(content) = content_of(ctx.item.item) else {
        return UseResult::Pass;
    };
    if content == Content::PowderSnow {
        return UseResult::Pass;
    }
    let Some((pos, face)) = raycast(level, ctx, content == Content::Empty) else {
        return UseResult::Pass;
    };
    let neighbor = offset(pos, face);
    let clicked = level.block(pos);
    let place_at = if accepts_water(clicked) && matches!(content, Content::Water(_)) {
        pos
    } else {
        neighbor
    };
    if content == Content::Empty {
        // Paper asks the bucket fill event only when the block would fill the bucket.
        let mut given = None;
        if player_hooks::bucket_listening(true)
            && let Some(peek) = pickup_result(level, pos)
        {
            let at = player_hooks::BucketAt {
                block: pos,
                clicked: pos,
                face: face.id() as i32,
            };
            match player_hooks::bucket(true, ctx.player, at, ctx.hand, &ctx.item, &peek) {
                Some(s) => given = Some(s),
                None => return UseResult::Fail,
            }
        }
        return match pickup(level, pos) {
            Some((bucket, sound)) => {
                let bucket = given.unwrap_or(bucket);
                level.sound_by(Some(ctx.player), center(pos), sound, 1.0, 1.0);
                crate::game_event(
                    level,
                    crate::GameEvent::FluidPickup,
                    pos,
                    Some(ctx.player),
                    None,
                );
                let filled = vec![("item", magnetite_entity::TArg::Item(bucket.clone()))];
                let who = crate::Audience::Player(ctx.player);
                level.trigger(who, "minecraft:filled_bucket", filled);
                swap_held(ctx, bucket);
                UseResult::Success
            }
            None => UseResult::Fail,
        };
    }
    let held = ctx.item.clone();
    let left = std::cell::RefCell::new(None);
    let by = EmptyBy {
        player: ctx.player,
        clicked: pos,
        face,
        hand: ctx.hand,
        held: &held,
        left: &left,
    };
    if empty_contents_by(
        level,
        content,
        place_at,
        ctx.sneaking,
        Some(neighbor),
        Some(by),
    ) {
        let spawned = match content {
            Content::Water(Some(mob)) => {
                spawn_mob(level, mob, place_at, &held);
                true
            }
            Content::Mob(mob) => {
                spawn_bucket_mob(level, mob, place_at, &ctx.item);
                true
            }
            _ => false,
        };
        if spawned {
            crate::game_event(
                level,
                crate::GameEvent::EntityPlace,
                place_at,
                Some(ctx.player),
                None,
            );
        }
        super::count_use(level, super::PLACED, ctx.player, place_at, &held);
        // A listener may leave another item than the empty bucket.
        let left = left.into_inner().filter(|_| !ctx.creative);
        swap_held(ctx, left.unwrap_or_else(|| item("bucket")));
        UseResult::Success
    } else {
        UseResult::Fail
    }
}

fn is_cauldron(s: u32) -> bool {
    state::is(s, "cauldron")
        || state::is(s, "water_cauldron")
        || state::is(s, "lava_cauldron")
        || state::is(s, "powder_snow_cauldron")
}

fn under_water(level: &dyn Level, pos: Pos) -> bool {
    fluid_of(level.block(offset(pos, Dir::Up))).is_some_and(|f| f.is_water())
}

// The item a cauldron leaves in the hand. None when a plugin stops the bucket.
fn cauldron_bucket(fill: bool, pos: Pos, ctx: &UseContext, left: ItemStack) -> Option<ItemStack> {
    let at = player_hooks::BucketAt {
        block: pos,
        clicked: pos,
        face: ctx.face.id() as i32,
    };
    player_hooks::bucket(fill, ctx.player, at, ctx.hand, &ctx.item, &left)
}

fn cauldron_use(level: &mut dyn Level, s: u32, pos: Pos, ctx: &mut UseContext) -> UseResult {
    let Some(content) = content_of(ctx.item.item) else {
        return UseResult::Pass;
    };
    let new = match content {
        Content::Water(None) => state::with_int(default_of("minecraft:water_cauldron"), "level", 3),
        Content::Lava => default_of("minecraft:lava_cauldron"),
        Content::PowderSnow => {
            state::with_int(default_of("minecraft:powder_snow_cauldron"), "level", 3)
        }
        Content::Empty => {
            let full = if state::is(s, "water_cauldron") && state::int(s, "level") == 3 {
                Some((item("water_bucket"), "item.bucket.fill"))
            } else if state::is(s, "lava_cauldron") {
                Some((item("lava_bucket"), "item.bucket.fill_lava"))
            } else if state::is(s, "powder_snow_cauldron") && state::int(s, "level") == 3 {
                Some((item("powder_snow_bucket"), "item.bucket.fill_powder_snow"))
            } else {
                None
            };
            let Some((bucket, sound)) = full else {
                return UseResult::TryEmptyHand;
            };
            let Some(bucket) = cauldron_bucket(true, pos, ctx, bucket) else {
                return UseResult::Pass;
            };
            let empty = default_of("minecraft:cauldron");
            if !set_cauldron(level, pos, empty, Some(ctx.player), "BUCKET_FILL") {
                return UseResult::Success;
            }
            swap_held(ctx, bucket);
            level.sound(center(pos), sound, 1.0, 1.0);
            crate::game_event(
                level,
                crate::GameEvent::FluidPickup,
                pos,
                Some(ctx.player),
                None,
            );
            return UseResult::Success;
        }
        Content::Water(Some(_)) | Content::Mob(_) => return UseResult::Pass,
    };
    if matches!(content, Content::Lava | Content::PowderSnow) && under_water(level, pos) {
        return UseResult::Consume;
    }
    let Some(left) = cauldron_bucket(false, pos, ctx, item("bucket")) else {
        return UseResult::Pass;
    };
    if !set_cauldron(level, pos, new, Some(ctx.player), "BUCKET_EMPTY") {
        return UseResult::Success;
    }
    swap_held(ctx, left);
    play_empty(level, None, pos, content);
    crate::game_event(
        level,
        crate::GameEvent::FluidPlace,
        pos,
        Some(ctx.player),
        None,
    );
    UseResult::Success
}

/// Uses a held bucket on a block.
pub fn use_on(level: &mut dyn Level, s: u32, pos: Pos, ctx: &mut UseContext) -> UseResult {
    if is_cauldron(s) {
        return cauldron_use(level, s, pos, ctx);
    }
    if content_of(ctx.item.item) != Some(Content::PowderSnow) {
        return UseResult::Pass;
    }
    let target = if state::is_replaceable(s) {
        pos
    } else {
        offset(pos, ctx.face)
    };
    if !state::is_replaceable(level.block(target)) && !is_air(level.block(target)) {
        return UseResult::Fail;
    }
    let placed = default_of("minecraft:powder_snow");
    if !level.is_loaded(target) {
        return UseResult::Fail;
    }
    crate::update::set_block(level, target, placed, flags::ALL);
    let sound = "item.bucket.empty_powder_snow";
    level.sound_by(Some(ctx.player), center(target), sound, 1.0, 1.0);
    crate::game_event(
        level,
        crate::GameEvent::FluidPlace,
        target,
        Some(ctx.player),
        None,
    );
    swap_held(ctx, item("bucket"));
    UseResult::Success
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ticking::testlevel::TestLevel;
    use magnetite_nbt::Tag;

    #[test]
    fn water_bucket_places_a_source() {
        let mut l = TestLevel::new();
        assert!(empty_contents(
            &mut l,
            Content::Water(None),
            [0, 1, 0],
            false,
            None
        ));
        assert!(state::is(l.block([0, 1, 0]), "water"));
        assert_eq!(state::int(l.block([0, 1, 0]), "level"), 0);
    }

    #[test]
    fn pickup_takes_only_sources() {
        let mut l = TestLevel::new();
        l.put([0, 1, 0], "minecraft:water");
        let (bucket, _) = pickup(&mut l, [0, 1, 0]).expect("a bucket");
        assert_eq!(bucket.item as u32, ITEM.id("water_bucket").unwrap());
        assert!(is_air(l.block([0, 1, 0])));
        let flowing = state::with_int(default_of("minecraft:water"), "level", 3);
        l.put_state([1, 1, 0], flowing);
        assert!(pickup(&mut l, [1, 1, 0]).is_none());
    }

    #[test]
    fn waterlogged_blocks_fill_and_drain() {
        let mut l = TestLevel::new();
        let slab = default_of("minecraft:stone_slab");
        l.put_state([0, 1, 0], slab);
        assert!(empty_contents(
            &mut l,
            Content::Water(None),
            [0, 1, 0],
            false,
            None
        ));
        assert!(state::flag(l.block([0, 1, 0]), "waterlogged"));
        assert!(pickup(&mut l, [0, 1, 0]).is_some());
        assert!(!state::flag(l.block([0, 1, 0]), "waterlogged"));
    }

    #[test]
    fn a_sulfur_cube_bucket_lets_its_cube_out_on_the_ground() {
        let mut l = TestLevel::new();
        let full = ItemStack::new(ITEM.id("sulfur_cube_bucket").unwrap() as i32, 1);
        let mut ctx = UseContext {
            player: 1,
            hand: 0,
            item: full.clone(),
            creative: false,
            may_build: true,
            sneaking: false,
            face: Dir::Up,
            hit: [0.5, 2.62, 0.5],
            inside: false,
            yaw: 0.0,
            pitch: 90.0,
            eye: [0.5, 2.62, 0.5],
            reach: 4.5,
            actions: Vec::new(),
            clicker: Default::default(),
        };
        assert_eq!(
            content_of(full.item),
            Some(Content::Mob("minecraft:sulfur_cube"))
        );
        assert_eq!(use_item(&mut l, &mut ctx), UseResult::Success);
        assert_eq!(
            ctx.item.item as u32,
            ITEM.id("bucket").unwrap(),
            "an empty bucket back"
        );
        let (kind, pos, data) = l.spawned.first().expect("a cube");
        assert_eq!(kind, "minecraft:sulfur_cube");
        assert_eq!(*pos, [0.5, 1.0, 0.5], "on top of the clicked ground");
        assert_eq!(data.get("from_bucket"), Some(&Tag::Byte(1)));
        assert!(is_air(l.block([0, 1, 0])), "no fluid comes out");
    }
}
