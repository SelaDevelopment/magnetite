// Menu layouts, slot rules and the per kind behaviour hooks.

use crate::fuel::is_fuel;
use crate::menu::{Event, Kind, Loc, Menu, OFFHAND, Role, Slot, WorkstationState};
use crate::recipe::{Cook, Grid, Recipe, recipes};
use crate::stack::{self, in_tag, is};
use crate::workstations;
use magnetite_entity::item_info;
use magnetite_protocol::types::ItemStack;
use magnetite_text::Component;

fn add(m: &mut Menu, loc: Loc, role: Role) {
    m.slots.push(Slot { loc, role });
}

fn add_player(m: &mut Menu) {
    for i in 9..36 {
        add(m, Loc::Inv(i), Role::Normal);
    }
    for i in 0..9 {
        add(m, Loc::Inv(i), Role::Normal);
    }
}

/// The player inventory menu with the 2x2 grid.
pub fn inventory_menu(id: i32) -> Menu {
    let mut m = Menu::empty(id, Kind::Inventory, Component::default(), 5);
    add(&mut m, Loc::Own(0), Role::Result);
    for i in 1..5 {
        add(&mut m, Loc::Own(i), Role::Input);
    }
    for e in [3u8, 2, 1, 0] {
        add(&mut m, Loc::Inv(36 + e as usize), Role::Armor(e));
    }
    add_player(&mut m);
    add(&mut m, Loc::Inv(OFFHAND), Role::Normal);
    m
}

/// A menu of a kind with its own container slots, title and the player slots.
pub fn new_menu(id: i32, kind: Kind, title: Component) -> Menu {
    let mut m = Menu::empty(id, kind, title, 0);
    let plain = |m: &mut Menu, n: usize| {
        m.own = vec![ItemStack::empty(); n];
        for i in 0..n {
            add(m, Loc::Own(i), Role::Normal);
        }
    };
    match kind {
        Kind::Inventory => return inventory_menu(id),
        Kind::Generic(rows) => plain(&mut m, rows * 9),
        Kind::Generic3x3 => plain(&mut m, 9),
        Kind::Hopper => plain(&mut m, 5),
        // A chest menu with one data slot that starts with no position.
        Kind::Jukebox => {
            plain(&mut m, 27);
            m.data = vec![-1];
        }
        Kind::Shulker => {
            plain(&mut m, 27);
            for s in &mut m.slots {
                s.role = Role::Shulker;
            }
        }
        Kind::Furnace(_) => {
            m.own = vec![ItemStack::empty(); 3];
            add(&mut m, Loc::Own(0), Role::Input);
            add(&mut m, Loc::Own(1), Role::Fuel);
            add(&mut m, Loc::Own(2), Role::Result);
            m.data = vec![0; 4];
        }
        Kind::Crafting => {
            m.own = vec![ItemStack::empty(); 10];
            add(&mut m, Loc::Own(0), Role::Result);
            for i in 1..10 {
                add(&mut m, Loc::Own(i), Role::Input);
            }
        }
        Kind::Stonecutter => {
            m.own = vec![ItemStack::empty(); 2];
            add(&mut m, Loc::Own(0), Role::Input);
            add(&mut m, Loc::Own(1), Role::Result);
            m.data = vec![-1];
            m.x.selected = -1;
        }
        Kind::Smithing => {
            m.own = vec![ItemStack::empty(); 4];
            add(&mut m, Loc::Own(0), Role::Template);
            add(&mut m, Loc::Own(1), Role::Base);
            add(&mut m, Loc::Own(2), Role::Addition);
            add(&mut m, Loc::Own(3), Role::Result);
            m.data = vec![0];
        }
        Kind::Anvil | Kind::Grindstone | Kind::Cartography => {
            m.own = vec![ItemStack::empty(); 3];
            let (a, b) = match kind {
                Kind::Cartography => (Role::Map, Role::MapExtra),
                _ => (Role::Input, Role::Input),
            };
            add(&mut m, Loc::Own(0), a);
            add(&mut m, Loc::Own(1), b);
            add(&mut m, Loc::Own(2), Role::Result);
            if kind == Kind::Anvil {
                m.data = vec![0];
            }
        }
        Kind::Loom => {
            m.own = vec![ItemStack::empty(); 4];
            add(&mut m, Loc::Own(0), Role::Banner);
            add(&mut m, Loc::Own(1), Role::Dye);
            add(&mut m, Loc::Own(2), Role::PatternItem);
            add(&mut m, Loc::Own(3), Role::Result);
            m.data = vec![0];
        }
        Kind::Enchanting => {
            m.own = vec![ItemStack::empty(); 2];
            add(&mut m, Loc::Own(0), Role::EnchantItem);
            add(&mut m, Loc::Own(1), Role::Lapis);
            m.data = vec![0, 0, 0, 0, -1, -1, -1, -1, -1, -1];
            m.x.clue = [-1; 3];
        }
        Kind::Brewing => {
            m.own = vec![ItemStack::empty(); 5];
            for i in 0..3 {
                add(&mut m, Loc::Own(i), Role::BrewBottle);
            }
            add(&mut m, Loc::Own(3), Role::BrewIngredient);
            add(&mut m, Loc::Own(4), Role::BrewFuel);
            m.data = vec![0, 0];
        }
        Kind::Beacon => {
            m.own = vec![ItemStack::empty(); 1];
            add(&mut m, Loc::Own(0), Role::Payment);
            m.data = vec![0, 0, 0];
        }
        Kind::Crafter => {
            m.own = vec![ItemStack::empty(); 10];
            for i in 0..9 {
                add(&mut m, Loc::Own(i), Role::CrafterIn);
            }
            m.data = vec![0; 10];
        }
        Kind::Lectern => {
            m.own = vec![ItemStack::empty(); 1];
            add(&mut m, Loc::Own(0), Role::Book);
            m.data = vec![0];
            return m;
        }
        Kind::Merchant => {
            m.own = vec![ItemStack::empty(); 3];
            add(&mut m, Loc::Own(0), Role::Normal);
            add(&mut m, Loc::Own(1), Role::Normal);
            add(&mut m, Loc::Own(2), Role::Result);
        }
        Kind::Mount(cols) => {
            m.own = vec![ItemStack::empty(); 2 + cols * 3];
            add(&mut m, Loc::Own(0), Role::MountSaddle);
            add(&mut m, Loc::Own(1), Role::MountBody);
            for i in 0..cols * 3 {
                add(&mut m, Loc::Own(2 + i), Role::Normal);
            }
        }
    }
    add_player(&mut m);
    if kind == Kind::Crafter {
        add(&mut m, Loc::Own(9), Role::NoTake);
    }
    m
}

// True when an item is worn in a mount slot by the mount type.
fn mount_fits(m: &Menu, s: &ItemStack, slot: &str) -> bool {
    item_info::equip_slot(s) == Some(slot) && item_info::may_wear(s, m.x.mount.kind)
}

// True when players may wear a stack.
fn player_wears(s: &ItemStack) -> bool {
    let player = magnetite_data::entities::by_name("minecraft:player");
    player.is_some_and(|p| item_info::may_wear(s, p.id))
}

// Shift click in a mount menu.
fn mount_quick_move(m: &mut Menu, i: usize, clicked: ItemStack) -> ItemStack {
    let mut s = clicked.clone();
    let start = m.own.len();
    let n = m.len();
    let ok = if i < start {
        m.move_to(&mut s, start, n, true)
    } else if m.may_place(1, &s) && m.get(1).is_empty() {
        m.move_to(&mut s, 1, 2, false)
    } else if m.may_place(0, &s) && m.get(0).is_empty() {
        m.move_to(&mut s, 0, 1, false)
    } else if start == 2 || !m.move_to(&mut s, 2, start, false) {
        let main_end = start + 27;
        let hot_end = main_end + 9;
        let moved = if i >= main_end && i < hot_end {
            m.move_to(&mut s, start, main_end, false)
        } else if i >= start && i < main_end {
            m.move_to(&mut s, main_end, hot_end, false)
        } else {
            false
        };
        // Vanilla stops the shift click loop here even after a move.
        if moved {
            m.put(i, s);
        }
        return ItemStack::empty();
    } else {
        true
    };
    if !ok {
        return ItemStack::empty();
    }
    m.put(i, s);
    clicked
}

fn is_shulker(s: &ItemStack) -> bool {
    stack::item_name(s.item).ends_with("shulker_box")
}

fn cook_of(kind: u8) -> Cook {
    match kind {
        0 => Cook::Smelting,
        1 => Cook::Blasting,
        _ => Cook::Smoking,
    }
}

/// Slot rules.
pub fn may_place(m: &Menu, i: usize, s: &ItemStack) -> bool {
    match m.slots[i].role {
        Role::Input if m.kind == Kind::Grindstone => workstations::grindstone_accepts(s),
        Role::Normal | Role::Input => true,
        Role::CrafterIn => !m.x.disabled[i],
        Role::MountSaddle => m.x.mount.saddle && mount_fits(m, s, "saddle"),
        Role::MountBody => m.x.mount.body && mount_fits(m, s, "body"),
        Role::Result | Role::NoTake => false,
        Role::Armor(e) => stack::equip_slot(s) == Some(e) && player_wears(s),
        Role::Shulker => !is_shulker(s),
        Role::Fuel => match m.kind {
            Kind::Furnace(k) => is_fuel(s, k),
            _ => false,
        },
        Role::BrewBottle => recipes().accepts_brew_input(s),
        Role::BrewIngredient => recipes().accepts_reagent(s),
        Role::BrewFuel => stack::has(s, "brewing_fuel"),
        Role::EnchantItem => true,
        Role::Lapis => is(s, "minecraft:lapis_lazuli"),
        Role::Payment => in_tag(s.item, "minecraft:beacon_payment_items"),
        Role::Book => is(s, "minecraft:writable_book") || is(s, "minecraft:written_book"),
        Role::Banner => in_tag(s.item, "minecraft:banners"),
        Role::Dye => in_tag(s.item, "minecraft:loom_dyes") && stack::dye_color(s).is_some(),
        Role::PatternItem => {
            in_tag(s.item, "minecraft:loom_patterns") && stack::has(s, "provides_banner_patterns")
        }
        Role::Map => stack::has(s, "map_id"),
        Role::MapExtra => {
            is(s, "minecraft:paper") || is(s, "minecraft:map") || is(s, "minecraft:glass_pane")
        }
        // Smithing slots go by item type.
        Role::Template => {
            let r = recipes();
            r.smithing.iter().any(|&k| match &r.all[k].kind {
                crate::recipe::Kind::SmithTransform { template, .. }
                | crate::recipe::Kind::SmithTrim { template, .. } => template.has_item(s.item),
                _ => false,
            })
        }
        Role::Base => {
            let r = recipes();
            r.smithing.iter().any(|&k| match &r.all[k].kind {
                crate::recipe::Kind::SmithTransform { base, .. }
                | crate::recipe::Kind::SmithTrim { base, .. } => base.has_item(s.item),
                _ => false,
            })
        }
        Role::Addition => {
            let r = recipes();
            r.smithing.iter().any(|&k| match &r.all[k].kind {
                crate::recipe::Kind::SmithTransform { addition, .. }
                | crate::recipe::Kind::SmithTrim { addition, .. } => addition.has_item(s.item),
                _ => false,
            })
        }
    }
}

/// True when pick all may take from a slot.
pub fn can_take_for_pick_all(m: &Menu, i: usize, _carried: &ItemStack) -> bool {
    let whole = matches!(
        m.kind,
        Kind::Inventory | Kind::Crafting | Kind::Stonecutter | Kind::Smithing | Kind::Cartography
    );
    let result = m.slots[i].role == Role::Result;
    m.kind != Kind::Merchant && !(whole && result)
}

/// Pickup rules for result slots.
pub fn result_may_pickup(m: &Menu, _i: usize) -> bool {
    match m.kind {
        Kind::Anvil => workstations::anvil_may_take(m),
        Kind::Grindstone | Kind::Stonecutter | Kind::Smithing | Kind::Loom => {
            !m.own[result_own(m)].is_empty()
        }
        Kind::Merchant => workstations::merchant_may_take(m),
        _ => true,
    }
}

fn result_own(m: &Menu) -> usize {
    match m.kind {
        Kind::Stonecutter => 1,
        Kind::Smithing | Kind::Loom => 3,
        _ => 2,
    }
}

/// What happens after the player takes from a slot.
pub fn on_take(m: &mut Menu, i: usize, taken: &ItemStack) {
    if m.slots[i].role == Role::BrewBottle {
        if let Some(p) = crate::recipe::potion_of(taken) {
            m.events.push(Event::Brewed(p));
        }
        return;
    }
    if m.slots[i].role != Role::Result {
        return;
    }
    if !taken.is_empty() {
        m.events.push(Event::Unlock(taken.item));
    }
    match m.kind {
        Kind::Inventory | Kind::Crafting => craft_take(m, i, taken),
        Kind::Furnace(_) => workstations::furnace_take(m, taken),
        Kind::Stonecutter => workstations::stonecutter_take(m, taken),
        Kind::Smithing => workstations::smithing_take(m, taken),
        Kind::Anvil => workstations::anvil_take(m),
        Kind::Grindstone => workstations::grindstone_take(m),
        Kind::Loom => workstations::loom_take(m),
        Kind::Cartography => workstations::cartography_take(m),
        Kind::Merchant => workstations::merchant_take(m, taken),
        _ => {}
    }
}

pub(crate) fn grid_slots(m: &Menu) -> Vec<usize> {
    m.slots
        .iter()
        .enumerate()
        .filter(|(_, s)| s.role == Role::Input)
        .map(|(i, _)| i)
        .collect()
}

pub(crate) fn grid_of(m: &Menu) -> (usize, Vec<ItemStack>) {
    let slots = grid_slots(m);
    let w = if m.kind == Kind::Inventory { 2 } else { 3 };
    (w, slots.iter().map(|&i| m.get(i).clone()).collect())
}

/// The recipe the crafting grid of a menu holds.
pub fn crafting_recipe(m: &Menu) -> Option<&'static Recipe> {
    let (w, cells) = match m.kind {
        Kind::Inventory | Kind::Crafting => grid_of(m),
        Kind::Crafter => (3, m.own[..9].to_vec()),
        _ => return None,
    };
    recipes().craft(&Grid {
        w,
        h: cells.len() / w,
        cells: &cells,
    })
}

fn craft_take(m: &mut Menu, _i: usize, taken: &ItemStack) {
    let (w, cells) = grid_of(m);
    let h = cells.len() / w;
    let g = Grid {
        w,
        h,
        cells: &cells,
    };
    // Every take costs one of each input with or without a recipe.
    let recipe = recipes().craft(&g);
    let remaining = recipe.map(|r| r.remaining(&g)).unwrap_or_default();
    let id = recipe.map(|r| r.id.clone());
    let slots = grid_slots(m);
    for (n, &s) in slots.iter().enumerate() {
        let mut cur = m.get(s).clone();
        if !cur.is_empty() {
            cur.count -= 1;
            if cur.count <= 0 {
                cur = ItemStack::empty();
            }
        }
        if let Some(rem) = remaining.get(n).filter(|r| !r.is_empty()) {
            if cur.is_empty() {
                cur = rem.clone();
            } else if stack::same_stack(&cur, rem) {
                cur.count += rem.count;
            } else {
                m.events.push(Event::Give(rem.clone()));
            }
        }
        m.put_quiet(s, cur);
    }
    if let Some(id) = id {
        m.events.push(Event::Crafted(id, cells));
    }
    m.events.push(Event::Made(taken.clone()));
    m.slots_changed();
}

/// Recomputes results.
pub fn slots_changed(m: &mut Menu) {
    match m.kind {
        Kind::Inventory | Kind::Crafting => {
            let (w, cells) = grid_of(m);
            let h = cells.len() / w;
            let g = Grid {
                w,
                h,
                cells: &cells,
            };
            let result = recipes()
                .craft(&g)
                .map(|r| r.assemble(&g))
                .unwrap_or_else(ItemStack::empty);
            m.own[0] = result;
        }
        Kind::Furnace(_) => {}
        Kind::Stonecutter => workstations::stonecutter_changed(m),
        Kind::Smithing => workstations::smithing_changed(m),
        Kind::Anvil => workstations::anvil_changed(m),
        Kind::Grindstone => workstations::grindstone_changed(m),
        Kind::Loom => workstations::loom_changed(m),
        Kind::Cartography => workstations::cartography_changed(m),
        Kind::Enchanting => workstations::enchant_changed(m),
        Kind::Merchant => workstations::merchant_changed(m),
        Kind::Crafter => workstations::crafter_changed(m),
        _ => {}
    }
}

/// Container button clicks.
pub fn button(m: &mut Menu, id: i32) -> bool {
    match m.kind {
        Kind::Stonecutter => workstations::stonecutter_button(m, id),
        Kind::Loom => workstations::loom_button(m, id),
        Kind::Enchanting => workstations::enchant_button(m, id),
        Kind::Lectern => workstations::lectern_button(m, id),
        _ => false,
    }
}

/// Turns an empty slot of a crafter on or off.
pub fn slot_state(m: &mut Menu, slot: i32, on: bool) {
    if m.kind == Kind::Crafter && (0..9).contains(&slot) && m.get(slot as usize).is_empty() {
        m.x.disabled[slot as usize] = !on;
        m.data[slot as usize] = i32::from(!on);
        m.events.push(Event::CrafterSlot);
        m.slots_changed();
    }
}

/// Returns inputs to the player when a menu closes.
pub fn removed(m: &mut Menu) {
    let give: Vec<usize> = match m.kind {
        Kind::Inventory | Kind::Crafting => grid_slots(m),
        Kind::Stonecutter => vec![0],
        Kind::Smithing => vec![0, 1, 2],
        Kind::Anvil | Kind::Grindstone | Kind::Cartography => vec![0, 1],
        Kind::Loom => vec![0, 1, 2],
        Kind::Enchanting => vec![0, 1],
        Kind::Merchant => vec![0, 1],
        _ => Vec::new(),
    };
    for s in give {
        let st = m.get(s).clone();
        if !st.is_empty() {
            m.put_quiet(s, ItemStack::empty());
            m.events.push(Event::Give(st));
        }
    }
    // A beacon throws the payment out.
    if m.kind == Kind::Beacon && !m.own[0].is_empty() {
        let payment = std::mem::take(&mut m.own[0]);
        m.events.push(Event::Drop(payment));
    }
}

fn finish_move(
    m: &mut Menu,
    i: usize,
    s: ItemStack,
    clicked: ItemStack,
    drop_rest: bool,
) -> ItemStack {
    m.put(
        i,
        if s.is_empty() {
            ItemStack::empty()
        } else {
            s.clone()
        },
    );
    if s.count == clicked.count {
        return ItemStack::empty();
    }
    // These two only count what did not fit.
    let taken = if matches!(m.kind, Kind::Stonecutter | Kind::Smithing) {
        s.clone()
    } else {
        stack::with_count(&clicked, clicked.count - s.count)
    };
    on_take(m, i, &taken);
    if drop_rest && !s.is_empty() {
        m.events.push(Event::Drop(s));
    }
    clicked
}

/// Shift click behaviour of every kind.
pub fn quick_move(m: &mut Menu, i: usize) -> ItemStack {
    let clicked = m.get(i).clone();
    if clicked.is_empty() {
        return ItemStack::empty();
    }
    if let Kind::Mount(_) = m.kind {
        return mount_quick_move(m, i, clicked);
    }
    let mut s = clicked.clone();
    let n = m.len();
    let simple_container = matches!(
        m.kind,
        Kind::Generic(_) | Kind::Generic3x3 | Kind::Hopper | Kind::Shulker | Kind::Jukebox
    );
    if simple_container {
        let size = m.own.len();
        let moved = if i < size {
            m.move_to(&mut s, size, n, true)
        } else {
            m.move_to(&mut s, 0, size, false)
        };
        if !moved {
            return ItemStack::empty();
        }
        m.put(i, s);
        return clicked;
    }
    if m.kind == Kind::Inventory {
        let eq = stack::equip_slot(&clicked);
        let armor_target = eq
            .filter(|&e| e <= 3)
            .map(|e| 8 - e as usize)
            .filter(|&t| m.get(t).is_empty());
        let ok = if i == 0 {
            m.move_to(&mut s, 9, 45, true)
        } else if (1..9).contains(&i) {
            m.move_to(&mut s, 9, 45, false)
        } else if let Some(t) = armor_target {
            m.move_to(&mut s, t, t + 1, false)
        } else if eq == Some(4) && m.get(45).is_empty() {
            m.move_to(&mut s, 45, 46, false)
        } else if (9..36).contains(&i) {
            m.move_to(&mut s, 36, 45, false)
        } else if (36..45).contains(&i) {
            m.move_to(&mut s, 9, 36, false)
        } else {
            m.move_to(&mut s, 9, 45, false)
        };
        if !ok {
            return ItemStack::empty();
        }
        return finish_move(m, i, s, clicked, i == 0);
    }
    if m.kind == Kind::Enchanting {
        return workstations::enchant_quick_move(m, i, clicked);
    }
    work_quick_move(m, i, clicked)
}

// Slots a shift click fills and whether it starts at the last one.
type Range = (usize, usize, bool);

// Where a shift click from the player inventory goes in a work menu.
fn work_target(m: &Menu, s: &ItemStack) -> Option<Range> {
    let one = |slot: usize| Some((slot, slot + 1, false));
    let free = |slot: usize| m.get(slot).is_empty();
    match m.kind {
        Kind::Furnace(k) if recipes().cook_input(cook_of(k), s.item) => one(0),
        Kind::Furnace(k) if is_fuel(s, k) => one(1),
        Kind::Brewing if m.may_place(3, s) => one(3),
        Kind::Brewing if m.may_place(0, s) => Some((0, 3, false)),
        Kind::Stonecutter if !recipes().stonecut(s).is_empty() => one(0),
        Kind::Loom => (0..3).find(|&k| m.may_place(k, s)).and_then(one),
        Kind::Cartography => (0..2).find(|&k| m.may_place(k, s)).and_then(one),
        Kind::Grindstone if free(0) || free(1) => Some((0, 2, false)),
        Kind::Anvil => Some((0, 2, false)),
        Kind::Smithing => {
            let fits = (0..3).any(|k| free(k) && m.may_place(k, s));
            fits.then_some((0, 3, false))
        }
        Kind::Beacon if free(0) && s.count == 1 && m.may_place(0, s) => one(0),
        Kind::Crafter => Some((0, 9, false)),
        _ => None,
    }
}

// Shift click in a menu with work slots before the player inventory.
fn work_quick_move(m: &mut Menu, i: usize, clicked: ItemStack) -> ItemStack {
    let mut s = clicked.clone();
    let own = |sl: &Slot| !matches!(sl.loc, Loc::Inv(_));
    let start = m.slots.iter().take_while(|sl| own(sl)).count();
    if start == m.len() {
        return ItemStack::empty();
    }
    let (hotbar, end) = (start + 27, start + 36);
    let result = m.slots[i].role == Role::Result;
    let ok = if i < start {
        let last = result || matches!(m.kind, Kind::Brewing | Kind::Beacon | Kind::Crafter);
        m.move_to(&mut s, start, end, last)
    } else if i >= end {
        false
    } else if m.kind == Kind::Brewing && m.may_place(4, &s) && m.move_to(&mut s, 4, 5, false) {
        // Vanilla stops the shift click loop after new fuel.
        m.put(i, s);
        return ItemStack::empty();
    } else if let Some((from, to, last)) = work_target(m, &s) {
        m.move_to(&mut s, from, to, last)
    } else if m.kind == Kind::Crafting && m.move_to(&mut s, 1, 10, false) {
        true
    } else if i < hotbar {
        m.move_to(&mut s, hotbar, end, false)
    } else {
        m.move_to(&mut s, start, hotbar, false)
    };
    if !ok {
        return ItemStack::empty();
    }
    // What does not fit of these results falls to the ground.
    let drops = result && matches!(m.kind, Kind::Crafting | Kind::Stonecutter);
    finish_move(m, i, s, clicked, drops)
}

impl WorkstationState {
    /// Resets the transient state of a menu kind.
    pub fn reset(&mut self) {
        *self = WorkstationState::default();
    }
}

impl Menu {
    /// Sets a slot without recomputing results.
    pub fn put_quiet(&mut self, i: usize, s: ItemStack) {
        match self.slots[i].loc {
            Loc::Own(n) => self.own[n] = s,
            Loc::Inv(n) => self.inv[n] = s,
        }
    }
}
