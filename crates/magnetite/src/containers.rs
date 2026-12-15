// Menus, inventories, crafting and container block entities.

use crate::blocks::GameLevel;
use crate::game::{GameEntity, PlayerSim};
use crate::packets::PlayerCtx;
use magnetite_block::{Dir, Level, flags, state as bs};
use magnetite_data::packets::play::serverbound as sb;
use magnetite_inventory::furnace::{Brewing, Furnace, read_items, write_items};
use magnetite_inventory::stack;
use magnetite_inventory::{self as inv, Event, Kind, Menu, Out};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::packets::play::{
    ContainerButtonClick, ContainerClick, ContainerCloseIn, ContainerSetContent, ContainerSetData,
    ContainerSetSlot, ContainerSlotStateChanged, EditBook, MerchantOffers, OpenScreen,
    PlaceGhostRecipe, PlaceRecipe, RecipeBookAdd, RecipeBookChangeSettings, RecipeBookSeenRecipe,
    RecipeBookSettings, RenameItem, SelectTrade, SetBeacon, SetCursorItem, SetPlayerInventory,
    UpdateRecipes,
};
use magnetite_protocol::types::recipe::{RecipeBookAddEntry, StonecutterOption};
use magnetite_protocol::types::{
    ComponentValue, Filterable, ItemStack, MerchantOffer, VarInt, WrittenBookContent,
};
use magnetite_protocol::{Decode, Packet};
use magnetite_text::Component;
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Why a menu closes, as plugins see it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CloseReason {
    Plugin = 0,
    Player = 1,
    OpenNew = 2,
    CantUse = 3,
    Death = 4,
    Disconnect = 5,
}

/// Where an open menu keeps its items.
#[derive(Debug, Clone)]
enum Backing {
    None,
    Chest(Vec<[i32; 3]>),
    Furnace([i32; 3], u8),
    Brewing([i32; 3]),
    Crafter([i32; 3]),
    Lectern([i32; 3]),
    Beacon([i32; 3]),
    Ender,
    /// Chest of a boat or minecart, by entity id.
    Entity(i32),
}

#[derive(Debug)]
struct Open {
    menu: Menu,
    backing: Backing,
    pos: Option<[i32; 3]>,
    merchant: i32,
    dim: String,
}

/// A trade a player made, for the villager that owns the offers.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TradeDone {
    /// Merchant entity id.
    pub merchant: i32,
    /// Offer index.
    pub offer: usize,
    /// Experience the merchant gains.
    pub xp: i32,
    /// False when a trade listener kept the use count.
    pub count_use: bool,
    /// False when a trade listener took the experience away.
    pub reward: bool,
    /// Maximum uses and result a trade listener set on the offer.
    pub fixed: Option<(i32, ItemStack)>,
}

/// Open menu and crafting state of one player.
#[derive(Debug, Default)]
pub(crate) struct PlayerMenus {
    base: Option<Menu>,
    open: Option<Open>,
    next_id: i32,
    ender: Vec<ItemStack>,
    enchant_seed: i32,
    known: HashSet<i32>,
    settings: [(bool, bool); 4],
    sent_init: bool,
    trades: Vec<TradeDone>,
    ticks: u64,
    last_pulse: u64,
    last_conduit: u64,
    // Window id of the menu a plugin opened, and menu records plugins queued.
    plugin: Option<i32>,
    plugin_pending: bool,
    // True while a menu a plugin runs opens, and the window id of one whose items the plugin keeps.
    running: bool,
    keeps: Option<i32>,
    plugin_ops: Vec<(i32, Vec<u8>)>,
    // What a trade listener changed for the take in progress.
    trade_fix: Option<crate::menu_events::TradeFix>,
    // Body and saddle stacks, which a player keeps outside its inventory.
    pub(crate) worn_extra: [ItemStack; 2],
}

impl PlayerMenus {
    /// Queues a menu record a plugin sent, applied in the next player stage.
    pub(crate) fn queue_plugin(&mut self, op: i32, data: Vec<u8>) {
        self.plugin_ops.push((op, data));
    }

    /// Seed of the enchanting table offers.
    pub(crate) fn enchant_seed(&self) -> i32 {
        self.enchant_seed
    }

    /// Sets the enchanting table seed.
    pub(crate) fn set_enchant_seed(&mut self, seed: i32) {
        self.enchant_seed = seed;
    }

    /// Trades made since the last call, for the mobs code to apply.
    pub(crate) fn take_trades(&mut self) -> Vec<TradeDone> {
        std::mem::take(&mut self.trades)
    }

    /// True while the trading screen of a plugin merchant is open.
    pub(crate) fn plugin_merchant_open(&self) -> bool {
        self.open
            .as_ref()
            .is_some_and(|o| o.menu.kind == Kind::Merchant && o.merchant == 0)
    }

    /// The merchant whose trading screen is open.
    pub(crate) fn merchant(&self) -> Option<i32> {
        self.open
            .as_ref()
            .filter(|o| o.menu.kind == Kind::Merchant && o.merchant != 0)
            .map(|o| o.merchant)
    }
}

type ViewerKey = (String, [i32; 3]);

fn viewers() -> &'static Mutex<HashMap<ViewerKey, i32>> {
    static V: OnceLock<Mutex<HashMap<ViewerKey, i32>>> = OnceLock::new();
    V.get_or_init(Default::default)
}

/// Changes the viewer count of a container and returns the new count.
fn viewers_add(dim: &str, pos: [i32; 3], d: i32) -> i32 {
    let mut m = viewers().lock();
    let key = (dim.to_owned(), pos);
    let n = m.entry(key.clone()).or_insert(0);
    *n = (*n + d).max(0);
    let out = *n;
    if out == 0 {
        m.remove(&key);
    }
    out
}

fn with_level<R>(ctx: &mut PlayerCtx<'_, '_, '_>, f: impl FnOnce(&mut dyn Level) -> R) -> R {
    let mut lvl = GameLevel::new(
        &mut *ctx.lease,
        ctx.shared.world,
        ctx.shared.tick,
        &mut ctx.out.blocks,
    );
    f(&mut lvl)
}

fn sim<'a>(ctx: &'a mut PlayerCtx<'_, '_, '_>) -> Option<&'a mut PlayerSim> {
    ctx.player.player_mut()
}

fn base_menu(menus: &mut PlayerMenus) -> &mut Menu {
    menus.base.get_or_insert_with(|| inv::inventory_menu(0))
}

fn send_out(sim: &PlayerSim, menu: &mut Menu) {
    for o in std::mem::take(&mut menu.out) {
        match o {
            Out::Slot { slot, state, item } => sim.link.send(&ContainerSetSlot {
                container_id: menu.id,
                state_id: state,
                slot: slot as i16,
                item,
            }),
            Out::Content {
                state,
                items,
                carried,
            } => sim.link.send(&ContainerSetContent {
                container_id: menu.id,
                state_id: state,
                items,
                carried,
            }),
            Out::Cursor(item) => sim.link.send(&SetCursorItem { item }),
            Out::Data { id, value } => sim.link.send(&ContainerSetData {
                container_id: menu.id,
                id: id as i16,
                value: value as i16,
            }),
        }
    }
}

// Block entity backing

fn read_chest(level: &dyn Level, pos: [i32; 3], size: usize) -> Vec<ItemStack> {
    level.block_entity(pos).map_or_else(
        || vec![ItemStack::empty(); size],
        |be| read_items(&be.data, size),
    )
}

fn data_i(level: &dyn Level, pos: [i32; 3], key: &str) -> i32 {
    level
        .block_entity(pos)
        .and_then(|be| be.data.get(key))
        .and_then(Tag::as_i64)
        .unwrap_or(0) as i32
}

fn load_backing(level: &mut dyn Level, backing: &Backing, menu: &mut Menu) {
    match backing {
        Backing::Chest(list) => {
            let size = menu.own.len() / list.len().max(1);
            let mut all = Vec::new();
            for &p in list {
                all.extend(read_chest(level, p, size));
            }
            menu.own = all;
            // The playlist position of the jukebox below.
            if menu.kind == Kind::Jukebox
                && let Some(&p) = list.first()
            {
                let below = magnetite_block::offset(p, Dir::Down);
                menu.data = vec![magnetite_block::blocks::jukebox_playlist_position(
                    level, below,
                )];
            }
        }
        Backing::Furnace(pos, _) => {
            if let Some(be) = level.block_entity(*pos) {
                let f = Furnace::load(&be.data);
                menu.own = f.items.clone();
                menu.data = vec![f.lit_time, f.lit_total, f.cook, f.cook_total];
                menu.x.recipes_used = f.used;
            }
        }
        Backing::Brewing(pos) => {
            if let Some(be) = level.block_entity(*pos) {
                let b = Brewing::load(&be.data);
                menu.own = b.items;
                menu.data = vec![b.brew_time, b.fuel];
            }
        }
        Backing::Crafter(pos) => {
            let mut items = read_chest(level, *pos, 9);
            items.push(ItemStack::empty());
            let old_result = menu.own.get(9).cloned().unwrap_or_default();
            items[9] = old_result;
            menu.own = items;
            if let Some(Tag::IntArray(d)) = level
                .block_entity(*pos)
                .and_then(|b| b.data.get("disabled_slots"))
            {
                for i in 0..9 {
                    menu.x.disabled[i] = d.contains(&(i as i32));
                    menu.data[i] = i32::from(menu.x.disabled[i]);
                }
            }
        }
        Backing::Lectern(pos) => {
            if let Some(be) = level.block_entity(*pos) {
                menu.own[0] = be
                    .data
                    .get("Book")
                    .and_then(Tag::as_compound)
                    .and_then(magnetite_entity::item_from_nbt)
                    .unwrap_or_default();
                menu.x.page = be.data.get("Page").and_then(Tag::as_i64).unwrap_or(0) as i32;
                menu.data[0] = menu.x.page;
            }
        }
        Backing::Beacon(pos) => {
            menu.x.levels = data_i(level, *pos, "Levels");
            // Effects show as registry id plus one, zero for none.
            let effect = |k: &str| {
                level
                    .block_entity(*pos)
                    .and_then(|be| be.data.get(k))
                    .and_then(Tag::as_str)
                    .and_then(|n| magnetite_data::registries::MOB_EFFECT.id(n))
                    .map_or(0, |i| i as i32 + 1)
            };
            menu.x.primary = effect("primary_effect");
            menu.x.secondary = effect("secondary_effect");
            menu.data = vec![menu.x.levels, menu.x.primary, menu.x.secondary];
        }
        Backing::Ender | Backing::Entity(_) | Backing::None => {}
    }
}

fn store_backing(level: &mut dyn Level, backing: &Backing, menu: &mut Menu) {
    match backing {
        Backing::Chest(list) => {
            let size = menu.own.len() / list.len().max(1);
            for (n, &p) in list.iter().enumerate() {
                let part = &menu.own[n * size..(n + 1) * size];
                if read_chest(level, p, size) != part
                    && let Some(be) = level.block_entity_mut(p)
                {
                    write_items(&mut be.data, part);
                }
            }
        }
        Backing::Furnace(pos, kind) => {
            if let Some(be) = level.block_entity_mut(*pos) {
                let mut f = Furnace::load(&be.data);
                let input_changed = !stack::same_stack(&f.items[0], &menu.own[0]);
                if f.items != menu.own || f.used != menu.x.recipes_used {
                    f.items = menu.own.clone();
                    f.used = menu.x.recipes_used.clone();
                    if input_changed {
                        f.input_changed(*kind);
                    }
                    f.save(&mut be.data);
                    menu.data = vec![f.lit_time, f.lit_total, f.cook, f.cook_total];
                } else if let [lit, lit_total, cook, cook_total] = menu.data[..]
                    && [lit, lit_total, cook, cook_total]
                        != [f.lit_time, f.lit_total, f.cook, f.cook_total]
                {
                    // Times a plugin view set.
                    (f.lit_time, f.lit_total, f.cook, f.cook_total) =
                        (lit, lit_total, cook, cook_total);
                    f.save(&mut be.data);
                }
            }
        }
        Backing::Brewing(pos) => {
            if let Some(be) = level.block_entity_mut(*pos) {
                let mut b = Brewing::load(&be.data);
                if b.items != menu.own {
                    b.items = menu.own.clone();
                    b.save(&mut be.data);
                } else if let [brew, fuel, ..] = menu.data[..]
                    && [brew, fuel] != [b.brew_time, b.fuel]
                {
                    // Brew time and fuel a plugin view set.
                    (b.brew_time, b.fuel) = (brew, fuel);
                    b.save(&mut be.data);
                }
            }
        }
        Backing::Crafter(pos) => {
            if let Some(be) = level.block_entity_mut(*pos) {
                write_items(&mut be.data, &menu.own[..9]);
                let d: Vec<i32> = (0..9)
                    .filter(|&i| menu.x.disabled[i])
                    .map(|i| i as i32)
                    .collect();
                be.data.insert("disabled_slots".into(), Tag::IntArray(d));
            }
        }
        Backing::Lectern(pos) => {
            let old_page = data_i(level, *pos, "Page");
            if let Some(be) = level.block_entity_mut(*pos) {
                if menu.own[0].is_empty() {
                    be.data.shift_remove("Book");
                } else {
                    be.data.insert(
                        "Book".into(),
                        Tag::Compound(magnetite_entity::item_to_nbt(&menu.own[0])),
                    );
                }
                be.data.insert("Page".into(), Tag::Int(menu.x.page));
            }
            let st = level.block(*pos);
            let below = magnetite_block::offset(*pos, Dir::Down);
            if menu.own[0].is_empty() && bs::flag(st, "has_book") {
                let new = bs::with_flag(bs::with_flag(st, "powered", false), "has_book", false);
                magnetite_block::set_block(level, *pos, new, flags::ALL);
                magnetite_block::game_event(
                    level,
                    magnetite_block::GameEvent::BlockChange,
                    *pos,
                    None,
                    Some(new),
                );
                magnetite_block::update_neighbors_at(level, below, bs::block_id(st));
            } else if old_page != menu.x.page && bs::flag(st, "has_book") {
                // A page turn pulses the lectern.
                let new = bs::with_flag(st, "powered", true);
                magnetite_block::set_block(level, *pos, new, flags::ALL);
                magnetite_block::update_neighbors_at(level, below, bs::block_id(st));
                level.schedule_tick(*pos, bs::block_id(st), 2, 0);
                level.level_event(1043, *pos, 0);
            }
        }
        Backing::Beacon(_) | Backing::Ender | Backing::Entity(_) | Backing::None => {}
    }
}

// Opening menus

fn title_of(level: &dyn Level, pos: [i32; 3], key: &str) -> Component {
    match level
        .block_entity(pos)
        .and_then(|be| be.data.get("CustomName"))
    {
        Some(Tag::String(s)) => Component::from_json_str(s),
        Some(t) => magnetite_command::util::component_from_nbt(t),
        None => Component::translate(key, Vec::new()),
    }
}

// Whether the lock of a container keeps a player out.
fn locked_for(ctx: &mut PlayerCtx<'_, '_, '_>, pos: [i32; 3]) -> bool {
    let lock = with_level(ctx, |l| {
        l.block_entity(pos)
            .and_then(|be| be.data.get("lock"))
            .map(magnetite_command::util::nbt_to_json)
    });
    let Some(lock) = lock else { return false };
    if crate::survival::is_spectator(ctx.player) {
        return false;
    }
    let held = ctx
        .player
        .player()
        .map(|p| p.inventory.slots[p.inventory.selected].clone())
        .filter(|s| !s.is_empty())
        .map(|s| magnetite_entity::item_to_nbt(&s));
    !magnetite_entity::loot::item_predicate(&lock, held.as_ref())
}

/// Lids plugins hold open.
fn held_lids() -> &'static Mutex<HashSet<ViewerKey>> {
    static L: OnceLock<Mutex<HashSet<ViewerKey>>> = OnceLock::new();
    L.get_or_init(Default::default)
}

// Counts the held lids, so block changes skip the lock while there are none.
static HELD_LIDS: AtomicUsize = AtomicUsize::new(0);

/// Tells whether a plugin holds the lid of a container open.
pub(crate) fn lid_held(dim: &str, pos: [i32; 3]) -> bool {
    held_lids().lock().contains(&(dim.to_owned(), pos))
}

/// Opens or closes the lid of one container block for a plugin, who counts as one more viewer.
pub(crate) fn hold_lid(level: &mut dyn Level, pos: [i32; 3], open: bool) {
    let dim = level.dimension().to_owned();
    let key = (dim.clone(), pos);
    let changed = {
        let mut held = held_lids().lock();
        let changed = if open {
            held.insert(key)
        } else {
            held.remove(&key)
        };
        HELD_LIDS.store(held.len(), Ordering::Relaxed);
        changed
    };
    if changed {
        let n = viewers_add(&dim, pos, if open { 1 } else { -1 });
        lid_event(level, pos, n, open, None);
    }
}

/// Forgets a held lid when its container is gone.
pub(crate) fn drop_lid(dim: &str, pos: [i32; 3]) {
    if HELD_LIDS.load(Ordering::Relaxed) == 0 {
        return;
    }
    let mut held = held_lids().lock();
    if held.remove(&(dim.to_owned(), pos)) {
        viewers_add(dim, pos, -1);
    }
    HELD_LIDS.store(held.len(), Ordering::Relaxed);
}

fn is_chest(name: &str) -> bool {
    name.ends_with("chest") && name != "minecraft:ender_chest"
}

fn chest_positions(state: u32, pos: [i32; 3]) -> Vec<[i32; 3]> {
    let ty = bs::prop(state, "type").unwrap_or("single");
    let facing = bs::prop(state, "facing")
        .and_then(Dir::from_name)
        .unwrap_or(Dir::North);
    let other = match ty {
        "left" => Some(magnetite_block::offset(pos, facing.clockwise())),
        "right" => Some(magnetite_block::offset(pos, facing.counter_clockwise())),
        _ => None,
    };
    match (ty, other) {
        ("right", Some(o)) => vec![pos, o],
        ("left", Some(o)) => vec![o, pos],
        _ => vec![pos],
    }
}

fn next_id(menus: &mut PlayerMenus) -> i32 {
    menus.next_id = menus.next_id % 100 + 1;
    menus.next_id
}

// Hinge sounds of a copper chest by its oxidation.
fn copper_chest_sounds(name: &str) -> (&'static str, &'static str) {
    if name.contains("weathered") {
        (
            "minecraft:block.copper_chest_weathered.open",
            "minecraft:block.copper_chest_weathered.close",
        )
    } else if name.contains("oxidized") {
        (
            "minecraft:block.copper_chest_oxidized.open",
            "minecraft:block.copper_chest_oxidized.close",
        )
    } else {
        (
            "minecraft:block.copper_chest.open",
            "minecraft:block.copper_chest.close",
        )
    }
}

fn lid_event(level: &mut dyn Level, pos: [i32; 3], count: i32, opened: bool, by: Option<i32>) {
    let name = bs::name(level.block(pos));
    let (open, close) = if name.contains("barrel") {
        (
            "minecraft:block.barrel.open",
            "minecraft:block.barrel.close",
        )
    } else if name.contains("shulker_box") {
        (
            "minecraft:block.shulker_box.open",
            "minecraft:block.shulker_box.close",
        )
    } else if name.contains("ender_chest") {
        (
            "minecraft:block.ender_chest.open",
            "minecraft:block.ender_chest.close",
        )
    } else if name.contains("copper_chest") {
        copper_chest_sounds(name)
    } else if name.contains("chest") {
        ("minecraft:block.chest.open", "minecraft:block.chest.close")
    } else {
        return;
    };
    magnetite_block::blocks::viewers_changed(level, pos, count);
    // Only the first opener and the last closer make a sound.
    if (opened && count == 1) || (!opened && count == 0) {
        let state = level.block(pos);
        let ty = if is_chest(name) {
            bs::prop(state, "type").unwrap_or("single")
        } else {
            "single"
        };
        // A double chest sounds once from its middle.
        if ty != "left" {
            let mut c = [
                f64::from(pos[0]) + 0.5,
                f64::from(pos[1]) + 0.5,
                f64::from(pos[2]) + 0.5,
            ];
            if ty == "right" {
                let facing = bs::prop(state, "facing")
                    .and_then(Dir::from_name)
                    .unwrap_or(Dir::North);
                let other = magnetite_block::offset(pos, facing.counter_clockwise());
                c[0] += f64::from(other[0] - pos[0]) * 0.5;
                c[2] += f64::from(other[2] - pos[2]) * 0.5;
            }
            let pitch = 0.9 + level.next_float() * 0.1;
            level.sound(c, if opened { open } else { close }, 0.5, pitch);
        }
        let event = if opened {
            magnetite_block::GameEvent::ContainerOpen
        } else {
            magnetite_block::GameEvent::ContainerClose
        };
        magnetite_block::game_event(level, event, pos, by, None);
    }
}

fn finish_open(ctx: &mut PlayerCtx<'_, '_, '_>, mut open: Open) {
    close_open(ctx, false, CloseReason::OpenNew as i32);
    let from_plugin = sim(ctx).is_some_and(|s| std::mem::take(&mut s.menus.plugin_pending));
    let running = sim(ctx).is_some_and(|s| std::mem::take(&mut s.menus.running));
    if !from_plugin
        && !running
        && crate::plugin_events::menu_open(ctx.id, &open.menu, backing_block(&open.backing))
    {
        return;
    }
    let Some(s) = sim(ctx) else { return };
    let seed = s.menus.enchant_seed;
    let menus = &mut s.menus;
    if !running {
        open.menu.id = next_id(menus);
    }
    open.menu.x.seed = seed;
    open.menu.creative = s.creative;
    open.menu.inv = s.inventory.slots.clone();
    match (open.menu.kind, &open.backing) {
        _ if running => {}
        // Mount menus have no menu type, the client builds them for the entity.
        (Kind::Mount(cols), Backing::Entity(eid)) => {
            s.link
                .send(&magnetite_protocol::packets::play::MountScreenOpen {
                    container_id: open.menu.id,
                    columns: cols as i32,
                    entity_id: *eid,
                });
        }
        _ => s.link.send(&OpenScreen {
            container_id: open.menu.id,
            menu: open.menu.kind.menu_id(),
            title: open.menu.title.clone(),
        }),
    }
    open.menu.slots_changed();
    open.menu.broadcast_full();
    send_out(s, &mut open.menu);
    if open.menu.kind == Kind::Merchant {
        s.link.send(&MerchantOffers {
            container_id: open.menu.id,
            offers: open.menu.x.offers.clone(),
            level: open.menu.x.merchant_level,
            xp: open.menu.x.merchant_xp,
            show_progress: true,
            can_restock: true,
        });
    }
    s.menus.plugin = from_plugin.then_some(open.menu.id);
    let block = backing_block(&open.backing);
    crate::plugin_menus::publish(&s.host, &open.menu, block, open.merchant);
    s.menus.open = Some(open);
}

// Applies a menu record queued by a plugin, 0 opens, 1 closes and 2 sets one slot.
fn plugin_op(ctx: &mut PlayerCtx<'_, '_, '_>, op: i32, data: &[u8]) {
    match op {
        0 => {
            let Some((kind, title, items)) = crate::plugin_events::parse_menu(data) else {
                return;
            };
            let mut menu = inv::new_menu(0, kind, Component::from_json_str(&title));
            for (i, s) in items.into_iter().enumerate().take(menu.own.len()) {
                menu.own[i] = s;
            }
            if let Some(s) = sim(ctx) {
                s.menus.plugin_pending = true;
            }
            finish_open(
                ctx,
                Open {
                    menu,
                    backing: Backing::None,
                    pos: None,
                    merchant: 0,
                    dim: String::new(),
                },
            );
            if let Some(s) = sim(ctx) {
                s.menus.plugin_pending = false;
            }
        }
        1 => {
            // The reason a plugin gave and whether the client already knows.
            let mut r = magnetite_jvm::wire::WireReader::new(data);
            let reason = r.int().unwrap_or(CloseReason::Plugin as i32);
            close_open(ctx, r.int().is_none_or(|quiet| quiet == 0), reason);
        }
        3 => plugin_open_station(ctx, data),
        4 => plugin_open_merchant(ctx, data),
        crate::plugin_menus::op::RUN => plugin_run_menu(ctx, data),
        6..=12 => plugin_view_op(ctx, op, data),
        5 => {
            // A window property, for the menu that is open.
            let mut r = magnetite_jvm::wire::WireReader::new(data);
            let (Some(id), Some(value)) = (r.int(), r.int()) else {
                return;
            };
            if let Some(s) = sim(ctx)
                && let Some(o) = s.menus.open.as_ref()
            {
                s.link.send(&ContainerSetData {
                    container_id: o.menu.id,
                    id: id as i16,
                    value: value as i16,
                });
            }
        }
        _ => {
            let mut r = magnetite_jvm::wire::WireReader::new(data);
            let (Some(slot), Some(bytes)) = (r.int(), r.bytes()) else {
                return;
            };
            let stack = crate::plugin_events::parse_item(bytes);
            let Some(s) = sim(ctx) else { return };
            let owned = s.menus.plugin;
            if let Some(o) = s.menus.open.as_mut()
                && owned == Some(o.menu.id)
                && let Ok(i) = usize::try_from(slot)
                && i < o.menu.len()
            {
                o.menu.put(i, stack);
            }
        }
    }
}

// Ops of the typed menu views of plugins, see plugin_menus.
fn plugin_view_op(ctx: &mut PlayerCtx<'_, '_, '_>, op: i32, data: &[u8]) {
    use crate::plugin_menus as pm;
    match op {
        pm::op::OPEN_BLOCK => {
            if let Some(view) = pm::block_view(data) {
                open_block_as(ctx, view.0, Some(view));
            }
        }
        pm::op::EXPECT => {
            if let Some(s) = sim(ctx) {
                pm::expect(&s.host, data);
            }
        }
        _ => {
            let Some(cid) = sim(ctx).and_then(|s| pm::target(&s.host, data)) else {
                return;
            };
            let mut offers = false;
            interact(ctx, cid, |m| offers = pm::write(m, op, data));
            if offers
                && let Some(s) = sim(ctx)
                && let Some(o) = s.menus.open.as_ref()
            {
                s.link.send(&MerchantOffers {
                    container_id: o.menu.id,
                    offers: o.menu.x.offers.clone(),
                    level: o.menu.x.merchant_level,
                    xp: o.menu.x.merchant_xp,
                    show_progress: true,
                    can_restock: true,
                });
            }
        }
    }
}

// Block behind a menu for plugin views, and whether its items live in that block.
fn backing_block(b: &Backing) -> Option<([i32; 3], bool)> {
    match b {
        Backing::Chest(l) => l.first().map(|&p| (p, l.len() == 1)),
        Backing::Furnace(p, _) | Backing::Brewing(p) | Backing::Crafter(p) => Some((*p, true)),
        Backing::Lectern(p) | Backing::Beacon(p) => Some((*p, false)),
        Backing::None | Backing::Ender | Backing::Entity(_) => None,
    }
}

// Opens a menu a plugin runs, without an event or an open screen.
fn plugin_run_menu(ctx: &mut PlayerCtx<'_, '_, '_>, data: &[u8]) {
    let Some(run) = crate::plugin_menus::run_menu(data) else {
        return;
    };
    let mut menu = inv::new_menu(run.window, run.kind, run.title);
    for (slot, item) in menu.own.iter_mut().zip(run.items) {
        *slot = item;
    }
    let dim = with_level(ctx, |l| l.dimension().to_owned());
    if let Some(s) = sim(ctx) {
        s.menus.running = true;
    }
    finish_open(
        ctx,
        Open {
            menu,
            backing: Backing::None,
            pos: None,
            merchant: 0,
            dim,
        },
    );
    if let Some(s) = sim(ctx) {
        s.menus.keeps = run.keeps.then_some(run.window);
    }
}

// Opens a workstation menu for a plugin.
fn plugin_open_station(ctx: &mut PlayerCtx<'_, '_, '_>, data: &[u8]) {
    let mut r = magnetite_jvm::wire::WireReader::new(data);
    let (Some(code), Some(title)) = (r.int(), r.str()) else {
        return;
    };
    let (Some(x), Some(y), Some(z), Some(reach)) = (r.int(), r.int(), r.int(), r.int()) else {
        return;
    };
    let (kind, key) = match code {
        200 => (Kind::Crafting, "container.crafting"),
        201 => (Kind::Anvil, "container.repair"),
        202 => (Kind::Enchanting, "container.enchant"),
        203 => (Kind::Grindstone, "container.grindstone_title"),
        204 => (Kind::Loom, "container.loom"),
        205 => (Kind::Cartography, "container.cartography_table"),
        206 => (Kind::Smithing, "container.upgrade"),
        207 => (Kind::Stonecutter, "container.stonecutter"),
        _ => return,
    };
    let pos = [x, y, z];
    let title = if title.is_empty() {
        with_level(ctx, |l| title_of(l, pos, key))
    } else {
        Component::from_json_str(title)
    };
    let mut menu = inv::new_menu(0, kind, title);
    if kind == Kind::Enchanting {
        // The table power counts the bookshelves around the given spot.
        menu.x.levels = with_level(ctx, |l| count_bookshelves(l, pos));
    }
    let dim = with_level(ctx, |l| l.dimension().to_owned());
    finish_open(
        ctx,
        Open {
            menu,
            backing: Backing::None,
            // Without a reach check the menu stays open wherever the player goes.
            pos: (reach != 0).then_some(pos),
            merchant: 0,
            dim,
        },
    );
}

// Opens a trading menu for a plugin merchant.
fn plugin_open_merchant(ctx: &mut PlayerCtx<'_, '_, '_>, data: &[u8]) {
    let mut r = magnetite_jvm::wire::WireReader::new(data);
    let (Some(title), Some(level), Some(xp), Some(n)) = (r.str(), r.int(), r.int(), r.int()) else {
        return;
    };
    let title = Component::from_json_str(title);
    let cost = |bytes: &[u8]| {
        let s = crate::plugin_events::parse_item(bytes);
        (!s.is_empty()).then(|| magnetite_protocol::types::ItemCost {
            item: s.item,
            count: s.count,
            components: s.components.added,
        })
    };
    let mut offers = Vec::new();
    for _ in 0..n.clamp(0, 256) {
        let (Some(a), Some(b), Some(result)) = (r.bytes(), r.bytes(), r.bytes()) else {
            return;
        };
        let (Some(uses), Some(max_uses), Some(offer_xp), Some(special), Some(demand)) =
            (r.int(), r.int(), r.int(), r.int(), r.int())
        else {
            return;
        };
        let Some(mult) = r.long() else {
            return;
        };
        let (Some(cost_a), result) = (cost(a), crate::plugin_events::parse_item(result)) else {
            continue;
        };
        if result.is_empty() {
            continue;
        }
        offers.push(MerchantOffer {
            cost_a,
            result,
            cost_b: cost(b),
            out_of_stock: uses >= max_uses,
            uses,
            max_uses,
            xp: offer_xp,
            special_price_diff: special,
            price_multiplier: f64::from_bits(mult as u64) as f32,
            demand,
        });
    }
    // Opens a merchant without a villager, so no talked to villager stat.
    let mut menu = inv::new_menu(0, Kind::Merchant, title);
    menu.x.offers = offers;
    menu.x.merchant_level = level;
    menu.x.merchant_xp = xp;
    menu.x.trade = 0;
    finish_open(
        ctx,
        Open {
            menu,
            backing: Backing::None,
            pos: None,
            merchant: 0,
            dim: String::new(),
        },
    );
}

/// Opens the menu of a block such as a chest or furnace.
pub(crate) fn open_block(ctx: &mut PlayerCtx<'_, '_, '_>, pos: [i32; 3]) {
    open_block_as(ctx, pos, None);
}

// Opens a block menu, for a plugin view with its title, reach check and single chest flag when given.
fn open_block_as(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    pos: [i32; 3],
    view: Option<crate::plugin_menus::BlockView>,
) {
    let state = with_level(ctx, |l| l.block(pos));
    let name = bs::name(state);
    let short = name.trim_start_matches("minecraft:");
    if view.is_none() {
        // Both halves of a double chest must unlock.
        let halves = if is_chest(name) {
            chest_positions(state, pos)
        } else {
            vec![pos]
        };
        if halves.into_iter().any(|p| locked_for(ctx, p)) {
            refuse_locked(ctx, pos, short);
            return;
        }
        crate::stats::opened(ctx.player, short);
    }
    let mut backing = Backing::None;
    let (kind, key) = if is_chest(name) {
        let mut list = chest_positions(state, pos);
        // A view of one chest block shows that half alone.
        if view.as_ref().is_some_and(|v| v.3) {
            list.retain(|&p| p == pos);
        }
        let double = list.len() == 2;
        backing = Backing::Chest(list);
        if double {
            (Kind::Generic(6), "container.chestDouble")
        } else if with_level(ctx, |l| on_jukebox(l, pos)) {
            (Kind::Jukebox, "container.chest")
        } else {
            (Kind::Generic(3), "container.chest")
        }
    } else {
        match short {
            "ender_chest" => {
                backing = Backing::Ender;
                (Kind::Generic(3), "container.enderchest")
            }
            "barrel" => {
                backing = Backing::Chest(vec![pos]);
                (Kind::Generic(3), "container.barrel")
            }
            s if s.ends_with("shulker_box") => {
                backing = Backing::Chest(vec![pos]);
                (Kind::Shulker, "container.shulkerBox")
            }
            "dispenser" => {
                backing = Backing::Chest(vec![pos]);
                (Kind::Generic3x3, "container.dispenser")
            }
            "dropper" => {
                backing = Backing::Chest(vec![pos]);
                (Kind::Generic3x3, "container.dropper")
            }
            "hopper" => {
                backing = Backing::Chest(vec![pos]);
                (Kind::Hopper, "container.hopper")
            }
            "furnace" => {
                backing = Backing::Furnace(pos, 0);
                (Kind::Furnace(0), "container.furnace")
            }
            "blast_furnace" => {
                backing = Backing::Furnace(pos, 1);
                (Kind::Furnace(1), "container.blast_furnace")
            }
            "smoker" => {
                backing = Backing::Furnace(pos, 2);
                (Kind::Furnace(2), "container.smoker")
            }
            "crafting_table" => (Kind::Crafting, "container.crafting"),
            "stonecutter" => (Kind::Stonecutter, "container.stonecutter"),
            "smithing_table" => (Kind::Smithing, "container.upgrade"),
            "anvil" | "chipped_anvil" | "damaged_anvil" => (Kind::Anvil, "container.repair"),
            "grindstone" => (Kind::Grindstone, "container.grindstone_title"),
            "loom" => (Kind::Loom, "container.loom"),
            "cartography_table" => (Kind::Cartography, "container.cartography_table"),
            "enchanting_table" => (Kind::Enchanting, "container.enchant"),
            "brewing_stand" => {
                backing = Backing::Brewing(pos);
                (Kind::Brewing, "container.brewing")
            }
            "beacon" => {
                backing = Backing::Beacon(pos);
                (Kind::Beacon, "container.beacon")
            }
            "crafter" => {
                backing = Backing::Crafter(pos);
                (Kind::Crafter, "container.crafter")
            }
            "lectern" => {
                backing = Backing::Lectern(pos);
                (Kind::Lectern, "container.lectern")
            }
            _ => return,
        }
    };
    let be_kind = if short.ends_with("shulker_box") {
        "minecraft:shulker_box".to_owned()
    } else {
        name.to_owned()
    };
    if !matches!(backing, Backing::None | Backing::Ender) {
        let at: Vec<[i32; 3]> = match &backing {
            Backing::Chest(l) => l.clone(),
            _ => vec![pos],
        };
        with_level(ctx, |l| {
            for p in at {
                if l.block_entity(p).is_none() {
                    l.set_block_entity(p, magnetite_world::BlockEntity::new(be_kind.clone()));
                }
            }
        });
    }
    let title = match view.as_ref().and_then(|v| v.1.clone()) {
        Some(t) => t,
        None => with_level(ctx, |l| title_of(l, pos, key)),
    };
    let mut menu = inv::new_menu(0, kind, title);
    let ender = sim(ctx).map(|s| s.menus.ender.clone());
    let mut bookshelves = 0;
    let mut generated = Vec::new();
    if let Backing::Chest(list) = &backing {
        // Only unopened loot containers need the player as a loot party.
        let unrolled = |b: &magnetite_world::BlockEntity| b.data.contains_key("LootTable");
        if with_level(ctx, |l| {
            list.iter()
                .any(|&p| l.block_entity(p).is_some_and(unrolled))
        }) {
            let who = crate::cmd_host::killer_gear(ctx.player);
            with_level(ctx, |l| {
                for &p in list {
                    generated.extend(magnetite_block::container_loot::unpack(l, p, Some(&who)));
                }
            });
        }
    }
    with_level(ctx, |l| {
        load_backing(l, &backing, &mut menu);
        if kind == Kind::Enchanting {
            bookshelves = count_bookshelves(l, pos);
        }
    });
    for table in generated {
        crate::advancements::fire(
            ctx.player,
            "minecraft:player_generates_container_loot",
            || vec![("loot_table", crate::advancements::Arg::Str(table))],
        );
    }
    menu.x.levels = if kind == Kind::Enchanting {
        bookshelves
    } else {
        menu.x.levels
    };
    if backing_is_ender(&backing) {
        menu.own = ender.unwrap_or_default();
        menu.own.resize(27, ItemStack::empty());
    }
    let dim = with_level(ctx, |l| l.dimension().to_owned());
    let lids: Vec<[i32; 3]> = match &backing {
        Backing::Chest(list) => list.clone(),
        Backing::Ender => vec![pos],
        _ => Vec::new(),
    };
    let who = ctx.id;
    with_level(ctx, |l| {
        for &p in &lids {
            let n = viewers_add(&dim, p, 1);
            lid_event(l, p, n, true, Some(who));
        }
    });
    finish_open(
        ctx,
        Open {
            menu,
            backing,
            // The menu stays open anywhere.
            pos: view.is_none_or(|v| v.2).then_some(pos),
            merchant: 0,
            dim,
        },
    );
}

// Tells a player that a container is locked.
fn refuse_locked(ctx: &mut PlayerCtx<'_, '_, '_>, pos: [i32; 3], short: &str) {
    let key = match short {
        "barrel" => "container.barrel",
        "dispenser" => "container.dispenser",
        "dropper" => "container.dropper",
        "hopper" => "container.hopper",
        "furnace" => "container.furnace",
        "blast_furnace" => "container.blast_furnace",
        "smoker" => "container.smoker",
        "brewing_stand" => "container.brewing",
        "beacon" => "container.beacon",
        "crafter" => "container.crafter",
        s if s.ends_with("shulker_box") => "container.shulkerBox",
        _ => "container.chest",
    };
    let name = with_level(ctx, |l| title_of(l, pos, key));
    if let Some(p) = ctx.player.player() {
        p.link
            .send(&magnetite_protocol::packets::play::SetActionBarText {
                text: Component::translate("container.isLocked", vec![name]),
            });
    }
    with_level(ctx, |l| {
        let at = pos.map(|v| f64::from(v) + 0.5);
        l.sound(at, "minecraft:block.chest.locked", 1.0, 1.0);
    });
}

// A single chest on a jukebox opens the jukebox menu.
fn on_jukebox(level: &dyn Level, pos: [i32; 3]) -> bool {
    level
        .block_entity(magnetite_block::offset(pos, Dir::Down))
        .is_some_and(|be| be.kind == "minecraft:jukebox")
}

fn backing_is_ender(b: &Backing) -> bool {
    matches!(b, Backing::Ender)
}

fn count_bookshelves(l: &dyn Level, pos: [i32; 3]) -> i32 {
    let mut n = 0;
    for dx in -2..=2i32 {
        for dz in -2..=2i32 {
            if dx.abs() != 2 && dz.abs() != 2 {
                continue;
            }
            for dy in 0..=1 {
                let mid = [pos[0] + dx / 2, pos[1] + dy, pos[2] + dz / 2];
                if bs::is_air(l.block(mid))
                    && bs::is(
                        l.block([pos[0] + dx, pos[1] + dy, pos[2] + dz]),
                        "bookshelf",
                    )
                {
                    n += 1;
                }
            }
        }
    }
    n
}

/// Opens the chest of a boat or minecart with the items it holds.
pub(crate) fn open_entity_chest(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    entity: i32,
    kind: Kind,
    title: Component,
    items: Vec<ItemStack>,
) {
    let mut menu = inv::new_menu(0, kind, title);
    menu.own = items;
    finish_open(
        ctx,
        Open {
            menu,
            backing: Backing::Entity(entity),
            pos: None,
            merchant: 0,
            dim: String::new(),
        },
    );
}

/// Opens the horse inventory of a mount, saddle and body slots then the chest.
pub(crate) fn open_mount(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    entity: i32,
    cols: usize,
    facts: inv::MountFacts,
    title: Component,
    items: Vec<ItemStack>,
) {
    let mut menu = inv::new_menu(0, Kind::Mount(cols), title);
    menu.own = items;
    menu.x.mount = facts;
    finish_open(
        ctx,
        Open {
            menu,
            backing: Backing::Entity(entity),
            pos: None,
            merchant: 0,
            dim: String::new(),
        },
    );
}

/// Opens a merchant trading menu with the offers of a villager.
pub(crate) fn open_merchant(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    merchant: i32,
    title: Component,
    offers: Vec<MerchantOffer>,
    level: i32,
    xp: i32,
) {
    crate::stats::custom(ctx.player, "minecraft:talked_to_villager", 1);
    let mut menu = inv::new_menu(0, Kind::Merchant, title);
    menu.x.offers = offers;
    menu.x.merchant_level = level;
    menu.x.merchant_xp = xp;
    menu.x.trade = 0;
    finish_open(
        ctx,
        Open {
            menu,
            backing: Backing::None,
            pos: None,
            merchant,
            dim: String::new(),
        },
    );
}

/// Closes the open menu, returning and dropping what it holds.
fn close_open(ctx: &mut PlayerCtx<'_, '_, '_>, notify: bool, reason: i32) {
    let Some(mut open) = sim(ctx).and_then(|s| s.menus.open.take()) else {
        return;
    };
    let plugin = sim(ctx).is_some_and(|s| s.menus.plugin.take() == Some(open.menu.id));
    sync_in(ctx, &mut open);
    crate::plugin_events::menu_close(ctx.id, plugin, &open.menu, reason);
    if sim(ctx).is_some_and(|s| s.menus.keeps.take() == Some(open.menu.id)) {
        open.menu.own.fill(ItemStack::empty());
    }
    open.menu.removed();
    sync_out(ctx, &mut open);
    if let Some(s) = sim(ctx) {
        crate::plugin_menus::closed(&s.host);
        if notify {
            s.link
                .send(&magnetite_protocol::packets::play::ContainerClose {
                    container_id: open.menu.id,
                });
        }
        s.menus.ender = if backing_is_ender(&open.backing) {
            open.menu.own.clone()
        } else {
            std::mem::take(&mut s.menus.ender)
        };
    }
    let list: Vec<[i32; 3]> = match &open.backing {
        Backing::Chest(l) => l.clone(),
        Backing::Ender => open.pos.into_iter().collect(),
        _ => Vec::new(),
    };
    if !list.is_empty() {
        let dim = open.dim.clone();
        let who = ctx.id;
        with_level(ctx, |l| {
            for p in list {
                let n = viewers_add(&dim, p, -1);
                lid_event(l, p, n, false, Some(who));
            }
        });
    }
}

// Syncing the menu with the player and the block

// Scale and lock of every map the cartography table may see, from the map store.
fn map_facts(s: &PlayerSim, menu: &mut Menu) {
    let ids: Vec<i32> = menu
        .own
        .iter()
        .chain(menu.inv.iter())
        .chain(std::iter::once(&menu.carried))
        .filter_map(crate::maps::map_id)
        .collect();
    let mut store = s.maps.lock();
    menu.x.maps = ids
        .into_iter()
        .filter_map(|id| {
            let m = store.get(id)?;
            Some((id, i32::from(m.scale), m.locked))
        })
        .collect();
}

fn sync_in(ctx: &mut PlayerCtx<'_, '_, '_>, open: &mut Open) {
    let level = {
        let Some(s) = sim(ctx) else { return };
        open.menu.reload_inv(&s.inventory.slots);
        open.menu.creative = s.creative;
        if open.menu.kind == Kind::Cartography {
            map_facts(s, &mut open.menu);
        }
        s.survival.xp_level
    };
    open.menu.player_level = level;
    if let Backing::Entity(eid) = open.backing {
        if let Some(items) = crate::vehicles::chest_read(ctx, eid)
            && items != open.menu.own
        {
            open.menu.own = items;
            open.menu.slots_changed();
        }
    } else if !matches!(open.backing, Backing::None | Backing::Ender) {
        let backing = open.backing.clone();
        with_level(ctx, |l| load_backing(l, &backing, &mut open.menu));
        open.menu.slots_changed();
    }
}

fn sync_out(ctx: &mut PlayerCtx<'_, '_, '_>, open: &mut Open) {
    write_inv(ctx, &mut open.menu);
    if let Backing::Entity(eid) = open.backing {
        crate::vehicles::chest_write(ctx, eid, &open.menu.own);
    } else if !matches!(open.backing, Backing::None | Backing::Ender) {
        let backing = open.backing.clone();
        with_level(ctx, |l| store_backing(l, &backing, &mut open.menu));
    }
    apply_events(ctx, &mut open.menu, open.pos, open.merchant);
}

fn write_inv(ctx: &mut PlayerCtx<'_, '_, '_>, menu: &mut Menu) {
    let Some(s) = sim(ctx) else { return };
    let mut mirror = s.host.inventory.lock();
    for i in 0..menu.inv.len().min(s.inventory.slots.len()) {
        if s.inventory.slots[i] != menu.inv[i] {
            s.inventory.slots[i] = menu.inv[i].clone();
            if i < mirror.len() {
                mirror[i] = menu.inv[i].clone();
            }
        }
    }
}

/// Spawns a dropped item, thrown ones fly where the player looks.
fn drop_stack(
    e: &GameEntity,
    stack: ItemStack,
    thrown: bool,
    fx: &mut Vec<magnetite_entity::Effect>,
) {
    use magnetite_entity::Vec3;
    let mut rng = magnetite_entity::entity_rng();
    let vel = if thrown {
        let (yaw, pitch) = (e.yaw * 0.017_453_292, e.pitch * 0.017_453_292);
        let (sy, cy, sp, cp) = (yaw.sin(), yaw.cos(), pitch.sin(), pitch.cos());
        let angle = rng.next_float() * std::f32::consts::TAU;
        let power = 0.02 * rng.next_float();
        Vec3::new(
            f64::from(-sy * cp * 0.3 + angle.cos() * power),
            f64::from(-sp * 0.3 + 0.1 + (rng.next_float() - rng.next_float()) * 0.1),
            f64::from(cy * cp * 0.3 + angle.sin() * power),
        )
    } else {
        let f = rng.next_float() * 0.5;
        let angle = rng.next_float() * std::f32::consts::TAU;
        Vec3::new(-f64::from(angle.sin() * f), 0.2, f64::from(angle.cos() * f))
    };
    let pos = Vec3::new(e.pos.x, e.pos.y + e.eye_height() - 0.3, e.pos.z);
    let mut item = magnetite_entity::new_item(0, pos, stack, Some(vel), 40, rng);
    if thrown && let magnetite_entity::Body::Item(d) = &mut item.body {
        d.thrower = Some(e.uuid);
    }
    fx.push(magnetite_entity::Effect::Spawn(Box::new(item)));
}

fn give_stack(ctx: &mut PlayerCtx<'_, '_, '_>, mut s: ItemStack) {
    let Some(p) = ctx.player.player_mut() else {
        return;
    };
    let changed = p.inventory.add(&mut s, p.creative);
    let mut mirror = p.host.inventory.lock();
    for slot in changed {
        mirror[slot] = p.inventory.slots[slot].clone();
        p.link.send(&SetPlayerInventory {
            slot: slot as i32,
            item: p.inventory.slots[slot].clone(),
        });
    }
    drop(mirror);
    if !s.is_empty() {
        drop_stack(ctx.player, s, false, &mut ctx.out.effects);
    }
}

fn apply_events(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    menu: &mut Menu,
    pos: Option<[i32; 3]>,
    merchant: i32,
) {
    let events = std::mem::take(&mut menu.events);
    for ev in events {
        match ev {
            Event::Drop(s) => drop_stack(ctx.player, s, false, &mut ctx.out.effects),
            Event::Throw(s) => drop_stack(ctx.player, s, true, &mut ctx.out.effects),
            Event::Give(s) => give_stack(ctx, s),
            Event::Xp(f) => {
                let whole = f.floor() as i32;
                let frac = f - whole as f32;
                let extra = i32::from(frac > 0.0 && with_level(ctx, |l| l.next_float()) < frac);
                crate::survival::xp::give_experience_points(
                    ctx.player,
                    whole + extra,
                    ctx.shared.tick,
                    &mut ctx.out.effects,
                );
            }
            Event::XpSpread(base) => {
                let extra = with_level(ctx, |l| l.next_int(base.max(1)));
                crate::survival::xp::give_experience_points(
                    ctx.player,
                    base + extra,
                    ctx.shared.tick,
                    &mut ctx.out.effects,
                );
            }
            Event::Levels(n) => {
                crate::survival::xp::give_levels(
                    ctx.player,
                    n,
                    ctx.shared.tick,
                    &mut ctx.out.effects,
                );
            }
            Event::Sound(name, v, p) => {
                let at = pos.map_or_else(
                    || [ctx.player.pos.x, ctx.player.pos.y + 1.3, ctx.player.pos.z],
                    |p| {
                        [
                            f64::from(p[0]) + 0.5,
                            f64::from(p[1]) + 0.5,
                            f64::from(p[2]) + 0.5,
                        ]
                    },
                );
                with_level(ctx, |l| l.sound(at, name, v, p));
            }
            Event::Crafted(id, n) => {
                if let Some(r) = inv::recipes().get(&id) {
                    crate::stats::item(ctx.player, crate::stats::Kind::Crafted, r.result.item, n);
                }
                crate::advancements::fire(ctx.player, "minecraft:recipe_crafted", || {
                    vec![("recipe_id", crate::advancements::Arg::Str(id.clone()))]
                });
            }
            Event::Unlock(_) => {}
            Event::AnvilUsed => {
                if let Some(p) = pos {
                    anvil_used(ctx, p);
                }
            }
            Event::Trade(i) => {
                crate::stats::custom(ctx.player, "minecraft:traded_with_villager", 1);
                crate::advancements::fire(ctx.player, "minecraft:villager_trade", Vec::new);
                let xp = menu.x.offers.get(i).map_or(0, |o| o.xp);
                if let Some(s) = sim(ctx) {
                    let fix = s.menus.trade_fix.take().filter(|f| f.offer == i);
                    let fixed = fix
                        .as_ref()
                        .and_then(|_| menu.x.offers.get(i).map(|o| (o.max_uses, o.result.clone())));
                    s.menus.trades.push(TradeDone {
                        merchant,
                        offer: i,
                        xp,
                        count_use: fix.as_ref().is_none_or(|f| f.count_use),
                        reward: fix.as_ref().is_none_or(|f| f.reward),
                        fixed,
                    });
                }
                if let Some(s) = sim(ctx) {
                    s.link.send(&MerchantOffers {
                        container_id: menu.id,
                        offers: menu.x.offers.clone(),
                        level: menu.x.merchant_level,
                        xp: menu.x.merchant_xp,
                        show_progress: true,
                        can_restock: true,
                    });
                }
            }
            Event::Enchanted(_) => {
                crate::stats::custom(ctx.player, "minecraft:enchant_item", 1);
                crate::advancements::fire(ctx.player, "minecraft:enchanted_item", Vec::new);
                if let Some(s) = sim(ctx) {
                    s.menus.enchant_seed = with_level_seed(s);
                    menu.x.seed = s.menus.enchant_seed;
                }
            }
            Event::Beacon(..) => {
                if let Some(p) = pos {
                    let levels = with_level(ctx, |l| {
                        l.block_entity(p)
                            .and_then(|b| b.data.get("Levels"))
                            .and_then(Tag::as_i64)
                            .unwrap_or(0)
                    });
                    crate::advancements::fire(ctx.player, "minecraft:construct_beacon", || {
                        vec![("level", crate::advancements::Arg::Num(levels as f64))]
                    });
                }
            }
            Event::CrafterSlot => {}
            Event::TradeResult(offer, result) => {
                crate::menu_events::trade_result(ctx.id, menu, offer, &result);
            }
            Event::Brewed(p) => {
                crate::advancements::fire(ctx.player, "minecraft:brewed_potion", || {
                    let name = magnetite_data::registries::POTION.name(p as u32);
                    vec![(
                        "potion",
                        crate::advancements::Arg::Str(name.unwrap_or("minecraft:water").to_owned()),
                    )]
                });
            }
        }
    }
    // Reload the inventory after gives so the menu knows what the client has.
    if let Some(s) = sim(ctx) {
        menu.reload_inv(&s.inventory.slots);
    }
}

fn with_level_seed(s: &PlayerSim) -> i32 {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as i64);
    ((t ^ i64::from(s.menus.enchant_seed).wrapping_mul(0x9E37_79B9)) >> 7) as i32
}

fn anvil_used(ctx: &mut PlayerCtx<'_, '_, '_>, pos: [i32; 3]) {
    let creative = ctx.player.player().is_some_and(|p| p.creative);
    with_level(ctx, |l| {
        let st = l.block(pos);
        if !creative && bs::name(st).ends_with("anvil") && l.next_float() < 0.12 {
            let name = bs::name(st);
            let next = match name {
                "minecraft:anvil" => Some("minecraft:chipped_anvil"),
                "minecraft:chipped_anvil" => Some("minecraft:damaged_anvil"),
                _ => None,
            };
            match next {
                Some(n) => {
                    let ns = bs::copy_props(st, bs::default_of(n));
                    magnetite_block::set_block(l, pos, ns, flags::CLIENTS);
                    l.level_event(1030, pos, 0);
                }
                None => {
                    magnetite_block::set_block(l, pos, 0, flags::ALL);
                    l.level_event(1029, pos, 0);
                }
            }
        } else {
            l.level_event(1030, pos, 0);
        }
    });
}

// Recipe book

fn unlock_recipes(ctx: &mut PlayerCtx<'_, '_, '_>, ids: &[usize], replace: bool) {
    let Some(s) = sim(ctx) else { return };
    let mut entries = Vec::new();
    for &i in ids {
        let Some(r) = inv::recipes().all.get(i) else {
            continue;
        };
        if !s.menus.known.insert(r.display_id) && !replace {
            continue;
        }
        if let Some(d) = inv::display(r) {
            entries.push(RecipeBookAddEntry {
                contents: d,
                flags: u8::from(!replace),
            });
        }
    }
    if !entries.is_empty() || replace {
        s.link.send(&RecipeBookAdd { entries, replace });
    }
}

/// Sends the recipe list again.
pub(crate) fn send_recipes(link: &magnetite_net::Link) {
    link.send_raw(recipes_packet());
}

// The recipe list is the same for every player, so it is built once per recipe reload.
fn recipes_packet() -> std::sync::Arc<Vec<u8>> {
    static PACKET: parking_lot::Mutex<Option<(u64, std::sync::Arc<Vec<u8>>)>> =
        parking_lot::Mutex::new(None);
    let generation = inv::recipes_generation();
    let mut p = PACKET.lock();
    match &*p {
        Some((g, b)) if *g == generation => b.clone(),
        _ => {
            let b = build_recipes_packet();
            *p = Some((generation, b.clone()));
            b
        }
    }
}

fn build_recipes_packet() -> std::sync::Arc<Vec<u8>> {
    let r = inv::recipes();
    let mut m: std::collections::BTreeMap<&str, Vec<i32>> = std::collections::BTreeMap::new();
    for key in [
        "smithing_base",
        "smithing_template",
        "smithing_addition",
        "furnace_input",
        "blast_furnace_input",
        "smoker_input",
        "campfire_input",
    ] {
        m.entry(key).or_default();
    }
    for x in &r.all {
        match &x.kind {
            inv::recipe::Kind::Cooking {
                station,
                ingredient,
                ..
            } => {
                let key = match station {
                    inv::Cook::Smelting => "furnace_input",
                    inv::Cook::Blasting => "blast_furnace_input",
                    inv::Cook::Smoking => "smoker_input",
                    inv::Cook::Campfire => "campfire_input",
                };
                m.entry(key).or_default().extend(&ingredient.ids);
            }
            inv::recipe::Kind::SmithTransform {
                template,
                base,
                addition,
            }
            | inv::recipe::Kind::SmithTrim {
                template,
                base,
                addition,
                ..
            } => {
                m.entry("smithing_base").or_default().extend(&base.ids);
                m.entry("smithing_template")
                    .or_default()
                    .extend(&template.ids);
                m.entry("smithing_addition")
                    .or_default()
                    .extend(&addition.ids);
            }
            _ => {}
        }
    }
    let mut sets: Vec<(String, Vec<VarInt>)> = m
        .into_iter()
        .map(|(k, mut v)| {
            v.sort_unstable();
            v.dedup();
            (
                format!("minecraft:{k}"),
                v.into_iter().map(VarInt).collect(),
            )
        })
        .collect();
    let mut brew_in: Vec<i32> = r
        .brewing
        .iter()
        .flat_map(|b| b.input.ids.iter().copied())
        .collect();
    brew_in.sort_unstable();
    brew_in.dedup();
    let mut brew_re: Vec<i32> = r
        .brewing
        .iter()
        .flat_map(|b| b.reagent.ids.iter().copied())
        .collect();
    brew_re.sort_unstable();
    brew_re.dedup();
    sets.push((
        "minecraft:brewing_input".to_owned(),
        brew_in.into_iter().map(VarInt).collect(),
    ));
    sets.push((
        "minecraft:brewing_reagent".to_owned(),
        brew_re.into_iter().map(VarInt).collect(),
    ));
    let stonecutter = r
        .stonecutting
        .iter()
        .filter_map(|&i| {
            let rec = &r.all[i];
            let d = inv::display(rec)?;
            match d.display {
                magnetite_protocol::types::recipe::RecipeDisplay::Stonecutter {
                    result, ..
                } => {
                    let ing = rec.ingredients().first().copied()?;
                    Some(StonecutterOption {
                        input: match &ing.tag {
                            Some(t) => {
                                magnetite_protocol::types::recipe::ItemHolderSet::Tag(t.clone())
                            }
                            None => magnetite_protocol::types::recipe::ItemHolderSet::Items(
                                ing.ids.clone(),
                            ),
                        },
                        display: result,
                    })
                }
                _ => None,
            }
        })
        .collect();
    std::sync::Arc::new(
        UpdateRecipes {
            item_sets: sets,
            stonecutter,
        }
        .to_bytes(),
    )
}

fn send_init(ctx: &mut PlayerCtx<'_, '_, '_>) {
    let Some(s) = sim(ctx) else { return };
    s.link.send_raw(recipes_packet());
    let st = s.menus.settings;
    let book = |i: usize| magnetite_protocol::types::recipe::RecipeBookTypeSettings {
        open: st[i].0,
        filtering: st[i].1,
    };
    s.link.send(&RecipeBookSettings {
        settings: magnetite_protocol::types::recipe::RecipeBookSettings {
            crafting: book(0),
            furnace: book(1),
            blast_furnace: book(2),
            smoker: book(3),
        },
    });
    s.menus.sent_init = true;
    let mut base = std::mem::replace(base_menu(&mut s.menus), inv::inventory_menu(0));
    base.inv = s.inventory.slots.clone();
    base.broadcast_full();
    send_out(s, &mut base);
    s.menus.base = Some(base);
    let known: Vec<usize> = s.menus.known.iter().map(|&i| i as usize).collect();
    s.menus.known.clear();
    unlock_recipes(ctx, &known, true);
}

// Packets

/// Handles container, recipe and trade packets.
pub(crate) fn packet(ctx: &mut PlayerCtx<'_, '_, '_>, id: i32, body: &[u8]) {
    let mut r = body;
    match id {
        sb::CONTAINER_CLICK => {
            if let Ok(p) = ContainerClick::decode(&mut r) {
                click(ctx, p);
            }
        }
        sb::CONTAINER_CLOSE => {
            if let Ok(p) = ContainerCloseIn::decode(&mut r) {
                close(ctx, p.container_id);
            }
        }
        sb::CONTAINER_BUTTON_CLICK => {
            if let Ok(p) = ContainerButtonClick::decode(&mut r) {
                let (id, pos) = (ctx.id, open_pos(ctx));
                interact(ctx, p.container_id, |m| {
                    if m.kind == Kind::Enchanting && crate::player_events::enchant_listening() {
                        crate::menu_events::enchant_click(id, pos, m, p.button_id);
                    } else {
                        m.button(p.button_id);
                    }
                });
            }
        }
        sb::CONTAINER_SLOT_STATE_CHANGED => {
            if let Ok(p) = ContainerSlotStateChanged::decode(&mut r) {
                interact(ctx, p.container_id, |m| {
                    m.slot_state(p.slot_id, p.new_state)
                });
            }
        }
        sb::RENAME_ITEM => {
            if let Ok(p) = RenameItem::decode(&mut r) {
                let cid = open_id(ctx);
                interact(ctx, cid, |m| inv::anvil_rename(m, &p.name));
            }
        }
        sb::SELECT_TRADE => {
            if let Ok(p) = SelectTrade::decode(&mut r) {
                let cid = open_id(ctx);
                interact(ctx, cid, |m| {
                    if m.kind == Kind::Merchant {
                        inv::merchant_select(m, p.item);
                    }
                });
            }
        }
        sb::SET_BEACON => {
            if let Ok(p) = SetBeacon::decode(&mut r) {
                set_beacon(ctx, p);
            }
        }
        sb::PLACE_RECIPE => {
            if let Ok(p) = PlaceRecipe::decode(&mut r) {
                place_recipe(ctx, p);
            }
        }
        sb::RECIPE_BOOK_CHANGE_SETTINGS => {
            if let Ok(p) = RecipeBookChangeSettings::decode(&mut r)
                && let Some(s) = sim(ctx)
                && let Some(e) = s.menus.settings.get_mut(p.book_type.clamp(0, 3) as usize)
            {
                *e = (p.open, p.filtering);
            }
        }
        sb::RECIPE_BOOK_SEEN_RECIPE => {
            let _ = RecipeBookSeenRecipe::decode(&mut r);
        }
        sb::EDIT_BOOK => {
            if let Ok(p) = EditBook::decode(&mut r) {
                edit_book(ctx, p);
            }
        }
        _ => {}
    }
}

// Block of the open menu, none for menus without one.
fn open_pos(ctx: &mut PlayerCtx<'_, '_, '_>) -> Option<[i32; 3]> {
    sim(ctx).and_then(|s| s.menus.open.as_ref().and_then(|o| o.pos))
}

fn open_id(ctx: &mut PlayerCtx<'_, '_, '_>) -> i32 {
    sim(ctx)
        .and_then(|s| s.menus.open.as_ref().map(|o| o.menu.id))
        .unwrap_or(0)
}

/// Runs a change on a menu with the inventory and block entity synced around it.
fn interact(ctx: &mut PlayerCtx<'_, '_, '_>, container_id: i32, f: impl FnOnce(&mut Menu)) {
    let Some(s) = sim(ctx) else { return };
    let mut open = if container_id == 0 {
        let menu = std::mem::replace(base_menu(&mut s.menus), inv::inventory_menu(0));
        Open {
            menu,
            backing: Backing::None,
            pos: None,
            merchant: 0,
            dim: String::new(),
        }
    } else if s
        .menus
        .open
        .as_ref()
        .is_some_and(|o| o.menu.id == container_id)
    {
        s.menus.open.take().expect("checked")
    } else {
        return;
    };
    sync_in(ctx, &mut open);
    let inputs = crate::menu_events::inputs(&open.menu);
    f(&mut open.menu);
    crate::menu_events::prepare(ctx.id, open.pos, &mut open.menu, inputs);
    if let Some(maps) = sim(ctx).map(|s| s.maps.clone()) {
        crate::maps::post_process_menu(&maps, &mut open.menu, [ctx.player.pos.x, ctx.player.pos.z]);
    }
    sync_out(ctx, &mut open);
    open.menu.broadcast_changes();
    if let Some(s) = sim(ctx) {
        send_out(s, &mut open.menu);
        if container_id == 0 {
            s.menus.base = Some(open.menu);
        } else {
            s.menus.open = Some(open);
        }
    }
}

fn click(ctx: &mut PlayerCtx<'_, '_, '_>, p: ContainerClick) {
    let player_id = ctx.id;
    let Some(s) = sim(ctx) else { return };
    if s.game_mode == magnetite_command::GameMode::Spectator {
        return;
    }
    // Native plugin event first, the Java InventoryClickEvent call goes after it.
    if let Some(n) = crate::native_plugins::current()
        && n.inventory_click(
            player_id,
            p.container_id,
            i32::from(p.slot),
            i32::from(p.button),
            p.input,
        )
        .cancelled
    {
        return;
    }
    let cid = p.container_id;
    let valid = if cid == 0 {
        true
    } else {
        s.menus.open.as_ref().is_some_and(|o| o.menu.id == cid)
    };
    if !valid {
        return;
    }
    interact_click(ctx, cid, p);
}

/// Click input of a drag over slots.
const DRAG: i32 = 5;

fn interact_click(ctx: &mut PlayerCtx<'_, '_, '_>, cid: i32, p: ContainerClick) {
    let Some(s) = sim(ctx) else { return };
    let mut open = if cid == 0 {
        let menu = std::mem::replace(base_menu(&mut s.menus), inv::inventory_menu(0));
        Open {
            menu,
            backing: Backing::None,
            pos: None,
            merchant: 0,
            dim: String::new(),
        }
    } else {
        s.menus.open.take().expect("checked")
    };
    sync_in(ctx, &mut open);
    // Only the inventory menu has the worn slots, which play the equip sound when filled.
    let worn = (cid == 0).then(|| crate::player_equip::worn(ctx.player));
    let mut full = p.state_id != open.menu.state_id;
    let plugin = cid != 0 && sim(ctx).is_some_and(|s| s.menus.plugin == Some(cid));
    let crafting = matches!(open.menu.kind, Kind::Inventory | Kind::Crafting);
    let mut dragged = None;
    let mut veto = if p.input == DRAG {
        let drag = open.menu.ending_drag(i32::from(p.button));
        match drag.map(|d| crate::plugin_events::menu_drag(ctx.id, plugin, &open.menu, &d)) {
            Some(Ok(carried)) => {
                dragged = carried;
                false
            }
            Some(Err(())) => {
                open.menu.cancel_drag();
                true
            }
            None => false,
        }
    } else {
        crate::plugin_events::menu_click(
            ctx.id,
            plugin,
            &open.menu,
            i32::from(p.slot),
            i32::from(p.button),
            p.input,
        )
    };
    if !veto && crafting && p.slot == 0 && !open.menu.get(0).is_empty() {
        veto = crate::plugin_events::craft(
            ctx.id,
            &open.menu,
            i32::from(p.slot),
            i32::from(p.button),
            p.input,
        );
    }
    // A trade listener may refuse the take or change the offer before it happens.
    let mut trade = None;
    if !veto {
        match crate::menu_events::trade_click(
            ctx.id,
            open.merchant,
            &mut open.menu,
            i32::from(p.slot),
            p.input,
        ) {
            Ok(fix) => trade = fix,
            Err(()) => {
                veto = true;
                if let Some(s) = sim(ctx) {
                    s.link.send(&MerchantOffers {
                        container_id: open.menu.id,
                        offers: open.menu.x.offers.clone(),
                        level: open.menu.x.merchant_level,
                        xp: open.menu.x.merchant_xp,
                        show_progress: true,
                        can_restock: true,
                    });
                }
            }
        }
    }
    if veto {
        full = true;
    } else if open.menu.is_valid_slot(i32::from(p.slot)) {
        let grid_before = crafting.then(|| open.menu.own.clone());
        let inputs = crate::menu_events::inputs(&open.menu);
        open.menu
            .click(i32::from(p.slot), i32::from(p.button), p.input);
        if let Some(carried) = dragged {
            open.menu.carried = carried;
            full = true;
        }
        if let Some(before) = grid_before
            && before[1..] != open.menu.own[1..]
            && let Some(result) = crate::plugin_events::prepare_craft(ctx.id, &open.menu)
        {
            open.menu.put(0, result);
        }
        if let Some(fix) = trade
            && crate::menu_events::trade_taken(&mut open.menu, &fix)
            && let Some(s) = sim(ctx)
        {
            s.menus.trade_fix = Some(fix);
        }
        crate::menu_events::prepare(ctx.id, open.pos, &mut open.menu, inputs);
    }
    open.menu.set_remote(&p.changed_slots, &p.carried);
    if let Some(maps) = sim(ctx).map(|s| s.maps.clone()) {
        crate::maps::post_process_menu(&maps, &mut open.menu, [ctx.player.pos.x, ctx.player.pos.z]);
    }
    sync_out(ctx, &mut open);
    for (slot, old) in crate::player_equip::WORN.iter().zip(worn.iter().flatten()) {
        let seed = ctx.shared.tick as i64;
        let sound = crate::player_equip::equip_sound(ctx.player, *slot, old, seed);
        ctx.out.effects.extend(sound);
    }
    if full {
        open.menu.broadcast_full();
    } else {
        open.menu.broadcast_changes();
    }
    if let Some(s) = sim(ctx) {
        send_out(s, &mut open.menu);
        if cid == 0 {
            s.menus.base = Some(open.menu);
        } else {
            s.menus.open = Some(open);
        }
    }
}

fn close(ctx: &mut PlayerCtx<'_, '_, '_>, cid: i32) {
    if cid == 0 {
        interact(ctx, 0, |m| m.removed());
        return;
    }
    if sim(ctx).is_some_and(|s| s.menus.open.as_ref().is_some_and(|o| o.menu.id == cid)) {
        close_open(ctx, false, CloseReason::Player as i32);
    }
}

fn set_beacon(ctx: &mut PlayerCtx<'_, '_, '_>, p: SetBeacon) {
    let cid = open_id(ctx);
    let Some(pos) = sim(ctx).and_then(|s| s.menus.open.as_ref().and_then(|o| o.pos)) else {
        return;
    };
    interact(ctx, cid, |m| {
        if m.kind != Kind::Beacon || !stack::in_tag(m.own[0].item, "minecraft:beacon_payment_items")
        {
            return;
        }
        let levels = m.x.levels;
        let name = |v: &Option<VarInt>| {
            v.and_then(|x| magnetite_data::registries::MOB_EFFECT.name(x.0 as u32))
        };
        let tier1 = ["minecraft:speed", "minecraft:haste"];
        let tier2 = ["minecraft:resistance", "minecraft:jump_boost"];
        let tier3 = ["minecraft:strength"];
        let ok_primary = |n: Option<&str>| match n {
            None => true,
            Some(n) => {
                (levels >= 1 && tier1.contains(&n))
                    || (levels >= 2 && tier2.contains(&n))
                    || (levels >= 3 && tier3.contains(&n))
            }
        };
        let (a, b) = (name(&p.primary), name(&p.secondary));
        let ok_secondary = match b {
            None => true,
            Some(n) => levels >= 4 && (n == "minecraft:regeneration" || Some(n) == a),
        };
        if levels < 1 || !ok_primary(a) || !ok_secondary {
            return;
        }
        let mut pay = m.own[0].clone();
        pay.count -= 1;
        m.own[0] = if pay.count <= 0 {
            ItemStack::empty()
        } else {
            pay
        };
        m.x.primary = p.primary.map_or(0, |v| v.0 + 1);
        m.x.secondary = p.secondary.map_or(0, |v| v.0 + 1);
        m.events.push(Event::Beacon(m.x.primary, m.x.secondary));
    });
    let effects = sim(ctx).and_then(|s| {
        s.menus
            .open
            .as_ref()
            .map(|o| (o.menu.x.primary, o.menu.x.secondary))
    });
    if let Some((a, b)) = effects {
        with_level(ctx, |l| {
            if let Some(be) = l.block_entity_mut(pos) {
                let nm = |v: i32| {
                    (v > 0)
                        .then(|| magnetite_data::registries::MOB_EFFECT.name((v - 1) as u32))
                        .flatten()
                };
                match nm(a) {
                    Some(n) => be
                        .data
                        .insert("primary_effect".into(), Tag::String(n.into())),
                    None => be.data.shift_remove("primary_effect"),
                };
                match nm(b) {
                    Some(n) => be
                        .data
                        .insert("secondary_effect".into(), Tag::String(n.into())),
                    None => be.data.shift_remove("secondary_effect"),
                };
            }
        });
    }
    close_open(ctx, true, CloseReason::Player as i32);
}

fn place_recipe(ctx: &mut PlayerCtx<'_, '_, '_>, p: PlaceRecipe) {
    let known = sim(ctx).is_some_and(|s| s.menus.known.contains(&p.recipe));
    let Some(r) = inv::recipes().by_display(p.recipe) else {
        return;
    };
    if !known
        || !matches!(
            r.kind,
            inv::recipe::Kind::Shaped(_) | inv::recipe::Kind::Shapeless(_)
        )
    {
        return;
    }
    let r = r.clone();
    let mut missing = false;
    interact(ctx, p.container_id, |m| {
        if !matches!(m.kind, Kind::Inventory | Kind::Crafting) {
            return;
        }
        let grid: Vec<usize> = m
            .slots
            .iter()
            .enumerate()
            .filter(|(_, s)| s.role == inv::Role::Input)
            .map(|(i, _)| i)
            .collect();
        let w = if m.kind == Kind::Inventory { 2 } else { 3 };
        // Clear the grid back into the inventory first.
        for &g in &grid {
            let s = m.get(g).clone();
            if !s.is_empty() {
                m.put(g, ItemStack::empty());
                m.events.push(Event::Give(s));
            }
        }
        let wants: Vec<(usize, &inv::Ingredient)> = match &r.kind {
            inv::recipe::Kind::Shaped(sh) => {
                if sh.w > w || sh.h > grid.len() / w {
                    missing = true;
                    return;
                }
                (0..sh.h)
                    .flat_map(|y| (0..sh.w).map(move |x| (x, y)))
                    .filter_map(|(x, y)| {
                        sh.cells[y * sh.w + x]
                            .as_ref()
                            .map(|i| (grid[y * w + x], i))
                    })
                    .collect()
            }
            inv::recipe::Kind::Shapeless(v) => {
                if v.len() > grid.len() {
                    missing = true;
                    return;
                }
                v.iter()
                    .enumerate()
                    .map(|(i, ing)| (grid[i], ing))
                    .collect()
            }
            _ => return,
        };
        let mut times = if p.use_max_items { 64 } else { 1 };
        let mut pick: Vec<(usize, usize)> = Vec::new();
        let mut taken: HashMap<usize, i32> = HashMap::new();
        for (slot, ing) in &wants {
            let found = (0..36usize).chain(std::iter::once(40)).find(|&k| {
                let used = taken.get(&k).copied().unwrap_or(0);
                ing.test(&m.inv[k]) && m.inv[k].count > used
            });
            match found {
                Some(k) => {
                    *taken.entry(k).or_insert(0) += 1;
                    pick.push((*slot, k));
                }
                None => {
                    missing = true;
                    return;
                }
            }
        }
        if p.use_max_items {
            for (_, k) in &pick {
                times = times.min(m.inv[*k].count);
            }
            times = times.min(stack::max_stack(&m.inv[pick[0].1])).max(1);
        }
        let mut count_per_inv: HashMap<usize, i32> = HashMap::new();
        for (_, k) in &pick {
            *count_per_inv.entry(*k).or_insert(0) += 1;
        }
        let times = count_per_inv
            .iter()
            .map(|(k, n)| m.inv[*k].count / n)
            .min()
            .unwrap_or(1)
            .min(times)
            .max(1);
        for (slot, k) in pick {
            let one = stack::with_count(&m.inv[k], times);
            m.inv[k].count -= times;
            if m.inv[k].count <= 0 {
                m.inv[k] = ItemStack::empty();
            }
            m.put(slot, one);
        }
    });
    if missing
        && let Some(d) = inv::display(&r)
        && let Some(s) = sim(ctx)
    {
        s.link.send(&PlaceGhostRecipe {
            container_id: p.container_id,
            display: d.display,
        });
    }
}

fn edit_book(ctx: &mut PlayerCtx<'_, '_, '_>, p: EditBook) {
    let pid = ctx.id;
    let Some(s) = sim(ctx) else { return };
    // Only a hotbar slot or the off hand holds the book.
    let slot = p.slot as usize;
    if !(slot < 9 || slot == 40) || slot >= s.inventory.slots.len() {
        return;
    }
    let cur = s.inventory.slots[slot].clone();
    if !stack::is(&cur, "minecraft:writable_book") {
        return;
    }
    let name = s.host.link.profile.name.clone();
    let mut book = crate::player_events::BookVerdict {
        signing: p.title.is_some(),
        title: p
            .title
            .map(|t| t.chars().take(32).collect())
            .unwrap_or_default(),
        author: name,
        pages: p
            .pages
            .into_iter()
            .take(100)
            .map(|t| t.chars().take(1024).collect())
            .collect(),
    };
    // Paper asks the edit book event with the old and new pages, a cancel sends the slot again.
    if crate::player_events::edit_book_listening() {
        let old: Vec<String> = match stack::component(&cur, "writable_book_content") {
            Some(ComponentValue::WritableBook(pages)) => {
                pages.iter().map(|f| f.raw.clone()).collect()
            }
            _ => Vec::new(),
        };
        match crate::player_events::edit_book(pid, slot as i32, &old, book) {
            Some(b) => book = b,
            None => {
                s.link.send(&SetPlayerInventory {
                    slot: slot as i32,
                    item: cur,
                });
                return;
            }
        }
    }
    let mut out = cur;
    let pages = book
        .pages
        .into_iter()
        .map(|raw| Filterable {
            raw,
            filtered: None,
        })
        .collect::<Vec<_>>();
    if book.signing {
        let content = WrittenBookContent {
            title: Filterable {
                raw: book.title,
                filtered: None,
            },
            author: book.author,
            generation: 0,
            pages: pages
                .into_iter()
                .map(|f| Filterable {
                    raw: Component::text(f.raw),
                    filtered: None,
                })
                .collect(),
            resolved: false,
        };
        out = ItemStack::new(stack::item_id("minecraft:written_book"), 1);
        stack::set_component(
            &mut out,
            "written_book_content",
            ComponentValue::WrittenBook(content),
        );
    } else {
        stack::set_component(
            &mut out,
            "writable_book_content",
            ComponentValue::WritableBook(pages),
        );
    }
    s.inventory.slots[slot] = out.clone();
    s.host.inventory.lock()[slot] = out.clone();
    s.link.send(&SetPlayerInventory {
        slot: slot as i32,
        item: out,
    });
}

/// Per tick work for one player, called after the player packets.
pub(crate) fn tick_player(ctx: &mut PlayerCtx<'_, '_, '_>) {
    let Some(s) = sim(ctx) else { return };
    s.menus.ticks += 1;
    let ticks = s.menus.ticks;
    let ops = std::mem::take(&mut s.menus.plugin_ops);
    for (op, data) in ops {
        plugin_op(ctx, op, &data);
    }
    let Some(s) = sim(ctx) else { return };
    if !s.menus.sent_init {
        send_init(ctx);
    }
    if crate::survival::is_dead(ctx.player) {
        close_open(ctx, true, CloseReason::Death as i32);
    }
    apply_pulses(ctx);
    let last = sim(ctx).map_or(0, |s| s.menus.last_conduit);
    let seen = crate::conduit::power_player(ctx, last);
    let Some(s) = sim(ctx) else { return };
    s.menus.last_conduit = seen;
    let Some(mut open) = s.menus.open.take() else {
        return;
    };
    // Close when too far away or when the block is gone.
    let pos = ctx.player.pos;
    let mut keep = true;
    if let Some(p) = open.pos {
        let d2 = (pos.x - f64::from(p[0]) - 0.5).powi(2)
            + (pos.y - f64::from(p[1]) - 0.5).powi(2)
            + (pos.z - f64::from(p[2]) - 0.5).powi(2);
        let alive = with_level(ctx, |l| {
            if matches!(open.backing, Backing::Lectern(_)) {
                return l
                    .block_entity(p)
                    .is_some_and(|be| be.data.contains_key("Book"));
            }
            l.block_entity(p).is_some()
                || !matches!(
                    open.backing,
                    Backing::Chest(_)
                        | Backing::Furnace(..)
                        | Backing::Brewing(_)
                        | Backing::Crafter(_)
                )
        });
        keep = d2 <= 64.0 && alive;
    }
    if let (Kind::Mount(cols), Backing::Entity(eid)) = (open.menu.kind, &open.backing) {
        keep = crate::mount_menu::still_valid(ctx, *eid, cols);
    }
    if open.menu.kind == Kind::Merchant && open.merchant != 0 {
        keep = crate::villager_life::still_trading(ctx, open.merchant);
    }
    if !keep {
        if let Some(s) = sim(ctx) {
            s.menus.open = Some(open);
        }
        close_open(ctx, true, CloseReason::CantUse as i32);
        return;
    }
    let reload = match open.backing {
        // The jukebox menu follows the playlist every tick like its data slot.
        Backing::Chest(_) => ticks % 10 == 0 || open.menu.kind == Kind::Jukebox,
        Backing::None | Backing::Ender | Backing::Beacon(_) => false,
        Backing::Entity(_) => ticks % 4 == 0,
        _ => true,
    };
    if reload {
        sync_in(ctx, &mut open);
    } else if let Some(s) = sim(ctx) {
        open.menu.reload_inv(&s.inventory.slots);
    }
    open.menu.broadcast_changes();
    if let Some(s) = sim(ctx) {
        send_out(s, &mut open.menu);
        let block = backing_block(&open.backing);
        crate::plugin_menus::publish(&s.host, &open.menu, block, open.merchant);
        s.menus.open = Some(open);
    }
}

// Offers the burn and smelt of one furnace tick to plugins. True when the furnace was changed.
fn furnace_events(f: &mut Furnace, before: &Furnace, pos: [i32; 3], dim: u8) -> bool {
    use crate::plugin_events::{furnace_burn, furnace_smelt};
    let mut touched = false;
    if f.lit_time > before.lit_time {
        let mut fuel = before.items[1].clone();
        fuel.count = 1;
        match furnace_burn(dim, pos, &fuel, f.lit_total) {
            None => {
                *f = before.clone();
                return true;
            }
            Some(ticks) if ticks != f.lit_total => {
                f.lit_time = ticks;
                f.lit_total = ticks;
                touched = true;
            }
            Some(_) => {}
        }
    }
    let was = before.items[2].count.max(0);
    if f.items[2].count > was || (was == 0 && !f.items[2].is_empty()) {
        let mut source = before.items[0].clone();
        source.count = 1;
        let mut made = f.items[2].clone();
        made.count -= was;
        match furnace_smelt(dim, pos, &source, &made) {
            None => {
                f.items[0] = before.items[0].clone();
                f.items[2] = before.items[2].clone();
                f.cook = 0;
                f.used = before.used.clone();
                return true;
            }
            Some(result) if result != made => {
                let mut out = result;
                out.count += was;
                f.items[2] = out;
                touched = true;
            }
            Some(_) => {}
        }
    }
    touched
}

/// Ticks a container block entity such as a furnace or brewing stand.
pub(crate) fn tick_block_entity(level: &mut dyn Level, pos: [i32; 3], kind: &str) {
    init();
    match kind {
        "minecraft:furnace" | "minecraft:blast_furnace" | "minecraft:smoker" => {
            let k = match kind {
                "minecraft:furnace" => 0,
                "minecraft:blast_furnace" => 1,
                _ => 2,
            };
            let dim = crate::dimension::from_name(level.dimension()).unwrap_or(0);
            let Some(be) = level.block_entity_mut(pos) else {
                return;
            };
            let mut f = Furnace::load(&be.data);
            let before = crate::plugin_events::furnace_listening().then(|| f.clone());
            let progress = (f.lit_time, f.cook, f.cook_total);
            let mut t = f.tick(k);
            // The burn and cook counters live in the block entity, so every step is kept.
            t.changed |= progress != (f.lit_time, f.cook, f.cook_total);
            let mut touched = false;
            if let Some(before) = before {
                touched = furnace_events(&mut f, &before, pos, dim);
                if touched {
                    t.drops.clear();
                }
            }
            if t.changed || touched {
                f.save(&mut be.data);
            }
            for d in t.drops {
                level.spawn_item(
                    [
                        f64::from(pos[0]) + 0.5,
                        f64::from(pos[1]) + 1.0,
                        f64::from(pos[2]) + 0.5,
                    ],
                    d,
                );
            }
            if let Some(lit) = t.lit {
                let st = level.block(pos);
                if bs::has(st, "lit") {
                    let new = bs::with_flag(st, "lit", lit);
                    magnetite_block::set_block(level, pos, new, flags::ALL);
                }
            }
        }
        "minecraft:brewing_stand" => {
            let Some(be) = level.block_entity_mut(pos) else {
                return;
            };
            let mut b = Brewing::load(&be.data);
            let before = b.bottles();
            // The ingredient being brewed is kept in the data so it survives between ticks.
            b.ingredient = be
                .data
                .get("ingredient_item")
                .and_then(Tag::as_i64)
                .unwrap_or(0) as i32;
            let t = b.tick();
            if t.changed {
                b.save(&mut be.data);
                be.data
                    .insert("ingredient_item".into(), Tag::Int(b.ingredient));
            }
            let after = b.bottles();
            if t.finished {
                level.level_event(1035, pos, 0);
            }
            if before != after || t.finished {
                let mut st = level.block(pos);
                for (i, on) in after.iter().enumerate() {
                    st = bs::with_flag(st, &format!("has_bottle_{i}"), *on);
                }
                magnetite_block::set_block(level, pos, st, flags::CLIENTS);
            }
        }
        "minecraft:campfire" | "minecraft:soul_campfire" => {
            let lit = bs::flag(level.block(pos), "lit");
            let Some(be) = level.block_entity_mut(pos) else {
                return;
            };
            let mut fire = inv::furnace::Campfire::load(&be.data);
            let (done, changed) = fire.tick(lit);
            if changed || lit || fire.times.iter().any(|t| *t > 0) {
                fire.save(&mut be.data);
            }
            for d in done {
                level.spawn_item(
                    [
                        f64::from(pos[0]) + 0.5,
                        f64::from(pos[1]) + 0.7,
                        f64::from(pos[2]) + 0.5,
                    ],
                    d,
                );
            }
        }
        "minecraft:beacon" => tick_beacon(level, pos),
        _ => {}
    }
}

/// Writes ender chest items and the recipe book to vanilla player data.
pub(crate) fn save(player: &GameEntity, tag: &mut Compound) {
    let Some(p) = player.player() else { return };
    let mut c = Compound::new();
    write_items(&mut c, &p.menus.ender);
    if let Some(items) = c.shift_remove("Items") {
        tag.insert("EnderItems".into(), items);
    }
    // Body and saddle join the saved equipment.
    for (name, s) in ["body", "saddle"].iter().zip(&p.menus.worn_extra) {
        if s.is_empty() {
            continue;
        }
        if !matches!(tag.get("equipment"), Some(Tag::Compound(_))) {
            tag.insert("equipment".into(), Tag::Compound(Compound::new()));
        }
        if let Some(Tag::Compound(eq)) = tag.get_mut("equipment") {
            eq.insert(
                (*name).into(),
                Tag::Compound(magnetite_entity::item_to_nbt(s)),
            );
        }
    }
    let mut names: Vec<String> = p
        .menus
        .known
        .iter()
        .filter_map(|&i| inv::recipes().by_display(i).map(|r| r.id.clone()))
        .collect();
    names.sort();
    let mut book = Compound::new();
    book.insert(
        "recipes".into(),
        Tag::List(names.into_iter().map(Tag::String).collect()),
    );
    book.insert("toBeDisplayed".into(), Tag::List(Vec::new()));
    let flag = |i: usize, f: bool| {
        Tag::Byte(i8::from(if f {
            p.menus.settings[i].1
        } else {
            p.menus.settings[i].0
        }))
    };
    for (i, n) in ["", "furnace", "blastFurnace", "smoker"].iter().enumerate() {
        let (open, filter) = if i == 0 {
            ("isGuiOpen".to_owned(), "isFilteringCraftable".to_owned())
        } else {
            (
                format!("is{}GuiOpen", cap(n)),
                format!("is{}FilteringCraftable", cap(n)),
            )
        };
        book.insert(open, flag(i, false));
        book.insert(filter, flag(i, true));
    }
    tag.insert("recipeBook".into(), Tag::Compound(book));
}

fn cap(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| {
        f.to_uppercase().collect::<String>() + c.as_str()
    })
}

/// Reads ender chest items and the recipe book from vanilla player data.
pub(crate) fn load(player: &mut GameEntity, tag: &Compound) {
    let Some(p) = player.player_mut() else { return };
    let mut c = Compound::new();
    if let Some(items) = tag.get("EnderItems") {
        c.insert("Items".into(), items.clone());
    }
    p.menus.ender = read_items(&c, 27);
    if let Some(Tag::Compound(eq)) = tag.get("equipment") {
        for (i, name) in ["body", "saddle"].iter().enumerate() {
            p.menus.worn_extra[i] = eq
                .get(*name)
                .and_then(Tag::as_compound)
                .and_then(magnetite_entity::item_from_nbt)
                .unwrap_or_else(ItemStack::empty);
        }
    }
    p.menus.enchant_seed = tag.get("XpSeed").and_then(Tag::as_i64).unwrap_or(0) as i32;
    if let Some(Tag::Compound(book)) = tag.get("recipeBook") {
        if let Some(Tag::List(list)) = book.get("recipes") {
            for n in list.iter().filter_map(Tag::as_str) {
                if let Some(r) = inv::recipes().get(n) {
                    p.menus.known.insert(r.display_id);
                }
            }
        }
        for (i, n) in ["", "furnace", "blastFurnace", "smoker"].iter().enumerate() {
            let (open, filter) = if i == 0 {
                ("isGuiOpen".to_owned(), "isFilteringCraftable".to_owned())
            } else {
                (
                    format!("is{}GuiOpen", cap(n)),
                    format!("is{}FilteringCraftable", cap(n)),
                )
            };
            let get = |k: &str| book.get(k).and_then(Tag::as_i64).unwrap_or(0) != 0;
            p.menus.settings[i] = (get(&open), get(&filter));
        }
    }
}

/// Adds a stack to a player inventory, returning what did not fit.
pub(crate) fn give(player: &mut GameEntity, mut s: ItemStack) -> ItemStack {
    let Some(p) = player.player_mut() else {
        return s;
    };
    let changed = p.inventory.add(&mut s, p.creative);
    let mut mirror = p.host.inventory.lock();
    for slot in changed {
        mirror[slot] = p.inventory.slots[slot].clone();
        p.link.send(&SetPlayerInventory {
            slot: slot as i32,
            item: p.inventory.slots[slot].clone(),
        });
    }
    s
}

/// Unlocks or locks recipes for a player, returning how many changed.
pub(crate) fn set_recipes(player: &mut GameEntity, unlock: bool, names: &[String]) -> i32 {
    let pid = player.id;
    let Some(p) = player.player_mut() else {
        return 0;
    };
    let all = inv::recipes();
    let ids: Vec<usize> = if names.is_empty() {
        (0..all.all.len()).collect()
    } else {
        names
            .iter()
            .filter_map(|n| all.get(n).map(|r| r.display_id as usize))
            .collect()
    };
    let mut n = 0;
    let mut add = Vec::new();
    let mut remove = Vec::new();
    let mut unlocked: Vec<String> = Vec::new();
    for i in ids {
        let Some(r) = all.all.get(i) else { continue };
        let Some(d) = inv::display(r) else { continue };
        if unlock && !p.menus.known.contains(&r.display_id) {
            // Paper asks the discover event first, which may hide the toast or refuse the recipe.
            let flags = match crate::player_events::recipe_discover(pid, &r.id) {
                None => continue,
                Some(true) => 3,
                Some(false) => 2,
            };
            p.menus.known.insert(r.display_id);
            add.push(RecipeBookAddEntry { contents: d, flags });
            unlocked.push(r.id.clone());
            n += 1;
        } else if !unlock && p.menus.known.remove(&r.display_id) {
            remove.push(VarInt(r.display_id));
            n += 1;
        }
    }
    if !add.is_empty() {
        p.link.send(&RecipeBookAdd {
            entries: add,
            replace: false,
        });
    }
    if !remove.is_empty() {
        p.link
            .send(&magnetite_protocol::packets::play::RecipeBookRemove { recipes: remove });
    }
    for id in unlocked {
        crate::advancements::fire(player, "minecraft:recipe_unlocked", || {
            vec![("recipes", crate::advancements::Arg::Str(id))]
        });
    }
    n
}

/// Known recipe ids of a player, kept by name across a recipe reload.
pub(crate) fn known_recipe_ids(player: &GameEntity) -> Vec<String> {
    known_recipe_ids_in(player, inv::recipes())
}

/// Known recipe ids of a player, read against the recipe list the player got.
pub(crate) fn known_recipe_ids_in(player: &GameEntity, all: &inv::Recipes) -> Vec<String> {
    player.player().map_or_else(Vec::new, |p| {
        p.menus
            .known
            .iter()
            .filter_map(|&i| all.all.get(i as usize).map(|r| r.id.clone()))
            .collect()
    })
}

/// Restores known recipes after a reload and sends the recipe list and the whole book again.
pub(crate) fn reload_recipe_book(player: &mut GameEntity, ids: &[String]) {
    let Some(p) = player.player_mut() else {
        return;
    };
    let all = inv::recipes();
    p.menus.known = ids
        .iter()
        .filter_map(|n| all.get(n).map(|r| r.display_id))
        .collect();
    p.link.send_raw(recipes_packet());
    let entries = p
        .menus
        .known
        .iter()
        .filter_map(|&i| all.all.get(i as usize).and_then(inv::display))
        .map(|contents| RecipeBookAddEntry { contents, flags: 0 })
        .collect();
    p.link.send(&RecipeBookAdd {
        entries,
        replace: true,
    });
}

/// Counts or removes matching items by id or tag. Zero only counts, below zero removes all.
pub(crate) fn clear_items(player: &mut GameEntity, item: Option<&str>, max: i32) -> i32 {
    let Some(p) = player.player_mut() else {
        return 0;
    };
    let tag = item.and_then(|i| i.strip_prefix('#'));
    let id = item.filter(|i| !i.starts_with('#')).map(stack::item_id);
    let mut total = 0;
    let mut mirror = p.host.inventory.lock();
    let own = p.inventory.slots.len();
    // The body and saddle slots come after the others.
    for slot in 0..own + p.menus.worn_extra.len() {
        let s = match slot.checked_sub(own) {
            Some(i) => p.menus.worn_extra[i].clone(),
            None => p.inventory.slots[slot].clone(),
        };
        if s.is_empty() {
            continue;
        }
        let hit = match (tag, id) {
            (Some(t), _) => stack::in_tag(s.item, t),
            (_, Some(i)) => s.item == i,
            _ => true,
        };
        if !hit {
            continue;
        }
        let take = if max < 0 {
            s.count
        } else {
            s.count.min((max - total).max(0))
        };
        if max == 0 {
            total += s.count;
            continue;
        }
        if take <= 0 {
            break;
        }
        total += take;
        let mut left = s;
        left.count -= take;
        if left.count <= 0 {
            left = ItemStack::empty();
        }
        if let Some(i) = slot.checked_sub(own) {
            p.menus.worn_extra[i] = left;
            continue;
        }
        p.inventory.slots[slot] = left.clone();
        mirror[slot] = left.clone();
        p.link.send(&SetPlayerInventory {
            slot: slot as i32,
            item: left,
        });
    }
    total
}

/// Sets a slot by vanilla slot name such as hotbar.0, false for an unknown slot.
pub(crate) fn set_slot(player: &mut GameEntity, name: &str, s: ItemStack) -> bool {
    let Some(p) = player.player_mut() else {
        return false;
    };
    let num = |p: &str| name.strip_prefix(p).and_then(|n| n.parse::<usize>().ok());
    let slot = if let Some(n) = num("hotbar.").filter(|n| *n < 9) {
        n
    } else if let Some(n) = num("inventory.").filter(|n| *n < 27) {
        9 + n
    } else if let Some(n) = num("container.").filter(|n| *n < 36) {
        n
    } else {
        match name {
            "armor.feet" => 36,
            "armor.legs" => 37,
            "armor.chest" => 38,
            "armor.head" => 39,
            "weapon" | "weapon.mainhand" => p.inventory.selected,
            "weapon.offhand" => 40,
            _ => return false,
        }
    };
    p.inventory.slots[slot] = s.clone();
    p.host.inventory.lock()[slot] = s.clone();
    p.link.send(&SetPlayerInventory {
        slot: slot as i32,
        item: s,
    });
    true
}

static INIT: std::sync::Once = std::sync::Once::new();

/// Registers the crafter hook with the redstone code, safe to call often.
pub(crate) fn init() {
    INIT.call_once(|| magnetite_block::redstone::set_crafter_hook(crafter_craft));
}

/// Crafts for a powered crafter and ejects the result in front of it.
fn crafter_craft(level: &mut dyn Level, pos: [i32; 3], state: u32) {
    let mut items = read_chest(level, pos, 9);
    let disabled: Vec<i64> = match level
        .block_entity(pos)
        .and_then(|b| b.data.get("disabled_slots"))
    {
        Some(Tag::IntArray(v)) => v.iter().map(|&x| i64::from(x)).collect(),
        _ => Vec::new(),
    };
    let cells: Vec<ItemStack> = (0..9)
        .map(|i| {
            if disabled.contains(&(i as i64)) {
                ItemStack::empty()
            } else {
                items[i].clone()
            }
        })
        .collect();
    let grid = inv::Grid {
        w: 3,
        h: 3,
        cells: &cells,
    };
    let Some(r) = inv::recipes().craft(&grid) else {
        level.level_event(1050, pos, 0);
        return;
    };
    let result = r.assemble(&grid);
    let dim = crate::dimension::from_name(level.dimension()).unwrap_or(0);
    let Some(result) = crate::plugin_events::crafter_craft(dim, pos, &result) else {
        level.level_event(1050, pos, 0);
        return;
    };
    let remaining = r.remaining(&grid);
    let recipe_id = r.id.clone();
    let front = magnetite_block::offset(pos, magnetite_block::redstone::crafter_front(state));
    let at = [
        f64::from(front[0]) + 0.5,
        f64::from(front[1]) + 0.5,
        f64::from(front[2]) + 0.5,
    ];
    for i in 0..9 {
        if cells[i].is_empty() {
            continue;
        }
        items[i].count -= 1;
        if items[i].count <= 0 {
            items[i] = ItemStack::empty();
        }
        let rem = &remaining[i];
        if !rem.is_empty() {
            if items[i].is_empty() {
                items[i] = rem.clone();
            } else {
                level.spawn_item(at, rem.clone());
            }
        }
    }
    if let Some(be) = level.block_entity_mut(pos) {
        write_items(&mut be.data, &items);
    }
    magnetite_block::redstone::crafter_start_crafting(level, pos);
    let rest = insert_into(level, front, result);
    if !rest.is_empty() {
        level.spawn_item(at, rest);
        let centre = [
            f64::from(pos[0]) + 0.5,
            f64::from(pos[1]) + 0.5,
            f64::from(pos[2]) + 0.5,
        ];
        level.trigger(
            -1,
            centre,
            8.5,
            "minecraft:crafter_recipe_crafted",
            vec![
                ("recipe_id", magnetite_entity::TArg::Str(recipe_id)),
                ("ingredients", magnetite_entity::TArg::Items(cells.clone())),
            ],
        );
    }
    level.level_event(1049, pos, 0);
}

/// Inserts a stack into a container block at a position and returns what did not fit.
fn insert_into(level: &mut dyn Level, pos: [i32; 3], mut s: ItemStack) -> ItemStack {
    let st = level.block(pos);
    let name = bs::name(st).trim_start_matches("minecraft:");
    let (list, size) = if is_chest(bs::name(st)) {
        (chest_positions(st, pos), 27)
    } else if name == "barrel" || name.ends_with("shulker_box") {
        (vec![pos], 27)
    } else if name == "hopper" {
        (vec![pos], 5)
    } else if name == "dispenser" || name == "dropper" {
        (vec![pos], 9)
    } else {
        return s;
    };
    if name.ends_with("shulker_box") && stack::item_name(s.item).ends_with("shulker_box") {
        return s;
    }
    for p in list {
        let mut items = read_chest(level, p, size);
        let max = stack::max_stack(&s);
        for it in items.iter_mut() {
            if s.is_empty() {
                break;
            }
            if !it.is_empty() && stack::same_stack(it, &s) && it.count < max {
                let n = (max - it.count).min(s.count);
                it.count += n;
                s.count -= n;
            }
        }
        for it in items.iter_mut() {
            if s.is_empty() {
                break;
            }
            if it.is_empty() {
                let n = max.min(s.count);
                *it = stack::with_count(&s, n);
                s.count -= n;
            }
        }
        if let Some(be) = level.block_entity_mut(p) {
            write_items(&mut be.data, &items);
        }
        if s.is_empty() {
            return ItemStack::empty();
        }
    }
    s
}

/// A beacon effect pulse waiting for the players in range to pick it up.
struct Pulse {
    id: u64,
    time: i64,
    // Dimension of the beacon, only its players are in range.
    dim: u8,
    pos: [i32; 3],
    range: f64,
    levels: i32,
    primary: Option<String>,
    secondary: Option<String>,
    // Build height of the dimension, the box reaches that far up.
    height: f64,
}

fn pulses() -> &'static Mutex<(u64, Vec<Pulse>)> {
    static P: OnceLock<Mutex<(u64, Vec<Pulse>)>> = OnceLock::new();
    P.get_or_init(Default::default)
}

// Pyramid layers under a beacon, stopping at the bottom of its world.
fn pyramid_levels(level: &dyn Level, pos: [i32; 3]) -> i32 {
    let base = magnetite_data::network::tags()
        .get("minecraft:block")
        .and_then(|t| t.get("minecraft:beacon_base_blocks"));
    let Some(base) = base else { return 0 };
    let min_y = level.dim_type().min_y;
    let mut levels = 0;
    for i in 1..=4i32 {
        let y = pos[1] - i;
        if y < min_y {
            break;
        }
        let ok = (pos[0] - i..=pos[0] + i).all(|x| {
            (pos[2] - i..=pos[2] + i)
                .all(|z| base.contains(&(bs::block_id(level.block([x, y, z])) as i32)))
        });
        if !ok {
            break;
        }
        levels = i;
    }
    levels
}

// Whether the beam reaches the top of the beacon world, opaque blocks stop it but bedrock.
fn beam_clear(level: &dyn Level, pos: [i32; 3]) -> bool {
    (pos[1] + 1..=level.dim_type().max_y()).all(|y| {
        let st = level.block([pos[0], y, pos[2]]);
        magnetite_data::light::dampening(st) < 15 || bs::is(st, "bedrock")
    })
}

fn tick_beacon(level: &mut dyn Level, pos: [i32; 3]) {
    let t = level.game_time();
    if t % 80 != 0 {
        return;
    }
    // The base is measured only while the beam is up, else Levels stays.
    if !beam_clear(level, pos) {
        return;
    }
    let levels = pyramid_levels(level, pos);
    let height = f64::from(level.dim_type().height);
    let dim =
        magnetite_data::dims::id_of(level.dimension()).unwrap_or(magnetite_data::dims::OVERWORLD);
    let Some(be) = level.block_entity_mut(pos) else {
        return;
    };
    be.data.insert("Levels".into(), Tag::Int(levels));
    if levels <= 0 {
        return;
    }
    // A plugin may set its own range.
    let range = match be.data.get("Paper.Range") {
        Some(Tag::Double(d)) if *d >= 0.0 => *d,
        _ => f64::from(levels * 10 + 10),
    };
    let get = |k: &str| be.data.get(k).and_then(Tag::as_str).map(str::to_owned);
    let (primary, secondary) = (get("primary_effect"), get("secondary_effect"));
    let mut p = pulses().lock();
    p.0 += 1;
    let id = p.0;
    p.1.retain(|x| x.time > t - 10);
    p.1.push(Pulse {
        id,
        time: t,
        dim,
        pos,
        range,
        levels,
        primary,
        secondary,
        height,
    });
}

// Effects of pulses after the last one seen whose box holds a player.
fn pulse_effects(
    list: &[Pulse],
    last: u64,
    dim: Option<u8>,
    b: &magnetite_entity::Aabb,
) -> (u64, Vec<(String, i32, i32)>) {
    let mut newest = last;
    let mut todo = Vec::new();
    for x in list.iter().filter(|x| x.id > last) {
        newest = newest.max(x.id);
        if dim != Some(x.dim) {
            continue;
        }
        let lo = x.pos.map(|v| f64::from(v) - x.range);
        let hi = x.pos.map(|v| f64::from(v) + 1.0 + x.range);
        let top = hi[1] + x.height;
        if b.max.x <= lo[0]
            || b.min.x >= hi[0]
            || b.max.z <= lo[2]
            || b.min.z >= hi[2]
            || b.max.y <= lo[1]
            || b.min.y >= top
        {
            continue;
        }
        let Some(primary) = &x.primary else {
            continue;
        };
        let duration = (9 + x.levels * 2) * 20;
        let same = x.primary == x.secondary;
        todo.push((primary.clone(), i32::from(x.levels >= 4 && same), duration));
        if x.levels >= 4
            && !same
            && let Some(n) = &x.secondary
        {
            todo.push((n.clone(), 0, duration));
        }
    }
    (newest, todo)
}

fn apply_pulses(ctx: &mut PlayerCtx<'_, '_, '_>) {
    let last = sim(ctx).map_or(0, |s| s.menus.last_pulse);
    let (newest, todo) = {
        let p = pulses().lock();
        let e = &*ctx.player;
        let dim = (!crate::survival::is_spectator(e)).then_some(e.dim);
        pulse_effects(&p.1, last, dim, &e.bbox())
    };
    if let Some(s) = sim(ctx) {
        s.menus.last_pulse = newest;
    }
    for (name, amp, dur) in todo {
        if let Some(mut eff) = crate::survival::ActiveEffect::named(&name, amp, dur) {
            eff.ambient = true;
            use magnetite_entity::entity_events::{EffectCause, cause};
            let why = EffectCause::of(cause::BEACON);
            let tick = ctx.shared.tick;
            crate::survival::add_effect(ctx.player, eff, why, tick, &mut ctx.out.effects);
        }
    }
}

/// What a leaving player leaves behind in open menus.
#[derive(Debug, Default)]
pub(crate) struct Released {
    /// Container positions with their dimension whose viewer count drops.
    pub viewers: Vec<(String, [i32; 3])>,
    /// Stacks to drop where the player stood, the cursor and the crafting inputs.
    pub drops: Vec<ItemStack>,
}

/// Tells plugins that the open menu of a leaving player closes.
pub(crate) fn quit_event(id: i32, e: &GameEntity) {
    if let Some(p) = e.player()
        && let Some(open) = &p.menus.open
    {
        let plugin = p.menus.plugin == Some(open.menu.id);
        crate::plugin_events::menu_close(id, plugin, &open.menu, CloseReason::Disconnect as i32);
    }
}

/// Takes the open menus from a leaving player like a disconnect close in vanilla.
pub(crate) fn release_viewers(e: &mut GameEntity) -> Released {
    let Some(p) = e.player_mut() else {
        return Released::default();
    };
    let mut out = Released::default();
    let mut menus: Vec<Menu> = Vec::new();
    if let Some(open) = p.menus.open.take() {
        match &open.backing {
            Backing::Chest(l) => out.viewers = l.iter().map(|&q| (open.dim.clone(), q)).collect(),
            Backing::Ender => {
                out.viewers = open
                    .pos
                    .into_iter()
                    .map(|q| (open.dim.clone(), q))
                    .collect();
            }
            _ => {}
        }
        menus.push(open.menu);
    }
    if let Some(base) = p.menus.base.take() {
        menus.push(base);
    }
    for mut m in menus {
        m.removed();
        for ev in m.events {
            match ev {
                Event::Give(s) | Event::Drop(s) | Event::Throw(s) => out.drops.push(s),
                _ => {}
            }
        }
    }
    out
}

/// Players and mobs with a container open, by dimension name and position.
pub(crate) fn viewer_count(dim: &str, pos: [i32; 3]) -> i32 {
    viewers()
        .lock()
        .get(&(dim.to_owned(), pos))
        .copied()
        .unwrap_or(0)
}

/// A mob opens or closes both halves of a chest.
pub(crate) fn mob_lid(level: &mut dyn Level, pos: [i32; 3], open: bool, by: i32) {
    let dim = level.dimension().to_owned();
    let state = level.block(pos);
    if !is_chest(bs::name(state)) {
        return;
    }
    for p in chest_positions(state, pos) {
        let n = viewers_add(&dim, p, if open { 1 } else { -1 });
        lid_event(level, p, n, open, Some(by));
    }
}

/// Both halves of a chest, the right half first.
pub(crate) fn chest_halves(state: u32, pos: [i32; 3]) -> Vec<[i32; 3]> {
    chest_positions(state, pos)
}

/// Stack on the cursor of the menu a player has open.
pub(crate) fn carried(p: &PlayerSim) -> ItemStack {
    match (&p.menus.open, &p.menus.base) {
        (Some(open), _) => open.menu.carried.clone(),
        (None, Some(base)) => base.carried.clone(),
        (None, None) => ItemStack::empty(),
    }
}

/// Puts a stack on the cursor of the menu a player has open.
pub(crate) fn set_carried(p: &mut PlayerSim, s: ItemStack) {
    if let Some(open) = &mut p.menus.open {
        // The open menu sends the cursor with its next broadcast.
        open.menu.carried = s;
        return;
    }
    let mut base = std::mem::replace(base_menu(&mut p.menus), inv::inventory_menu(0));
    base.inv = p.inventory.slots.clone();
    base.carried = s;
    base.broadcast_changes();
    send_out(p, &mut base);
    p.menus.base = Some(base);
}

/// Stack in the two by two crafting grid of the inventory menu.
pub(crate) fn craft_slot(p: &PlayerSim, i: usize) -> ItemStack {
    p.menus
        .base
        .as_ref()
        .and_then(|m| m.own.get(1 + i).cloned())
        .unwrap_or_else(ItemStack::empty)
}

/// Puts a stack in the crafting grid of the inventory menu and updates its result.
pub(crate) fn set_craft_slot(p: &mut PlayerSim, i: usize, s: ItemStack) {
    let mut base = std::mem::replace(base_menu(&mut p.menus), inv::inventory_menu(0));
    base.inv = p.inventory.slots.clone();
    base.put(1 + i, s);
    if p.menus.open.is_none() {
        base.broadcast_changes();
        send_out(p, &mut base);
    }
    p.menus.base = Some(base);
}

/// Body or saddle stack of a player by index, body first.
pub(crate) fn extra_worn(p: &PlayerSim, i: usize) -> ItemStack {
    p.menus
        .worn_extra
        .get(i)
        .cloned()
        .unwrap_or_else(ItemStack::empty)
}

/// Puts the body or saddle stack of a player by index, body first.
pub(crate) fn set_extra_worn(p: &mut PlayerSim, i: usize, s: ItemStack) {
    if let Some(slot) = p.menus.worn_extra.get_mut(i) {
        *slot = s;
    }
}

/// Stack in a slot of the ender chest of a player, the open ender chest menu first.
pub(crate) fn ender_slot(p: &PlayerSim, i: usize) -> ItemStack {
    let list = match &p.menus.open {
        Some(open) if backing_is_ender(&open.backing) => &open.menu.own,
        _ => &p.menus.ender,
    };
    list.get(i).cloned().unwrap_or_else(ItemStack::empty)
}

/// Puts a stack in the ender chest of a player, cut to what a slot holds.
pub(crate) fn set_ender_slot(p: &mut PlayerSim, i: usize, mut s: ItemStack) {
    if !s.is_empty() {
        s.count = s.count.min(stack::max_stack(&s).min(99));
    }
    let list = match &mut p.menus.open {
        Some(open) if backing_is_ender(&open.backing) => &mut open.menu.own,
        _ => &mut p.menus.ender,
    };
    if list.len() < 27 {
        list.resize(27, ItemStack::empty());
    }
    if let Some(slot) = list.get_mut(i) {
        *slot = s;
    }
}

/// Decrements viewer counts and closes lids for positions from release_viewers.
pub(crate) fn viewers_closed(level: &mut dyn Level, list: &[(String, [i32; 3])]) {
    for (dim, pos) in list {
        let n = viewers_add(dim, *pos, -1);
        lid_event(level, *pos, n, false, None);
    }
}

#[cfg(test)]
#[path = "beacon_tests.rs"]
mod beacon_tests;

#[cfg(test)]
#[path = "jukebox_menu_tests.rs"]
mod jukebox_menu_tests;
