// Menu layouts, slot rules and the per kind behaviour hooks.

use crate::menu::{Event, Kind, Loc, Menu, OFFHAND, Role, Slot, WorkstationState};
use crate::recipe::{Cook, Grid, recipes};
use crate::stack::{self, in_tag, is};
use crate::workstations;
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
        // Like JukeboxMenu, a chest menu with one data slot that starts with no position.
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

// True when an item is worn in a mount slot by the mount type, like isEquippableInSlot.
fn mount_fits(m: &Menu, s: &ItemStack, slot: &str) -> bool {
    let Some(v) = magnetite_data::item_components::by_id(s.item, "minecraft:equippable") else {
        return false;
    };
    if v.get("slot").and_then(|x| x.as_str()) != Some(slot) {
        return false;
    }
    let kind = m.x.mount.kind;
    let name = magnetite_data::entities::by_id(kind).map_or("", |k| k.name);
    match v.get("allowed_entities") {
        Some(serde_json::Value::String(t)) => match t.strip_prefix('#') {
            Some(tag) => magnetite_data::network::tags()
                .get("minecraft:entity_type")
                .and_then(|g| g.get(tag))
                .is_some_and(|ids| ids.contains(&(kind as i32))),
            None => t == name,
        },
        Some(serde_json::Value::Array(list)) => list.iter().any(|x| x.as_str() == Some(name)),
        _ => true,
    }
}

// Shift click in a mount menu, like AbstractMountInventoryMenu.quickMoveStack.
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

/// Burn time of a fuel item in a furnace kind in ticks, zero when it is no fuel.
pub fn fuel_ticks(s: &ItemStack, kind: u8) -> i32 {
    let Some(f) = magnetite_data::item_components::by_id(s.item, "minecraft:cooking_fuel") else {
        return 0;
    };
    let Some(name) = f.get("burn_time").and_then(|v| v.as_str()) else {
        return 0;
    };
    let path = format!(
        "context_int_provider/{}.json",
        name.trim_start_matches("minecraft:")
    );
    let Some(j) = magnetite_data::files::data_json(&path) else {
        return 0;
    };
    let left = j.get("left").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
    if kind == 0 { left } else { left / 2 }
}

/// Speed multiplier of fuel in a furnace kind.
pub fn fuel_speed(kind: u8) -> f32 {
    if kind == 0 { 1.0 } else { 2.0 }
}

fn cook_of(kind: u8) -> Cook {
    match kind {
        0 => Cook::Smelting,
        1 => Cook::Blasting,
        _ => Cook::Smoking,
    }
}

/// True when the stack can be fuel, a bucket counts too.
pub fn is_fuel(s: &ItemStack, kind: u8) -> bool {
    fuel_ticks(s, kind) > 0 || is(s, "minecraft:bucket")
}

/// Slot rules.
pub fn may_place(m: &Menu, i: usize, s: &ItemStack) -> bool {
    match m.slots[i].role {
        Role::Input if m.kind == Kind::Grindstone => workstations::grindstone_accepts(s),
        Role::Normal | Role::Input | Role::CrafterIn => true,
        Role::MountSaddle => m.x.mount.saddle && mount_fits(m, s, "saddle"),
        Role::MountBody => m.x.mount.body && mount_fits(m, s, "body"),
        Role::Result | Role::NoTake => false,
        Role::Armor(e) => stack::equip_slot(s.item) == Some(e),
        Role::Shulker => !is_shulker(s),
        Role::Fuel => match m.kind {
            Kind::Furnace(k) => is_fuel(s, k),
            _ => false,
        },
        Role::BrewBottle => recipes().accepts_brew_input(s),
        Role::BrewIngredient => recipes().accepts_reagent(s),
        Role::BrewFuel => is(s, "minecraft:blaze_powder"),
        Role::EnchantItem => true,
        Role::Lapis => is(s, "minecraft:lapis_lazuli"),
        Role::Payment => in_tag(s.item, "minecraft:beacon_payment_items"),
        Role::Book => is(s, "minecraft:writable_book") || is(s, "minecraft:written_book"),
        Role::Banner => in_tag(s.item, "minecraft:banners"),
        Role::Dye => stack::dye_color(s.item).is_some(),
        Role::PatternItem => stack::item_name(s.item).ends_with("banner_pattern"),
        Role::Map => stack::has(s, "map_id"),
        Role::MapExtra => {
            is(s, "minecraft:paper") || is(s, "minecraft:map") || is(s, "minecraft:glass_pane")
        }
        // Smithing slots go by item type like the vanilla property sets the client knows.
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

/// Click overrides such as bundles, none yet.
pub fn click_override(
    _m: &mut Menu,
    _i: usize,
    _primary: bool,
    _clicked: &ItemStack,
    _carried: &ItemStack,
) -> bool {
    false
}

/// True when pick all may take from a slot.
pub fn can_take_for_pick_all(m: &Menu, i: usize, _carried: &ItemStack) -> bool {
    !matches!(m.slots[i].role, Role::Result | Role::NoTake)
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
        Kind::Furnace(k) => workstations::furnace_take(m, taken, k),
        Kind::Stonecutter => workstations::stonecutter_take(m),
        Kind::Smithing => workstations::smithing_take(m),
        Kind::Anvil => workstations::anvil_take(m),
        Kind::Grindstone => workstations::grindstone_take(m),
        Kind::Loom => workstations::loom_take(m),
        Kind::Cartography => workstations::cartography_take(m),
        Kind::Merchant => workstations::merchant_take(m, taken),
        _ => {}
    }
}

fn grid_slots(m: &Menu) -> Vec<usize> {
    m.slots
        .iter()
        .enumerate()
        .filter(|(_, s)| s.role == Role::Input)
        .map(|(i, _)| i)
        .collect()
}

fn grid_of(m: &Menu) -> (usize, Vec<ItemStack>) {
    let slots = grid_slots(m);
    let w = if m.kind == Kind::Inventory { 2 } else { 3 };
    (w, slots.iter().map(|&i| m.get(i).clone()).collect())
}

fn craft_take(m: &mut Menu, _i: usize, taken: &ItemStack) {
    let (w, cells) = grid_of(m);
    let h = cells.len() / w;
    let g = Grid {
        w,
        h,
        cells: &cells,
    };
    let Some(r) = recipes().craft(&g) else {
        return;
    };
    let remaining = r.remaining(&g);
    let id = r.id.clone();
    let slots = grid_slots(m);
    for (n, &s) in slots.iter().enumerate() {
        let mut cur = m.get(s).clone();
        if !cur.is_empty() {
            cur.count -= 1;
            if cur.count <= 0 {
                cur = ItemStack::empty();
            }
        }
        let rem = &remaining[n];
        if !rem.is_empty() {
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
    m.events.push(Event::Crafted(id, taken.count.max(1)));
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

/// Crafter slot toggles.
pub fn slot_state(m: &mut Menu, slot: i32, on: bool) {
    if m.kind == Kind::Crafter && (0..9).contains(&slot) {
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
    let taken = stack::with_count(&clicked, clicked.count - s.count);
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
    let role = m.slots[i].role;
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
        let eq = stack::equip_slot(clicked.item);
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
    if m.kind == Kind::Beacon && i > 0 && m.get(0).is_empty() && m.may_place(0, &s) && s.count == 1
    {
        m.move_to(&mut s, 0, 1, false);
        return finish_move(m, i, s, clicked, false);
    }
    // Own slots first, then the player slots, the crafter result sits at the very end.
    let inv_start = m
        .slots
        .iter()
        .position(|sl| matches!(sl.loc, Loc::Inv(_)))
        .unwrap_or(n);
    let inv_end = if m.kind == Kind::Crafter { 45 } else { n };
    let is_result = role == Role::Result || role == Role::NoTake;
    let ok = if is_result {
        m.move_to(&mut s, inv_start, inv_end, true)
    } else if i < inv_start {
        m.move_to(&mut s, inv_start, inv_end, false)
    } else {
        let order: Vec<usize> = match m.kind {
            Kind::Brewing => vec![4, 3, 0, 1, 2],
            Kind::Stonecutter if recipes().stonecut(&s).is_empty() => vec![],
            // Only a single item goes into the payment slot, handled above.
            Kind::Beacon => vec![],
            Kind::Furnace(k) => {
                if recipes().cook_input(cook_of(k), s.item) {
                    vec![0]
                } else if is_fuel(&s, k) {
                    vec![1]
                } else {
                    vec![]
                }
            }
            _ => (0..inv_start)
                .filter(|&k| !matches!(m.slots[k].role, Role::Result | Role::NoTake))
                .collect(),
        };
        let mut moved = false;
        for t in order {
            let fits = m.get(t).is_empty() || stack::same_stack(m.get(t), &s);
            if fits && m.may_place(t, &s) {
                let before = s.count;
                m.move_to(&mut s, t, t + 1, false);
                if s.count != before {
                    moved = true;
                    if s.is_empty() {
                        break;
                    }
                }
            }
        }
        if !moved && m.kind != Kind::Anvil && m.kind != Kind::Smithing {
            let main_end = inv_start + 27;
            if i >= inv_start && i < main_end {
                moved = m.move_to(&mut s, main_end, inv_end, false);
            } else if i >= main_end && i < inv_end {
                moved = m.move_to(&mut s, inv_start, main_end, false);
            }
        }
        moved
    };
    if !ok {
        return ItemStack::empty();
    }
    finish_move(m, i, s, clicked, false)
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
