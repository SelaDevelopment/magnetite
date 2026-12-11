// Player events fired alike by block, entity and game code through plugin hooks.

use crate::item_info;
use crate::math::Rng;
use crate::plugin_hooks as hooks;
use magnetite_protocol::types::ItemStack;

/// Event ids, the same numbers as the player events of the bridge.
pub mod ids {
    /// A player empties a bucket.
    pub const BUCKET_EMPTY: u8 = 66;
    /// A player fills a bucket from a block or a mob.
    pub const BUCKET_FILL: u8 = 67;
    /// A player scoops a mob into a bucket.
    pub const BUCKET_ENTITY: u8 = 68;
    /// A fishing step.
    pub const FISH: u8 = 69;
    /// An item of a player takes durability damage.
    pub const ITEM_DAMAGE: u8 = 75;
    /// An item of a player breaks.
    pub const ITEM_BREAK: u8 = 76;
}

/// Where a bucket event happens, the block that changes, the one clicked and the face id.
#[derive(Debug, Clone, Copy)]
pub struct BucketAt {
    /// The block the fluid goes to or comes from.
    pub block: [i32; 3],
    /// The block the player clicked.
    pub clicked: [i32; 3],
    /// Face id of the click, minus one for none.
    pub face: i32,
}

/// True when a plugin listens to bucket fills, or empties when fill is false.
pub fn bucket_listening(fill: bool) -> bool {
    hooks::listening(if fill {
        ids::BUCKET_FILL
    } else {
        ids::BUCKET_EMPTY
    })
}

/// A bucket about to be filled or emptied by a player. None when cancelled, else the hand item.
pub fn bucket(
    fill: bool,
    player: i32,
    at: BucketAt,
    hand: u8,
    held: &ItemStack,
    result: &ItemStack,
) -> Option<ItemStack> {
    let kind = if fill {
        ids::BUCKET_FILL
    } else {
        ids::BUCKET_EMPTY
    };
    let Some(mut a) = hooks::fire(kind, |p| {
        p.int(player).pos(at.block).pos(at.clicked);
        p.int(at.face).int(i32::from(hand)).item(held).item(result);
    }) else {
        return Some(result.clone());
    };
    if a.cancelled() {
        return None;
    }
    Some(a.item().unwrap_or_else(|| result.clone()))
}

/// A mob about to be scooped into a bucket. None when cancelled, else the filled bucket.
pub fn bucket_entity(
    player: i32,
    mob: i32,
    original: &ItemStack,
    filled: &ItemStack,
    hand: u8,
) -> Option<ItemStack> {
    let Some(mut a) = hooks::fire(ids::BUCKET_ENTITY, |p| {
        p.int(player).int(mob).item(original).item(filled);
        p.int(i32::from(hand));
    }) else {
        return Some(filled.clone());
    };
    if a.cancelled() {
        return None;
    }
    Some(a.item().unwrap_or_else(|| filled.clone()))
}

/// Fishing states in the Bukkit order.
pub mod fish_state {
    /// The rod casts a hook.
    pub const FISHING: i32 = 0;
    /// A fish or treasure was caught.
    pub const CAUGHT_FISH: i32 = 1;
    /// A hooked entity is pulled in.
    pub const CAUGHT_ENTITY: i32 = 2;
    /// The hook lies on the ground.
    pub const IN_GROUND: i32 = 3;
    /// A bite got away.
    pub const FAILED_ATTEMPT: i32 = 4;
    /// The hook comes back with nothing.
    pub const REEL_IN: i32 = 5;
    /// A fish bites.
    pub const BITE: i32 = 6;
    /// A fish swims toward the hook.
    pub const LURED: i32 = 7;
}

/// One fishing step of a player hook.
#[derive(Debug, Clone)]
pub struct FishStep<'a> {
    /// The hook, also an id the world does not know yet for a cast.
    pub hook: i32,
    /// One of the fish states.
    pub state: i32,
    /// Hand of the rod, none for steps the hook takes by itself.
    pub hand: Option<u8>,
    /// The hooked entity, minus one when none.
    pub caught: i32,
    /// The catch of a fish catch, else empty.
    pub catch: &'a ItemStack,
    /// Experience of a fish catch.
    pub exp: i32,
    /// Where the hook is.
    pub at: [f64; 3],
}

/// What fishing listeners decided.
#[derive(Debug, Clone)]
pub struct FishVerdict {
    /// A listener cancelled the step.
    pub cancelled: bool,
    /// Experience of a catch.
    pub exp: i32,
    /// The caught stack after listeners, for a catch.
    pub caught: Option<ItemStack>,
}

/// True when a plugin listens to fishing.
pub fn fish_listening() -> bool {
    hooks::listening(ids::FISH)
}

/// One fishing step of a player and its hook.
pub fn fish(player: i32, step: &FishStep<'_>) -> FishVerdict {
    let vanilla = FishVerdict {
        cancelled: false,
        exp: step.exp,
        caught: (!step.catch.is_empty()).then(|| step.catch.clone()),
    };
    let Some(mut a) = hooks::fire(ids::FISH, |p| {
        p.int(player).int(step.hook).int(step.state);
        p.int(step.hand.map_or(-1, i32::from)).int(step.caught);
        p.item(step.catch).int(step.exp).vec(step.at);
    }) else {
        return vanilla;
    };
    let cancelled = a.cancelled();
    let exp = a.int().unwrap_or(step.exp);
    let caught = match a.item() {
        Some(s) if !s.is_empty() => Some(s),
        Some(_) => None,
        None => vanilla.caught,
    };
    FishVerdict {
        cancelled,
        exp,
        caught,
    }
}

/// True when a plugin listens to item wear or breaks.
pub fn wear_listening() -> bool {
    hooks::listening(ids::ITEM_DAMAGE) || hooks::listening(ids::ITEM_BREAK)
}

// The item damage event. None when cancelled, else the damage to apply.
fn damage_event(player: i32, stack: &ItemStack, damage: i32, original: i32) -> Option<i32> {
    let Some(mut a) = hooks::fire(ids::ITEM_DAMAGE, |p| {
        p.int(player).item(stack).int(damage).int(original);
    }) else {
        return Some(damage);
    };
    if a.cancelled() {
        return None;
    }
    Some(a.int().unwrap_or(damage))
}

// Applies wear like applyDamage, with the break event of a single item. True when it broke.
fn apply_wear(player: i32, stack: &mut ItemStack, change: i32, shrink_one: bool) -> bool {
    if change == 0 {
        return false;
    }
    let total = (item_info::damage(stack) + change).max(0);
    crate::enchant_fx::set_damage(stack, total);
    if total < item_info::max_damage(stack) {
        return false;
    }
    if stack.count == 1 {
        hooks::fire(ids::ITEM_BREAK, |p| {
            p.int(player).item(stack);
        });
    }
    // The hurt variant keeps the item id with no count, like the wear it stands in for.
    if shrink_one {
        stack.count -= 1;
        if stack.count <= 0 {
            *stack = ItemStack::empty();
        }
    } else {
        stack.count = 0;
    }
    true
}

/// Wears a player item like hurt_and_break with the damage and break events. True when it broke.
pub fn hurt(
    player: i32,
    stack: &mut ItemStack,
    amount: i32,
    roll: &mut dyn FnMut(i32) -> i32,
) -> bool {
    if !wear_listening() {
        return item_info::hurt_and_break(stack, amount, roll);
    }
    if !crate::enchant_fx::damageable(stack) || amount <= 0 {
        return false;
    }
    let unbreaking = item_info::enchantment_level(stack, "unbreaking");
    let mut wear = 0;
    for _ in 0..amount {
        if unbreaking <= 0 || roll(unbreaking + 1) == 0 {
            wear += 1;
        }
    }
    match damage_event(player, stack, wear, amount) {
        Some(change) => apply_wear(player, stack, change, false),
        None => false,
    }
}

/// Wears a player item like enchant_fx wear with the damage and break events. True if it broke.
pub fn wear(player: i32, item: &mut ItemStack, amount: i32, rng: &mut Rng) -> bool {
    if !wear_listening() {
        return crate::enchant_fx::wear(item, amount, rng);
    }
    if !crate::enchant_fx::damageable(item) {
        return false;
    }
    let change = crate::enchant_fx::durability_change(item, amount, rng);
    match damage_event(player, item, change, amount) {
        Some(change) => apply_wear(player, item, change, true),
        None => false,
    }
}
