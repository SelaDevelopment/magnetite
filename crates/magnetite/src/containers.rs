// Menus, inventories, crafting and container block entities.

use crate::advancements::{Arg, ItemF};
use crate::blocks::GameLevel;
use crate::game::{GameEntity, PlayerSim};
use crate::packets::PlayerCtx;
use crate::plugin_menus::Behind;
use crate::shared_slots::{SharedSlots, Viewing};
use magnetite_block::{Audience, Dir, Level, flags, redstone as crafter, state as bs};
use magnetite_data::packets::play::serverbound as sb;
use magnetite_entity::fresh::Fresh;
use magnetite_entity::loot_refill::{Due, due};
use magnetite_entity::plugin_hooks::{self as hooks, ids};
use magnetite_entity::{Aabb, Award, OrbReason, TArg, Vec3};
use magnetite_inventory::furnace::{Brewing, Furnace, read_items, write_items};
use magnetite_inventory::stack;
use magnetite_inventory::{self as inv, Event, Kind, Menu, Out};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::packets::play::{
    ContainerButtonClick, ContainerClick, ContainerCloseIn, ContainerSetContent, ContainerSetData,
    ContainerSetSlot, ContainerSlotStateChanged, EditBook, MerchantOffers, OpenScreen, PlaceRecipe,
    RecipeBookAdd, RecipeBookChangeSettings, RecipeBookSeenRecipe, RecipeBookSettings, RenameItem,
    SelectBundleItem, SelectTrade, SetBeacon, SetCreativeModeSlot, SetCursorItem,
    SetPlayerInventory, UpdateRecipes,
};
use magnetite_protocol::types::recipe::{RecipeBookAddEntry, StonecutterOption};
use magnetite_protocol::types::{
    ComponentValue, Filterable, ItemStack, MerchantOffer, VarInt, WrittenBookContent,
};
use magnetite_protocol::{Decode, Packet};
use magnetite_text::Component;
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

mod input;

/// Why a menu closes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CloseReason {
    Plugin = 0,
    Player = 1,
    OpenNew = 2,
    CantUse = 3,
    Death = 4,
    Disconnect = 5,
    Unloaded = 7,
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
    /// Chest of a boat or minecart.
    Entity(i32),
    /// Plugin inventory.
    Shared(Box<Viewing>),
}

impl Backing {
    // The slots other viewers may change too.
    fn shared(&self) -> Option<Arc<SharedSlots>> {
        match self {
            Self::Shared(v) => Some(v.slots.clone()),
            _ => None,
        }
    }

    // The blocks behind the menu.
    fn blocks(&self) -> &[[i32; 3]] {
        match self {
            Self::Chest(parts) => parts,
            Self::Furnace(p, _) | Self::Brewing(p) | Self::Crafter(p) => std::slice::from_ref(p),
            Self::Lectern(p) | Self::Beacon(p) => std::slice::from_ref(p),
            _ => &[],
        }
    }
}

#[derive(Debug)]
struct Open {
    menu: Menu,
    backing: Backing,
    pos: Option<[i32; 3]>,
    merchant: i32,
    dim: String,
    // A spectator looks inside without opening the lid.
    quiet: bool,
    // The block entity types behind the menu when it opened.
    kinds: Vec<String>,
}

impl Open {
    // The blocks whose lids the menu holds open.
    fn lids(&self) -> Vec<[i32; 3]> {
        match &self.backing {
            _ if self.quiet => Vec::new(),
            Backing::Chest(list) => list.clone(),
            Backing::Ender => self.pos.into_iter().collect(),
            _ => Vec::new(),
        }
    }

    // True while the blocks behind the menu hold what they held at first.
    fn stands(&self, level: &dyn Level) -> bool {
        let blocks = self.backing.blocks().iter();
        blocks
            .zip(&self.kinds)
            .all(|(&p, kind)| level.block_entity(p).is_some_and(|be| be.kind == *kind))
    }
}

/// A trade a player made.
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
    /// True when the offer gives the player experience.
    pub orb: bool,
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
    // Known recipes the player has not looked at yet.
    fresh: HashSet<i32>,
    settings: [(bool, bool); 4],
    sent_init: bool,
    trades: Vec<TradeDone>,
    // Merchants that say yes or no to a trade result.
    nods: Vec<(i32, bool)>,
    // Offer changes of the merchant the player knows about.
    offer_changes: u32,
    ticks: u64,
    last_pulse: u64,
    last_conduit: u64,
    // Window id of the menu a plugin opened.
    plugin: Option<i32>,
    plugin_pending: bool,
    // True while a menu a plugin runs opens.
    running: bool,
    keeps: Option<i32>,
    plugin_ops: Vec<(i32, Vec<u8>)>,
    // What a trade listener changed for the take in progress.
    trade_fix: Option<crate::menu_events::TradeFix>,
    // What plugins last heard of the inventory.
    told: Vec<ItemStack>,
    // Ticks until items may be thrown from the creative inventory again.
    thrown: i32,
    // Body and saddle stacks.
    pub(crate) worn_extra: [ItemStack; 2],
}

impl PlayerMenus {
    /// Whether the recipe book holds a recipe.
    pub(crate) fn knows(&self, recipe: i32) -> bool {
        self.known.contains(&recipe)
    }

    /// Queues a menu record a plugin sent.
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

    /// Trades made since the last call.
    pub(crate) fn take_trades(&mut self) -> Vec<TradeDone> {
        std::mem::take(&mut self.trades)
    }

    /// Merchants that say yes or no since the last call.
    pub(crate) fn take_nods(&mut self) -> Vec<(i32, bool)> {
        std::mem::take(&mut self.nods)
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

// Keeps the inventory menu and shows plugins its crafting grid.
fn keep_base(s: &mut PlayerSim, menu: Menu) {
    let mut grid = s.host.grid.lock();
    if *grid != menu.own {
        grid.clone_from(&menu.own);
    }
    drop(grid);
    s.menus.base = Some(menu);
}

fn base_menu(menus: &mut PlayerMenus) -> &mut Menu {
    menus.base.get_or_insert_with(|| inv::inventory_menu(0))
}

// Lets plugins read what the cursor holds.
fn show_cursor(sim: &PlayerSim, stack: &ItemStack) {
    let mut shown = sim.host.cursor.lock();
    if *shown != *stack {
        shown.clone_from(stack);
    }
}

fn send_out(sim: &PlayerSim, menu: &mut Menu) {
    show_cursor(sim, &menu.carried);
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
            // Effects show as registry id plus one.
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
        Backing::Ender | Backing::Entity(_) | Backing::Shared(_) | Backing::None => {}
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
            level.texts_changed(*pos, None);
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
                magnetite_block::blocks::lectern_turned(level, *pos);
            }
        }
        Backing::Beacon(_)
        | Backing::Ender
        | Backing::Entity(_)
        | Backing::Shared(_)
        | Backing::None => {}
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

// The name of a container without a custom one.
fn container_key(short: &str) -> &'static str {
    match short {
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
    }
}

// Whether a block entity can have a lock.
fn lockable(kind: &str) -> bool {
    let short = kind.trim_start_matches("minecraft:");
    matches!(short, "chest" | "trapped_chest") || container_key(short) != "container.chest"
}

// Whether a player may open a container. A locked one tells the player so.
fn unlocks(ctx: &mut PlayerCtx<'_, '_, '_>, pos: [i32; 3], short: &str) -> bool {
    let lock = with_level(ctx, |l| {
        let be = l.block_entity(pos).filter(|be| lockable(&be.kind))?;
        Some(
            be.data
                .get("lock")
                .map(magnetite_command::util::nbt_to_json),
        )
    });
    let Some(lock) = lock else { return true };
    if lock.is_none() && !hooks::listening(ids::LOCK_CHECK) {
        return true;
    }
    let name = with_level(ctx, |l| title_of(l, pos, container_key(short)));
    let says = crate::menu_asks::lock(ctx.id, pos, name);
    let held = ctx
        .player
        .player()
        .map(|p| p.inventory.slots[p.inventory.selected].clone());
    let fits = || {
        let Some(lock) = &lock else { return true };
        let key = says.key.clone().or(held).filter(|s| !s.is_empty());
        let key = key.map(|s| magnetite_entity::item_to_nbt(&s));
        crate::survival::is_spectator(ctx.player)
            || magnetite_entity::loot::item_predicate(lock, key.as_ref())
    };
    if says.open.unwrap_or_else(fits) {
        return true;
    }
    if let Some(text) = says.message
        && let Some(p) = ctx.player.player()
    {
        p.link
            .send(&magnetite_protocol::packets::play::SetActionBarText { text });
    }
    if let Some((sound, volume, pitch)) = says.sound {
        let at = pos.map(|v| f64::from(v) + 0.5);
        with_level(ctx, |l| l.sound(at, &sound, volume, pitch));
    }
    false
}

/// Lids plugins hold open.
fn held_lids() -> &'static Mutex<HashSet<ViewerKey>> {
    static L: OnceLock<Mutex<HashSet<ViewerKey>>> = OnceLock::new();
    L.get_or_init(Default::default)
}

// Counts the held lids.
static HELD_LIDS: AtomicUsize = AtomicUsize::new(0);

/// Tells whether a plugin holds the lid of a container open.
pub(crate) fn lid_held(dim: &str, pos: [i32; 3]) -> bool {
    held_lids().lock().contains(&(dim.to_owned(), pos))
}

/// Opens or closes the lid of one container block for a plugin.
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
            // Barrels sound from their lid.
            if name.contains("barrel")
                && let Some(lid) = bs::prop(state, "facing").and_then(Dir::from_name)
            {
                let step = lid.step();
                c = std::array::from_fn(|i| c[i] + f64::from(step[i]) * 0.5);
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
        && crate::plugin_events::menu_open(ctx.id, &open.menu, behind(&open))
    {
        return;
    }
    let blocks = open.backing.blocks();
    if !blocks.is_empty() {
        let kind = |l: &dyn Level, p| l.block_entity(p).map(|be| be.kind.clone());
        open.kinds = with_level(ctx, |l| {
            let kinds = blocks.iter().map(|&p| kind(l, p).unwrap_or_default());
            kinds.collect()
        });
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
        // Mount menus have no menu type.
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
    // An empty recipe picker or trade has nothing to work out.
    let picker = matches!(
        open.menu.kind,
        Kind::Stonecutter | Kind::Loom | Kind::Merchant
    );
    if !picker || open.menu.own.iter().any(|i| !i.is_empty()) {
        open.menu.slots_changed();
    }
    open.menu.broadcast_full();
    send_out(s, &mut open.menu);
    if open.menu.kind == Kind::Merchant {
        send_offers(s, &open.menu);
    }
    s.menus.plugin = from_plugin.then_some(open.menu.id);
    crate::plugin_menus::publish(&s.host, &open.menu, behind(&open), open.merchant);
    let lids = (open.lids(), open.dim.clone());
    s.menus.open = Some(open);
    crate::advancements::menu_opened(s);
    move_lids(ctx, lids, true);
}

// Counts the player at the lids of its menu.
fn move_lids(ctx: &mut PlayerCtx<'_, '_, '_>, (lids, dim): (Vec<[i32; 3]>, String), opened: bool) {
    if lids.is_empty() {
        return;
    }
    let who = Some(ctx.id);
    let change = if opened { 1 } else { -1 };
    with_level(ctx, |l| {
        for p in lids {
            let n = viewers_add(&dim, p, change);
            lid_event(l, p, n, opened, who);
        }
    });
}

// Applies a menu record queued by a plugin.
fn plugin_op(ctx: &mut PlayerCtx<'_, '_, '_>, op: i32, data: &[u8]) {
    match op {
        0 => {
            let key = magnetite_jvm::wire::WireReader::new(data).long();
            let record = data.get(8..).and_then(crate::plugin_events::parse_menu);
            let Some((kind, title, items)) = record else {
                return;
            };
            let mut menu = inv::new_menu(0, kind, Component::from_json_str(&title));
            for (i, s) in items.into_iter().enumerate().take(menu.own.len()) {
                menu.own[i] = s;
            }
            if let Some(s) = sim(ctx) {
                s.menus.plugin_pending = true;
            }
            let slots = key.and_then(|k| ctx.shared.host.shared_menus.get(k));
            let backing = match slots {
                Some(slots) => Backing::Shared(Box::new(Viewing::start(slots, &mut menu))),
                None => Backing::None,
            };
            finish_open(
                ctx,
                Open {
                    menu,
                    backing,
                    pos: None,
                    merchant: 0,
                    dim: String::new(),
                    quiet: false,
                    kinds: Vec::new(),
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
        crate::plugin_menus::op::REFRESH => {
            let cid = open_id(ctx);
            interact(ctx, cid, Menu::broadcast_full);
        }
        6..=15 => plugin_view_op(ctx, op, data),
        5 => {
            // A window property.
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

// Ops of the typed menu views of plugins.
fn plugin_view_op(ctx: &mut PlayerCtx<'_, '_, '_>, op: i32, data: &[u8]) {
    use crate::plugin_menus as pm;
    match op {
        pm::op::OPEN_BLOCK => {
            if let Some(view) = pm::block_view(data) {
                open_block_as(ctx, view.0, Some(view));
            }
        }
        pm::op::OPEN_ENTITY => {
            let mut r = magnetite_jvm::wire::WireReader::new(data);
            if let (Some(id), Some(title)) = (r.int(), r.str()) {
                let title = (!title.is_empty()).then(|| Component::from_json_str(title));
                crate::vehicles::open_container(ctx, id, title);
            }
        }
        pm::op::TITLE => {
            let Some(s) = sim(ctx) else { return };
            let (Some(cid), Some(title)) = (pm::target(&s.host, data), pm::title(data)) else {
                return;
            };
            if let Some(mut o) = s.menus.open.take() {
                if o.menu.id == cid && !matches!(o.menu.kind, Kind::Mount(_)) {
                    o.menu.title = title;
                    s.link.send(&OpenScreen {
                        container_id: cid,
                        menu: o.menu.kind.menu_id(),
                        title: o.menu.title.clone(),
                    });
                    o.menu.broadcast_full();
                    send_out(s, &mut o.menu);
                    pm::retitled(&s.host, &o.menu);
                }
                s.menus.open = Some(o);
            }
        }
        pm::op::GRID => {
            let mut r = magnetite_jvm::wire::WireReader::new(data);
            if let (Some(slot @ 0..5), Some(bytes)) = (r.int(), r.bytes())
                && let Some(s) = sim(ctx)
            {
                let stack = crate::plugin_events::parse_item(bytes);
                set_grid_slot(s, slot as usize, stack);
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
                send_offers(s, &o.menu);
            }
        }
    }
}

// What plugins find behind a menu.
fn behind(open: &Open) -> Behind {
    match &open.backing {
        Backing::Chest(l) => l.first().map_or(Behind::Nothing, |&p| Behind::Items(p)),
        Backing::Furnace(p, _) | Backing::Brewing(p) | Backing::Crafter(p) => Behind::Items(*p),
        Backing::Lectern(p) | Backing::Beacon(p) => Behind::Block(*p),
        Backing::Ender => open.pos.map_or(Behind::Nothing, Behind::EnderChest),
        Backing::Entity(id) => Behind::Entity(*id),
        Backing::Shared(_) => Behind::Nothing,
        Backing::None if open.merchant > 0 => Behind::Entity(open.merchant),
        Backing::None => open.pos.map_or(Behind::Nothing, Behind::Station),
    }
}

// Opens a menu a plugin runs.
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
            quiet: false,
            kinds: Vec::new(),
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
            quiet: false,
            kinds: Vec::new(),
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
            no_orb: false,
        });
    }
    // Opens a merchant without a villager.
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
            quiet: false,
            kinds: Vec::new(),
        },
    );
}

/// True for blocks that offer a menu to anyone who looks inside.
pub(crate) fn has_menu(state: u32) -> bool {
    let name = bs::name(state).trim_start_matches("minecraft:");
    match name {
        "lectern" => bs::prop(state, "has_book") == Some("true"),
        "barrel" | "dispenser" | "dropper" | "hopper" | "furnace" | "blast_furnace" | "smoker"
        | "crafting_table" | "stonecutter" | "smithing_table" | "anvil" | "chipped_anvil"
        | "damaged_anvil" | "grindstone" | "loom" | "cartography_table" | "enchanting_table"
        | "brewing_stand" | "beacon" | "crafter" => true,
        n => n.ends_with("shulker_box") || n != "ender_chest" && is_chest(bs::name(state)),
    }
}

/// Opens the menu of a block such as a chest or furnace.
pub(crate) fn open_block(ctx: &mut PlayerCtx<'_, '_, '_>, pos: [i32; 3]) {
    open_block_as(ctx, pos, None);
}

/// Piglins that see the player mind that it opens a chest.
pub(crate) fn rob(ctx: &mut PlayerCtx<'_, '_, '_>) {
    let (player, seen) = (ctx.id, true);
    let op = magnetite_entity::GameOp::Robbery { player, seen };
    ctx.out.effects.push(magnetite_entity::Effect::Game(op));
}

// Opens a block menu.
fn open_block_as(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    pos: [i32; 3],
    view: Option<crate::plugin_menus::BlockView>,
) {
    let state = with_level(ctx, |l| l.block(pos));
    let name = bs::name(state);
    let short = name.trim_start_matches("minecraft:");
    let spectator = crate::survival::is_spectator(ctx.player);
    if view.is_none() {
        let boxed = !spectator && short.ends_with("shulker_box");
        if boxed && !crate::box_lids::lid_free(ctx, pos, state) {
            return;
        }
        // Both halves of a double chest must unlock.
        let halves = if is_chest(name) {
            chest_positions(state, pos)
        } else {
            vec![pos]
        };
        if !halves.into_iter().all(|p| unlocks(ctx, p, short)) {
            return;
        }
        if !spectator {
            crate::stats::opened(ctx.player, short);
            if short.ends_with("chest") || short.ends_with("shulker_box") || short == "barrel" {
                rob(ctx);
            }
        }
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
    let ender = sim(ctx).map(|s| ender_items(s).clone());
    let mut bookshelves = 0;
    let mut generated = Vec::new();
    if let Backing::Chest(list) = &backing {
        // Only unopened loot containers need the player as a loot party.
        let by = ctx.player.uuid;
        let unrolled = |b: &magnetite_world::BlockEntity| due(&b.data, Some(by)) != Due::Nothing;
        if with_level(ctx, |l| {
            list.iter()
                .any(|&p| l.block_entity(p).is_some_and(unrolled))
        }) {
            // Looking inside rolls no loot.
            if spectator {
                let key = "container.spectatorCantOpen";
                crate::interact::place::red_overlay(ctx.player, key, Vec::new());
                return;
            }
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
            || vec![("loot_tables", crate::advancements::Arg::Str(table))],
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
    finish_open(
        ctx,
        Open {
            menu,
            backing,
            // The menu stays open anywhere.
            pos: view.is_none_or(|v| v.2).then_some(pos),
            merchant: 0,
            dim,
            quiet: spectator,
            kinds: Vec::new(),
        },
    );
}

// Tells a player that a container is locked.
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
    let tagged = magnetite_block::ticking::in_tag;
    let mut n = 0;
    for dx in -2..=2i32 {
        for dz in -2..=2i32 {
            if dx.abs() != 2 && dz.abs() != 2 {
                continue;
            }
            for dy in 0..=1 {
                let mid = [pos[0] + dx / 2, pos[1] + dy, pos[2] + dz / 2];
                let shelf = l.block([pos[0] + dx, pos[1] + dy, pos[2] + dz]);
                if tagged(shelf, "minecraft:enchantment_power_provider")
                    && tagged(l.block(mid), "minecraft:enchantment_power_transmitter")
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
            quiet: false,
            kinds: Vec::new(),
        },
    );
}

/// Opens the horse inventory of a mount.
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
            quiet: false,
            kinds: Vec::new(),
        },
    );
}

/// Shows the trades of a villager.
pub(crate) fn show_trades(ctx: &mut PlayerCtx<'_, '_, '_>, m: crate::mobs::Merchant) {
    let mut menu = inv::new_menu(0, Kind::Merchant, m.title);
    menu.x.offers = m.offers;
    menu.x.merchant_level = m.level;
    menu.x.merchant_xp = m.xp;
    menu.x.restocks = m.restocks;
    menu.x.trade = 0;
    if let Some(s) = sim(ctx) {
        s.menus.offer_changes = m.changes;
    }
    finish_open(
        ctx,
        Open {
            menu,
            backing: Backing::None,
            pos: None,
            merchant: m.id,
            dim: String::new(),
            quiet: false,
            kinds: Vec::new(),
        },
    );
}

/// Closes the open menu.
fn close_open(ctx: &mut PlayerCtx<'_, '_, '_>, notify: bool, reason: i32) {
    let Some(mut open) = sim(ctx).and_then(|s| s.menus.open.take()) else {
        return;
    };
    let plugin = sim(ctx).is_some_and(|s| s.menus.plugin.take() == Some(open.menu.id));
    let shared = open.backing.shared();
    let _turn = shared.as_ref().map(|s| s.turn.lock());
    sync_in(ctx, &mut open);
    crate::plugin_events::menu_close(ctx.id, plugin, &open.menu, reason);
    if sim(ctx).is_some_and(|s| s.menus.keeps.take() == Some(open.menu.id)) {
        open.menu.own.fill(ItemStack::empty());
    }
    open.menu.removed();
    sync_out(ctx, &mut open);
    if let Some(s) = sim(ctx) {
        crate::plugin_menus::closed(&s.host);
        show_cursor(s, &carried(s));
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
    let lids = open.lids();
    move_lids(ctx, (lids, open.dim), false);
}

// Syncing the menu with the player and the block

// Scale and lock of every map the cartography table may see.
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
    if let Backing::Shared(view) = &mut open.backing {
        view.pull(&mut open.menu);
    } else if let Backing::Entity(eid) = open.backing {
        if let Some(items) = crate::vehicles::chest_read(ctx, eid)
            && items != open.menu.own
        {
            open.menu.own = items;
            open.menu.slots_changed();
        }
    } else if !matches!(open.backing, Backing::None | Backing::Ender) {
        with_level(ctx, |l| {
            if open.stands(l) {
                load_backing(l, &open.backing, &mut open.menu);
            } else {
                open.menu.own.fill(ItemStack::empty());
            }
        });
        open.menu.slots_changed();
    }
}

fn sync_out(ctx: &mut PlayerCtx<'_, '_, '_>, open: &mut Open) {
    write_inv(ctx, &mut open.menu);
    if let Backing::Shared(view) = &mut open.backing {
        view.push(&open.menu);
    } else if let Backing::Entity(eid) = open.backing {
        crate::vehicles::chest_write(ctx, eid, &open.menu.own);
    } else if !matches!(open.backing, Backing::None | Backing::Ender) {
        with_level(ctx, |l| {
            if open.stands(l) {
                store_backing(l, &open.backing, &mut open.menu);
            }
        });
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

/// The item entity of a stack that leaves a player.
pub(crate) fn let_go(e: &GameEntity, id: i32, stack: ItemStack, from_hand: bool) -> Fresh {
    let mut rng = magnetite_entity::entity_rng();
    let (yaw, pitch) = (e.yaw * 0.017_453_292, e.pitch * 0.017_453_292);
    let (sy, cy, sp, cp) = (yaw.sin(), yaw.cos(), pitch.sin(), pitch.cos());
    let angle = rng.next_float() * std::f32::consts::TAU;
    let power = 0.02 * rng.next_float();
    let vel = Vec3::new(
        f64::from(-sy * cp * 0.3) + f64::from(angle.cos() * power),
        f64::from(-sp * 0.3 + 0.1 + (rng.next_float() - rng.next_float()) * 0.1),
        f64::from(cy * cp * 0.3) + f64::from(angle.sin() * power),
    );
    let pos = Vec3::new(e.pos.x, e.pos.y + e.eye_height() - 0.3, e.pos.z);
    let mut item = magnetite_entity::new_item(id, pos, stack, Some(vel), 40, rng);
    if from_hand && let magnetite_entity::Body::Item(d) = &mut item.body {
        d.thrower = Some(e.uuid);
    }
    item
}

/// Gives a stack to a player who lets go of what does not fit.
pub(crate) fn give_or_toss(
    e: &mut GameEntity,
    stack: ItemStack,
    fx: &mut Vec<magnetite_entity::Effect>,
) {
    let rest = give(e, stack);
    if !rest.is_empty() {
        fx.push(magnetite_entity::Effect::Toss {
            player: e.id,
            item: Box::new(let_go(e, 0, rest, false)),
        });
    }
}

fn give_stack(ctx: &mut PlayerCtx<'_, '_, '_>, mut s: ItemStack) {
    // The inventory of a dead player is gone already.
    if crate::survival::is_dead(ctx.player) {
        crate::interact::throw(ctx, s, false);
        return;
    }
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
        crate::interact::throw(ctx, s, false);
    }
}

// Plays a bundle sound for everyone but the player.
fn bundle_sound(ctx: &mut PlayerCtx<'_, '_, '_>, name: &str, varied: bool) {
    let (pos, player) = (ctx.player.pos, ctx.id);
    let (volume, pitch) = if varied {
        (0.8, 0.8 + ctx.player.rng.next_float() * 0.4)
    } else {
        (1.0, 1.0)
    };
    let seed = ctx.shared.tick as i64;
    if let Some(packet) = magnetite_entity::sound_packet(name, 7, pos, volume, pitch, seed) {
        ctx.out.effects.push(magnetite_entity::Effect::SoundExcept {
            pos,
            packet,
            player,
        });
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
            Event::Drop(s) => crate::interact::throw(ctx, s, false),
            Event::Throw(s) => crate::interact::throw(ctx, s, true),
            Event::Bundle(name, varied) => bundle_sound(ctx, name, varied),
            Event::Give(s) => give_stack(ctx, s),
            Event::Smelted(taken, used) => {
                let items = menu.own.get(..3).unwrap_or_default().to_vec();
                smelted(ctx, pos, &taken, (&used, &items));
            }
            Event::Ground(base) => {
                if let Some(at) = pos {
                    ground(ctx, at, base);
                }
            }
            Event::Levels(n) => {
                crate::survival::xp::give_levels(
                    ctx.player,
                    n,
                    ctx.shared.tick,
                    &mut ctx.out.effects,
                );
            }
            Event::LevelEvent(event) => {
                if let Some(p) = pos {
                    with_level(ctx, |l| l.level_event(event, p, 0));
                }
            }
            Event::Sound(name, v, p) => {
                // Results taken in one tick ring once.
                let now = Some(ctx.shared.tick);
                let result = name.starts_with("minecraft:ui.");
                if result && std::mem::replace(&mut menu.x.last_sound, now) == now {
                    continue;
                }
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
            Event::Crafted(id, items) => recipe_used(ctx.player, id, &items),
            Event::Made(s) => {
                if matches!(menu.kind, Kind::Inventory | Kind::Crafting) {
                    crate::menu_asks::crafted(ctx.id, &s);
                }
                let kind = crate::stats::Kind::Crafted;
                crate::stats::item(ctx.player, kind, s.item, s.count.max(1));
            }
            Event::Unlock(_) => {}
            Event::AnvilUsed => {
                if let Some(p) = pos {
                    anvil_used(ctx, menu, p);
                }
            }
            Event::Trade(i) => {
                crate::stats::custom(ctx.player, "minecraft:traded_with_villager", 1);
                // Only a trader in the world counts.
                if merchant != 0 {
                    let result = menu.x.offers.get(i).map(|o| ItemF::of(&o.result));
                    crate::advancements::fire(ctx.player, "minecraft:villager_trade", || {
                        let item = Arg::Item(result.unwrap_or_else(ItemF::air));
                        vec![("villager", Arg::EntId(merchant)), ("item", item)]
                    });
                }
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
                        reward: fix.as_ref().map_or(merchant != 0, |f| f.reward),
                        orb: menu.x.offers.get(i).is_some_and(|o| !o.no_orb),
                        fixed,
                    });
                }
                if let Some(s) = sim(ctx) {
                    send_offers(s, menu);
                }
            }
            Event::Enchanted(paid) => {
                let pitch = ctx.player.rng.next_float() * 0.1 + 0.9;
                if let Some(p) = pos {
                    let at = p.map(|c| f64::from(c) + 0.5);
                    let name = "minecraft:block.enchantment_table.use";
                    with_level(ctx, |l| l.sound(at, name, 1.0, pitch));
                }
                crate::stats::custom(ctx.player, "minecraft:enchant_item", 1);
                crate::advancements::fire(ctx.player, "minecraft:enchanted_item", || {
                    let item = menu.own.first().map_or_else(ItemF::air, ItemF::of);
                    let levels = Arg::Num(f64::from(paid));
                    vec![("item", Arg::Item(item)), ("levels", levels)]
                });
                if let Some(s) = sim(ctx) {
                    s.menus.enchant_seed = with_level_seed(s);
                    inv::enchant_reseed(menu, s.menus.enchant_seed);
                }
            }
            Event::Beacon(..) | Event::CrafterSlot => {}
            Event::TradeResult(offer, result) => {
                crate::menu_events::trade_result(ctx.id, menu, offer, &result);
                let paid = menu.own.iter().take(2).any(|s| !s.is_empty());
                if merchant != 0
                    && paid
                    && let Some(s) = sim(ctx)
                {
                    s.menus.nods.push((merchant, !result.is_empty()));
                }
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

// A player who uses a recipe learns it.
fn recipe_used(player: &mut GameEntity, id: String, items: &[ItemStack]) {
    let learned = player.player().is_some_and(|p| {
        let r = inv::recipes().get(&id);
        r.is_none_or(|r| p.menus.known.contains(&r.display_id))
    });
    if !learned {
        set_recipes(player, true, std::slice::from_ref(&id));
    }
    crate::advancements::fire(player, "minecraft:recipe_crafted", || {
        let items = items.iter().map(ItemF::of).collect();
        vec![
            ("recipes", Arg::Str(id)),
            ("ingredients", Arg::Items(items)),
        ]
    });
}

// The player took a cooked stack and gets the experience of its recipes.
fn smelted(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    pos: Option<[i32; 3]>,
    taken: &ItemStack,
    (used, items): (&[(String, i32)], &[ItemStack]),
) {
    use magnetite_entity::{Effect, GameOp};
    let worth = with_level(ctx, |l| inv::furnace::experience(used, || l.next_float()));
    for xp in worth {
        let taker = Some((ctx.id, taken));
        let xp = pos.map_or(xp, |p| magnetite_block::asks::furnace_exp(p, taker, xp));
        let award = Award::new(ctx.player.pos, xp, OrbReason::Furnace).by(Some(ctx.id), None);
        ctx.out.effects.push(Effect::Game(GameOp::Award(award)));
    }
    for (id, _) in used {
        recipe_used(ctx.player, id.clone(), items);
    }
}

// A grindstone gives back experience and grinds.
fn ground(ctx: &mut PlayerCtx<'_, '_, '_>, pos: [i32; 3], base: i32) {
    const GRINDS: i32 = 1042;
    let trigger = Some(ctx.id);
    with_level(ctx, |l| {
        let xp = match base {
            0 => 0,
            _ => base + l.next_int(base),
        };
        let xp = magnetite_block::asks::furnace_exp(pos, None, xp);
        magnetite_block::loot::award_xp(l, pos, xp, OrbReason::Grindstone, trigger);
        l.level_event(GRINDS, pos, 0);
    });
}

fn with_level_seed(s: &PlayerSim) -> i32 {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as i64);
    ((t ^ i64::from(s.menus.enchant_seed).wrapping_mul(0x9E37_79B9)) >> 7) as i32
}

// An anvil may wear down after each use.
fn anvil_used(ctx: &mut PlayerCtx<'_, '_, '_>, menu: &Menu, pos: [i32; 3]) {
    const STEPS: [&str; 3] = [
        "minecraft:anvil",
        "minecraft:chipped_anvil",
        "minecraft:damaged_anvil",
    ];
    let creative = ctx.player.player().is_some_and(|p| p.creative);
    let state = with_level(ctx, |l| l.block(pos));
    let step = STEPS.iter().position(|&s| s == bs::name(state));
    let next = step
        .filter(|_| !creative && with_level(ctx, |l| l.next_float() < 0.12))
        .and_then(|i| crate::menu_asks::anvil_wear(ctx.id, pos, menu, i as i32 + 1));
    with_level(ctx, |l| {
        let Some(next) = next else {
            l.level_event(1030, pos, 0);
            return;
        };
        match usize::try_from(next).ok().and_then(|n| STEPS.get(n)) {
            Some(name) => {
                let worn = bs::copy_props(state, bs::default_of(name));
                magnetite_block::set_block(l, pos, worn, flags::CLIENTS);
                l.level_event(1030, pos, 0);
            }
            None => {
                magnetite_block::set_block(l, pos, 0, flags::ALL);
                l.level_event(1029, pos, 0);
            }
        }
    });
}

// Recipe book

// Bit of a recipe the player has not looked at yet.
const FRESH: u8 = 2;

// Sends the whole recipe book.
fn send_book(s: &PlayerSim) {
    let all = inv::recipes();
    let entry = |&i: &i32| {
        let contents = inv::display(all.all.get(i as usize)?)?;
        let flags = if s.menus.fresh.contains(&i) { FRESH } else { 0 };
        Some(RecipeBookAddEntry { contents, flags })
    };
    s.link.send(&RecipeBookAdd {
        entries: s.menus.known.iter().filter_map(entry).collect(),
        replace: true,
    });
}

/// Sends the recipe list again.
pub(crate) fn send_recipes(link: &magnetite_net::Link) {
    link.send_raw(recipes_packet());
}

// The recipe list is the same for every player.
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
    // Pulses sent before the player came reach nobody new.
    s.menus.last_pulse = pulses().lock().0;
    let mut base = std::mem::replace(base_menu(&mut s.menus), inv::inventory_menu(0));
    base.inv = s.inventory.slots.clone();
    base.broadcast_full();
    send_out(s, &mut base);
    s.menus.base = Some(base);
    send_book(s);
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
                use magnetite_command::GameMode;
                let (id, pos) = (ctx.id, open_pos(ctx));
                let host = ctx.shared.host;
                let builds = sim(ctx).is_some_and(|s| {
                    matches!(s.game_mode, GameMode::Survival | GameMode::Creative)
                });
                interact(ctx, p.container_id, |m| {
                    crate::menu_asks::button(host, (id, pos), builds, m, p.button_id);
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
                let (id, cid) = (ctx.id, open_id(ctx));
                interact(ctx, cid, |m| {
                    if m.kind != Kind::Merchant {
                        return;
                    }
                    if crate::menu_asks::trade_select(id, m, p.item) {
                        m.broadcast_full();
                    } else {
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
                input::place_recipe(ctx, p);
            }
        }
        sb::BUNDLE_ITEM_SELECTED => {
            if let Ok(p) = SelectBundleItem::decode(&mut r) {
                input::pick_in_bundle(ctx, &p);
            }
        }
        sb::SET_CREATIVE_MODE_SLOT => {
            // Items of other players are not even read.
            if sim(ctx).is_none_or(|s| !s.creative) {
                return;
            }
            match magnetite_protocol::decode_exact::<SetCreativeModeSlot>(r) {
                Ok(p) => input::creative_slot(ctx, p),
                Err(e) => {
                    let why = format!("Invalid creative item: {e}");
                    crate::player_events::kick_illegal(ctx.player, &why);
                }
            }
        }
        sb::RECIPE_BOOK_CHANGE_SETTINGS => {
            if let Ok(p) = RecipeBookChangeSettings::decode(&mut r) {
                let book = p.book_type.clamp(0, 3);
                crate::menu_asks::recipe_book(ctx.id, book, p.open, p.filtering);
                if let Some(s) = sim(ctx) {
                    s.menus.settings[book as usize] = (p.open, p.filtering);
                }
            }
        }
        sb::RECIPE_BOOK_SEEN_RECIPE => {
            if let Ok(p) = RecipeBookSeenRecipe::decode(&mut r)
                && let Some(s) = sim(ctx)
            {
                s.menus.fresh.remove(&p.recipe);
            }
        }
        sb::EDIT_BOOK => {
            if let Ok(p) = EditBook::decode(&mut r) {
                edit_book(ctx, p);
            }
        }
        _ => {}
    }
}

// Block of the open menu.
fn open_pos(ctx: &mut PlayerCtx<'_, '_, '_>) -> Option<[i32; 3]> {
    sim(ctx).and_then(|s| s.menus.open.as_ref().and_then(|o| o.pos))
}

fn open_id(ctx: &mut PlayerCtx<'_, '_, '_>) -> i32 {
    sim(ctx)
        .and_then(|s| s.menus.open.as_ref().map(|o| o.menu.id))
        .unwrap_or(0)
}

// Whether the player can still use what is behind a menu.
fn usable(ctx: &mut PlayerCtx<'_, '_, '_>, open: &Open) -> bool {
    if open.menu.kind == Kind::Merchant && open.merchant != 0 {
        return crate::villager_life::still_trading(ctx, open.merchant);
    }
    if let Backing::Entity(eid) = open.backing {
        return match open.menu.kind {
            Kind::Mount(cols) => crate::mount_menu::still_valid(ctx, eid, cols),
            _ => crate::mount_menu::in_reach(ctx, eid).is_some(),
        };
    }
    let Some(p) = open.pos else {
        let loaded = |l: &dyn Level| open.backing.blocks().iter().all(|&p| l.is_loaded(p));
        return with_level(ctx, |l| !loaded(l) || open.stands(l));
    };
    let alive = with_level(ctx, |l| match open.backing {
        Backing::None => station_stands(open.menu.kind, bs::name(l.block(p))),
        Backing::Lectern(_) => l
            .block_entity(p)
            .is_some_and(|be| be.data.contains_key("Book")),
        Backing::Ender => bs::name(l.block(p)) == "minecraft:ender_chest",
        _ => open.stands(l),
    });
    alive && within_reach(ctx.player, p)
}

// Whether the open menu of a player still works. One that does not closes in the next tick.
fn open_works(ctx: &mut PlayerCtx<'_, '_, '_>) -> bool {
    let Some(open) = sim(ctx).and_then(|s| s.menus.open.take()) else {
        return true;
    };
    let works = usable(ctx, &open);
    if let Some(s) = sim(ctx) {
        s.menus.open = Some(open);
    }
    works
}

/// Runs a change on a menu with the inventory and block entity synced around it.
fn interact(ctx: &mut PlayerCtx<'_, '_, '_>, container_id: i32, f: impl FnOnce(&mut Menu)) {
    if container_id != 0 && !open_works(ctx) {
        return;
    }
    let Some(s) = sim(ctx) else { return };
    let mut open = if container_id == 0 {
        let menu = std::mem::replace(base_menu(&mut s.menus), inv::inventory_menu(0));
        Open {
            menu,
            backing: Backing::None,
            pos: None,
            merchant: 0,
            dim: String::new(),
            quiet: false,
            kinds: Vec::new(),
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
    let shared = open.backing.shared();
    let _turn = shared.as_ref().map(|s| s.turn.lock());
    sync_in(ctx, &mut open);
    let inputs = crate::menu_events::inputs(&open.menu);
    f(&mut open.menu);
    let who = (ctx.id, open.pos);
    crate::menu_events::prepare(ctx.shared.host, who, &mut open.menu, inputs);
    if let Some(maps) = sim(ctx).map(|s| s.maps.clone()) {
        crate::maps::post_process_menu(&maps, &mut open.menu, [ctx.player.pos.x, ctx.player.pos.z]);
    }
    sync_out(ctx, &mut open);
    open.menu.broadcast_changes();
    if let Some(s) = sim(ctx) {
        send_out(s, &mut open.menu);
        if container_id == 0 {
            keep_base(s, open.menu);
        } else {
            s.menus.open = Some(open);
        }
    }
}

fn click(ctx: &mut PlayerCtx<'_, '_, '_>, p: ContainerClick) {
    let player_id = ctx.id;
    let Some(s) = sim(ctx) else { return };
    let cid = p.container_id;
    // A click belongs to the menu that is open now.
    if s.menus.open.as_ref().map_or(0, |o| o.menu.id) != cid {
        return;
    }
    if s.game_mode == magnetite_command::GameMode::Spectator && p.input == DRAG {
        interact(ctx, cid, Menu::broadcast_full);
        return;
    }
    // Native plugin event first.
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
    let menu = s.menus.open.as_ref().map(|o| &o.menu);
    let menu = menu.or(s.menus.base.as_ref());
    if menu.is_some_and(|m| !m.is_valid_slot(i32::from(p.slot))) {
        return;
    }
    interact_click(ctx, cid, p);
}

// Takes what plugins wrote while a menu event ran. True when there was something.
fn take_plugin_writes(ctx: &mut PlayerCtx<'_, '_, '_>, open: &mut Open) -> bool {
    crate::survival::adopt_plugin_writes(ctx.player);
    let written = ctx.shared.host.written_slots(ctx.id);
    let stale = matches!(&open.backing, Backing::Shared(view) if view.stale());
    let any = stale || !written.is_empty();
    for (slot, stack) in written {
        if slot == crate::settle::CURSOR {
            open.menu.carried = stack;
        } else if let Some(p) = ctx.player.player_mut() {
            crate::plugins::put_slot(p, slot, stack);
        }
    }
    if any {
        sync_in(ctx, open);
    }
    any
}

/// Click input of a drag over slots.
const DRAG: i32 = 5;

fn interact_click(ctx: &mut PlayerCtx<'_, '_, '_>, cid: i32, p: ContainerClick) {
    if cid != 0 && !open_works(ctx) {
        return;
    }
    let Some(s) = sim(ctx) else { return };
    let mut open = if cid == 0 {
        let menu = std::mem::replace(base_menu(&mut s.menus), inv::inventory_menu(0));
        Open {
            menu,
            backing: Backing::None,
            pos: None,
            merchant: 0,
            dim: String::new(),
            quiet: false,
            kinds: Vec::new(),
        }
    } else {
        s.menus.open.take().expect("checked")
    };
    let shared = open.backing.shared();
    let _turn = shared.as_ref().map(|s| s.turn.lock());
    sync_in(ctx, &mut open);
    // Only the inventory menu has the worn slots.
    let worn = (cid == 0).then(|| crate::player_equip::worn(ctx.player));
    let mut full = p.state_id != open.menu.state_id;
    let plugin = cid != 0 && sim(ctx).is_some_and(|s| s.menus.plugin == Some(cid));
    let crafting = matches!(open.menu.kind, Kind::Inventory | Kind::Crafting);
    let mut dragged = None;
    let (host, id) = (ctx.shared.host, ctx.id);
    let mut veto = if p.input == DRAG {
        let drag = open.menu.ending_drag(i32::from(p.button));
        let asked = drag.map(|d| {
            crate::plugin_menus::live(host, id, &mut open.menu, |m| {
                crate::plugin_events::menu_drag(id, plugin, m, &d)
            })
        });
        match asked {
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
    } else if crate::plugin_events::listening(magnetite_jvm::events::INVENTORY_CLICK) {
        let (slot, button) = (i32::from(p.slot), i32::from(p.button));
        crate::plugin_menus::live(host, id, &mut open.menu, |m| {
            crate::plugin_events::menu_click(id, plugin, m, slot, button, p.input)
        })
    } else {
        // A spectator only looks unless a listener allows the click.
        crate::survival::is_spectator(ctx.player)
    };
    full |= take_plugin_writes(ctx, &mut open);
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
                    send_offers(s, &open.menu);
                }
            }
        }
    }
    if veto {
        full = true;
    } else if open.menu.is_valid_slot(i32::from(p.slot)) {
        // The shelves may have changed since the table was opened.
        if open.menu.kind == Kind::Enchanting
            && let Some(at) = open.pos
        {
            open.menu.x.levels = with_level(ctx, |l| count_bookshelves(l, at));
        }
        let grid_before = crafting.then(|| open.menu.own.clone());
        let inputs = crate::menu_events::inputs(&open.menu);
        open.menu
            .click(i32::from(p.slot), i32::from(p.button), p.input);
        if let Some(carried) = dragged {
            open.menu.carried = carried;
            full = true;
        }
        if let Some(before) = grid_before {
            crate::menu_events::grid_changed(ctx.id, &mut open.menu, &before);
        }
        crate::menu_events::crafter_changed(ctx.id, &mut open.menu);
        if let Some(fix) = trade
            && crate::menu_events::trade_taken(&mut open.menu, &fix)
            && let Some(s) = sim(ctx)
        {
            s.menus.trade_fix = Some(fix);
        }
        let who = (ctx.id, open.pos);
        crate::menu_events::prepare(ctx.shared.host, who, &mut open.menu, inputs);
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
            keep_base(s, open.menu);
        } else {
            s.menus.open = Some(open);
        }
    }
}

fn close(ctx: &mut PlayerCtx<'_, '_, '_>, cid: i32) {
    if cid == 0 {
        crate::plugin_events::own_menu_close(ctx.id, CloseReason::Player as i32);
        interact(ctx, 0, |m| m.removed());
        return;
    }
    if sim(ctx).is_some_and(|s| s.menus.open.as_ref().is_some_and(|o| o.menu.id == cid)) {
        close_open(ctx, false, CloseReason::Player as i32);
    }
}

/// Closes what a player looks at before it leaves its world.
pub(crate) fn leave_world(ctx: &mut PlayerCtx<'_, '_, '_>) {
    if sim(ctx).is_some_and(|s| s.menus.open.is_some()) {
        close_open(ctx, true, CloseReason::Unloaded as i32);
    } else {
        crate::plugin_events::own_menu_close(ctx.id, CloseReason::Unloaded as i32);
    }
}

fn set_beacon(ctx: &mut PlayerCtx<'_, '_, '_>, p: SetBeacon) {
    let cid = open_id(ctx);
    let Some(pos) = sim(ctx).and_then(|s| s.menus.open.as_ref().and_then(|o| o.pos)) else {
        return;
    };
    let id = ctx.id;
    let mut refused = false;
    interact(ctx, cid, |m| {
        if m.kind != Kind::Beacon {
            return;
        }
        if !stack::in_tag(m.own[0].item, "minecraft:beacon_payment_items") {
            refused = true;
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
            refused = true;
            return;
        }
        let effect = |v: Option<VarInt>| v.map(|v| v.0);
        let picked = (effect(p.primary), effect(p.secondary));
        let Some(choice) = crate::menu_asks::beacon_choice(id, pos, picked.0, picked.1) else {
            return;
        };
        if choice.pays {
            let mut pay = m.own[0].clone();
            pay.count -= 1;
            m.own[0] = if pay.count <= 0 {
                ItemStack::empty()
            } else {
                pay
            };
        }
        m.x.primary = choice.primary.map_or(0, |v| v + 1);
        m.x.secondary = choice.secondary.map_or(0, |v| v + 1);
        m.events.push(Event::Beacon(m.x.primary, m.x.secondary));
    });
    if refused {
        crate::player_events::kick_invalid(ctx.player, "generic", "ILLEGAL_ACTION");
        return;
    }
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
            if beam_clear(l, pos) {
                let at = pos.map(|v| f64::from(v) + 0.5);
                l.sound(at, "minecraft:block.beacon.power_select", 1.0, 1.0);
            }
        });
    }
    close_open(ctx, true, CloseReason::Player as i32);
}

// Short pages and wide letters leave less room in a book.
fn too_large(pages: &[String]) -> bool {
    const PAGE: f64 = 2560.0;
    const SHARE: f64 = 0.98;
    let (mut used, mut room) = (0, PAGE);
    for page in pages {
        let letters = page.encode_utf16().count();
        used += page.len();
        room += PAGE * (letters as f64 / 255.0).clamp(0.1, 1.0) * SHARE;
        let wide = page.encode_utf16().filter(|c| *c > 127).count();
        if wide > 1 {
            room -= wide as f64;
        }
    }
    used as f64 > room
}

fn edit_book(ctx: &mut PlayerCtx<'_, '_, '_>, p: EditBook) {
    let pid = ctx.id;
    if too_large(&p.pages) {
        crate::player_events::kick_illegal(ctx.player, "Book too large!");
        return;
    }
    let tick = ctx.shared.tick;
    let Some(s) = sim(ctx) else { return };
    if s.actions.book_tick.is_some_and(|last| last + 20 > tick) {
        crate::player_events::kick_illegal(ctx.player, "Book edited too quickly!");
        return;
    }
    s.actions.book_tick = Some(tick);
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
    // Paper asks the edit book event with the old and new pages.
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
    // A signed book keeps everything else on the stack.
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
            resolved: true,
        };
        out.item = stack::item_id("minecraft:written_book");
        stack::clear_component(&mut out, "writable_book_content");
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

/// Runs the menu records plugins sent.
pub(crate) fn run_plugin_ops(ctx: &mut PlayerCtx<'_, '_, '_>) {
    let Some(s) = sim(ctx) else { return };
    let ops = std::mem::take(&mut s.menus.plugin_ops);
    if ops.is_empty() {
        return;
    }
    for (op, data) in ops {
        plugin_op(ctx, op, &data);
    }
    if let Some(s) = sim(ctx)
        && let Some(open) = &s.menus.open
    {
        crate::plugin_menus::publish(&s.host, &open.menu, behind(open), open.merchant);
    }
}

// True while a block can still run the menu of a work station.
fn station_stands(kind: Kind, name: &str) -> bool {
    match kind {
        Kind::Crafting => name == "minecraft:crafting_table",
        Kind::Anvil => name.ends_with("anvil"),
        Kind::Enchanting => name == "minecraft:enchanting_table",
        Kind::Grindstone => name == "minecraft:grindstone",
        Kind::Loom => name == "minecraft:loom",
        Kind::Cartography => name == "minecraft:cartography_table",
        Kind::Smithing => name == "minecraft:smithing_table",
        Kind::Stonecutter => name == "minecraft:stonecutter",
        _ => true,
    }
}

// True while a block is at most four blocks past the reach of a player.
fn within_reach(player: &GameEntity, block: [i32; 3]) -> bool {
    let range = player
        .player()
        .map_or(4.5, |p| p.survival.attrs.value("block_interaction_range"))
        + 4.0;
    let eye = player.pos + Vec3::new(0.0, player.eye_height(), 0.0);
    let gap = |v: f64, low: i32| (f64::from(low) - v).max(v - f64::from(low) - 1.0).max(0.0);
    let [x, y, z] = block;
    let d2 = gap(eye.x, x).powi(2) + gap(eye.y, y).powi(2) + gap(eye.z, z).powi(2);
    d2 < range * range
}

/// Per tick work for one player.
pub(crate) fn tick_player(ctx: &mut PlayerCtx<'_, '_, '_>) {
    run_plugin_ops(ctx);
    let Some(s) = sim(ctx) else { return };
    s.menus.ticks += 1;
    let ticks = s.menus.ticks;
    if !s.menus.sent_init {
        send_init(ctx);
    }
    if crate::survival::is_dead(ctx.player) {
        close_open(ctx, true, CloseReason::Death as i32);
    }
    input::tell_slots(ctx);
    apply_pulses(ctx);
    let last = sim(ctx).map_or(0, |s| s.menus.last_conduit);
    let seen = crate::conduit::power_player(ctx, last);
    let Some(s) = sim(ctx) else { return };
    s.menus.last_conduit = seen;
    let Some(mut open) = s.menus.open.take() else {
        return;
    };
    // Close when too far away or when the block is gone.
    let keep = usable(ctx, &open);
    // A container that a plugin opened from afar closes with its chunk.
    let far = open.pos.is_none();
    let unloaded = far
        && with_level(ctx, |l| {
            open.backing.blocks().iter().any(|&p| !l.is_loaded(p))
        });
    if !keep || unloaded {
        if let Some(s) = sim(ctx) {
            s.menus.open = Some(open);
        }
        let why = if unloaded {
            CloseReason::Unloaded
        } else {
            CloseReason::CantUse
        };
        close_open(ctx, true, why as i32);
        return;
    }
    let reload = match open.backing {
        // The jukebox menu follows the playlist every tick like its data slot.
        Backing::Chest(_) => ticks % 10 == 0 || open.menu.kind == Kind::Jukebox,
        Backing::None | Backing::Ender | Backing::Beacon(_) => false,
        Backing::Shared(ref view) => view.stale(),
        Backing::Entity(_) => ticks % 4 == 0,
        _ => true,
    };
    if reload {
        sync_in(ctx, &mut open);
        crate::menu_events::crafter_changed(ctx.id, &mut open.menu);
    } else if let Some(s) = sim(ctx) {
        open.menu.reload_inv(&s.inventory.slots);
    }
    if open.merchant > 0 {
        new_offers(ctx, &mut open);
    }
    open.menu.broadcast_changes();
    if let Some(s) = sim(ctx) {
        send_out(s, &mut open.menu);
        crate::plugin_menus::publish(&s.host, &open.menu, behind(&open), open.merchant);
        s.menus.open = Some(open);
    }
}

// Shows offers and prices that changed while the trading screen is open.
fn new_offers(ctx: &mut PlayerCtx<'_, '_, '_>, open: &mut Open) {
    // Safe because the open screen proves that the merchant is in this lease.
    let Some(e) = (unsafe { ctx.shared.entities.get_unchecked(open.merchant) }) else {
        return;
    };
    let known = sim(ctx).map_or(0, |s| s.menus.offer_changes);
    if e.offer_changes() == known {
        return;
    }
    let Some(m) = crate::mobs::trades(e, ctx.player) else {
        return;
    };
    let x = &mut open.menu.x;
    (x.offers, x.merchant_level, x.merchant_xp) = (m.offers, m.level, m.xp);
    if open.menu.own.iter().any(|i| !i.is_empty()) {
        open.menu.slots_changed();
    }
    if let Some(s) = sim(ctx) {
        s.menus.offer_changes = m.changes;
        send_offers(s, &open.menu);
    }
}

// Sends the offers of the open trading screen.
fn send_offers(s: &PlayerSim, menu: &Menu) {
    s.link.send(&MerchantOffers {
        container_id: menu.id,
        offers: menu.x.offers.clone(),
        level: menu.x.merchant_level,
        xp: menu.x.merchant_xp,
        show_progress: menu.x.restocks,
        can_restock: menu.x.restocks,
    });
}

/// Ticks a container block entity such as a furnace or brewing stand.
pub(crate) fn tick_block_entity(level: &mut dyn Level, pos: [i32; 3], kind: &str) {
    init();
    if kind == "minecraft:beacon" {
        tick_beacon(level, pos);
    } else {
        crate::cooking::tick(level, pos, kind);
    }
}

/// Writes ender chest items and the recipe book to vanilla player data.
pub(crate) fn save(player: &GameEntity, tag: &mut Compound) {
    let Some(p) = player.player() else { return };
    let mut c = Compound::new();
    write_items(&mut c, ender_items(p));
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
    let names = |ids: &HashSet<i32>| {
        let name = |&i: &i32| inv::recipes().by_display(i).map(|r| r.id.clone());
        let mut names: Vec<String> = ids.iter().filter_map(name).collect();
        names.sort();
        Tag::List(names.into_iter().map(Tag::String).collect())
    };
    let mut book = Compound::new();
    book.insert("recipes".into(), names(&p.menus.known));
    book.insert("toBeDisplayed".into(), names(&p.menus.fresh));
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

// Display ids of recipes by name.
fn ids_of<'a>(names: impl Iterator<Item = &'a str>) -> impl Iterator<Item = i32> {
    names.filter_map(|n| inv::recipes().get(n).map(|r| r.display_id))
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
        let read = |key: &str| {
            let Some(Tag::List(list)) = book.get(key) else {
                return HashSet::new();
            };
            ids_of(list.iter().filter_map(Tag::as_str)).collect()
        };
        (p.menus.known, p.menus.fresh) = (read("recipes"), read("toBeDisplayed"));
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

/// Adds a stack to a player inventory.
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

/// Unlocks or locks recipes for a player.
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
            // Paper asks the discover event first.
            let flags = match crate::player_events::recipe_discover(pid, &r.id, r.notifies) {
                None => continue,
                Some(true) => 1 | FRESH,
                Some(false) => FRESH,
            };
            p.menus.known.insert(r.display_id);
            p.menus.fresh.insert(r.display_id);
            add.push(RecipeBookAddEntry { contents: d, flags });
            unlocked.push(r.id.clone());
            n += 1;
        } else if !unlock && p.menus.known.remove(&r.display_id) {
            p.menus.fresh.remove(&r.display_id);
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

/// Recipe ids a player knows and the ones not looked at yet.
#[derive(Debug, Default)]
pub(crate) struct Book {
    pub known: Vec<String>,
    pub fresh: Vec<String>,
}

/// The recipe book of a player in names.
pub(crate) fn recipe_book(player: &GameEntity) -> Book {
    recipe_book_in(player, inv::recipes())
}

/// The recipe book of a player in names of a recipe list.
pub(crate) fn recipe_book_in(player: &GameEntity, all: &inv::Recipes) -> Book {
    let names = |ids: &HashSet<i32>| {
        let name = |&i: &i32| all.all.get(i as usize).map(|r| r.id.clone());
        ids.iter().filter_map(name).collect()
    };
    player.player().map_or_else(Book::default, |p| Book {
        known: names(&p.menus.known),
        fresh: names(&p.menus.fresh),
    })
}

/// Restores known recipes after a reload and sends the recipe list and the whole book again.
pub(crate) fn reload_recipe_book(player: &mut GameEntity, book: &Book) {
    let Some(p) = player.player_mut() else {
        return;
    };
    p.menus.known = ids_of(book.known.iter().map(String::as_str)).collect();
    p.menus.fresh = ids_of(book.fresh.iter().map(String::as_str)).collect();
    p.link.send_raw(recipes_packet());
    send_book(p);
}

/// Counts or removes matching items by id or tag. Zero only counts.
pub(crate) fn clear_items(player: &mut GameEntity, item: Option<&str>, max: i32) -> i32 {
    let Some(p) = player.player_mut() else {
        return 0;
    };
    let tag = item.and_then(|i| i.strip_prefix('#'));
    let id = item.filter(|i| !i.starts_with('#')).map(stack::item_id);
    let mut total = 0;
    // Takes what is still wanted from a stack. True when the stack changed.
    let mut take = |s: &mut ItemStack| {
        let hit = match (tag, id) {
            (Some(t), _) => stack::in_tag(s.item, t),
            (_, Some(i)) => s.item == i,
            _ => true,
        };
        let wanted = if max <= 0 {
            s.count
        } else {
            s.count.min(max - total)
        };
        if s.is_empty() || !hit || wanted <= 0 {
            return false;
        }
        total += wanted;
        if max == 0 {
            return false;
        }
        s.count -= wanted;
        if s.count <= 0 {
            *s = ItemStack::empty();
        }
        true
    };
    let mut mirror = p.host.inventory.lock();
    for (slot, s) in p.inventory.slots.iter_mut().enumerate() {
        if take(s) {
            mirror[slot] = s.clone();
            p.link.send(&SetPlayerInventory {
                slot: slot as i32,
                item: s.clone(),
            });
        }
    }
    drop(mirror);
    crate::gameevents::lose_armor(p);
    for s in &mut p.menus.worn_extra {
        take(s);
    }
    // The crafting grid and the cursor count as well.
    let mut base = std::mem::replace(base_menu(&mut p.menus), inv::inventory_menu(0));
    let mut changed = false;
    for s in &mut base.own[1..] {
        changed |= take(s);
    }
    let mut open = p.menus.open.take();
    let shown = open.as_mut().map_or(&mut base, |o| &mut o.menu);
    changed |= take(&mut shown.carried);
    if changed {
        base.slots_changed();
        let shown = open.as_mut().map_or(&mut base, |o| &mut o.menu);
        shown.reload_inv(&p.inventory.slots);
        shown.broadcast_changes();
        send_out(p, shown);
    }
    p.menus.open = open;
    keep_base(p, base);
    total
}

/// The menu with the crafting grid of the own inventory.
pub(crate) fn own_grid(player: &mut GameEntity) -> Option<&mut Menu> {
    Some(base_menu(&mut player.player_mut()?.menus))
}

/// Sets a slot by vanilla slot name such as hotbar.0.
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

/// Registers the crafter hook with the redstone code.
pub(crate) fn init() {
    INIT.call_once(|| magnetite_block::redstone::set_crafter_hook(crafter_craft));
}

/// Crafts for a powered crafter and ejects the result in front of it.
fn crafter_craft(level: &mut dyn Level, pos: [i32; 3], state: u32) {
    let items = read_chest(level, pos, 9);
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
    let Some(mut result) = crate::plugin_events::crafter_craft(dim, pos, &result, &r.id) else {
        return;
    };
    if result.is_empty() {
        level.level_event(1050, pos, 0);
        return;
    }
    crafter::crafter_start_crafting(level, pos);
    level.finish_map(&mut result);
    let front = crafter::crafter_front(state);
    for made in std::iter::once(result).chain(r.remaining(&grid)) {
        if made.is_empty() || !crafter::crafter_eject(level, pos, state, made) {
            continue;
        }
        let centre = Vec3::from_array(pos.map(|v| f64::from(v) + 0.5));
        let reach = Vec3::new(8.5, 8.5, 8.5);
        level.trigger(
            Audience::Area(Aabb::new(centre - reach, centre + reach)),
            "minecraft:crafter_recipe_crafted",
            vec![
                ("recipes", TArg::Str(r.id.clone())),
                ("ingredients", TArg::Items(items.clone())),
            ],
        );
        level.level_event(1049, pos, 0);
        level.level_event(2010, pos, front.id() as i32);
    }
    let mut left = read_chest(level, pos, 9);
    for s in left.iter_mut().filter(|s| !s.is_empty()) {
        s.count -= 1;
        if s.count <= 0 {
            *s = ItemStack::empty();
        }
    }
    if let Some(be) = level.block_entity_mut(pos) {
        write_items(&mut be.data, &left);
    }
}

/// A beacon effect pulse waiting for the players in range to pick it up.
struct Pulse {
    id: u64,
    time: i64,
    // Dimension of the beacon.
    dim: u8,
    pos: [i32; 3],
    range: f64,
    levels: i32,
    primary: Option<String>,
    secondary: Option<String>,
    // Build height of the dimension.
    height: f64,
}

fn pulses() -> &'static Mutex<(u64, Vec<Pulse>)> {
    static P: OnceLock<Mutex<(u64, Vec<Pulse>)>> = OnceLock::new();
    P.get_or_init(Default::default)
}

// Pyramid layers under a beacon.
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

// Whether the beam reaches the top of the beacon world.
fn beam_clear(level: &dyn Level, pos: [i32; 3]) -> bool {
    (pos[1] + 1..=level.dim_type().max_y()).all(|y| {
        let st = level.block([pos[0], y, pos[2]]);
        magnetite_data::light::dampening(st) < 15 || bs::is(st, "bedrock")
    })
}

// A beacon lights up when its base is complete and goes out when it breaks.
fn beacon_switched(level: &mut dyn Level, pos: [i32; 3], levels: i32) {
    let on = levels > 0;
    magnetite_block::asks::beacon_state(pos, on);
    let name = if on { "activate" } else { "deactivate" };
    let at = pos.map(|v| f64::from(v) + 0.5);
    level.sound(at, &format!("minecraft:block.beacon.{name}"), 1.0, 1.0);
    if on {
        let args = vec![("level", magnetite_entity::TArg::Num(f64::from(levels)))];
        let [x, y, z] = pos.map(f64::from);
        let area = Aabb::new(
            Vec3::new(x - 10.0, y - 9.0, z - 10.0),
            Vec3::new(x + 10.0, y + 5.0, z + 10.0),
        );
        level.trigger(Audience::Area(area), "minecraft:construct_beacon", args);
    }
}

fn tick_beacon(level: &mut dyn Level, pos: [i32; 3]) {
    let t = level.game_time();
    if t % 80 != 0 {
        return;
    }
    // The base is measured only while the beam is up.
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
    let before = be.data.insert("Levels".into(), Tag::Int(levels));
    let was_on = before.and_then(|t| t.as_i64()).is_some_and(|v| v > 0);
    if was_on != (levels > 0) {
        beacon_switched(level, pos, levels);
    }
    if levels <= 0 {
        return;
    }
    let at = pos.map(|v| f64::from(v) + 0.5);
    level.sound(at, "minecraft:block.beacon.ambient", 1.0, 1.0);
    let Some(be) = level.block_entity(pos) else {
        return;
    };
    // A plugin may set its own range.
    let own = be.data.get("Paper.Range").and_then(Tag::as_f64);
    let range = own
        .filter(|d| *d >= 0.0)
        .unwrap_or(f64::from(levels * 10 + 10));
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

/// An effect a beacon gives.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Gift {
    beacon: [i32; 3],
    effect: String,
    amplifier: i32,
    ticks: i32,
    primary: bool,
}

// Effects of pulses after the last one seen whose box holds a player.
fn pulse_effects(
    list: &[Pulse],
    last: u64,
    dim: Option<u8>,
    b: &magnetite_entity::Aabb,
) -> (u64, Vec<Gift>) {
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
        let same = x.primary == x.secondary;
        let gift = |effect: &String, amplifier: i32, primary: bool| Gift {
            beacon: x.pos,
            effect: effect.clone(),
            amplifier,
            ticks: (9 + x.levels * 2) * 20,
            primary,
        };
        todo.push(gift(primary, i32::from(x.levels >= 4 && same), true));
        if x.levels >= 4
            && !same
            && let Some(secondary) = &x.secondary
        {
            todo.push(gift(secondary, 0, false));
        }
    }
    (newest, todo)
}

// Asks plugins about an effect a beacon gives a player. None when cancelled.
fn beacon_gift(player: i32, gift: &Gift) -> Option<crate::survival::ActiveEffect> {
    use crate::survival::ActiveEffect;
    use magnetite_entity::plugin_hooks::{self as hooks, ids};
    let mut eff = ActiveEffect::named(&gift.effect, gift.amplifier, gift.ticks)?;
    eff.ambient = true;
    let Some(mut a) = hooks::fire(ids::BEACON_EFFECT, |p| {
        p.pos(gift.beacon)
            .int(player)
            .int(i32::from(gift.primary))
            .str(&gift.effect)
            .int(eff.duration)
            .int(eff.amplifier);
        for on in [eff.ambient, eff.visible, eff.icon] {
            p.int(i32::from(on));
        }
    }) else {
        return Some(eff);
    };
    if a.cancelled() {
        return None;
    }
    let Some(name) = a.str() else {
        return Some(eff);
    };
    let ticks = a.int()?;
    let mut given = ActiveEffect::named(&name, a.int()?, ticks)?;
    given.ambient = a.int()? != 0;
    given.visible = a.int()? != 0;
    given.icon = a.int()? != 0;
    Some(given)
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
    for gift in todo {
        if let Some(eff) = beacon_gift(ctx.id, &gift) {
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
    /// Stacks to drop where the player stood.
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
        let lids = open.lids().into_iter();
        out.viewers = lids.map(|q| (open.dim.clone(), q)).collect();
        if backing_is_ender(&open.backing) {
            p.menus.ender.clone_from(&open.menu.own);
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

/// Players and mobs with a container open.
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

/// Both halves of a chest.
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
        p.host.cursor.lock().clone_from(&s);
        open.menu.carried = s;
        return;
    }
    let mut base = std::mem::replace(base_menu(&mut p.menus), inv::inventory_menu(0));
    base.inv = p.inventory.slots.clone();
    base.carried = s;
    base.broadcast_changes();
    send_out(p, &mut base);
    keep_base(p, base);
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
    set_grid_slot(p, 1 + i, s);
}

// Puts a stack in a slot of the crafting grid. Slot 0 is the result.
fn set_grid_slot(p: &mut PlayerSim, i: usize, s: ItemStack) {
    let mut base = std::mem::replace(base_menu(&mut p.menus), inv::inventory_menu(0));
    base.inv = p.inventory.slots.clone();
    base.put(i, s);
    if p.menus.open.is_none() {
        base.broadcast_changes();
        send_out(p, &mut base);
    }
    keep_base(p, base);
}

/// Body or saddle stack of a player by index.
pub(crate) fn extra_worn(p: &PlayerSim, i: usize) -> ItemStack {
    p.menus
        .worn_extra
        .get(i)
        .cloned()
        .unwrap_or_else(ItemStack::empty)
}

/// Puts the body or saddle stack of a player by index.
pub(crate) fn set_extra_worn(p: &mut PlayerSim, i: usize, s: ItemStack) {
    if let Some(slot) = p.menus.worn_extra.get_mut(i) {
        *slot = s;
    }
}

// Items in the ender chest of a player. The open menu has the newest ones.
fn ender_items(p: &PlayerSim) -> &Vec<ItemStack> {
    match &p.menus.open {
        Some(open) if backing_is_ender(&open.backing) => &open.menu.own,
        _ => &p.menus.ender,
    }
}

/// Stack in a slot of the ender chest of a player.
pub(crate) fn ender_slot(p: &PlayerSim, i: usize) -> ItemStack {
    ender_items(p)
        .get(i)
        .cloned()
        .unwrap_or_else(ItemStack::empty)
}

/// Puts a stack in the ender chest of a player.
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
#[path = "box_lids_tests.rs"]
mod box_lids_tests;
#[cfg(test)]
#[path = "jukebox_menu_tests.rs"]
mod jukebox_menu_tests;

#[cfg(test)]
#[path = "chest_lid_tests.rs"]
mod chest_lid_tests;

#[cfg(test)]
#[path = "robbery_tests.rs"]
mod robbery_tests;

#[cfg(test)]
#[path = "menu_click_tests.rs"]
mod menu_click_tests;
