// Fires Bukkit events into the Java bridge from gameplay code, see the ABI 3 section of jvm-abi.md.

use crate::game::Shared;
use magnetite_jvm::events::Verdict;
use magnetite_jvm::wire::WireWriter;
use magnetite_jvm::{Bridge, Lending};
use magnetite_lattice::{LeaseChunks, TileLease};
use magnetite_protocol::Encode;
use magnetite_protocol::types::ItemStack;
use std::cell::{Cell, RefCell};
use std::sync::OnceLock;

static BRIDGE: OnceLock<Bridge> = OnceLock::new();

#[derive(Clone, Copy)]
enum Ctx {
    // No plugin code may run here.
    None,
    // The Server thread, outside the tile stages.
    Main,
    // A tile worker inside the player stage, lending to the Server thread.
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
pub(crate) fn listening(id: u8) -> bool {
    BRIDGE.get().is_some_and(|b| b.listening(id)) && CTX.with(|c| !matches!(c.get(), Ctx::None))
}

/// Fires an event and returns the verdict, or None when nobody listens or it cannot run here.
pub(crate) fn fire(id: u8, build: impl FnOnce(&mut WireWriter)) -> Option<Verdict> {
    let bridge = *BRIDGE.get()?;
    if !bridge.listening(id) {
        return None;
    }
    let mut w = WireWriter::new();
    build(&mut w);
    fire_payload(id, &w.finish()).map(Verdict::parse)
}

/// Sends a built payload on the Server thread, lending the lease from a tile worker.
pub(crate) fn fire_payload(id: u8, payload: &[u8]) -> Option<Vec<u8>> {
    let bridge = *BRIDGE.get()?;
    match CTX.with(Cell::get) {
        Ctx::None => None,
        Ctx::Main => bridge.event(id, payload),
        Ctx::Stage(lending, view) => {
            // Safe because the stage guard outlives every call and the pool joins before the lending ends.
            let lending = unsafe { &*lending };
            lending
                .lend(|| crate::world_access::with_lease(view, || bridge.event(id, payload)))
                .flatten()
        }
    }
}

/// The flag byte of an event, zero without the bridge.
pub(crate) fn flags(id: u8) -> u8 {
    BRIDGE.get().map_or(0, |b| b.flags(id))
}

/// World index of the code on this thread, the stage world on a tile worker.
pub(crate) fn current_dim() -> u8 {
    match CTX.with(Cell::get) {
        Ctx::Stage(..) => STAGE_DIM.with(Cell::get),
        _ => crate::world_access::active(),
    }
}

/// True on the Server thread, where queued batches may be sent.
pub(crate) fn on_main() -> bool {
    matches!(CTX.with(Cell::get), Ctx::Main)
}

/// True when the event was cancelled.
pub(crate) fn cancelled(id: u8, build: impl FnOnce(&mut WireWriter)) -> bool {
    fire(id, build).is_some_and(|v| v.cancelled())
}

/// Appends an item as length prefixed network codec bytes, empty as length zero.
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
use magnetite_block::state::is_air;
use magnetite_jvm::events as ev;

/// A left click on a block, fires the interact and the damage event. True when cancelled.
pub(crate) fn left_click(
    id: i32,
    held: &ItemStack,
    pos: [i32; 3],
    face: Dir,
    state: u32,
    creative: bool,
) -> bool {
    if punched(id, held, Some((pos, face))) {
        return true;
    }
    if is_air(state) {
        return false;
    }
    fire(ev::BLOCK_DAMAGE, |w| {
        w.int(id).int(pos[0]).int(pos[1]).int(pos[2]);
        item(w, held);
        w.int(i32::from(creative));
    })
    .is_some_and(|v| v.cancelled())
}

/// A left click on a block or into the air, fires only the interact event. True when cancelled.
pub(crate) fn punched(id: i32, held: &ItemStack, target: Option<([i32; 3], Dir)>) -> bool {
    fire(ev::PLAYER_INTERACT, |w| {
        let (pos, face) = target.unwrap_or(([0; 3], Dir::Up));
        w.int(id).int(i32::from(target.is_some())).int(0);
        w.int(pos[0]).int(pos[1]).int(pos[2]).int(face.id() as i32);
        item(w, held);
    })
    .is_some_and(|v| v.cancelled() || v.has(2))
}

/// What a right click listener denied, the block use and the item use.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Denied {
    pub block: bool,
    pub item: bool,
}

/// A right click on a block or into the air.
pub(crate) fn right_click(
    id: i32,
    hand: u8,
    held: &ItemStack,
    target: Option<([i32; 3], Dir)>,
) -> Denied {
    let Some(v) = fire(ev::PLAYER_INTERACT, |w| {
        let (pos, face) = target.unwrap_or(([0; 3], Dir::Up));
        w.int(id)
            .int(if target.is_some() { 3 } else { 2 })
            .int(i32::from(hand));
        w.int(pos[0]).int(pos[1]).int(pos[2]).int(face.id() as i32);
        item(w, held);
    }) else {
        return Denied::default();
    };
    Denied {
        block: v.cancelled() || v.has(2),
        item: v.cancelled() || v.has(4),
    }
}

/// A block about to be placed. True when a listener cancelled it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn block_place(
    id: i32,
    at: [i32; 3],
    new_state: u32,
    old_state: u32,
    against: [i32; 3],
    hand: u8,
    held: &ItemStack,
) -> bool {
    cancelled(ev::BLOCK_PLACE, |w| {
        w.int(id).int(at[0]).int(at[1]).int(at[2]);
        w.int(new_state as i32).int(old_state as i32);
        w.int(against[0]).int(against[1]).int(against[2]);
        w.int(i32::from(hand));
        item(w, held);
    })
}

/// A player about to drop an item. True when cancelled.
pub(crate) fn drop_item(id: i32, stack: &ItemStack) -> bool {
    cancelled(ev::DROP_ITEM, |w| {
        w.int(id);
        item(w, stack);
    })
}

/// A sneak or sprint change. True when cancelled.
pub(crate) fn toggle(kind: u8, id: i32, on: bool) -> bool {
    cancelled(kind, |w| {
        w.int(id).int(i32::from(on));
    })
}

use magnetite_inventory::{Drag, Kind, Menu};
use magnetite_jvm::wire::WireReader;

/// Menu code for Java, chest rows from one to six, 100 to 126 the other kinds, 200 a mount and 0 the inventory.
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

/// Reads a plugin menu record, the code then the title JSON then the slots.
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
        // Plugin made inventories of the other creatable types, see PluginMenu code.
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

/// Decodes item codec bytes, empty bytes give an empty stack.
pub(crate) fn parse_item(bytes: &[u8]) -> ItemStack {
    use magnetite_protocol::Decode;
    let mut b = bytes;
    if bytes.is_empty() {
        return ItemStack::empty();
    }
    ItemStack::decode(&mut b).unwrap_or_else(|_| ItemStack::empty())
}

fn own_items(w: &mut WireWriter, menu: &Menu) {
    w.int(menu.own.len() as i32);
    for s in &menu.own {
        item(w, s);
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
        own_items(w, menu);
        let clicked = usize::try_from(slot)
            .ok()
            .filter(|&i| i < menu.len())
            .map_or_else(ItemStack::empty, |i| menu.get(i).clone());
        item(w, &clicked);
        item(w, &menu.carried);
    })
}

/// A carried item about to be spread over slots. Err when cancelled, else the carried item a listener set.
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

/// A menu closing, with its final contents.
pub(crate) fn menu_close(id: i32, plugin: bool, menu: &Menu, reason: i32) {
    fire(ev::INVENTORY_CLOSE, |w| {
        w.int(id).int(i32::from(plugin)).int(menu_code(menu.kind));
        own_items(w, menu);
        w.int(reason);
    });
}

/// A menu about to open for a player, with the block behind it and whether its items live there. True when cancelled.
pub(crate) fn menu_open(id: i32, menu: &Menu, block: Option<([i32; 3], bool)>) -> bool {
    cancelled(ev::INVENTORY_OPEN, |w| {
        w.int(id).int(menu_code(menu.kind));
        w.str(&menu.title.to_json().to_string());
        own_items(w, menu);
        match block {
            Some((p, items)) => {
                w.int(if items { 1 } else { 2 })
                    .int(p[0])
                    .int(p[1])
                    .int(p[2]);
            }
            None => {
                w.int(0);
            }
        }
    })
}

/// A sign edit. Err when cancelled, else the lines to use when a listener changed them.
pub(crate) fn sign_change(
    id: i32,
    pos: [i32; 3],
    front: bool,
    lines: &[String],
) -> Result<Option<Vec<String>>, ()> {
    let Some(v) = fire(ev::SIGN_CHANGE, |w| {
        w.int(id).int(pos[0]).int(pos[1]).int(pos[2]);
        w.int(i32::from(front));
        for i in 0..4 {
            w.str(lines.get(i).map_or("", String::as_str));
        }
    }) else {
        return Ok(None);
    };
    if v.cancelled() {
        return Err(());
    }
    let mut r = v.reader();
    Ok(Some(
        (0..4)
            .map(|_| r.str().unwrap_or_default().to_owned())
            .collect(),
    ))
}

/// A food level change. None when cancelled, else the level to use.
pub(crate) fn food_level(id: i32, level: i32) -> Option<i32> {
    match fire(ev::FOOD_LEVEL, |w| {
        w.int(id).int(level);
    }) {
        None => Some(level),
        Some(v) if v.cancelled() => None,
        Some(v) => Some(v.reader().int().unwrap_or(level)),
    }
}

/// What listeners decided about a player death.
pub(crate) struct DeathVerdict {
    pub keep_inventory: bool,
    pub exp: i32,
    /// None when listeners removed the message.
    pub message: Option<magnetite_text::Component>,
    /// The items to drop, the vanilla list when nobody listens.
    pub drops: Vec<ItemStack>,
}

/// Fires the death event with vanilla defaults. Listeners may change the drops.
pub(crate) fn death(
    id: i32,
    src: &magnetite_entity::DamageSource,
    message: &magnetite_text::Component,
    exp: i32,
    keep: bool,
    drops: Vec<ItemStack>,
) -> DeathVerdict {
    let Some(v) = fire(ev::PLAYER_DEATH, |w| {
        w.int(id);
        hit_source(w, src);
        w.str(&message.to_json().to_string()).int(exp);
        w.int(i32::from(keep));
        w.int(drops.len() as i32);
        for d in &drops {
            item(w, d);
        }
    }) else {
        return DeathVerdict {
            keep_inventory: keep,
            exp,
            message: Some(message.clone()),
            drops,
        };
    };
    let mut r = v.reader();
    let exp = r.int().unwrap_or(exp);
    let text = r.str().unwrap_or_default();
    let mut out = Vec::new();
    for _ in 0..r.int().unwrap_or(0).max(0) {
        match r.bytes() {
            Some(b) if !b.is_empty() => out.push(parse_item(b)),
            Some(_) => {}
            None => break,
        }
    }
    DeathVerdict {
        keep_inventory: v.has(2),
        exp,
        message: (!text.is_empty()).then(|| magnetite_text::Component::from_json_str(text)),
        drops: out,
    }
}

/// Causes of a player teleport.
pub(crate) mod cause {
    pub const COMMAND: i32 = 0;
    pub const ENDER_PEARL: i32 = 1;
    pub const CONSUMABLE_EFFECT: i32 = 2;
    pub const SPECTATE: i32 = 3;
}

/// The teleport event. None when cancelled, else the destination after listeners.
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
pub(crate) fn respawn(id: i32, pos: [f64; 3], bed: bool) -> Option<[f64; 3]> {
    let v = fire(ev::RESPAWN, |w| {
        w.int(id);
        w.double(pos[0]);
        w.double(pos[1]);
        w.double(pos[2]);
        w.int(i32::from(bed));
    })?;
    if !v.has(2) {
        return None;
    }
    let mut r = v.reader();
    let mut next = [0.0; 3];
    for c in &mut next {
        *c = f64::from_bits(r.long()? as u64);
    }
    Some(next)
}

/// What consume listeners decided, the item to eat instead and the item the hand gets instead.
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
    // Bit 2 brings the item to eat, bit 4 the item the hand keeps.
    let mut r = v.reader();
    let item = v.has(2).then(|| r.bytes().map(parse_item)).flatten();
    let replacement = v.has(4).then(|| r.bytes().map(parse_item)).flatten();
    Some(ConsumeVerdict { item, replacement })
}

/// An entity behind a hit, its id, type and position.
pub(crate) type Dealer = (i32, &'static str, [f64; 3]);

thread_local! {
    // Entities behind the hit that runs on this thread.
    static DEALERS: RefCell<Vec<Dealer>> = const { RefCell::new(Vec::new()) };
}

/// The attacker and the direct entity of a hit, empty while no plugin listens to hits.
pub(crate) fn dealers(
    entities: &magnetite_entity::Store<crate::game::GameEntity>,
    src: &magnetite_entity::DamageSource,
) -> Vec<Dealer> {
    if ![
        ev::ENTITY_DAMAGE,
        ev::MOB_DAMAGE,
        ev::ENTITY_DEATH,
        ev::PLAYER_DEATH,
    ]
    .into_iter()
    .any(listening)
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

/// Runs a hit with the entities behind it known, so its events name even one that is about to go.
pub(crate) fn with_dealers<R>(known: Vec<Dealer>, hit: impl FnOnce() -> R) -> R {
    let before = DEALERS.replace(known);
    let out = hit();
    DEALERS.set(before);
    out
}

// Writes an entity behind a hit, an empty type when nothing but its id is known.
fn dealer(w: &mut WireWriter, id: Option<i32>) {
    let known = DEALERS.with_borrow(|d| d.iter().find(|d| Some(d.0) == id).copied());
    let (_, kind, pos) = known.unwrap_or((-1, "", [0.0; 3]));
    w.int(id.unwrap_or(-1)).str(kind);
    for c in pos {
        w.double(c);
    }
}

// Writes who is behind a hit, its damage type and what only its event tells.
fn hit_source(w: &mut WireWriter, src: &magnetite_entity::DamageSource) {
    dealer(w, src.attacker);
    dealer(w, src.direct_entity());
    w.str(&crate::survival::info::damage_info(src.kind).name);
    dealer(w, src.note.entity);
    w.str(src.note.cause.unwrap_or(""));
    // One for a block that stands, two for one that is gone with the state it had.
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

// True for a plain explosion, whose source keeps no position unlike the one of a bed.
fn blast(src: &magnetite_entity::DamageSource) -> bool {
    matches!(
        src.type_name(),
        "minecraft:explosion" | "minecraft:player_explosion"
    )
}

/// A hit on a player. None when cancelled, else the damage to use.
pub(crate) fn damage(
    victim: i32,
    src: &magnetite_entity::DamageSource,
    amount: f32,
) -> Option<f32> {
    let Some(v) = fire(ev::ENTITY_DAMAGE, |w| {
        w.int(victim);
        hit_source(w, src);
        w.double(f64::from(amount));
    }) else {
        return Some(amount);
    };
    if v.cancelled() {
        return None;
    }
    Some(
        v.reader()
            .long()
            .map_or(amount, |b| f64::from_bits(b as u64) as f32),
    )
}

// Writes the facts of a mob, id, type, uuid halves, position and health.
fn mob_facts(w: &mut WireWriter, f: &magnetite_entity::HurtFacts) {
    let (hi, lo) = f.uuid.as_u64_pair();
    w.int(f.id).str(f.kind).long(hi as i64).long(lo as i64);
    w.double(f.pos.x);
    w.double(f.pos.y);
    w.double(f.pos.z);
    w.double(f64::from(f.health));
}

/// The hurt hook for mobs. None when a listener cancelled the hit, else the damage to use.
pub(crate) fn hook_damage(
    f: &magnetite_entity::HurtFacts,
    src: &magnetite_entity::DamageSource,
    amount: f32,
) -> Option<f32> {
    let mut amount = amount;
    if let Some(v) = fire(ev::MOB_DAMAGE, |w| {
        mob_facts(w, f);
        hit_source(w, src);
        w.double(f64::from(amount));
    }) {
        if v.cancelled() {
            return None;
        }
        if let Some(bits) = v.reader().long() {
            amount = f64::from_bits(bits as u64) as f32;
        }
    }
    crate::native_plugins::hurt_damage(f, src, amount)
}

/// The hurt hook for the death of a mob, after the loot hook ran.
pub(crate) fn hook_death(f: &magnetite_entity::HurtFacts, src: &magnetite_entity::DamageSource) {
    crate::native_plugins::hurt_death(f, src);
}

/// The loot hook for a dying mob. Listeners of the death event may change the drops and experience.
pub(crate) fn hook_loot(
    f: &magnetite_entity::HurtFacts,
    src: &magnetite_entity::DamageSource,
    drops: &mut Vec<ItemStack>,
    xp: &mut i32,
) {
    let Some(v) = fire(ev::ENTITY_DEATH, |w| {
        mob_facts(w, f);
        hit_source(w, src);
        w.int(*xp).int(drops.len() as i32);
        for d in drops.iter() {
            item(w, d);
        }
    }) else {
        return;
    };
    let mut r = v.reader();
    let Some(exp) = r.int() else {
        return;
    };
    *xp = exp.max(0);
    let Some(n) = r.int() else {
        return;
    };
    let mut out = Vec::new();
    for _ in 0..n.clamp(0, 4096) {
        let Some(b) = r.bytes() else {
            return;
        };
        let s = parse_item(b);
        if !s.is_empty() {
            out.push(s);
        }
    }
    *drops = out;
}

/// Spawn reasons for the spawn event.
pub(crate) mod reason {
    pub const NATURAL: i32 = 0;
    pub const SPAWNER_EGG: i32 = 1;
    pub const BREEDING: i32 = 2;
    pub const COMMAND: i32 = 3;
    pub const SPAWNER: i32 = 4;
    pub const CUSTOM: i32 = 5;
    pub const CHUNK_GEN: i32 = 6;
    pub const DROWNED: i32 = 7;
    pub const INFECTION: i32 = 8;
    pub const CURED: i32 = 9;
    pub const PIGLIN_ZOMBIFIED: i32 = 10;
    pub const SHEARED: i32 = 11;
    pub const METAMORPHOSIS: i32 = 12;
    pub const FROZEN: i32 = 13;
    pub const LIGHTNING: i32 = 14;
}

/// A creature or entity about to spawn. True when a listener cancelled it.
pub(crate) fn spawn(kind: &str, pos: [f64; 3], reason: i32, dim: Option<u8>) -> bool {
    cancelled(ev::ENTITY_SPAWN, |w| {
        let dim = dim.unwrap_or_else(|| STAGE_DIM.with(Cell::get));
        w.str(kind).int(reason).int(i32::from(dim));
        for c in pos {
            w.double(c);
        }
    })
}

/// What listeners made of an entity a spawner is about to spawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SpawnerSpawn {
    /// The entity spawns.
    Spawn,
    /// The spawner event was cancelled, which still counts as a spawn for the delay.
    SpawnerCancelled,
    /// The creature spawn event was cancelled.
    Cancelled,
}

/// Result flag of a spawn by a spawner, the spawner event was cancelled.
const SPAWNER_CANCELLED: u8 = 2;

/// An entity a spawner is about to spawn, the Paper spawner event then the creature spawn.
pub(crate) fn spawner_spawn(kind: &str, pos: [f64; 3], dim: u8, spawner: [i32; 3]) -> SpawnerSpawn {
    let Some(v) = fire(ev::ENTITY_SPAWN, |w| {
        w.str(kind).int(reason::SPAWNER).int(i32::from(dim));
        for c in pos {
            w.double(c);
        }
        w.int(spawner[0]).int(spawner[1]).int(spawner[2]);
    }) else {
        return SpawnerSpawn::Spawn;
    };
    if v.has(SPAWNER_CANCELLED) {
        SpawnerSpawn::SpawnerCancelled
    } else if v.cancelled() {
        SpawnerSpawn::Cancelled
    } else {
        SpawnerSpawn::Spawn
    }
}

/// What listeners made of a spawn a spawner is about to try.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PreSpawn {
    /// The spawn goes on.
    Try,
    /// Cancelled, which counts as a spawn for the delay.
    Cancelled,
    /// Cancelled and the rest of the attempts of this try are skipped.
    Abort,
}

/// Result flag of the pre spawner event, the listener asked to abort the other attempts.
const ABORT_SPAWN: u8 = 2;

/// The Paper pre spawner spawn event, before a spawner loads the entity of an attempt.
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
    match (v.cancelled(), v.has(ABORT_SPAWN)) {
        (false, _) => PreSpawn::Try,
        (true, false) => PreSpawn::Cancelled,
        (true, true) => PreSpawn::Abort,
    }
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
    /// Why it does not work, zero for no problem.
    pub problem: i32,
    /// Whether the bed sets the respawn point, zero for yes, one for too much light, two for never.
    pub spawn: i32,
    pub message: Option<&'a magnetite_text::Component>,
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
    pub message: Option<magnetite_text::Component>,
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
        message: (!text.is_empty()).then(|| magnetite_text::Component::from_json_str(text)),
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

/// A player about to use a portal, kind zero nether, one end, two gateway. True when cancelled.
pub(crate) fn portal(id: i32, from: u8, to: u8, kind: i32, pos: [f64; 3]) -> bool {
    cancelled(ev::PORTAL, |w| {
        w.int(id).int(i32::from(from)).int(i32::from(to)).int(kind);
        for c in pos {
            w.double(c);
        }
    })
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

/// A player about to pick up an item entity. True when cancelled.
pub(crate) fn pickup(player: i32, stack: &ItemStack) -> bool {
    cancelled(ev::PICKUP_ITEM, |w| {
        w.int(player);
        item(w, stack);
    })
}

/// Block flow, burn, leaf decay and wire power events. True when cancelled.
pub(crate) fn block_event(dim: u8, kind: u8, pos: [i32; 3], other: [i32; 3]) -> bool {
    if kind == ev::BLOCK_REDSTONE {
        let Some(v) = fire(kind, |w| {
            w.int(i32::from(dim));
            w.int(pos[0]).int(pos[1]).int(pos[2]);
            w.int(other[0]).int(other[1]);
        }) else {
            return false;
        };
        return v.reader().int().is_some_and(|now| now != other[1]);
    }
    cancelled(kind, |w| {
        w.int(i32::from(dim));
        w.int(pos[0]).int(pos[1]).int(pos[2]);
        if kind != ev::LEAVES_DECAY {
            w.int(other[0]).int(other[1]).int(other[2]);
        }
    })
}

/// A chunk unload in a world, not cancellable.
pub(crate) fn chunk(kind: u8, dim: u8, x: i32, z: i32) {
    fire(kind, |w| {
        w.int(x).int(z).int(0).int(i32::from(dim));
    });
}

/// A chunk loaded in a world. A new one runs the old populators.
pub(crate) fn chunk_loaded(dim: u8, x: i32, z: i32, fresh: bool) {
    fire(ev::CHUNK_LOAD, |w| {
        w.int(x).int(z).int(i32::from(fresh)).int(i32::from(dim));
    });
    if fresh {
        fire(ev::CHUNK_POPULATE, |w| {
            w.int(i32::from(dim)).int(x).int(z);
        });
    }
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

/// A swap of main and off hand items. None when cancelled, else what each hand gets.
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

// Writes the grid slots of a crafting menu, the slots after the result.
fn grid(w: &mut WireWriter, menu: &Menu) {
    let n = if menu.kind == Kind::Inventory { 4 } else { 9 };
    w.int(n as i32);
    for i in 1..=n {
        item(w, menu.get(i));
    }
}

/// A player about to take the result of a crafting grid. True when cancelled.
pub(crate) fn craft(id: i32, menu: &Menu, slot: i32, button: i32, input: i32) -> bool {
    cancelled(ev::CRAFT_ITEM, |w| {
        w.int(id)
            .int(menu_code(menu.kind))
            .int(slot)
            .int(button)
            .int(input);
        item(w, menu.get(0));
        grid(w, menu);
    })
}

/// A crafting grid has a result. Some with the result a listener put in its place.
pub(crate) fn prepare_craft(id: i32, menu: &Menu) -> Option<ItemStack> {
    let v = fire(ev::PREPARE_CRAFT, |w| {
        w.int(id).int(menu_code(menu.kind));
        item(w, menu.get(0));
        grid(w, menu);
    })?;
    if !v.has(2) {
        return None;
    }
    Some(parse_item(v.reader().bytes()?))
}

/// True when a plugin listens to furnace events.
pub(crate) fn furnace_listening() -> bool {
    listening(ev::FURNACE_SMELT) || listening(ev::FURNACE_BURN)
}

/// A furnace finished an item. None when cancelled, else the result to add.
pub(crate) fn furnace_smelt(
    dim: u8,
    pos: [i32; 3],
    source: &ItemStack,
    result: &ItemStack,
) -> Option<ItemStack> {
    let Some(v) = fire(ev::FURNACE_SMELT, |w| {
        w.int(i32::from(dim)).int(pos[0]).int(pos[1]).int(pos[2]);
        item(w, source);
        item(w, result);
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

/// A furnace burns a fuel item. None when cancelled, else the burn time to use.
pub(crate) fn furnace_burn(dim: u8, pos: [i32; 3], fuel: &ItemStack, ticks: i32) -> Option<i32> {
    let Some(v) = fire(ev::FURNACE_BURN, |w| {
        w.int(i32::from(dim)).int(pos[0]).int(pos[1]).int(pos[2]);
        item(w, fuel);
        w.int(ticks);
    }) else {
        return Some(ticks);
    };
    if v.cancelled() {
        return None;
    }
    Some(v.reader().int().unwrap_or(ticks))
}

/// A hopper moving an item. None when cancelled, else the item to move.
pub(crate) fn move_item(
    dim: u8,
    from: [i32; 3],
    to: [i32; 3],
    by_source: bool,
    stack: &ItemStack,
) -> Option<ItemStack> {
    let Some(v) = fire(ev::MOVE_ITEM, |w| {
        w.int(i32::from(dim));
        w.int(from[0]).int(from[1]).int(from[2]);
        w.int(to[0]).int(to[1]).int(to[2]);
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

/// Result flag of a block command, a Java command took the line.
pub(crate) const HANDLED: u8 = 2;
/// Result flag of a block command, the Java command succeeded.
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

/// A crafter block crafting. None when cancelled, else the result to eject.
pub(crate) fn crafter_craft(dim: u8, pos: [i32; 3], result: &ItemStack) -> Option<ItemStack> {
    let Some(v) = fire(ev::CRAFTER, |w| {
        w.int(i32::from(dim)).int(pos[0]).int(pos[1]).int(pos[2]);
        item(w, result);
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
