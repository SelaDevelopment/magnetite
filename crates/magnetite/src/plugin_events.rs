// Fires Bukkit events into the Java bridge from gameplay code.

use crate::game::Shared;
use crate::life_events::Respawning;
use crate::plugin_menus::Behind;
use magnetite_block::asks::Holder;
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::fresh::{self, Fresh};
use magnetite_entity::mob::first_phases;
use magnetite_entity::plugin_hooks::{self as hooks, ids};
pub(crate) use magnetite_entity::pre_spawn::{ABORT_SPAWN, PreSpawn, pre_spawn};
use magnetite_entity::projectile_hooks::Named;
use magnetite_entity::{HitMath, HitParts, Plating, Vec3};
use magnetite_jvm::events::Verdict;
use magnetite_jvm::wire::WireWriter;
use magnetite_jvm::{Bridge, Lending};
use magnetite_lattice::{LeaseChunks, TileLease};
use magnetite_protocol::Encode;
use magnetite_protocol::types::ItemStack;
use magnetite_text::Component;
use std::cell::Cell;
use std::sync::OnceLock;

static BRIDGE: OnceLock<Bridge> = OnceLock::new();

#[derive(Clone, Copy)]
enum Ctx {
    // No plugin code may run here.
    None,
    // The Server thread.
    Main,
    // A tile worker inside the player stage.
    Stage(*const Lending, LeaseChunks<'static>),
}

thread_local! {
    static CTX: Cell<Ctx> = const { Cell::new(Ctx::None) };
    // Dimension of the tile stage this worker runs.
    static STAGE_DIM: Cell<u8> = const { Cell::new(0) };
}

/// Remembers the bridge once it started.
pub(crate) fn init(bridge: Bridge) {
    let _ = BRIDGE.set(bridge);
    magnetite_inventory::recipe::set_predicate_test(crate::plugin_entity::predicate_choice);
    crate::plugin_hooks::install();
}

/// Marks this thread as the Server thread.
pub(crate) fn mark_main() {
    CTX.with(|c| c.set(Ctx::Main));
}

/// Keeps the stage context set while a tile worker handles its players.
pub(crate) struct StageGuard;

impl Drop for StageGuard {
    fn drop(&mut self) {
        CTX.with(|c| c.set(Ctx::None));
    }
}

/// Lets events fired on this tile worker run on the Server thread with the lease readable.
pub(crate) fn enter(shared: &Shared<'_>, lease: &TileLease<'_>) -> Option<StageGuard> {
    shared.bridge?;
    let view: LeaseChunks<'static> = unsafe { std::mem::transmute(lease.view()) };
    CTX.with(|c| c.set(Ctx::Stage(shared.lending, view)));
    STAGE_DIM.with(|d| d.set(shared.world.dim));
    Some(StageGuard)
}

/// True when a plugin listens to the event and this thread may fire it.
pub(crate) fn listening(id: u16) -> bool {
    #[cfg(test)]
    if fake::listens(id) {
        return true;
    }
    BRIDGE.get().is_some_and(|b| b.listening(id)) && CTX.with(|c| !matches!(c.get(), Ctx::None))
}

/// Listeners of a test on its own thread.
#[cfg(test)]
pub(crate) mod fake {
    use super::Verdict;
    use std::cell::RefCell;

    type Listener = Box<dyn Fn(&[u8]) -> Vec<u8>>;

    thread_local! {
        static LISTENERS: RefCell<Vec<(u16, Listener)>> = const { RefCell::new(Vec::new()) };
    }

    /// Answers one event with a flag byte and the fields after it.
    pub(crate) fn answer(id: u16, with: impl Fn(&[u8]) -> Vec<u8> + 'static) {
        LISTENERS.with_borrow_mut(|l| l.push((id, Box::new(with))));
    }

    /// Forgets every answer of this thread.
    pub(crate) fn forget() {
        LISTENERS.with_borrow_mut(Vec::clear);
    }

    pub(super) fn listens(id: u16) -> bool {
        LISTENERS.with_borrow(|l| l.iter().any(|f| f.0 == id))
    }

    pub(super) fn ask(id: u16, payload: &[u8]) -> Option<Verdict> {
        LISTENERS.with_borrow(|l| {
            let (_, with) = l.iter().find(|f| f.0 == id)?;
            Some(Verdict::parse(with(payload)))
        })
    }
}

/// Fires an event and returns the verdict.
pub(crate) fn fire(id: u16, build: impl FnOnce(&mut WireWriter)) -> Option<Verdict> {
    #[cfg(test)]
    if fake::listens(id) {
        let mut w = WireWriter::new();
        build(&mut w);
        return fake::ask(id, &w.finish());
    }
    let bridge = *BRIDGE.get()?;
    if !bridge.listening(id) {
        return None;
    }
    let mut w = WireWriter::new();
    build(&mut w);
    fire_payload(id, &w.finish()).map(Verdict::parse)
}

/// Sends a built payload on the Server thread.
pub(crate) fn fire_payload(id: u16, payload: &[u8]) -> Option<Vec<u8>> {
    let bridge = *BRIDGE.get()?;
    match CTX.with(Cell::get) {
        Ctx::None => None,
        Ctx::Main => bridge.event(id, payload),
        Ctx::Stage(lending, view) => {
            // Safe because the stage guard outlives every call and the pool joins before the lending ends.
            let lending = unsafe { &*lending };
            // The Server thread may change what this one lent.
            let mut lent = crate::lent::take();
            let fired = lending.lend(|| {
                crate::lent::carry(&mut lent, || {
                    crate::world_access::with_lease(view, || bridge.event(id, payload))
                })
            });
            crate::lent::restore(lent);
            fired.flatten()
        }
    }
}

/// Asks Java a permission of a player. None when it cannot tell.
pub(crate) fn has_permission(player: i32, permission: &str) -> Option<bool> {
    BRIDGE.get()?.has_permission(player, permission)
}

/// The flag byte of an event.
pub(crate) fn flags(id: u16) -> u8 {
    BRIDGE.get().map_or(0, |b| b.flags(id))
}

/// World index of the code on this thread.
pub(crate) fn current_dim() -> u8 {
    match CTX.with(Cell::get) {
        Ctx::Stage(..) => STAGE_DIM.with(Cell::get),
        _ => crate::world_access::active(),
    }
}

/// True on the Server thread.
pub(crate) fn on_main() -> bool {
    matches!(CTX.with(Cell::get), Ctx::Main)
}

/// True when the event was cancelled.
pub(crate) fn cancelled(id: u16, build: impl FnOnce(&mut WireWriter)) -> bool {
    fire(id, build).is_some_and(|v| v.cancelled())
}

/// Appends an item as length prefixed network codec bytes.
pub(crate) fn item(w: &mut WireWriter, s: &ItemStack) {
    if s.is_empty() {
        w.int(0);
    } else {
        let mut bytes = Vec::new();
        s.encode(&mut bytes);
        w.bytes(&bytes);
    }
}

use magnetite_block::Dir;
use magnetite_jvm::events as ev;

/// A player starts to dig a block. Says if it breaks at once. None when cancelled.
pub(crate) fn block_damage(
    id: i32,
    held: &ItemStack,
    pos: [i32; 3],
    face: Dir,
    instant: bool,
) -> Option<bool> {
    let Some(v) = fire(ev::BLOCK_DAMAGE, |w| {
        w.int(id).int(pos[0]).int(pos[1]).int(pos[2]);
        w.int(face.id() as i32);
        item(w, held);
        w.int(i32::from(instant));
    }) else {
        return Some(instant);
    };
    if v.cancelled() {
        return None;
    }
    Some(v.reader().int().map_or(instant, |now| now != 0))
}

/// A left click on a block or into the air. True when cancelled.
pub(crate) fn punched(id: i32, held: &ItemStack, target: Option<([i32; 3], Dir)>) -> bool {
    fire(ev::PLAYER_INTERACT, |w| {
        let (pos, face) = target.unwrap_or(([0; 3], Dir::South));
        w.int(id).int(i32::from(target.is_some())).int(0);
        w.int(pos[0]).int(pos[1]).int(pos[2]).int(face.id() as i32);
        item(w, held);
        w.int(0);
    })
    .is_some_and(|v| v.has(2) || v.has(4))
}

/// What a right click may not do.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Denied {
    pub block: bool,
    pub item: bool,
    /// A listener allowed the item use by name.
    pub item_allowed: bool,
}

/// A right click before plugins hear of it.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct RightClick {
    pub hand: u8,
    /// The clicked block, its face and the exact point.
    pub target: Option<([i32; 3], Dir, Vec3)>,
    /// What the click can't do anyway.
    pub denied: Denied,
}

/// A right click on a block or into the air.
pub(crate) fn right_click(id: i32, held: &ItemStack, c: &RightClick) -> Denied {
    let Some(v) = fire(ev::PLAYER_INTERACT, |w| {
        let (pos, face, at) = c.target.unwrap_or(([0; 3], Dir::South, Vec3::ZERO));
        w.int(id)
            .int(if c.target.is_some() { 3 } else { 2 })
            .int(i32::from(c.hand));
        w.int(pos[0]).int(pos[1]).int(pos[2]).int(face.id() as i32);
        item(w, held);
        let denied = i32::from(c.denied.block) | i32::from(c.denied.item) << 1;
        w.int(denied | i32::from(c.target.is_some()) << 2);
        if c.target.is_some() {
            for v in at.to_array() {
                w.long(v.to_bits() as i64);
            }
        }
    }) else {
        return c.denied;
    };
    Denied {
        block: v.has(2),
        item: v.has(4),
        item_allowed: v.has(8),
    }
}

/// One block that changes when a player places something.
pub(crate) struct Placed {
    pub at: [i32; 3],
    pub new: u32,
    pub old: u32,
}

/// A block about to be placed with its other half. True when a listener cancelled it.
pub(crate) fn block_place(
    id: i32,
    block: &Placed,
    other: Option<&Placed>,
    against: [i32; 3],
    hand: u8,
    held: &ItemStack,
) -> bool {
    cancelled(ev::BLOCK_PLACE, |w| {
        w.int(id).int(block.at[0]).int(block.at[1]).int(block.at[2]);
        w.int(block.new as i32).int(block.old as i32);
        w.int(against[0]).int(against[1]).int(against[2]);
        w.int(i32::from(hand));
        item(w, held);
        if let Some(o) = other {
            w.int(o.at[0]).int(o.at[1]).int(o.at[2]);
            w.int(o.new as i32).int(o.old as i32);
        }
    })
}

/// What became of an item a player let go of.
pub(crate) enum Dropped {
    Falls(Box<Fresh>),
    /// A listener cancelled the drop. The stack goes back.
    Kept(ItemStack),
    /// A listener took the item away.
    Gone,
}

/// Asks plugins about an item that just left a player.
pub(crate) fn drop_item(player: i32, e: Fresh) -> Dropped {
    if !listening(ev::DROP_ITEM) {
        return Dropped::Falls(Box::new(e));
    }
    let mut stack = e.item().map(|i| i.stack.clone()).unwrap_or_default();
    let id = e.id;
    let (mut left, answer) = fresh::show_all(None, vec![e], |who| {
        let who = who.first()?;
        fire(ev::DROP_ITEM, |w| {
            w.int(player);
            item(w, &stack);
            w.int(who.id);
            for c in who.pos.to_array() {
                w.double(c);
            }
        })
    });
    let answer = answer.flatten();
    let left = left.pop();
    if let Some(i) = left.as_ref().and_then(|e| e.item()) {
        stack.clone_from(&i.stack);
    }
    if let Some(v) = &answer
        && v.has(2)
        && let Some(now) = v.reader().bytes()
    {
        stack = parse_item(now);
    }
    if answer.is_some_and(|v| v.cancelled()) {
        crate::fresh::forget(id);
        return Dropped::Kept(stack);
    }
    let Some(mut e) = left else {
        return Dropped::Gone;
    };
    e.set_item_stack(stack);
    Dropped::Falls(Box::new(e))
}

/// Asks plugins about an entity a player is about to place. None when it was cancelled.
pub(crate) fn place_entity(
    player: i32,
    e: Fresh,
    block: [i32; 3],
    face: Dir,
    hand: u8,
) -> Option<Fresh> {
    if !hooks::listening(ids::ENTITY_PLACE) {
        return Some(e);
    }
    let (e, refused) = fresh::show(None, e, |who| {
        hooks::cancelled(ids::ENTITY_PLACE, |p| {
            p.entity(who.id, who.kind, who.pos.to_array())
                .int(player)
                .pos(block)
                .int(face.id() as i32)
                .int(i32::from(hand));
        })
    })?;
    if refused {
        crate::fresh::forget(e.id);
        return None;
    }
    Some(e)
}

/// A sneak or sprint change. True when cancelled.
pub(crate) fn toggle(kind: u16, id: i32, on: bool) -> bool {
    cancelled(kind, |w| {
        w.int(id).int(i32::from(on));
    })
}

use magnetite_inventory::furnace::Burn;
use magnetite_inventory::recipe::{Kind as RecipeKind, Special};
use magnetite_inventory::{Drag, Kind, Menu};
use magnetite_jvm::wire::WireReader;

/// Menu code for Java.
pub(crate) fn menu_code(kind: Kind) -> i32 {
    match kind {
        Kind::Generic(r) => r as i32,
        Kind::Generic3x3 => 100,
        Kind::Hopper => 101,
        Kind::Shulker => 102,
        Kind::Furnace(n) => 110 + i32::from(n.min(2)),
        Kind::Crafting => 113,
        Kind::Anvil => 114,
        Kind::Enchanting => 115,
        Kind::Brewing => 116,
        Kind::Beacon => 117,
        Kind::Grindstone => 118,
        Kind::Loom => 119,
        Kind::Cartography => 120,
        Kind::Smithing => 121,
        Kind::Stonecutter => 122,
        Kind::Lectern => 123,
        Kind::Crafter => 124,
        Kind::Jukebox => 125,
        Kind::Merchant => 126,
        Kind::Inventory => 0,
        Kind::Mount(_) => 200,
    }
}

/// Reads a plugin menu record.
pub(crate) fn parse_menu(data: &[u8]) -> Option<(Kind, String, Vec<ItemStack>)> {
    let mut r = WireReader::new(data);
    let code = r.int()?;
    let title = r.str()?.to_owned();
    let n = usize::try_from(r.int()?).ok()?.min(54);
    let mut items = Vec::with_capacity(n);
    for _ in 0..n {
        items.push(parse_item(r.bytes()?));
    }
    let kind = match code {
        1..=6 => Kind::Generic(code as usize),
        100 => Kind::Generic3x3,
        101 => Kind::Hopper,
        102 => Kind::Shulker,
        // Plugin made inventories of the other creatable types.
        110..=112 => Kind::Furnace((code - 110) as u8),
        113 => Kind::Crafting,
        114 => Kind::Anvil,
        115 => Kind::Enchanting,
        116 => Kind::Brewing,
        117 => Kind::Beacon,
        118 => Kind::Grindstone,
        119 => Kind::Loom,
        120 => Kind::Cartography,
        121 => Kind::Smithing,
        122 => Kind::Stonecutter,
        123 => Kind::Lectern,
        124 => Kind::Crafter,
        125 => Kind::Jukebox,
        _ => return None,
    };
    Some((kind, title, items))
}

/// Decodes item codec bytes.
pub(crate) fn parse_item(bytes: &[u8]) -> ItemStack {
    use magnetite_protocol::Decode;
    let mut b = bytes;
    if bytes.is_empty() {
        return ItemStack::empty();
    }
    ItemStack::decode(&mut b).unwrap_or_else(|_| ItemStack::empty())
}

pub(crate) fn own_items(w: &mut WireWriter, menu: &Menu) {
    w.int(menu.own.len() as i32);
    for s in &menu.own {
        item(w, s);
    }
}

// Whether a click takes the result of a crafting grid, a smithing or a cartography table.
fn taken_result(menu: &Menu, slot: i32) -> (i32, &'static str) {
    let filled = |i: usize| menu.own.get(i).is_some_and(|s| !s.is_empty());
    match (menu.kind, slot) {
        (Kind::Inventory | Kind::Crafting, 0) => {
            magnetite_inventory::crafting_recipe(menu).map_or((0, ""), |r| (1, &r.id))
        }
        (Kind::Smithing, 3) if filled(3) => (2, ""),
        (Kind::Cartography, 2) if filled(2) => (3, ""),
        _ => (0, ""),
    }
}

/// A click in a menu. True when a listener cancelled it.
pub(crate) fn menu_click(
    id: i32,
    plugin: bool,
    menu: &Menu,
    slot: i32,
    button: i32,
    input: i32,
) -> bool {
    cancelled(ev::INVENTORY_CLICK, |w| {
        w.int(id)
            .int(i32::from(plugin))
            .int(menu_code(menu.kind))
            .int(slot)
            .int(button)
            .int(input);
        let (kind, recipe) = taken_result(menu, slot);
        w.str(menu.action(slot, button, input))
            .int(kind)
            .str(recipe);
        own_items(w, menu);
        let clicked = usize::try_from(slot)
            .ok()
            .filter(|&i| i < menu.len())
            .map_or_else(ItemStack::empty, |i| menu.get(i).clone());
        item(w, &clicked);
        item(w, &menu.carried);
    })
}

/// A carried item about to be spread over slots. Err when cancelled.
pub(crate) fn menu_drag(
    id: i32,
    plugin: bool,
    menu: &Menu,
    drag: &Drag,
) -> Result<Option<ItemStack>, ()> {
    let Some(v) = fire(ev::INVENTORY_DRAG, |w| {
        w.int(id).int(i32::from(plugin)).int(menu_code(menu.kind));
        own_items(w, menu);
        w.int(i32::from(drag.single));
        item(w, &menu.carried);
        item(w, &drag.carried);
        w.int(drag.slots.len() as i32);
        for (slot, stack) in &drag.slots {
            w.int(*slot as i32);
            item(w, stack);
        }
    }) else {
        return Ok(None);
    };
    if v.cancelled() {
        return Err(());
    }
    Ok(v.has(2)
        .then(|| v.reader().bytes().map(parse_item))
        .flatten())
}

/// A menu closing.
pub(crate) fn menu_close(id: i32, plugin: bool, menu: &Menu, reason: i32) {
    fire(ev::INVENTORY_CLOSE, |w| {
        w.int(id).int(i32::from(plugin)).int(menu_code(menu.kind));
        own_items(w, menu);
        w.int(reason);
    });
}

/// A player leaving the own inventory.
pub(crate) fn own_menu_close(id: i32, reason: i32) {
    fire(ev::INVENTORY_CLOSE, |w| {
        w.int(id).int(0).int(0).int(0).int(reason);
    });
}

/// A menu about to open for a player. True when cancelled.
pub(crate) fn menu_open(id: i32, menu: &Menu, behind: Behind) -> bool {
    cancelled(ev::INVENTORY_OPEN, |w| {
        w.int(id).int(menu_code(menu.kind));
        w.str(&menu.title.to_json().to_string());
        own_items(w, menu);
        behind.put(w);
    })
}

/// A sign edit. Err when cancelled.
pub(crate) fn sign_change(
    id: i32,
    pos: [i32; 3],
    front: bool,
    lines: &[Component],
) -> Result<Option<Vec<Component>>, ()> {
    let Some(v) = fire(ev::SIGN_CHANGE, |w| {
        w.int(id).int(pos[0]).int(pos[1]).int(pos[2]);
        w.int(i32::from(front));
        for line in lines {
            w.str(&line.to_json().to_string());
        }
    }) else {
        return Ok(None);
    };
    if v.cancelled() {
        return Err(());
    }
    let mut r = v.reader();
    Ok(Some(
        lines
            .iter()
            .map(|_| r.str().map(Component::from_json_str).unwrap_or_default())
            .collect(),
    ))
}

/// A food level change. None when cancelled.
pub(crate) fn food_level(id: i32, level: i32) -> Option<i32> {
    match fire(ev::FOOD_LEVEL, |w| {
        w.int(id).int(level);
    }) {
        None => Some(level),
        Some(v) if v.cancelled() => None,
        Some(v) => Some(v.reader().int().unwrap_or(level)),
    }
}

/// Causes of a player teleport.
pub(crate) mod cause {
    pub const COMMAND: i32 = 0;
    pub const ENDER_PEARL: i32 = 1;
    pub const CONSUMABLE_EFFECT: i32 = 2;
    pub const SPECTATE: i32 = 3;
    pub const NETHER_PORTAL: i32 = 4;
    pub const END_PORTAL: i32 = 5;
    pub const DISMOUNT: i32 = 6;
    pub const EXIT_BED: i32 = 7;
}

thread_local! {
    static RELATIVE: Cell<i32> = const { Cell::new(0) };
}

/// Marks the axes a command moves its targets along and the turns it makes.
pub(crate) fn relative_axes(axes: [bool; 3], turns: [bool; 2]) {
    let moves: i32 = (0..3).map(|i| i32::from(axes[i]) * (0b10_0001 << i)).sum();
    let turned: i32 = (0..2).map(|i| i32::from(turns[i]) * (0b1000 << i)).sum();
    RELATIVE.with(|r| r.set(moves | turned));
}

/// Bits of the position packet for what a command moves along.
pub(crate) fn relative_bits() -> i32 {
    RELATIVE.with(Cell::get)
}

// What a teleport keeps of the player as bits of the position packet.
fn kept(cause: i32, same_world: bool) -> i32 {
    const SPEED: i32 = 0b1_1110_0000;
    // The API has no flags for turns.
    const PLACE: i32 = 0b111;
    match cause {
        cause::NETHER_PORTAL | cause::END_PORTAL | cause::DISMOUNT => SPEED,
        cause::COMMAND if same_world => relative_bits() & (PLACE | SPEED),
        cause::COMMAND => relative_bits() & SPEED,
        _ => 0,
    }
}

/// The teleport event. None when cancelled.
pub(crate) fn teleport(
    id: i32,
    cause: i32,
    from: (u8, [f64; 5]),
    to: (u8, [f64; 5]),
) -> Option<(u8, [f64; 5])> {
    let Some(v) = fire(ev::TELEPORT, |w| {
        w.int(id).int(cause);
        for (dim, pos) in [from, to] {
            w.int(i32::from(dim));
            for f in pos {
                w.double(f);
            }
        }
        w.int(kept(cause, from.0 == to.0));
    }) else {
        return Some(to);
    };
    if v.cancelled() {
        return None;
    }
    if !v.has(2) {
        return Some(to);
    }
    let mut r = v.reader();
    let world = u8::try_from(r.int()?).ok()?;
    let mut pos = [0.0; 5];
    for p in &mut pos {
        *p = f64::from_bits(r.long()? as u64);
    }
    Some((world, pos))
}

/// The respawn event. Some with the new position when a listener moved the respawn point.
pub(crate) fn respawn(id: i32, at: &Respawning) -> Option<Respawning> {
    let v = fire(ev::RESPAWN, |w| {
        w.int(id);
        w.int(i32::from(at.dim));
        w.double(at.pos[0]);
        w.double(at.pos[1]);
        w.double(at.pos[2]);
        w.double(f64::from(at.yaw));
        w.double(f64::from(at.pitch));
        w.int(i32::from(at.bed));
        w.int(i32::from(at.anchor));
        w.str(at.reason);
    })?;
    if !v.has(2) {
        return None;
    }
    let mut r = v.reader();
    let dim = u8::try_from(r.int()?).ok()?;
    let mut next = [0.0; 5];
    for c in &mut next {
        *c = f64::from_bits(r.long()? as u64);
    }
    Some(Respawning {
        dim,
        pos: [next[0], next[1], next[2]],
        yaw: next[3] as f32,
        pitch: next[4] as f32,
        ..*at
    })
}

/// What consume listeners decided.
#[derive(Debug, Clone, Default)]
pub(crate) struct ConsumeVerdict {
    pub item: Option<ItemStack>,
    pub replacement: Option<ItemStack>,
}

/// A finished meal or drink. None when a listener cancelled it.
pub(crate) fn consume(id: i32, stack: &ItemStack, hand: u8) -> Option<ConsumeVerdict> {
    let Some(v) = fire(ev::CONSUME, |w| {
        w.int(id);
        item(w, stack);
        w.int(i32::from(hand));
    }) else {
        return Some(ConsumeVerdict::default());
    };
    if v.cancelled() {
        return None;
    }
    // Bit 2 brings the item to eat.
    let mut r = v.reader();
    let item = v.has(2).then(|| r.bytes().map(parse_item)).flatten();
    let replacement = v.has(4).then(|| r.bytes().map(parse_item)).flatten();
    Some(ConsumeVerdict { item, replacement })
}

thread_local! {
    // True once plugins cancelled a hit on this thread.
    static REFUSED: Cell<bool> = const { Cell::new(false) };
}

/// Runs a hit. True when plugins cancelled it.
pub(crate) fn hit_refused(hit: impl FnOnce()) -> bool {
    REFUSED.set(false);
    hit();
    REFUSED.get()
}

/// The attacker and the direct entity of a hit.
pub(crate) fn dealers(
    entities: &magnetite_entity::Store<crate::game::GameEntity>,
    src: &magnetite_entity::DamageSource,
) -> Vec<magnetite_entity::dealers::Dealer> {
    if ![
        ev::ENTITY_DAMAGE,
        ev::MOB_DAMAGE,
        ev::ENTITY_DEATH,
        ev::PLAYER_DEATH,
        ids::OWN_ENTITY,
    ]
    .into_iter()
    .any(listening)
        && !magnetite_entity::vehicle_events::listening()
        && !magnetite_entity::vehicle_events::listening_break()
    {
        return Vec::new();
    }
    [src.attacker, src.direct, src.note.entity]
        .into_iter()
        .flatten()
        .filter_map(|id| {
            let e = entities.published(id)?.read();
            let kind = magnetite_data::entities::by_id(e.kind)?;
            Some((id, kind.name, [e.x, e.y, e.z]))
        })
        .collect()
}

// Writes an entity behind a hit.
fn dealer(w: &mut WireWriter, id: Option<i32>) {
    let known = id.and_then(magnetite_entity::dealers::dealer);
    let (_, kind, pos) = known.unwrap_or((-1, "", [0.0; 3]));
    w.int(id.unwrap_or(-1)).str(kind);
    for c in pos {
        w.double(c);
    }
}

// Writes who is behind a hit.
pub(crate) fn hit_source(w: &mut WireWriter, src: &magnetite_entity::DamageSource) {
    dealer(w, src.attacker);
    dealer(w, src.direct_entity());
    w.str(&crate::survival::info::damage_info(src.kind).name);
    dealer(w, src.note.entity);
    w.str(src.note.cause.unwrap_or(""));
    // One for a block that stands.
    match (src.note.block, src.note.gone) {
        (Some(p), gone) => {
            w.int(1 + i32::from(gone.is_some()));
            w.int(i32::from(current_dim()));
            w.int(p[0]).int(p[1]).int(p[2]);
            if let Some(state) = gone {
                w.int(state as i32);
            }
        }
        _ => {
            w.int(0).int(i32::from(current_dim()));
        }
    }
    // Only a source without entities has a place of its own.
    let alone = src.direct_entity().is_none() && src.note.entity.is_none();
    let at = src.source_pos.filter(|_| alone && !blast(src));
    w.int(i32::from(at.is_some()));
    if let Some(at) = at {
        w.double(at.x).double(at.y).double(at.z);
    }
}

// True for a plain explosion.
fn blast(src: &magnetite_entity::DamageSource) -> bool {
    matches!(
        src.type_name(),
        "minecraft:explosion" | "minecraft:player_explosion"
    )
}

/// A hit on a player. None when cancelled.
pub(crate) fn damage(
    victim: i32,
    src: &magnetite_entity::DamageSource,
    amount: f32,
    math: &HitMath,
) -> Option<HitParts> {
    let v = fire(ev::ENTITY_DAMAGE, |w| {
        w.int(victim);
        hit_source(w, src);
        hit_math(w, src, amount, Some(math));
    });
    match v {
        Some(v) if v.cancelled() => {
            REFUSED.set(true);
            None
        }
        Some(v) => hit_parts(&v).or_else(|| Some(math.parts(amount))),
        None => Some(math.parts(amount)),
    }
}

// Writes the damage of a hit and what stands between it and the health of the victim.
fn hit_math(
    w: &mut WireWriter,
    src: &magnetite_entity::DamageSource,
    amount: f32,
    math: Option<&HitMath>,
) {
    w.double(f64::from(amount)).int(i32::from(src.note.crit));
    let Some(m) = math else {
        w.int(0);
        return;
    };
    let bits = [
        true,
        m.last.is_some(),
        m.freezing.is_some(),
        m.helmet.is_some(),
        m.block.is_some(),
        m.plating.is_some(),
    ];
    let flags = bits.iter().rev().fold(0, |f, &b| f << 1 | i32::from(b));
    let plating = m.plating.unwrap_or(Plating {
        armor: 0.0,
        toughness: 0.0,
        scale: 1.0,
        shift: 0.0,
    });
    w.int(flags).int(m.resistance);
    for v in [
        m.last.unwrap_or(0.0),
        m.freezing.unwrap_or(1.0),
        m.helmet.unwrap_or(1.0),
        plating.armor,
        plating.toughness,
        plating.scale,
        plating.shift,
        m.protection,
        m.magic,
        m.absorption,
    ] {
        w.double(f64::from(v));
    }
    let shares = m.block.as_deref().unwrap_or(&[]);
    w.int(shares.len() as i32);
    for s in shares {
        w.double(f64::from(s.base)).double(f64::from(s.factor));
    }
}

// The parts of a hit as the listeners left them.
fn hit_parts(v: &Verdict) -> Option<HitParts> {
    let mut r = v.reader();
    let mut parts = [0.0; 9];
    for part in &mut parts {
        *part = f64::from_bits(r.long()? as u64);
    }
    Some(HitParts::of(parts))
}

// Writes the facts of a mob.
pub(crate) fn mob_facts(w: &mut WireWriter, f: &magnetite_entity::HurtFacts) {
    let (hi, lo) = f.uuid.as_u64_pair();
    w.int(f.id).str(f.kind).long(hi as i64).long(lo as i64);
    w.double(f.pos.x);
    w.double(f.pos.y);
    w.double(f.pos.z);
    w.double(f64::from(f.health));
}

/// The hurt hook for mobs. None when a listener cancelled the hit.
pub(crate) fn hook_damage(
    f: &magnetite_entity::HurtFacts,
    src: &magnetite_entity::DamageSource,
    amount: f32,
    math: Option<&HitMath>,
) -> Option<HitParts> {
    let split = |amount| math.map_or_else(|| HitParts::whole(amount), |m| m.parts(amount));
    let v = fire(ev::MOB_DAMAGE, |w| {
        mob_facts(w, f);
        hit_source(w, src);
        hit_math(w, src, amount, math);
    });
    let parts = match v {
        Some(v) if v.cancelled() => {
            REFUSED.set(true);
            return None;
        }
        Some(v) => hit_parts(&v).unwrap_or_else(|| split(amount)),
        None => split(amount),
    };
    let raw = parts.base as f32;
    let now = crate::native_plugins::hurt_damage(f, src, raw)?;
    Some(if now == raw { parts } else { split(now) })
}

/// The hurt hook for the death of a mob.
pub(crate) fn hook_death(f: &magnetite_entity::HurtFacts, src: &magnetite_entity::DamageSource) {
    crate::native_plugins::hurt_death(f, src);
}

/// Lets plugins see hits and deaths of mobs and things.
pub(crate) fn hook_hurts() {
    crate::lent::init();
    magnetite_entity::set_hurt_hooks(magnetite_entity::HurtHooks {
        damage: hook_damage,
        death: hook_death,
        loot: crate::death_events::mob,
        source: |src| {
            let mut w = WireWriter::new();
            hit_source(&mut w, src);
            w.finish()
        },
    });
}

/// True when some plugin listens to spawns.
pub(crate) fn spawn_listening() -> bool {
    listening(ev::ENTITY_SPAWN)
}

/// Asks plugins about a creature or entity that is about to spawn. None when it may not.
pub(crate) fn spawn(mut e: Fresh, reason: SpawnReason, dim: Option<u8>) -> Option<Fresh> {
    // A saved reason stays.
    if e.birth.told.is_none() {
        e.birth.reason = reason;
    }
    e.birth.asked = true;
    let dim = dim.unwrap_or_else(current_dim);
    let e = first_phases(e, dim)?;
    if !spawn_listening() {
        return Some(e);
    }
    let (e, denied) = fresh::show(Some(dim), e, |who| {
        cancelled(ev::ENTITY_SPAWN, |w| put_spawn(w, who, reason, dim))
    })?;
    if denied {
        crate::fresh::forget(e.id);
        return None;
    }
    Some(e)
}

fn put_spawn(w: &mut WireWriter, who: Named<'_>, reason: SpawnReason, dim: u8) {
    w.str(who.kind).str(reason.name()).int(i32::from(dim));
    for c in who.pos.to_array() {
        w.double(c);
    }
    w.int(who.id);
}

/// Why an entity of a spawner does not spawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SpawnerRefusal {
    /// The spawner event was cancelled.
    Spawner,
    /// The creature spawn event was cancelled.
    Creature,
}

/// Result flag of a spawn by a spawner.
const SPAWNER_CANCELLED: u8 = 2;

/// An entity a spawner is about to spawn.
pub(crate) fn spawner_spawn(
    mut e: Fresh,
    dim: u8,
    spawner: [i32; 3],
) -> Result<Fresh, SpawnerRefusal> {
    e.birth.reason = SpawnReason::Spawner;
    e.birth.from_spawner = true;
    e.birth.asked = true;
    spawned_by(e, dim, SpawnReason::Spawner, spawner)
}

/// An entity a spawner or trial spawner block is about to spawn.
pub(crate) fn spawned_by(
    e: Fresh,
    dim: u8,
    reason: SpawnReason,
    spawner: [i32; 3],
) -> Result<Fresh, SpawnerRefusal> {
    if !spawn_listening() {
        return Ok(e);
    }
    let shown = fresh::show(Some(dim), e, |who| {
        fire(ev::ENTITY_SPAWN, |w| {
            put_spawn(w, who, reason, dim);
            w.int(spawner[0]).int(spawner[1]).int(spawner[2]);
        })
    });
    let Some((e, answer)) = shown else {
        return Err(SpawnerRefusal::Spawner);
    };
    let refusal = match answer {
        Some(v) if v.has(SPAWNER_CANCELLED) => SpawnerRefusal::Spawner,
        Some(v) if v.cancelled() => SpawnerRefusal::Creature,
        _ => return Ok(e),
    };
    crate::fresh::forget(e.id);
    Err(refusal)
}

/// The Paper pre spawner spawn event.
pub(crate) fn pre_spawner_spawn(kind: &str, pos: [f64; 3], dim: u8, spawner: [i32; 3]) -> PreSpawn {
    let Some(v) = fire(ev::PRE_SPAWNER_SPAWN, |w| {
        w.str(kind).int(i32::from(dim));
        for c in pos {
            w.double(c);
        }
        w.int(spawner[0]).int(spawner[1]).int(spawner[2]);
    }) else {
        return PreSpawn::Try;
    };
    PreSpawn::of(v.cancelled(), v.has(ABORT_SPAWN))
}

/// Whether mobs spawn around a player. Returns the radius in chunks and none when cancelled.
pub(crate) fn natural_spawns(player: i32, radius: i32) -> Option<i32> {
    let Some(mut a) = hooks::fire(ids::NATURAL_SPAWNS, |p| {
        p.int(player).int(radius);
    }) else {
        return Some(radius);
    };
    let radius = a.int().unwrap_or(radius);
    (!a.cancelled() && radius >= 0).then_some(radius)
}

/// What plugins say to a player that wants to sleep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BedAnswer {
    /// The problem decides.
    Default,
    /// Sleeps in spite of any problem.
    Allow,
    Deny,
}

/// A try to sleep in a bed.
pub(crate) struct BedTry<'a> {
    pub player: i32,
    pub bed: [i32; 3],
    /// Why it does not work.
    pub problem: i32,
    /// Whether the bed sets the respawn point.
    pub spawn: i32,
    pub message: Option<&'a Component>,
}

impl BedTry<'_> {
    fn put(&self, w: &mut WireWriter) {
        w.int(self.player);
        for c in self.bed {
            w.int(c);
        }
        let message = self.message.map(|m| m.to_json().to_string());
        w.int(self.problem).int(self.spawn);
        w.str(&message.unwrap_or_default());
    }
}

/// A player about to lie down in a bed.
pub(crate) fn bed_enter(t: &BedTry<'_>) -> BedAnswer {
    match fire(ev::BED_ENTER, |w| t.put(w)) {
        Some(v) if v.cancelled() => BedAnswer::Deny,
        Some(v) if v.has(2) => BedAnswer::Allow,
        _ => BedAnswer::Default,
    }
}

/// What happens after a player could not sleep.
pub(crate) struct BedFail {
    pub explode: bool,
    pub message: Option<Component>,
}

/// A player could not fall asleep. None when a plugin keeps the bed and the player quiet.
pub(crate) fn bed_fail(t: &BedTry<'_>, explode: bool) -> Option<BedFail> {
    let Some(v) = fire(ev::BED_FAIL, |w| {
        t.put(w);
        w.int(i32::from(explode));
    }) else {
        return Some(BedFail {
            explode,
            message: t.message.cloned(),
        });
    };
    let mut r = v.reader();
    let text = r.str().unwrap_or_default();
    (!v.cancelled()).then(|| BedFail {
        explode: v.has(2),
        message: (!text.is_empty()).then(|| Component::from_json_str(text)),
    })
}

/// A sleeping player about to get up. True when cancelled.
pub(crate) fn bed_leave(id: i32, bed: [i32; 3]) -> bool {
    cancelled(ev::BED_LEAVE, |w| {
        w.int(id).int(bed[0]).int(bed[1]).int(bed[2]);
    })
}

/// A player arrived in another world.
pub(crate) fn changed_world(id: i32, from: u8) {
    fire(ev::CHANGED_WORLD, |w| {
        w.int(id).int(i32::from(from));
    });
}

/// A piston move. True when cancelled.
pub(crate) fn piston(
    dim: u8,
    piston: [i32; 3],
    dir: Dir,
    extending: bool,
    moved: &[[i32; 3]],
) -> bool {
    cancelled(ev::PISTON, |w| {
        w.int(i32::from(dim));
        w.int(piston[0]).int(piston[1]).int(piston[2]);
        w.int(dir.id() as i32).int(i32::from(extending));
        w.int(moved.len() as i32);
        for p in moved {
            w.int(p[0]).int(p[1]).int(p[2]);
        }
    })
}

/// What plugins made of an item a player touches.
pub(crate) struct Pickup {
    /// The stack to pick up. None when it stays.
    pub stack: Option<ItemStack>,
    /// The item flies to the player.
    pub flies: bool,
}

/// Asks plugins about an item entity a player touches.
pub(crate) fn pickup(player: i32, entity: Named<'_>, stack: &ItemStack, left: i32) -> Pickup {
    let Some(v) = fire(ev::PICKUP_ITEM, |w| {
        w.int(player);
        item(w, stack);
        w.int(entity.id);
        for c in entity.pos.to_array() {
            w.double(c);
        }
        w.int(left);
    }) else {
        return Pickup {
            stack: Some(stack.clone()),
            flies: true,
        };
    };
    let flies = v.has(4);
    if v.cancelled() {
        return Pickup { stack: None, flies };
    }
    let changed = v.reader().bytes().filter(|_| v.has(2)).map(parse_item);
    Pickup {
        stack: Some(changed.unwrap_or_else(|| stack.clone())),
        flies,
    }
}

/// Block flow, burn and leaf decay events. True when cancelled.
pub(crate) fn block_event(dim: u8, kind: u16, pos: [i32; 3], other: [i32; 3]) -> bool {
    cancelled(kind, |w| {
        w.int(i32::from(dim));
        w.int(pos[0]).int(pos[1]).int(pos[2]);
        if kind != ev::LEAVES_DECAY {
            w.int(other[0]).int(other[1]).int(other[2]);
        }
    })
}

/// A chunk unload in a world. False when a plugin leaves its blocks unsaved.
pub(crate) fn chunk_unload(dim: u8, x: i32, z: i32) -> bool {
    !cancelled(ev::CHUNK_UNLOAD, |w| {
        w.int(x).int(z).int(0).int(i32::from(dim));
    })
}

/// A chunk loaded in a world. A new one runs the old populators.
pub(crate) fn chunk_loaded(dim: u8, x: i32, z: i32, fresh: bool) {
    fire(ev::CHUNK_LOAD, |w| {
        w.int(x).int(z).int(i32::from(fresh)).int(i32::from(dim));
    });
}

/// A chunk the generator just made is complete.
pub(crate) fn chunk_populated(dim: u8, x: i32, z: i32) {
    fire(ev::CHUNK_POPULATE, |w| {
        w.int(i32::from(dim)).int(x).int(z);
    });
}

/// The entities of a chunk loaded or are about to unload.
pub(crate) fn chunk_entities(dim: u8, x: i32, z: i32, loaded: bool, ids: &[i32]) {
    fire(ev::CHUNK_ENTITIES, |w| {
        w.int(i32::from(dim)).int(x).int(z).int(i32::from(loaded));
        w.int(ids.len() as i32);
        for &id in ids {
            w.int(id);
        }
    });
}

/// An autosave of one world.
pub(crate) fn world_save(dim: u8) {
    fire(ev::WORLD_SAVE, |w| {
        w.int(i32::from(dim));
    });
}

/// A swap of main and off hand items. None when cancelled.
pub(crate) fn swap_hands(
    id: i32,
    main: &ItemStack,
    off: &ItemStack,
) -> Option<(ItemStack, ItemStack)> {
    // The event names what each hand gets after the swap.
    let Some(v) = fire(ev::SWAP_HANDS, |w| {
        w.int(id);
        item(w, off);
        item(w, main);
    }) else {
        return Some((off.clone(), main.clone()));
    };
    if v.cancelled() {
        return None;
    }
    let mut r = v.reader();
    match (r.bytes(), r.bytes()) {
        (Some(to_main), Some(to_off)) if v.has(2) => {
            Some((parse_item(to_main), parse_item(to_off)))
        }
        _ => Some((off.clone(), main.clone())),
    }
}

// Writes the grid slots of a crafting menu.
fn grid(w: &mut WireWriter, menu: &Menu) {
    let cells = match menu.kind {
        Kind::Inventory => 1..5,
        Kind::Crafter => 0..9,
        _ => 1..10,
    };
    w.int(cells.len() as i32);
    for i in cells {
        item(w, menu.get(i));
    }
}

/// A crafting grid has a result. Some with the result a listener put in its place.
pub(crate) fn prepare_craft(id: i32, menu: &Menu) -> Option<ItemStack> {
    let v = fire(ev::PREPARE_CRAFT, |w| {
        w.int(id).int(menu_code(menu.kind));
        let crafter = menu.kind == Kind::Crafter;
        item(w, if crafter { &menu.own[9] } else { menu.get(0) });
        grid(w, menu);
        let recipe = magnetite_inventory::crafting_recipe(menu);
        let repair =
            recipe.is_some_and(|r| matches!(r.kind, RecipeKind::Special(Special::RepairItem, _)));
        w.str(recipe.map_or("", |r| &r.id)).int(i32::from(repair));
    })?;
    if !v.has(2) {
        return None;
    }
    Some(parse_item(v.reader().bytes()?))
}

/// A furnace finished an item. None when cancelled.
pub(crate) fn furnace_smelt(
    dim: u8,
    pos: [i32; 3],
    source: &ItemStack,
    result: &ItemStack,
    recipe: &str,
) -> Option<ItemStack> {
    let Some(v) = fire(ev::FURNACE_SMELT, |w| {
        w.int(i32::from(dim)).int(pos[0]).int(pos[1]).int(pos[2]);
        item(w, source);
        item(w, result);
        w.str(recipe);
    }) else {
        return Some(result.clone());
    };
    if v.cancelled() {
        return None;
    }
    Some(
        v.reader()
            .bytes()
            .map_or_else(|| result.clone(), parse_item),
    )
}

/// A furnace burns a fuel item. None when cancelled.
pub(crate) fn furnace_burn(dim: u8, pos: [i32; 3], fuel: &ItemStack, ticks: i32) -> Option<Burn> {
    let Some(v) = fire(ev::FURNACE_BURN, |w| {
        w.int(i32::from(dim)).int(pos[0]).int(pos[1]).int(pos[2]);
        item(w, fuel);
        w.int(ticks);
    }) else {
        return Some(Burn {
            ticks,
            lit: true,
            consume: true,
        });
    };
    if v.cancelled() {
        return None;
    }
    let mut r = v.reader();
    Some(Burn {
        ticks: r.int().unwrap_or(ticks),
        lit: r.int() != Some(0),
        consume: r.int() != Some(0),
    })
}

/// A hopper moving an item. None when cancelled.
pub(crate) fn move_item(
    dim: u8,
    from: Holder,
    to: Holder,
    by_source: bool,
    stack: &ItemStack,
) -> Option<ItemStack> {
    let Some(v) = fire(ev::MOVE_ITEM, |w| {
        w.int(i32::from(dim));
        for holder in [from, to] {
            match holder {
                Holder::Block(at) => w.int(1).int(at[0]).int(at[1]).int(at[2]),
                Holder::Entity(id) => w.int(0).int(id),
            };
        }
        w.int(i32::from(by_source));
        item(w, stack);
    }) else {
        return Some(stack.clone());
    };
    if v.cancelled() {
        return None;
    }
    Some(v.reader().bytes().map_or_else(|| stack.clone(), parse_item))
}

/// Result flag of a block command.
pub(crate) const HANDLED: u8 = 2;
/// Result flag of a block command.
pub(crate) const SUCCEEDED: u8 = 4;

/// A command block or minecart runs a line. Fires even unheard.
pub(crate) fn block_command(
    dim: u8,
    pos: [i32; 3],
    cart: Option<i32>,
    name: &str,
    line: &str,
) -> Option<Verdict> {
    let bridge = *BRIDGE.get()?;
    if !matches!(CTX.with(Cell::get), Ctx::Main) {
        return None;
    }
    let mut w = WireWriter::new();
    w.int(i32::from(dim)).int(pos[0]).int(pos[1]).int(pos[2]);
    w.str(name).str(line).int(cart.unwrap_or(-1));
    bridge
        .event(ev::BLOCK_COMMAND, &w.finish())
        .map(Verdict::parse)
}

/// A crafter block crafting. None when cancelled.
pub(crate) fn crafter_craft(
    dim: u8,
    pos: [i32; 3],
    result: &ItemStack,
    recipe: &str,
) -> Option<ItemStack> {
    let Some(v) = fire(ev::CRAFTER, |w| {
        w.int(i32::from(dim)).int(pos[0]).int(pos[1]).int(pos[2]);
        item(w, result);
        w.str(recipe);
    }) else {
        return Some(result.clone());
    };
    if v.cancelled() {
        return None;
    }
    Some(
        v.reader()
            .bytes()
            .map_or_else(|| result.clone(), parse_item),
    )
}

#[cfg(test)]
#[path = "handler_tests.rs"]
mod handler_tests;
