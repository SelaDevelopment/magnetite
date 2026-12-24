// Menu state and the container click protocol.

use crate::recipe::Recipe;
use crate::stack::{self, matches_hashed, same_stack, split};
use magnetite_protocol::types::{HashedStack, ItemStack, MerchantOffer};
use magnetite_text::Component;

/// Click position outside the window.
pub const OUTSIDE: i32 = -999;
/// Index of the off hand in the player inventory.
pub const OFFHAND: usize = 40;

/// Menu types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The always open player inventory with the 2x2 grid.
    Inventory,
    /// Chest like container with this many rows of nine.
    Generic(usize),
    /// Dispenser or dropper.
    Generic3x3,
    Hopper,
    /// Shulker box.
    Shulker,
    /// Furnace.
    Furnace(u8),
    /// Crafting table.
    Crafting,
    Stonecutter,
    /// Smithing table.
    Smithing,
    Anvil,
    Grindstone,
    Loom,
    /// Cartography table.
    Cartography,
    /// Enchanting table.
    Enchanting,
    /// Brewing stand.
    Brewing,
    Beacon,
    Crafter,
    Lectern,
    /// Villager trading.
    Merchant,
    /// Horse like mount with saddle and body slots and this many chest columns.
    Mount(usize),
    /// Single chest on a jukebox.
    Jukebox,
}

impl Kind {
    /// Registry name of the menu type.
    pub fn menu_name(self) -> String {
        match self {
            Kind::Inventory => "minecraft:crafting".into(),
            Kind::Generic(r) => format!("minecraft:generic_9x{r}"),
            Kind::Generic3x3 => "minecraft:generic_3x3".into(),
            Kind::Hopper => "minecraft:hopper".into(),
            Kind::Shulker => "minecraft:shulker_box".into(),
            Kind::Furnace(0) => "minecraft:furnace".into(),
            Kind::Furnace(1) => "minecraft:blast_furnace".into(),
            Kind::Furnace(_) => "minecraft:smoker".into(),
            Kind::Crafting => "minecraft:crafting".into(),
            Kind::Stonecutter => "minecraft:stonecutter".into(),
            Kind::Smithing => "minecraft:smithing".into(),
            Kind::Anvil => "minecraft:anvil".into(),
            Kind::Grindstone => "minecraft:grindstone".into(),
            Kind::Loom => "minecraft:loom".into(),
            Kind::Cartography => "minecraft:cartography_table".into(),
            Kind::Enchanting => "minecraft:enchantment".into(),
            Kind::Brewing => "minecraft:brewing_stand".into(),
            Kind::Beacon => "minecraft:beacon".into(),
            Kind::Crafter => "minecraft:crafter_3x3".into(),
            Kind::Lectern => "minecraft:lectern".into(),
            Kind::Merchant => "minecraft:merchant".into(),
            // Mount menus open with the mount screen packet and have no menu type.
            Kind::Mount(_) => "minecraft:generic_9x3".into(),
            Kind::Jukebox => "minecraft:jukebox".into(),
        }
    }

    /// Menu type registry id for the open screen packet.
    pub fn menu_id(self) -> i32 {
        magnetite_data::registries::MENU
            .id(&self.menu_name())
            .map_or(0, |i| i as i32)
    }
}

/// Where a slot keeps its stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Loc {
    /// Index into the menu own container.
    Own(usize),
    /// Index into the player inventory.
    Inv(usize),
}

/// Slot behaviour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Takes anything.
    Normal,
    /// Input of a recipe that recomputes the result.
    Input,
    /// Result that can only be taken.
    Result,
    /// Result nobody can take.
    NoTake,
    /// Armor slot for an equipment slot.
    Armor(u8),
    /// Shulker box content.
    Shulker,
    /// Furnace fuel.
    Fuel,
    /// Brewing bottle.
    BrewBottle,
    /// Brewing ingredient.
    BrewIngredient,
    /// Brewing fuel.
    BrewFuel,
    /// Enchanting item.
    EnchantItem,
    /// Enchanting lapis.
    Lapis,
    /// Beacon payment.
    Payment,
    /// Lectern book.
    Book,
    /// Loom banner.
    Banner,
    /// Loom dye.
    Dye,
    /// Loom pattern item.
    PatternItem,
    /// Cartography map.
    Map,
    /// Cartography extra item.
    MapExtra,
    /// Smithing template.
    Template,
    /// Smithing base.
    Base,
    /// Smithing addition.
    Addition,
    /// Crafter input that may be disabled.
    CrafterIn,
    /// Saddle slot of a mount.
    MountSaddle,
    /// Body armor slot of a mount.
    MountBody,
}

/// What a mount menu needs to know about its mount.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MountFacts {
    /// Entity type registry id.
    pub kind: u32,
    /// The saddle slot is in use.
    pub saddle: bool,
    /// The body armor slot is in use.
    pub body: bool,
}

/// One menu slot.
#[derive(Debug, Clone, Copy)]
pub struct Slot {
    /// Storage.
    pub loc: Loc,
    /// Rules.
    pub role: Role,
}

/// How the client last saw a slot.
#[derive(Debug, Clone, PartialEq)]
pub enum Remote {
    /// Not known to match anything.
    Unknown,
    /// Sent by the server.
    Stack(ItemStack),
    /// Reported by the client.
    Hashed(HashedStack),
}

impl Remote {
    fn matches(&self, s: &ItemStack) -> bool {
        match self {
            Remote::Unknown => false,
            Remote::Stack(r) => same_stack(r, s) && r.count == s.count,
            Remote::Hashed(h) => matches_hashed(h, s),
        }
    }
}

/// Something to tell the client.
#[derive(Debug, Clone, PartialEq)]
pub enum Out {
    /// One slot.
    Slot {
        /// Slot index.
        slot: i32,
        /// State id.
        state: i32,
        /// Stack.
        item: ItemStack,
    },
    /// Everything.
    Content {
        /// State id.
        state: i32,
        /// Slots.
        items: Vec<ItemStack>,
        /// Cursor.
        carried: ItemStack,
    },
    /// The cursor stack.
    Cursor(ItemStack),
    /// A container property.
    Data {
        /// Property id.
        id: i32,
        value: i32,
    },
}

/// Something for the game to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Drop a stack at the player without a throw.
    Drop(ItemStack),
    /// Throw a stack away from the player.
    Throw(ItemStack),
    /// The player took a cooked stack and these recipes made it.
    Smelted(ItemStack, Vec<(String, i32)>),
    /// A grindstone gives back a base amount of experience plus a random amount below it.
    Ground(i32),
    /// Take experience levels.
    Levels(i32),
    /// Show a level event at the block.
    LevelEvent(i32),
    /// Play a sound at the block or the player.
    Sound(&'static str, f32, f32),
    /// Play a bundle sound for everyone around the player. True varies its pitch.
    Bundle(&'static str, bool),
    /// The player used a recipe with these items.
    Crafted(String, Vec<ItemStack>),
    /// The player made a stack in a menu.
    Made(ItemStack),
    /// The player picked up or made this item.
    Unlock(i32),
    /// The anvil was used and may break down.
    AnvilUsed,
    /// A trade was made.
    Trade(usize),
    /// Beacon effects were set.
    Beacon(i32, i32),
    /// The player enchanted the item with this many levels paid.
    Enchanted(i32),
    /// The crafter slot enabled state changed.
    CrafterSlot,
    /// The player took a brewed potion.
    Brewed(i32),
    /// Inventory stacks to add to the player.
    Give(ItemStack),
    /// The trade result was worked out again.
    TradeResult(Option<usize>, ItemStack),
}

/// State only the workstation menus use.
#[derive(Debug, Clone, Default)]
pub struct WorkstationState {
    /// Anvil rename text.
    pub text: Option<String>,
    /// Anvil cost in levels.
    pub cost: i32,
    /// Anvil repair material count.
    pub repair_count: i32,
    /// The anvil only gives the item another name.
    pub only_renaming: bool,
    /// Game tick of the last sound of a taken result.
    pub last_sound: Option<u64>,
    /// Anvil cost that is too expensive.
    pub max_cost: Option<i32>,
    /// Anvil enchantments may go past their maximum level.
    pub bypass_levels: bool,
    /// Selected recipe for stonecutter or pattern for loom.
    pub selected: i32,
    /// Enchanting seed.
    pub seed: i32,
    /// Enchanting level cost offered per row.
    pub costs: [i32; 3],
    /// Enchantment id offered per row.
    pub clue: [i32; 3],
    /// Level of the clue enchantment.
    pub clue_level: [i32; 3],
    /// Plugins chose the enchanting offers.
    pub chosen_offers: bool,
    /// Stonecutter result recipes.
    pub options: Vec<&'static Recipe>,
    /// Furnace recipes used since the last take.
    pub recipes_used: Vec<(String, i32)>,
    /// Merchant offers.
    pub offers: Vec<MerchantOffer>,
    /// Selected trade.
    pub trade: i32,
    pub merchant_level: i32,
    /// Merchant experience.
    pub merchant_xp: i32,
    /// The merchant learns and restocks.
    pub restocks: bool,
    /// Lectern page.
    pub page: i32,
    /// Beacon primary effect id.
    pub primary: i32,
    /// Beacon secondary effect id.
    pub secondary: i32,
    /// Beacon pyramid levels.
    pub levels: i32,
    /// Crafter disabled slots.
    pub disabled: [bool; 9],
    /// Result plugins chose for the items a crafter holds.
    pub asked: Option<(Vec<ItemStack>, Option<ItemStack>)>,
    /// Crafter is powered.
    pub triggered: bool,
    /// Loom patterns the current inputs allow.
    pub patterns: Vec<i32>,
    /// Map facts the game filled in.
    pub maps: Vec<(i32, i32, bool)>,
    /// The mount behind a mount menu.
    pub mount: MountFacts,
}

/// What a drag of the carried item over slots leaves behind.
#[derive(Debug, Clone)]
pub struct Drag {
    /// The slots that take some of the item.
    pub slots: Vec<(usize, ItemStack)>,
    /// What stays on the cursor.
    pub carried: ItemStack,
    /// One item per slot instead of an even split.
    pub single: bool,
}

/// An open menu with its slots and click state.
#[derive(Debug, Clone)]
pub struct Menu {
    /// Window id.
    pub id: i32,
    pub kind: Kind,
    /// Window title.
    pub title: Component,
    /// Slots in menu order.
    pub slots: Vec<Slot>,
    /// Stacks of the menu own container.
    pub own: Vec<ItemStack>,
    /// Copy of the player inventory.
    pub inv: Vec<ItemStack>,
    /// Stack on the cursor.
    pub carried: ItemStack,
    /// State id for click validation.
    pub state_id: i32,
    /// Container properties such as furnace progress.
    pub data: Vec<i32>,
    /// What the client knows.
    pub remote: Vec<Remote>,
    remote_carried: Remote,
    remote_data: Vec<i32>,
    qc_status: i32,
    qc_type: i32,
    qc_slots: Vec<usize>,
    /// The slot of a bundle and the place the player picked in it.
    pub(crate) bundle_pick: Option<(usize, usize)>,
    /// Creative mode of the player.
    pub creative: bool,
    /// Experience levels of the player.
    pub player_level: i32,
    /// Spectator mode.
    pub spectator: bool,
    /// Packets to send.
    pub out: Vec<Out>,
    /// Work for the game.
    pub events: Vec<Event>,
    /// Kind specific state.
    pub x: WorkstationState,
}

impl Menu {
    /// A menu with no slots yet.
    pub fn empty(id: i32, kind: Kind, title: Component, own: usize) -> Menu {
        Menu {
            id,
            kind,
            title,
            slots: Vec::new(),
            own: vec![ItemStack::empty(); own],
            inv: vec![ItemStack::empty(); 41],
            carried: ItemStack::empty(),
            state_id: 0,
            data: Vec::new(),
            remote: Vec::new(),
            remote_carried: Remote::Unknown,
            remote_data: Vec::new(),
            qc_status: 0,
            qc_type: 0,
            qc_slots: Vec::new(),
            bundle_pick: None,
            creative: false,
            player_level: 0,
            spectator: false,
            out: Vec::new(),
            events: Vec::new(),
            x: WorkstationState::default(),
        }
    }

    /// Stack in a slot.
    pub fn get(&self, i: usize) -> &ItemStack {
        match self.slots[i].loc {
            Loc::Own(n) => &self.own[n],
            Loc::Inv(n) => &self.inv[n],
        }
    }

    fn slot_mut(&mut self, i: usize) -> &mut ItemStack {
        match self.slots[i].loc {
            Loc::Own(n) => &mut self.own[n],
            Loc::Inv(n) => &mut self.inv[n],
        }
    }

    /// Replaces a slot stack and updates recipe results when it is an input.
    pub fn put(&mut self, i: usize, s: ItemStack) {
        *self.slot_mut(i) = if s.is_empty() { ItemStack::empty() } else { s };
        self.changed(i);
    }

    /// Tells the menu a slot changed so results are recomputed.
    pub fn changed(&mut self, i: usize) {
        if matches!(
            self.slots[i].role,
            Role::Input
                | Role::Template
                | Role::Base
                | Role::Addition
                | Role::Banner
                | Role::Dye
                | Role::PatternItem
                | Role::Map
                | Role::MapExtra
                | Role::EnchantItem
                | Role::Lapis
                | Role::CrafterIn
        ) || matches!(
            (self.kind, self.slots[i].role),
            (Kind::Anvil | Kind::Grindstone | Kind::Merchant, Role::Normal)
                if matches!(self.slots[i].loc, Loc::Own(_))
        ) {
            self.slots_changed();
        }
    }

    /// Number of slots.
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    /// True when the menu has no slots.
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    pub(crate) fn slot_max(&self, i: usize, s: &ItemStack) -> i32 {
        let base = stack::max_stack(s);
        match self.slots[i].role {
            Role::Armor(_)
            | Role::MountSaddle
            | Role::MountBody
            | Role::BrewBottle
            | Role::Payment
            | Role::EnchantItem
            | Role::Book
            | Role::PatternItem
            | Role::Map => 1,
            _ => base.min(self.container_max(i)),
        }
    }

    fn container_max(&self, _i: usize) -> i32 {
        99
    }

    pub(crate) fn may_pickup(&self, i: usize) -> bool {
        match self.slots[i].role {
            Role::NoTake => false,
            Role::Armor(_) => {
                self.creative
                    || !magnetite_entity::enchant_fx::has_component(
                        self.get(i),
                        "prevent_armor_change",
                    )
            }
            Role::Result => self.result_may_pickup(i),
            _ => true,
        }
    }

    pub(crate) fn allow_modification(&self, i: usize) -> bool {
        self.may_pickup(i) && self.may_place(i, &self.get(i).clone())
    }

    /// True when the stack may go in the slot.
    pub fn may_place(&self, i: usize, s: &ItemStack) -> bool {
        crate::layout::may_place(self, i, s)
    }

    fn take(&mut self, i: usize, amount: i32) -> ItemStack {
        let s = self.slot_mut(i);
        let out = split(s, amount);
        if s.is_empty() {
            *s = ItemStack::empty();
        }
        self.changed(i);
        out
    }

    fn try_remove(&mut self, i: usize, count: i32, decrement: i32) -> Option<ItemStack> {
        if !self.may_pickup(i) {
            return None;
        }
        let cur = self.get(i).count;
        if !self.allow_modification(i) && decrement < cur {
            return None;
        }
        let count = count.min(decrement);
        let removed = self.take(i, count);
        if removed.is_empty() {
            return None;
        }
        if self.get(i).is_empty() {
            self.put(i, ItemStack::empty());
        }
        Some(removed)
    }

    pub(crate) fn safe_take(&mut self, i: usize, count: i32, decrement: i32) -> ItemStack {
        match self.try_remove(i, count, decrement) {
            Some(r) => {
                self.on_take(i, &r);
                r
            }
            None => ItemStack::empty(),
        }
    }

    pub(crate) fn safe_insert(&mut self, i: usize, mut s: ItemStack, amount: i32) -> ItemStack {
        if s.is_empty() || !self.may_place(i, &s) {
            return s;
        }
        let cur = self.get(i).clone();
        let n = amount
            .min(s.count)
            .min(self.slot_max(i, &s) - cur.count)
            .max(0);
        if cur.is_empty() {
            let part = split(&mut s, n);
            self.put(i, part);
        } else if same_stack(&cur, &s) {
            s.count -= n;
            let mut c = cur;
            c.count += n;
            self.put(i, c);
        }
        s
    }

    fn set_carried(&mut self, s: ItemStack) {
        self.carried = if s.is_empty() { ItemStack::empty() } else { s };
    }

    fn quick_craft_header(button: i32) -> i32 {
        button & 3
    }

    fn quick_craft_type(button: i32) -> i32 {
        (button >> 2) & 3
    }

    fn reset_quick_craft(&mut self) {
        self.qc_status = 0;
        self.qc_slots.clear();
    }

    fn can_item_quick_replace(&self, i: usize, carried: &ItemStack, ignore_size: bool) -> bool {
        let cur = self.get(i);
        if cur.is_empty() {
            return true;
        }
        if !same_stack(cur, carried) {
            return false;
        }
        let size = cur.count + if ignore_size { 0 } else { carried.count };
        size <= carried_max(carried)
    }

    fn can_drag_to(&self, i: usize) -> bool {
        !matches!(self.slots[i].role, Role::Result | Role::NoTake)
    }

    fn place_count(&self, n_slots: usize, kind: i32, s: &ItemStack) -> i32 {
        match kind {
            0 => (s.count as f32 / n_slots as f32).floor() as i32,
            1 => 1,
            _ => stack::max_stack(s),
        }
    }

    /// True when a slot index is valid for a click.
    pub fn is_valid_slot(&self, i: i32) -> bool {
        i == -1 || i == OUTSIDE || (0..self.slots.len() as i32).contains(&i)
    }

    /// Runs one click.
    pub fn click(&mut self, slot: i32, button: i32, input: i32) {
        if self.qc_status != 0 && input != 5 {
            self.reset_quick_craft();
            return;
        }
        match input {
            5 => self.click_quick_craft(slot, button),
            0 | 1 if button == 0 || button == 1 => self.click_pickup(slot, button, input == 1),
            2 => self.click_swap(slot, button),
            3 if self.creative && self.carried.is_empty() && slot >= 0 => {
                let s = self.get(slot as usize).clone();
                if !s.is_empty() {
                    self.set_carried(stack::with_count(&s, stack::max_stack(&s)));
                }
            }
            4 => self.click_throw(slot, button),
            6 => self.click_pickup_all(slot, button),
            _ => {}
        }
    }

    /// What ending the running drag with this button would do. None when no drag would end.
    pub fn ending_drag(&self, button: i32) -> Option<Drag> {
        let ends = self.qc_status == 1 && Self::quick_craft_header(button) == 2;
        (ends && !self.qc_slots.is_empty() && !self.carried.is_empty()).then(|| self.spread())
    }

    /// Forgets the running drag and leaves every slot as it is.
    pub fn cancel_drag(&mut self) {
        self.reset_quick_craft();
    }

    // The carried item spread over the dragged slots that still take it.
    fn spread(&self) -> Drag {
        let source = &self.carried;
        let mut carried = source.clone();
        let mut slots = Vec::new();
        for &i in &self.qc_slots {
            if self.can_item_quick_replace(i, source, true)
                && self.may_place(i, source)
                && (self.qc_type == 2 || source.count >= self.qc_slots.len() as i32)
                && self.can_drag_to(i)
            {
                let carry = self.get(i).count;
                let cap = stack::max_stack(source).min(self.slot_max(i, source));
                let new =
                    (self.place_count(self.qc_slots.len(), self.qc_type, source) + carry).min(cap);
                carried.count -= new - carry;
                slots.push((i, stack::with_count(source, new)));
            }
        }
        if carried.count <= 0 {
            carried = ItemStack::empty();
        }
        Drag {
            slots,
            carried,
            single: self.qc_type == 1,
        }
    }

    fn click_quick_craft(&mut self, slot: i32, button: i32) {
        let expected = self.qc_status;
        self.qc_status = Self::quick_craft_header(button);
        if ((expected != 1 || self.qc_status != 2) && expected != self.qc_status)
            || self.carried.is_empty()
        {
            self.reset_quick_craft();
        } else if self.qc_status == 0 {
            self.qc_type = Self::quick_craft_type(button);
            if self.qc_type == 0 || self.qc_type == 1 || (self.qc_type == 2 && self.creative) {
                self.qc_status = 1;
                self.qc_slots.clear();
            } else {
                self.reset_quick_craft();
            }
        } else if self.qc_status == 1 {
            if slot < 0 || slot as usize >= self.slots.len() {
                return;
            }
            let i = slot as usize;
            let carried = self.carried.clone();
            if self.can_item_quick_replace(i, &carried, true)
                && self.may_place(i, &carried)
                && (self.qc_type == 2 || carried.count as usize > self.qc_slots.len())
                && self.can_drag_to(i)
                && !self.qc_slots.contains(&i)
            {
                self.qc_slots.push(i);
            }
        } else if self.qc_status == 2 {
            if !self.qc_slots.is_empty() {
                if self.qc_slots.len() == 1 {
                    let i = self.qc_slots[0] as i32;
                    self.reset_quick_craft();
                    self.click(i, self.qc_type, 0);
                    return;
                }
                let drag = self.spread();
                for (i, stack) in drag.slots {
                    self.put(i, stack);
                }
                self.set_carried(drag.carried);
            }
            self.reset_quick_craft();
        } else {
            self.reset_quick_craft();
        }
    }

    fn click_pickup(&mut self, slot: i32, button: i32, quick: bool) {
        let primary = button == 0;
        if slot == OUTSIDE {
            if !self.carried.is_empty() {
                if primary {
                    let c = std::mem::take(&mut self.carried);
                    self.events.push(Event::Throw(c));
                } else {
                    let one = split(&mut self.carried, 1);
                    if self.carried.is_empty() {
                        self.carried = ItemStack::empty();
                    }
                    self.events.push(Event::Throw(one));
                }
            }
            return;
        }
        if slot < 0 || slot as usize >= self.slots.len() {
            return;
        }
        let i = slot as usize;
        if quick {
            if !self.may_pickup(i) {
                return;
            }
            let mut clicked = self.quick_move(i);
            while !clicked.is_empty() && stack::same_item(self.get(i), &clicked) {
                clicked = self.quick_move(i);
            }
            return;
        }
        let clicked = self.get(i).clone();
        let carried = self.carried.clone();
        if crate::bundle::click(self, i, primary) {
            return;
        }
        if clicked.is_empty() {
            if !carried.is_empty() {
                let amount = if primary { carried.count } else { 1 };
                let rest = self.safe_insert(i, carried, amount);
                self.set_carried(rest);
            }
        } else if self.may_pickup(i) {
            if carried.is_empty() {
                let amount = if primary {
                    clicked.count
                } else {
                    (clicked.count + 1) / 2
                };
                if let Some(p) = self.try_remove(i, amount, i32::MAX) {
                    self.set_carried(p.clone());
                    self.on_take(i, &p);
                }
            } else if self.may_place(i, &carried) {
                if same_stack(&clicked, &carried) {
                    let amount = if primary { carried.count } else { 1 };
                    let rest = self.safe_insert(i, carried, amount);
                    self.set_carried(rest);
                } else if carried.count <= self.slot_max(i, &carried) {
                    self.set_carried(clicked);
                    self.put(i, carried);
                }
            } else if same_stack(&clicked, &carried) {
                let room = stack::max_stack(&carried) - carried.count;
                if let Some(p) = self.try_remove(i, clicked.count, room) {
                    self.carried.count += p.count;
                    self.on_take(i, &p);
                }
            }
        }
        self.changed(i);
    }

    fn click_swap(&mut self, slot: i32, button: i32) {
        if slot < 0 || slot as usize >= self.slots.len() {
            return;
        }
        let hotbar = (0..9).contains(&button);
        if !hotbar && button != OFFHAND as i32 {
            return;
        }
        let i = slot as usize;
        let b = button as usize;
        let current = self.inv[b].clone();
        let clicked = self.get(i).clone();
        if current.is_empty() && clicked.is_empty() {
            return;
        }
        if current.is_empty() {
            if self.may_pickup(i) {
                self.inv[b] = clicked.clone();
                self.put(i, ItemStack::empty());
                self.on_take(i, &clicked);
            }
        } else if clicked.is_empty() {
            if self.may_place(i, &current) {
                let max = self.slot_max(i, &current);
                if current.count > max {
                    let mut cur = current;
                    let part = split(&mut cur, max);
                    self.inv[b] = cur;
                    self.put(i, part);
                } else {
                    self.inv[b] = ItemStack::empty();
                    self.put(i, current);
                }
            }
        } else if self.may_pickup(i) && self.may_place(i, &current) {
            let max = self.slot_max(i, &current);
            if current.count > max {
                let mut cur = current;
                let part = split(&mut cur, max);
                self.inv[b] = cur;
                self.put(i, part);
                self.on_take(i, &clicked);
                self.give(clicked);
            } else {
                self.inv[b] = clicked.clone();
                self.put(i, current);
                self.on_take(i, &clicked);
            }
        }
    }

    fn click_throw(&mut self, slot: i32, button: i32) {
        if !self.carried.is_empty() || slot < 0 || slot as usize >= self.slots.len() {
            return;
        }
        let i = slot as usize;
        let amount = if button == 0 { 1 } else { self.get(i).count };
        let mut dropped = self.safe_take(i, amount, i32::MAX);
        self.events.push(Event::Throw(dropped.clone()));
        if button == 1 {
            while !dropped.is_empty() && stack::same_item(self.get(i), &dropped) {
                dropped = self.safe_take(i, amount, i32::MAX);
                if !dropped.is_empty() {
                    self.events.push(Event::Throw(dropped.clone()));
                }
            }
        }
    }

    fn click_pickup_all(&mut self, slot: i32, button: i32) {
        if slot < 0 || slot as usize >= self.slots.len() {
            return;
        }
        let i = slot as usize;
        let carried = self.carried.clone();
        if carried.is_empty() || (!self.get(i).is_empty() && self.may_pickup(i)) {
            return;
        }
        let n = self.slots.len() as i32;
        let (start, step) = if button == 0 { (0, 1) } else { (n - 1, -1) };
        for pass in 0..2 {
            let mut k = start;
            while k >= 0 && k < n && self.carried.count < stack::max_stack(&self.carried) {
                let t = k as usize;
                k += step;
                let item = self.get(t).clone();
                let carried = self.carried.clone();
                if !item.is_empty()
                    && self.can_item_quick_replace(t, &carried, true)
                    && self.may_pickup(t)
                    && crate::layout::can_take_for_pick_all(self, t, &carried)
                    && (pass != 0 || item.count != stack::max_stack(&item))
                {
                    let room = stack::max_stack(&carried) - carried.count;
                    let removed = self.safe_take(t, item.count, room);
                    self.carried.count += removed.count;
                }
            }
        }
    }

    /// Moves a stack into a slot range.
    pub fn move_to(&mut self, s: &mut ItemStack, start: usize, end: usize, reverse: bool) -> bool {
        let mut changed = false;
        let order = |a: usize, b: usize| -> Vec<usize> {
            if reverse {
                (a..b).rev().collect()
            } else {
                (a..b).collect()
            }
        };
        if stack::is_stackable(s) {
            for d in order(start, end) {
                if s.is_empty() {
                    break;
                }
                let target = self.get(d).clone();
                if !target.is_empty() && same_stack(s, &target) {
                    let total = target.count + s.count;
                    let max = self.slot_max(d, &target);
                    if total <= max {
                        s.count = 0;
                        let mut t = target;
                        t.count = total;
                        self.put(d, t);
                        changed = true;
                    } else if target.count < max {
                        s.count -= max - target.count;
                        let mut t = target;
                        t.count = max;
                        self.put(d, t);
                        changed = true;
                    }
                }
            }
        }
        if !s.is_empty() {
            for d in order(start, end) {
                if self.get(d).is_empty() && self.may_place(d, s) {
                    let max = self.slot_max(d, s);
                    let part = split(s, max.min(s.count));
                    self.put(d, part);
                    changed = true;
                    break;
                }
            }
        }
        if s.is_empty() {
            *s = ItemStack::empty();
        }
        changed
    }

    /// Adds a stack to the player inventory.
    pub fn give(&mut self, s: ItemStack) {
        self.events.push(Event::Give(s));
    }

    /// Shift click on a slot.
    pub fn quick_move(&mut self, i: usize) -> ItemStack {
        crate::layout::quick_move(self, i)
    }

    fn on_take(&mut self, i: usize, taken: &ItemStack) {
        crate::layout::on_take(self, i, taken);
    }

    fn result_may_pickup(&self, i: usize) -> bool {
        crate::layout::result_may_pickup(self, i)
    }

    /// Recomputes results after an input changed.
    pub fn slots_changed(&mut self) {
        crate::layout::slots_changed(self);
    }

    /// Container button such as a stonecutter recipe or an enchant row.
    pub fn button(&mut self, id: i32) -> bool {
        crate::layout::button(self, id)
    }

    /// Slot states the player toggled.
    pub fn slot_state(&mut self, slot: i32, on: bool) {
        crate::layout::slot_state(self, slot, on);
    }

    /// Stacks to return and drop when the menu closes.
    pub fn removed(&mut self) {
        if !self.carried.is_empty() {
            let c = std::mem::take(&mut self.carried);
            self.events.push(Event::Give(c));
        }
        crate::layout::removed(self);
    }

    // Client sync.

    /// The state id of the next change the client hears of.
    pub fn next_state(&mut self) -> i32 {
        self.state_id = (self.state_id + 1) & 32767;
        self.state_id
    }

    /// Sends everything and resets what the client knows.
    pub fn broadcast_full(&mut self) {
        let items: Vec<ItemStack> = (0..self.slots.len()).map(|i| self.get(i).clone()).collect();
        self.remote = items.iter().cloned().map(Remote::Stack).collect();
        self.remote_carried = Remote::Stack(self.carried.clone());
        let state = self.next_state();
        self.out.push(Out::Content {
            state,
            items,
            carried: self.carried.clone(),
        });
        self.remote_data = self.data.clone();
        for (id, v) in self.data.clone().into_iter().enumerate() {
            self.out.push(Out::Data {
                id: id as i32,
                value: v,
            });
        }
    }

    /// Sends what differs from the client view.
    pub fn broadcast_changes(&mut self) {
        if self.remote.len() != self.slots.len() {
            self.remote = vec![Remote::Unknown; self.slots.len()];
        }
        for i in 0..self.slots.len() {
            let cur = self.get(i).clone();
            if !self.remote[i].matches(&cur) {
                self.remote[i] = Remote::Stack(cur.clone());
                let state = self.next_state();
                self.out.push(Out::Slot {
                    slot: i as i32,
                    state,
                    item: cur,
                });
            }
        }
        if !self.remote_carried.matches(&self.carried) {
            self.remote_carried = Remote::Stack(self.carried.clone());
            self.out.push(Out::Cursor(self.carried.clone()));
        }
        if self.remote_data.len() != self.data.len() {
            self.remote_data = vec![i32::MIN; self.data.len()];
        }
        for i in 0..self.data.len() {
            if self.remote_data[i] != self.data[i] {
                self.remote_data[i] = self.data[i];
                self.out.push(Out::Data {
                    id: i as i32,
                    value: self.data[i],
                });
            }
        }
    }

    /// Replaces the player inventory copy after a change the client already knows about.
    pub fn reload_inv(&mut self, inv: &[ItemStack]) {
        if self.remote.len() != self.slots.len() {
            self.remote = vec![Remote::Unknown; self.slots.len()];
        }
        for i in 0..self.slots.len() {
            if let Loc::Inv(n) = self.slots[i].loc
                && n < inv.len()
                && self.inv[n] != inv[n]
            {
                self.remote[i] = Remote::Stack(inv[n].clone());
            }
        }
        self.inv = inv.to_vec();
    }

    /// Records what the client says it has after a click.
    pub fn set_remote(&mut self, changed: &[(i16, HashedStack)], carried: &HashedStack) {
        if self.remote.len() != self.slots.len() {
            self.remote = vec![Remote::Unknown; self.slots.len()];
        }
        for (slot, h) in changed {
            if let Some(r) = usize::try_from(*slot)
                .ok()
                .and_then(|s| self.remote.get_mut(s))
            {
                *r = Remote::Hashed(h.clone());
            }
        }
        self.remote_carried = Remote::Hashed(carried.clone());
    }
}

fn carried_max(s: &ItemStack) -> i32 {
    stack::max_stack(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::inventory_menu;
    use crate::stack::make;

    fn inv_menu() -> Menu {
        let mut m = inventory_menu(0);
        m.inv[0] = make("minecraft:stone", 10);
        m.broadcast_full();
        m.out.clear();
        m
    }

    #[test]
    fn pickup_and_place() {
        let mut m = inv_menu();
        m.click(36, 0, 0);
        assert_eq!(m.carried.count, 10);
        assert!(m.inv[0].is_empty());
        m.click(37, 1, 0);
        assert_eq!(m.inv[1].count, 1);
        assert_eq!(m.carried.count, 9);
        m.click(38, 0, 0);
        assert_eq!(m.inv[2].count, 9);
        assert!(m.carried.is_empty());
    }

    #[test]
    fn half_pickup() {
        let mut m = inv_menu();
        m.click(36, 1, 0);
        assert_eq!(m.carried.count, 5);
        assert_eq!(m.inv[0].count, 5);
    }

    #[test]
    fn shift_click_moves_hotbar_to_main() {
        let mut m = inv_menu();
        m.click(36, 0, 1);
        assert!(m.inv[0].is_empty());
        assert_eq!(m.inv[9].count, 10);
    }

    #[test]
    fn swap_with_hotbar() {
        let mut m = inv_menu();
        m.inv[9] = make("minecraft:dirt", 3);
        m.click(9, 0, 2);
        assert_eq!(m.inv[9].count, 10);
        assert_eq!(stack::item_name(m.inv[0].item), "minecraft:dirt");
    }

    #[test]
    fn drag_distributes() {
        let mut m = inv_menu();
        m.click(36, 0, 0);
        // header 0 starts a left drag
        m.click(OUTSIDE, 0, 5);
        m.click(9, 1, 5);
        m.click(10, 1, 5);
        m.click(11, 1, 5);
        m.click(OUTSIDE, 2, 5);
        assert_eq!(m.inv[9].count, 3);
        assert_eq!(m.inv[10].count, 3);
        assert_eq!(m.inv[11].count, 3);
        assert_eq!(m.carried.count, 1);
    }

    // Drags ten stones over three slots and stops before the end of the drag.
    fn dragging(single: i32) -> Menu {
        let mut m = inv_menu();
        m.click(36, 0, 0);
        m.click(OUTSIDE, 4 * single, 5);
        for slot in [9, 10, 11] {
            m.click(slot, 4 * single + 1, 5);
        }
        m
    }

    #[test]
    fn the_end_of_a_drag_is_known_before_it_happens() {
        for (single, each, left) in [(0, 3, 1), (1, 1, 7)] {
            let mut m = dragging(single);
            assert!(m.ending_drag(4 * single + 1).is_none(), "only the end");
            let end = 4 * single + 2;
            let drag = m.ending_drag(end).unwrap();
            assert_eq!(drag.single, single == 1);
            assert_eq!(drag.carried.count, left);
            assert_eq!(drag.slots.len(), 3);
            assert!(m.inv[9].is_empty(), "asking changes nothing");
            m.click(OUTSIDE, end, 5);
            for (slot, stack) in &drag.slots {
                assert_eq!(stack.count, each);
                assert_eq!(m.get(*slot), stack);
            }
            assert_eq!(m.carried, drag.carried);
        }
    }

    #[test]
    fn a_cancelled_drag_keeps_the_item_on_the_cursor() {
        let mut m = dragging(0);
        m.cancel_drag();
        assert!(m.ending_drag(2).is_none());
        m.click(OUTSIDE, 2, 5);
        assert!([9, 10, 11].iter().all(|&i| m.inv[i].is_empty()));
        assert_eq!(m.carried.count, 10);
    }

    #[test]
    fn double_click_collects() {
        let mut m = inv_menu();
        m.inv[0] = make("minecraft:stone", 4);
        m.inv[10] = make("minecraft:stone", 5);
        m.inv[12] = make("minecraft:stone", 6);
        m.click(36, 0, 0);
        m.click(36, 0, 6);
        assert_eq!(m.carried.count, 15);
    }

    #[test]
    fn a_throw_drops_and_a_close_gives_back() {
        let mut m = inv_menu();
        m.click(36, 0, 4);
        assert!(matches!(m.events.last(), Some(Event::Throw(s)) if s.count == 1));
        assert_eq!(m.inv[0].count, 9);
        m.click(36, 0, 0);
        m.removed();
        assert!(matches!(m.events.last(), Some(Event::Give(s)) if s.count == 9));
    }

    #[test]
    fn armor_slot_restricts() {
        let mut m = inv_menu();
        m.inv[0] = make("minecraft:iron_chestplate", 1);
        m.click(36, 0, 0);
        m.click(5, 0, 0);
        assert!(m.inv[39].is_empty());
        m.click(6, 0, 0);
        assert!(!m.inv[38].is_empty());
    }

    // An item with settings of its own.
    fn custom(id: &str, settings: &str) -> ItemStack {
        let text = format!("{{id:\"minecraft:{id}\",count:1,components:{{{settings}}}}}");
        let tag = magnetite_command::snbt::parse_compound(&text).expect("an item");
        magnetite_entity::item_from_nbt(&tag).expect("an item")
    }

    #[test]
    fn custom_hats_go_on_the_head() {
        for (more, fits) in [("", true), (",allowed_entities:\"minecraft:cow\"", false)] {
            let hat = custom(
                "paper",
                &format!("\"minecraft:equippable\":{{slot:\"head\"{more}}}"),
            );
            let mut m = inv_menu();
            m.inv[0] = hat;
            m.click(36, 0, 0);
            m.click(6, 0, 0);
            assert!(m.inv[38].is_empty(), "no chestplate");
            m.click(5, 0, 0);
            assert_eq!(!m.inv[39].is_empty(), fits);
        }
    }

    #[test]
    fn custom_repairs_and_enchantability_count() {
        use magnetite_entity::item_info::repairs;
        let sword = custom(
            "iron_sword",
            "\"minecraft:repairable\":{items:\"minecraft:paper\"}",
        );
        assert!(repairs(&sword, make("minecraft:paper", 1).item));
        assert!(!repairs(&sword, make("minecraft:iron_ingot", 1).item));
        let plain = make("minecraft:iron_sword", 1);
        assert!(repairs(&plain, make("minecraft:iron_ingot", 1).item));
        let value = crate::enchant::enchantability;
        assert_eq!(value(&plain), 14);
        assert_eq!(
            value(&custom("stick", "\"minecraft:enchantable\":{value:9}")),
            9
        );
        assert_eq!(value(&make("minecraft:stick", 1)), 0);
    }

    #[test]
    fn shift_click_armor_equips() {
        let mut m = inv_menu();
        m.inv[0] = make("minecraft:iron_helmet", 1);
        m.click(36, 0, 1);
        assert!(!m.inv[39].is_empty());
    }

    #[test]
    fn craft_planks_in_grid() {
        let mut m = inv_menu();
        m.inv[0] = make("minecraft:oak_log", 2);
        m.click(36, 0, 0);
        m.click(1, 1, 0);
        m.click(36, 0, 0);
        assert_eq!(stack::item_name(m.get(0).item), "minecraft:oak_planks");
        m.click(0, 0, 0);
        assert_eq!(m.carried.count, 4);
        assert_eq!(m.own[1].count, 0);
    }

    #[test]
    fn resync_detects_mismatch() {
        let mut m = inv_menu();
        m.click(36, 0, 0);
        m.set_remote(&[(36, HashedStack::Empty)], &HashedStack::Empty);
        m.broadcast_changes();
        assert!(m.out.iter().any(|o| matches!(o, Out::Cursor(_))));
    }
}
