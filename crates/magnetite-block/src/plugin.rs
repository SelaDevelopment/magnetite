// Plugin events of block code through the hooks of magnetite-entity.

use crate::level::{EntityRef, Level, Pos};
use magnetite_entity::plugin_hooks::{self as hooks, ids};

pub use magnetite_entity::plugin_hooks::ids as kinds;

/// Ignite causes in the order of the Bukkit enum the bridge maps them to.
pub mod cause {
    /// Lava set the block on fire.
    pub const LAVA: i32 = 0;
    pub const FLINT_AND_STEEL: i32 = 1;
    /// Fire spread from a nearby fire.
    pub const SPREAD: i32 = 2;
    /// A lightning bolt.
    pub const LIGHTNING: i32 = 3;
    /// A fireball or fire charge.
    pub const FIREBALL: i32 = 4;
    /// An end crystal.
    pub const ENDER_CRYSTAL: i32 = 5;
    pub const EXPLOSION: i32 = 6;
    /// A burning arrow.
    pub const ARROW: i32 = 7;
}

/// An entity an event names.
#[derive(Debug, Clone, Copy)]
pub struct Who<'a> {
    /// Network id.
    pub id: i32,
    /// Entity type name.
    pub kind: &'a str,
    /// Feet position.
    pub pos: [f64; 3],
}

impl Who<'static> {
    /// A player at a block.
    pub fn player(id: i32, at: Pos) -> Self {
        Self {
            id,
            kind: "minecraft:player",
            pos: at.map(f64::from),
        }
    }
}

impl<'a> From<&'a EntityRef> for Who<'a> {
    fn from(e: &'a EntityRef) -> Self {
        Self {
            id: e.id,
            kind: &e.kind,
            pos: e.pos,
        }
    }
}

/// True when a plugin listens to the event here.
pub fn listening(kind: u16) -> bool {
    hooks::listening(kind)
}

/// Asks plugins about a block that changes by itself. None when cancelled.
pub fn change(kind: u16, pos: Pos, state: u32) -> Option<u32> {
    answer_state(
        hooks::fire(kind, |p| {
            p.pos(pos).int(state as i32);
        }),
        state,
    )
}

/// Asks plugins about a block an entity forms. None when cancelled.
pub fn form_by(by: Who<'_>, pos: Pos, state: u32) -> Option<u32> {
    let asked = hooks::fire(ids::BLOCK_FORM, |p| {
        p.pos(pos).int(state as i32);
        p.entity(by.id, by.kind, by.pos);
    });
    answer_state(asked, state)
}

/// Asks plugins about a block that spreads from a source block.
pub fn spread(pos: Pos, source: Pos, state: u32) -> Option<u32> {
    answer_state(
        hooks::fire(ids::BLOCK_SPREAD, |p| {
            p.pos(pos).int(state as i32).pos(source);
        }),
        state,
    )
}

fn answer_state(a: Option<hooks::Answer>, state: u32) -> Option<u32> {
    let Some(mut a) = a else {
        return Some(state);
    };
    if a.cancelled() {
        return None;
    }
    Some(a.int().map_or(state, |s| s as u32))
}

/// Whether plugins let a block fade into another.
pub fn fades(pos: Pos, into: u32) -> bool {
    change(ids::BLOCK_FADE, pos, into).is_some()
}

/// Sets a block that changes by itself when plugins allow it.
pub fn set_if(level: &mut dyn Level, kind: u16, pos: Pos, state: u32, flags: u32) -> bool {
    match change(kind, pos, state) {
        Some(s) => crate::update::set_block(level, pos, s, flags),
        None => false,
    }
}

/// Sets a block that spreads from a source when plugins allow it.
pub fn spread_if(level: &mut dyn Level, pos: Pos, source: Pos, state: u32, flags: u32) -> bool {
    match spread(pos, source, state) {
        Some(s) => crate::update::set_block(level, pos, s, flags),
        None => false,
    }
}

/// Asks plugins whether a block may catch fire. True when cancelled.
pub fn ignite(pos: Pos, cause: i32, from: Option<Pos>, by: Option<Who<'_>>) -> bool {
    hooks::cancelled(ids::BLOCK_IGNITE, |p| {
        p.pos(pos).int(cause);
        match from {
            Some(f) => p.int(1).pos(f),
            None => p.int(0),
        };
        match by {
            Some(w) => p.entity(w.id, w.kind, w.pos),
            None => p.entity(-1, "", [0.0; 3]),
        };
    })
}

/// A neighbour update reaching a block. True when a listener cancelled it.
pub fn physics(pos: Pos, state: u32, source: Pos) -> bool {
    if !hooks::listening(ids::BLOCK_PHYSICS) {
        return false;
    }
    let build = |p: &mut hooks::Payload| {
        p.pos(pos).int(state as i32).pos(source);
    };
    if !hooks::needs_result(ids::BLOCK_PHYSICS) {
        hooks::queue(ids::BLOCK_PHYSICS, build);
        return false;
    }
    hooks::cancelled(ids::BLOCK_PHYSICS, build)
}

/// What a dispense listener decided. The wearer is the entity that gets an item on.
pub fn dispense(
    pos: Pos,
    item: &magnetite_protocol::types::ItemStack,
    velocity: [f64; 3],
    wearer: Option<i32>,
) -> Option<(magnetite_protocol::types::ItemStack, [f64; 3])> {
    let Some(mut a) = hooks::fire(ids::BLOCK_DISPENSE, |p| {
        p.pos(pos).item(item).vec(velocity);
        p.int(wearer.unwrap_or(-1));
    }) else {
        return Some((item.clone(), velocity));
    };
    if a.cancelled() {
        return None;
    }
    let stack = a.item().unwrap_or_else(|| item.clone());
    let v = [
        a.double().unwrap_or(velocity[0]),
        a.double().unwrap_or(velocity[1]),
        a.double().unwrap_or(velocity[2]),
    ];
    Some((stack, v))
}

/// Offers a list of changed blocks to plugins. None when cancelled.
pub fn block_list(
    kind: u16,
    head: impl FnOnce(&mut hooks::Payload),
    blocks: &[(Pos, u32)],
) -> Option<Vec<(Pos, u32)>> {
    let Some(mut a) = hooks::fire(kind, |p| {
        head(p);
        p.int(blocks.len() as i32);
        for (b, s) in blocks {
            p.pos(*b).int(*s as i32);
        }
    }) else {
        return Some(blocks.to_vec());
    };
    if a.cancelled() {
        return None;
    }
    let Some(n) = a.int() else {
        return Some(blocks.to_vec());
    };
    let mut out = Vec::new();
    for _ in 0..n.clamp(0, 1 << 20) {
        let (Some(x), Some(y), Some(z), Some(s)) = (a.int(), a.int(), a.int(), a.int()) else {
            break;
        };
        out.push(([x, y, z], s as u32));
    }
    Some(out)
}

/// A note block about to play. None when cancelled.
pub fn note_play(pos: Pos, instrument: &str, note: i32) -> Option<(String, i32)> {
    let Some(mut a) = hooks::fire(ids::NOTE_PLAY, |p| {
        p.pos(pos).str(instrument).int(note);
    }) else {
        return Some((instrument.to_owned(), note));
    };
    if a.cancelled() {
        return None;
    }
    let name = a.str().unwrap_or_else(|| instrument.to_owned());
    Some((name, a.int().unwrap_or(note)))
}

/// An entity about to change a block. True when cancelled.
pub fn entity_change_block(by: Who<'_>, pos: Pos, state: u32) -> bool {
    hooks::cancelled(ids::ENTITY_CHANGE_BLOCK, |p| {
        p.entity(by.id, by.kind, by.pos).pos(pos).int(state as i32);
    })
}

/// A player about to change a block with its hands. True when cancelled.
pub fn player_change_block(player: i32, pos: Pos, state: u32) -> bool {
    entity_change_block(Who::player(player, pos), pos, state)
}

/// The power of a block is about to change. Returns the power to use.
pub fn current(pos: Pos, old: i32, new: i32) -> i32 {
    if old == new {
        return new;
    }
    hooks::fire(ids::BLOCK_REDSTONE, |p| {
        p.pos(pos).int(old).int(new);
    })
    .and_then(|mut a| a.int())
    .map_or(new, |v| v.clamp(0, 15))
}

/// Whether plugins let a block turn on or off.
pub fn switches(pos: Pos, on: bool) -> bool {
    let (old, new) = if on { (0, 15) } else { (15, 0) };
    (current(pos, old, new) > 0) == on
}

/// Whether plugins let a block go to full power or to none.
pub fn switches_fully(pos: Pos, on: bool) -> bool {
    let (old, new) = if on { (0, 15) } else { (15, 0) };
    current(pos, old, new) == new
}

/// An entity is about to trigger a block by touching it. True when cancelled.
pub fn trigger(by: &EntityRef, pos: Pos) -> bool {
    hooks::cancelled(ids::PHYSICAL, |p| {
        p.entity(by.id, &by.kind, by.pos).pos(pos);
    })
}

/// An entity stands in a block that does something to it. True when cancelled.
pub fn inside(by: &EntityRef, pos: Pos) -> bool {
    hooks::cancelled(ids::INSIDE_BLOCK, |p| {
        p.entity(by.id, &by.kind, by.pos).pos(pos);
    })
}

/// A portal or the end platform is about to be built. True when cancelled.
pub fn portal(reason: &str, by: i32, blocks: &[(Pos, u32)]) -> bool {
    let head = |p: &mut hooks::Payload| {
        p.int(1).str(reason).int(by);
    };
    block_list(ids::WORLD_CHANGE, head, blocks).is_none()
}

thread_local! {
    static LIGHTER: std::cell::Cell<i32> = const { std::cell::Cell::new(-1) };
}

/// The entity that lights the fire block code on this thread places right now.
pub fn lighter() -> i32 {
    LIGHTER.with(std::cell::Cell::get)
}

/// Runs block code for an entity that lights a fire.
pub fn lit_by<R>(id: i32, f: impl FnOnce() -> R) -> R {
    let old = LIGHTER.with(|c| c.replace(id));
    let out = f();
    LIGHTER.with(|c| c.set(old));
    out
}

/// Who grows a feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Grower {
    /// True when bone meal grew it.
    pub bonemeal: bool,
    /// Player who used the bone meal.
    pub player: i32,
}

impl Grower {
    /// A feature that grew by itself.
    pub const NATURAL: Grower = Grower {
        bonemeal: false,
        player: -1,
    };
}

thread_local! {
    static GROWER: std::cell::Cell<Grower> = const { std::cell::Cell::new(Grower::NATURAL) };
}

/// The grower of the features block code on this thread asks for right now.
pub fn grower() -> Grower {
    GROWER.with(std::cell::Cell::get)
}

/// Runs block code with a grower.
pub fn with_grower<R>(by: Grower, f: impl FnOnce() -> R) -> R {
    let old = GROWER.with(|c| c.replace(by));
    let out = f();
    GROWER.with(|c| c.set(old));
    out
}

/// Bukkit tree type of a feature that saplings, fungi, mushrooms and azaleas grow.
pub fn tree_type(feature: &str) -> Option<&'static str> {
    Some(
        match feature.strip_prefix("minecraft:").unwrap_or(feature) {
            "oak" | "oak_bees_005" => "TREE",
            "fancy_oak" | "fancy_oak_bees_005" => "BIG_TREE",
            "spruce" => "REDWOOD",
            "pine" => "TALL_REDWOOD",
            "mega_spruce" => "MEGA_REDWOOD",
            "mega_pine" => "MEGA_PINE",
            "birch" | "birch_bees_005" => "BIRCH",
            "super_birch_bees_0002" => "TALL_BIRCH",
            "jungle_tree" => "COCOA_TREE",
            "jungle_tree_no_vine" => "SMALL_JUNGLE",
            "mega_jungle_tree" => "JUNGLE",
            "jungle_bush" => "JUNGLE_BUSH",
            "swamp_oak" => "SWAMP",
            "acacia" => "ACACIA",
            "cherry" | "cherry_bees_005" => "CHERRY",
            "dark_oak" => "DARK_OAK",
            "pale_oak" | "pale_oak_bonemeal" => "PALE_OAK",
            "pale_oak_creaking" => "PALE_OAK_CREAKING",
            "mangrove" => "MANGROVE",
            "tall_mangrove" => "TALL_MANGROVE",
            "azalea_tree" => "AZALEA",
            "huge_brown_mushroom" => "BROWN_MUSHROOM",
            "huge_red_mushroom" => "RED_MUSHROOM",
            "crimson_fungus" | "crimson_fungus_planted" => "CRIMSON_FUNGUS",
            "warped_fungus" | "warped_fungus_planted" => "WARPED_FUNGUS",
            "red_poplar" => "RED_POPLAR",
            "orange_poplar" => "ORANGE_POPLAR",
            "yellow_poplar" => "YELLOW_POPLAR",
            _ => return None,
        },
    )
}

/// True when a plugin listens to an event of a feature this grower placed.
pub fn grow_listening(feature: &str, by: Grower) -> bool {
    tree_type(feature).is_some() && listening(ids::WORLD_CHANGE)
        || by.bonemeal && listening(ids::BLOCK_FERTILIZE)
}

/// Offers a grown feature to the structure grow then fertilize event. None when cancelled.
pub fn grown(
    feature: &str,
    pos: Pos,
    by: Grower,
    changes: Vec<(Pos, u32)>,
) -> Option<Vec<(Pos, u32)>> {
    let kept = structure_grown(feature, pos, by, changes)?;
    if by.bonemeal {
        return fertilized(pos, by.player, kept);
    }
    Some(kept)
}

/// The structure grow event of a tree feature. None when cancelled.
pub fn structure_grown(
    feature: &str,
    pos: Pos,
    by: Grower,
    changes: Vec<(Pos, u32)>,
) -> Option<Vec<(Pos, u32)>> {
    let Some(tree) = tree_type(feature) else {
        return Some(changes);
    };
    let head = |p: &mut hooks::Payload| {
        p.int(0).pos(pos).str(tree);
        p.int(i32::from(by.bonemeal)).int(by.player);
    };
    block_list(ids::WORLD_CHANGE, head, &changes)
}

/// The one fertilize event of a bone meal use with every block it would set.
pub fn fertilized(pos: Pos, player: i32, changes: Vec<(Pos, u32)>) -> Option<Vec<(Pos, u32)>> {
    let head = |p: &mut hooks::Payload| {
        p.pos(pos).int(player);
    };
    block_list(ids::BLOCK_FERTILIZE, head, &changes)
}

/// The block item place check of a player. Plugins may change the answer.
pub fn can_build(pos: Pos, player: i32, state: u32, buildable: bool, hand: u8) -> bool {
    let Some(mut a) = hooks::fire(ids::BLOCK_CAN_BUILD, |p| {
        p.pos(pos).int(player).int(state as i32);
        p.int(i32::from(buildable)).int(i32::from(hand));
    }) else {
        return buildable;
    };
    a.int().map_or(buildable, |b| b != 0)
}
