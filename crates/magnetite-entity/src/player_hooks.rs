// Player events fired alike by block, entity and game code through plugin hooks.

use crate::item_info;
use crate::math::Rng;
use crate::plugin_hooks as hooks;
use magnetite_protocol::types::ItemStack;

/// The same numbers as the player events of the bridge.
pub mod ids {
    /// A player empties a bucket.
    pub const BUCKET_EMPTY: u16 = 66;
    /// A player fills a bucket from a block or a mob.
    pub const BUCKET_FILL: u16 = 67;
    /// A player scoops a mob into a bucket.
    pub const BUCKET_ENTITY: u16 = 68;
    /// A fishing step.
    pub const FISH: u16 = 69;
    /// An item of a player takes durability damage.
    pub const ITEM_DAMAGE: u16 = 75;
    /// An item of a player breaks.
    pub const ITEM_BREAK: u16 = 76;
}

/// Where a bucket event happens.
#[derive(Debug, Clone, Copy)]
pub struct BucketAt {
    /// The block the fluid goes to or comes from.
    pub block: [i32; 3],
    /// The block the player clicked.
    pub clicked: [i32; 3],
    /// Face id of the click.
    pub face: i32,
}

/// True when a plugin listens to bucket fills.
pub fn bucket_listening(fill: bool) -> bool {
    hooks::listening(if fill {
        ids::BUCKET_FILL
    } else {
        ids::BUCKET_EMPTY
    })
}

/// A bucket about to be filled or emptied by a player. None when cancelled.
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

/// A mob about to be scooped into a bucket. None when cancelled.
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
    /// The hook.
    pub hook: i32,
    /// One of the fish states.
    pub state: i32,
    /// Hand of the rod.
    pub hand: Option<u8>,
    /// The hooked entity.
    pub caught: i32,
    /// The catch of a fish catch.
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
    /// The caught stack after listeners.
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

// The item damage event. None when cancelled.
fn damage_event(player: i32, stack: &mut ItemStack, damage: i32, original: i32) -> Option<i32> {
    let Some(mut a) = hooks::fire(ids::ITEM_DAMAGE, |p| {
        p.int(player).item(stack).int(damage).int(original);
    }) else {
        return Some(damage);
    };
    let cancelled = a.cancelled();
    let wear = a.int().unwrap_or(damage);
    // Edits a plugin made on the item stay.
    if a.int() == Some(1)
        && let Some(edited) = a.item()
    {
        *stack = edited;
    }
    (!cancelled).then_some(wear)
}

// Applies wear. True when it broke.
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
    // The hurt variant keeps the item id with no count.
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

/// The advancement trigger of wear.
pub const WEAR_TRIGGER: &str = "minecraft:item_durability_changed";

/// What wear did to an item of a player.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Worn {
    /// The item broke.
    pub broke: bool,
    /// Durability the item lost.
    pub change: i32,
}

impl Worn {
    /// What the wear trigger reads with the item as it was before.
    pub fn facts(&self, before: ItemStack) -> Vec<(&'static str, crate::TArg)> {
        let left = item_info::max_damage(&before) - item_info::damage(&before) - self.change;
        vec![
            ("item", crate::TArg::Item(before)),
            ("durability", crate::TArg::Num(f64::from(left))),
            ("delta", crate::TArg::Num(f64::from(-self.change))),
        ]
    }
}

// Applies the wear plugins agreed to.
fn worn(player: i32, stack: &mut ItemStack, wear: i32, amount: i32, shrink_one: bool) -> Worn {
    let agreed = if wear_listening() {
        damage_event(player, stack, wear, amount)
    } else {
        Some(wear)
    };
    agreed.map_or(Worn::default(), |change| Worn {
        broke: apply_wear(player, stack, change, shrink_one),
        change,
    })
}

/// Wears a player item like hurt_and_break with the damage and break events.
pub fn hurt(
    player: i32,
    stack: &mut ItemStack,
    amount: i32,
    roll: &mut dyn FnMut(i32) -> i32,
) -> Worn {
    if !crate::enchant_fx::damageable(stack) || amount <= 0 {
        return Worn::default();
    }
    let unbreaking = item_info::enchantment_level(stack, "unbreaking");
    let mut wear = 0;
    for _ in 0..amount {
        if unbreaking <= 0 || roll(unbreaking + 1) == 0 {
            wear += 1;
        }
    }
    worn(player, stack, wear, amount, false)
}

/// Wears a player item like enchant_fx wear with the damage and break events.
pub fn wear(player: i32, item: &mut ItemStack, amount: i32, rng: &mut Rng) -> Worn {
    if !crate::enchant_fx::damageable(item) {
        return Worn::default();
    }
    let change = crate::enchant_fx::durability_change(item, amount, rng);
    worn(player, item, change, amount, true)
}
