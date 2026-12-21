// Plugin events about blocks that players and machines use.

use crate::level::{Dir, Level, Pos};
use magnetite_entity::plugin_hooks::{self as hooks, Answer, Payload, ids};
use magnetite_protocol::types::ItemStack;

/// What lit a tnt block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Primer {
    Fire,
    Redstone,
    Player(i32),
    Explosion(i32),
    /// A blast without an entity and the block at its center.
    Blast(Pos),
    /// The entity is the shooter.
    Projectile(Option<i32>),
    /// A player broke an unstable block.
    Break(i32),
    Dispenser(Pos),
}

impl Primer {
    // The name in the Bukkit enum.
    fn name(self) -> &'static str {
        match self {
            Self::Fire => "FIRE",
            Self::Redstone => "REDSTONE",
            Self::Player(_) => "PLAYER",
            Self::Explosion(_) | Self::Blast(_) => "EXPLOSION",
            Self::Projectile(_) => "PROJECTILE",
            Self::Break(_) => "BLOCK_BREAK",
            Self::Dispenser(_) => "DISPENSER",
        }
    }

    fn by(self) -> Option<i32> {
        match self {
            Self::Player(id) | Self::Break(id) | Self::Explosion(id) => Some(id),
            Self::Projectile(id) => id,
            Self::Fire | Self::Redstone | Self::Dispenser(_) | Self::Blast(_) => None,
        }
    }
}

pub use magnetite_entity::entity_hooks::{break_progress, compost};

/// What holds the items of a container.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holder {
    Block(Pos),
    Entity(i32),
}

impl Holder {
    /// Appends the holder to a payload.
    pub fn put(self, p: &mut Payload) {
        match self {
            Self::Block(pos) => p.int(1).pos(pos),
            Self::Entity(id) => p.int(0).int(id),
        };
    }
}

// The id of nobody is minus one.
fn who(by: Option<i32>) -> i32 {
    by.unwrap_or(-1)
}

fn put_items(p: &mut Payload, list: &[ItemStack]) {
    p.int(list.len() as i32);
    for i in list {
        p.item(i);
    }
}

fn take_items(a: &mut Answer) -> Option<Vec<ItemStack>> {
    let n = a.int()?;
    (0..n).map(|_| a.item()).collect()
}

// The list of an answer or the one that was offered. None when cancelled.
fn list_or(answer: Option<Answer>, offered: Vec<ItemStack>) -> Option<Vec<ItemStack>> {
    let Some(mut a) = answer else {
        return Some(offered);
    };
    if a.cancelled() {
        return None;
    }
    Some(take_items(&mut a).unwrap_or(offered))
}

/// A bell is about to ring. True when cancelled.
pub fn bell_ring(pos: Pos, dir: Dir, by: Option<i32>) -> bool {
    hooks::cancelled(ids::BELL_RING, |p| {
        p.pos(pos).int(dir.id() as i32).int(who(by));
    })
}

/// A bell resonates for raiders. Returns the ones that glow.
pub fn bell_resonate(pos: Pos, raiders: Vec<i32>) -> Vec<i32> {
    let asked = hooks::fire(ids::BELL_RESONATE, |p| {
        p.pos(pos).int(raiders.len() as i32);
        for id in &raiders {
            p.int(*id);
        }
    });
    let Some(mut a) = asked.filter(|a| !a.is_empty()) else {
        return raiders;
    };
    let n = a.int().unwrap_or(0);
    (0..n).filter_map(|_| a.int()).collect()
}

/// A tnt block is about to be lit. True when cancelled.
pub fn tnt_prime(pos: Pos, primer: Primer) -> bool {
    hooks::cancelled(ids::TNT_PRIME, |p| {
        p.pos(pos).str(primer.name()).int(who(primer.by()));
        match primer {
            Primer::Dispenser(from) | Primer::Blast(from) => p.int(1).pos(from),
            _ => p.int(0),
        };
    })
}

/// How a block breaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Destroy {
    /// The state the particles show.
    pub effect: u32,
    /// Whether particles and the sound play.
    pub shown: bool,
    pub drop: bool,
    pub xp: i32,
}

/// The game is about to destroy a block. None when cancelled.
pub fn block_destroy(pos: Pos, next: u32, mut how: Destroy) -> Option<Destroy> {
    let Some(mut a) = hooks::fire(ids::BLOCK_DESTROY, |p| {
        p.pos(pos).int(next as i32).int(how.effect as i32);
        p.int(how.xp).int(i32::from(how.drop));
    }) else {
        return Some(how);
    };
    if a.cancelled() {
        return None;
    }
    if let Some(effect) = a.int() {
        how.effect = effect as u32;
    }
    how.xp = a.int().unwrap_or(how.xp);
    how.drop = a.int().map_or(how.drop, |v| v != 0);
    how.shown = a.int().map_or(how.shown, |v| v != 0);
    Some(how)
}

/// A piston or a fluid breaks a block. Returns its drops and experience.
pub fn block_broken(
    pos: Pos,
    source: Pos,
    drops: Vec<ItemStack>,
    xp: i32,
) -> (Vec<ItemStack>, i32) {
    let Some(mut a) = hooks::fire(ids::BLOCK_BREAK_BLOCK, |p| {
        p.pos(pos).pos(source).int(xp);
        put_items(p, &drops);
    }) else {
        return (drops, xp);
    };
    let xp = a.int().unwrap_or(xp);
    (take_items(&mut a).unwrap_or(drops), xp)
}

/// A furnace gives the experience it kept. Nobody takes the items of a broken one.
pub fn furnace_exp(pos: Pos, taker: Option<(i32, &ItemStack)>, xp: i32) -> i32 {
    hooks::fire(ids::FURNACE_EXP, |p| {
        p.pos(pos).int(xp).int(who(taker.map(|t| t.0)));
        if let Some((_, taken)) = taker {
            p.item(taken);
        }
    })
    .and_then(|mut a| a.int())
    .unwrap_or(xp)
}

/// A cauldron changes. None when cancelled.
pub fn cauldron(pos: Pos, next: u32, by: Option<i32>, reason: &str) -> Option<u32> {
    let Some(mut a) = hooks::fire(ids::CAULDRON, |p| {
        p.pos(pos).int(next as i32).int(who(by)).str(reason);
    }) else {
        return Some(next);
    };
    if a.cancelled() {
        return None;
    }
    Some(a.int().map_or(next, |s| s as u32))
}

/// Changes a cauldron when plugins allow it.
pub fn set_cauldron(
    level: &mut dyn Level,
    pos: Pos,
    next: u32,
    by: Option<i32>,
    reason: &str,
) -> bool {
    let Some(next) = cauldron(pos, next, by, reason) else {
        return false;
    };
    crate::update::set_block(level, pos, next, crate::level::flags::ALL);
    true
}

/// A player puts a plant in a flower pot or takes it out. True when cancelled.
pub fn flower_pot(player: i32, pos: Pos, item: &ItemStack, placing: bool) -> bool {
    hooks::cancelled(ids::FLOWER_POT, |p| {
        p.int(player).pos(pos).item(item).int(i32::from(placing));
    })
}

/// A player puts a book on a lectern. None when cancelled.
pub fn lectern_insert(player: i32, pos: Pos, book: &ItemStack) -> Option<ItemStack> {
    let Some(mut a) = hooks::fire(ids::LECTERN_INSERT, |p| {
        p.int(player).pos(pos).item(book);
    }) else {
        return Some(book.clone());
    };
    (!a.cancelled()).then(|| a.item().unwrap_or_else(|| book.clone()))
}

/// A player picks berries. Returns what drops. None when cancelled.
pub fn harvest(player: i32, pos: Pos, hand: u8, items: Vec<ItemStack>) -> Option<Vec<ItemStack>> {
    let answer = hooks::fire(ids::HARVEST, |p| {
        p.int(player).pos(pos).int(i32::from(hand));
        put_items(p, &items);
    });
    list_or(answer, items)
}

/// A player shears a block. Returns what drops. None when cancelled.
pub fn shear_block(
    player: i32,
    pos: Pos,
    tool: &ItemStack,
    hand: u8,
    drops: Vec<ItemStack>,
) -> Option<Vec<ItemStack>> {
    let answer = hooks::fire(ids::SHEAR_BLOCK, |p| {
        p.int(player).pos(pos).item(tool).int(i32::from(hand));
        put_items(p, &drops);
    });
    list_or(answer, drops)
}

/// A dispenser shears an entity. Returns what drops. None when cancelled.
pub fn dispenser_shear(
    pos: Pos,
    entity: i32,
    tool: &ItemStack,
    drops: Vec<ItemStack>,
) -> Option<Vec<ItemStack>> {
    let answer = hooks::fire(ids::DISPENSER_SHEAR, |p| {
        p.pos(pos).int(entity).item(tool);
        put_items(p, &drops);
    });
    list_or(answer, drops)
}

/// A dispenser or dropper chose a slot. True when cancelled.
pub fn pre_dispense(pos: Pos, item: &ItemStack, slot: usize) -> bool {
    hooks::cancelled(ids::PRE_DISPENSE, |p| {
        p.pos(pos).item(item).int(slot as i32);
    })
}

/// A dispenser or dropper had nothing to give. True when the click plays.
pub fn failed_dispense(pos: Pos) -> bool {
    let asked = hooks::fire(ids::FAILED_DISPENSE, |p| {
        p.pos(pos);
    });
    asked.and_then(|mut a| a.int()).is_none_or(|v| v != 0)
}

/// A vault or trial spawner gives loot. None when cancelled.
pub fn dispense_loot(
    pos: Pos,
    player: Option<i32>,
    table: &str,
    items: Vec<ItemStack>,
) -> Option<Vec<ItemStack>> {
    let answer = hooks::fire(ids::DISPENSE_LOOT, |p| {
        p.pos(pos).int(who(player)).str(table);
        put_items(p, &items);
    });
    list_or(answer, items)
}

/// A beacon lit up or went out.
pub fn beacon_state(pos: Pos, on: bool) {
    hooks::fire(ids::BEACON_STATE, |p| {
        p.pos(pos).int(i32::from(on));
    });
}

/// A vault is about to change its state. True when cancelled.
pub fn vault_state(pos: Pos, player: Option<i32>, old: &str, new: &str) -> bool {
    hooks::cancelled(ids::VAULT_STATE, |p| {
        p.pos(pos).int(who(player)).str(old).str(new);
    })
}

/// A vault is about to show an item. None when cancelled.
pub fn vault_item(pos: Pos, shown: ItemStack) -> Option<ItemStack> {
    let Some(mut a) = hooks::fire(ids::VAULT_ITEM, |p| {
        p.pos(pos).item(&shown);
    }) else {
        return Some(shown);
    };
    (!a.cancelled()).then(|| a.item().unwrap_or(shown))
}

/// A catalyst blooms. Returns its charge. None when cancelled.
pub fn sculk_bloom(pos: Pos, charge: i32) -> Option<i32> {
    let Some(mut a) = hooks::fire(ids::SCULK_BLOOM, |p| {
        p.pos(pos).int(charge);
    }) else {
        return Some(charge);
    };
    (!a.cancelled()).then(|| a.int().unwrap_or(charge))
}

/// A hopper picks up an item entity. True when cancelled.
pub fn hopper_pickup(hopper: Holder, item: i32) -> bool {
    hooks::cancelled(ids::HOPPER_PICKUP, |p| {
        hopper.put(p);
        p.int(item);
    })
}

/// The container a hopper works with after plugins were asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Found {
    /// The one the hopper found.
    Same,
    Nothing,
    /// The container block at another position.
    Other(Pos),
}

/// A hopper looks for a container.
pub fn hopper_search(hopper: Pos, searched: Pos, source: bool, found: Option<Holder>) -> Found {
    let Some(mut a) = hooks::fire(ids::HOPPER_SEARCH, |p| {
        p.pos(hopper).pos(searched).int(i32::from(source));
        p.int(i32::from(found.is_some()));
        if let Some(f) = found {
            f.put(p);
        }
    }) else {
        return Found::Same;
    };
    match a.int() {
        Some(1) => Found::Nothing,
        Some(2) => match (a.int(), a.int(), a.int()) {
            (Some(x), Some(y), Some(z)) => Found::Other([x, y, z]),
            _ => Found::Same,
        },
        _ => Found::Same,
    }
}

/// A hopper is about to move one of the items. Returns the source slots it may not use.
pub fn hopper_transfer(
    from: Holder,
    to: Holder,
    by_source: bool,
    items: &[ItemStack],
) -> Vec<usize> {
    // An empty source moves nothing.
    if items.iter().all(|s| s.count <= 0) {
        return Vec::new();
    }
    let Some(mut a) = hooks::fire(ids::HOPPER_TRANSFER, |p| {
        from.put(p);
        to.put(p);
        p.int(i32::from(by_source));
    }) else {
        return Vec::new();
    };
    let n = a.int().unwrap_or(0);
    (0..n)
        .filter_map(|_| usize::try_from(a.int()?).ok())
        .collect()
}

/// A projectile hits a target block. Returns the signal. None when cancelled.
pub fn target_hit(projectile: Option<i32>, pos: Pos, face: Dir, signal: i32) -> Option<i32> {
    let Some(projectile) = projectile else {
        return Some(signal);
    };
    let Some(mut a) = hooks::fire(ids::TARGET_HIT, |p| {
        p.int(projectile).pos(pos).int(face.id() as i32).int(signal);
    }) else {
        return Some(signal);
    };
    (!a.cancelled()).then(|| a.int().unwrap_or(signal).clamp(0, 15))
}

/// A campfire starts to cook an item. Returns the ticks it takes.
pub fn cook_start(pos: Pos, source: &ItemStack, recipe: &str, ticks: i32) -> i32 {
    hooks::fire(ids::COOK_START, |p| {
        p.pos(pos).item(source).str(recipe).int(ticks);
    })
    .and_then(|mut a| a.int())
    .unwrap_or(ticks)
}

/// A player lets go of a block before it breaks.
pub fn damage_abort(player: i32, pos: Pos, held: &ItemStack) {
    hooks::fire(ids::DAMAGE_ABORT, |p| {
        p.int(player).pos(pos).item(held);
    });
}
