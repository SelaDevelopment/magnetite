// Container block entities read and written through their Items list.

use crate::blocks::{container_slot, item_container_size, set_container_slot};
use crate::level::{Dir, Level, Pos, offset};
use crate::state::{self, block_id};
use magnetite_entity::{item_from_nbt, item_to_nbt};
use magnetite_inventory::stack::{has, max_stack, same_stack};
use magnetite_nbt::Tag;
use magnetite_protocol::types::ItemStack;
use magnetite_world::BlockEntity;

/// Number of slots of a container block entity type.
pub fn container_size(kind: &str) -> Option<usize> {
    match kind.strip_prefix("minecraft:").unwrap_or(kind) {
        "chest" | "trapped_chest" | "barrel" | "shulker_box" | "copper_chest" => Some(27),
        "hopper" | "brewing_stand" => Some(5),
        "dispenser" | "dropper" | "crafter" => Some(9),
        "furnace" | "blast_furnace" | "smoker" => Some(3),
        _ => None,
    }
}

fn short(kind: &str) -> &str {
    kind.strip_prefix("minecraft:").unwrap_or(kind)
}

fn is_chest_kind(kind: &str) -> bool {
    matches!(short(kind), "chest" | "trapped_chest" | "copper_chest")
}

// Holders whose slots change one by one with their own effects.
fn shows_slots(kind: &str) -> bool {
    matches!(
        short(kind),
        "jukebox" | "decorated_pot" | "chiseled_bookshelf" | "shelf"
    )
}

// Every slot of a container block entity.
fn all_items(be: &BlockEntity, size: usize) -> Vec<ItemStack> {
    if shows_slots(&be.kind) {
        let slots = (0..size).map(|i| container_slot(be, i));
        return slots.map(Option::unwrap_or_default).collect();
    }
    read_items(be, size)
}

// Slots players turned off in a crafter.
fn disabled_slots(be: &BlockEntity) -> Vec<usize> {
    match be.data.get("disabled_slots") {
        Some(Tag::IntArray(off)) => off
            .iter()
            .filter_map(|&s| usize::try_from(s).ok())
            .collect(),
        _ => Vec::new(),
    }
}

fn is_shulker_box(item: &ItemStack) -> bool {
    let info = magnetite_data::item_components::info(item.item);
    info.and_then(|i| i.block.as_deref())
        .is_some_and(|b| magnetite_data::block_data::is_a(state::default_of(b), "ShulkerBoxBlock"))
}

/// Items of a block entity in slot order.
pub fn read_items(be: &BlockEntity, size: usize) -> Vec<ItemStack> {
    let mut out = vec![ItemStack::empty(); size];
    if let Some(Tag::List(list)) = be.data.get("Items") {
        for t in list {
            let Some(c) = t.as_compound() else { continue };
            let slot = c.get("Slot").and_then(Tag::as_i64).unwrap_or(-1);
            if slot >= 0
                && (slot as usize) < size
                && let Some(s) = item_from_nbt(c)
            {
                out[slot as usize] = s;
            }
        }
    }
    out
}

/// Writes items into the Items list of a block entity.
pub fn write_items(be: &mut BlockEntity, items: &[ItemStack]) {
    let mut list = Vec::new();
    for (i, s) in items.iter().enumerate() {
        if s.count > 0 {
            let mut c = item_to_nbt(s);
            c.insert("Slot".into(), Tag::Byte(i as i8));
            list.push(Tag::Compound(c));
        }
    }
    be.data.insert("Items".into(), Tag::List(list));
}

/// A container that may span two chests.
pub struct Cont {
    parts: Vec<(Pos, usize)>,
    // Composter position and state.
    compost: Option<(Pos, u32)>,
    /// Block entity type of the first part.
    pub kind: String,
    /// All slots in order.
    pub items: Vec<ItemStack>,
    // Contents before the changes of a holder that shows its slots.
    shown: Option<Vec<ItemStack>>,
    // Slots a crafter keeps closed.
    disabled: Vec<usize>,
    dirty: bool,
}

// Chest next to a chest that forms a double chest with it.
pub(crate) fn chest_partner(s: u32, pos: Pos) -> Option<Pos> {
    let ty = state::prop(s, "type")?;
    let facing = state::prop(s, "facing").and_then(Dir::from_name)?;
    match ty {
        "left" => Some(offset(pos, facing.clockwise())),
        "right" => Some(offset(pos, facing.counter_clockwise())),
        _ => None,
    }
}

impl Cont {
    /// Container at a position.
    pub fn at(level: &dyn Level, pos: Pos) -> Option<Cont> {
        Self::open(level, pos, true)
    }

    /// Container at a position.
    pub fn open(level: &dyn Level, pos: Pos, override_blocked: bool) -> Option<Cont> {
        let Some(be) = level.block_entity(pos) else {
            return Self::composter(level, pos);
        };
        let size = item_container_size(&be.kind)?;
        let s = level.block(pos);
        if !override_blocked && is_chest_kind(&be.kind) && chest_blocked(level, pos) {
            return None;
        }
        let mut parts = vec![(pos, size)];
        let mut items = all_items(be, size);
        if is_chest_kind(&be.kind)
            && let Some(other) = chest_partner(s, pos)
        {
            let os = level.block(other);
            if block_id(os) == block_id(s)
                && state::prop(os, "type") != state::prop(s, "type")
                && state::prop(os, "type") != Some("single")
                && let Some(ob) = level.block_entity(other)
            {
                if !override_blocked && chest_blocked(level, other) {
                    return None;
                }
                let oitems = read_items(ob, size);
                if state::prop(s, "type") == Some("right") {
                    items.extend(oitems);
                    parts.push((other, size));
                } else {
                    let mut all = oitems;
                    all.extend(items);
                    items = all;
                    parts.insert(0, (other, size));
                }
            }
        }
        Some(Cont {
            parts,
            compost: None,
            kind: be.kind.clone(),
            shown: shows_slots(&be.kind).then(|| items.clone()),
            items,
            disabled: disabled_slots(be),
            dirty: false,
        })
    }

    // A composter as a container.
    fn composter(level: &dyn Level, pos: Pos) -> Option<Cont> {
        let s = level.block(pos);
        if !state::is(s, "minecraft:composter") {
            return None;
        }
        let items = match state::int(s, "level") {
            8 => vec![ItemStack::new(
                magnetite_data::registries::ITEM
                    .id("minecraft:bone_meal")
                    .unwrap_or(0) as i32,
                1,
            )],
            7 => Vec::new(),
            _ => vec![ItemStack::empty()],
        };
        Some(Cont {
            parts: Vec::new(),
            compost: Some((pos, s)),
            kind: "minecraft:composter".into(),
            items,
            shown: None,
            disabled: Vec::new(),
            dirty: false,
        })
    }

    // Composts what was put in or empties a taken composter.
    fn store_composter(&mut self, level: &mut dyn Level, pos: Pos, s: u32) {
        let lvl = state::int(s, "level");
        if lvl == 8 {
            if self.items.first().is_some_and(|i| i.count <= 0) {
                let empty = state::with_int(s, "level", 0);
                crate::update::set_block(level, pos, empty, 3);
                let what = crate::GameEvent::BlockChange;
                crate::game_event(level, what, pos, None, Some(empty));
            }
            return;
        }
        let Some(item) = self.items.first().filter(|i| i.count > 0).cloned() else {
            return;
        };
        let layers = crate::loot::compost_layers(level, s, pos, &item, None).unwrap_or(0);
        let mut new = s;
        let levels = crate::asks::compost(pos, &item, layers.max(0), None).unwrap_or(0);
        if levels > 0 {
            let full = (lvl + levels).min(7);
            new = state::with_int(s, "level", full);
            crate::update::set_block(level, pos, new, 3);
            let what = crate::GameEvent::BlockChange;
            crate::game_event(level, what, pos, None, Some(new));
            if full == 7 {
                level.schedule_tick(pos, block_id(s), 20, 0);
            }
        }
        level.level_event(1500, pos, i32::from(new != s));
        self.items[0] = ItemStack::empty();
    }

    /// Number of slots.
    pub fn size(&self) -> usize {
        self.items.len()
    }

    /// Position of the block that stores a slot.
    pub(crate) fn half_of(&self, slot: usize) -> Option<Pos> {
        let mut left = slot;
        for &(pos, size) in &self.parts {
            if left < size {
                return Some(pos);
            }
            left -= size;
        }
        None
    }

    /// Marks the contents as changed.
    pub fn touch(&mut self) {
        self.dirty = true;
    }

    /// Writes the contents back and tells comparators.
    pub fn store(&mut self, level: &mut dyn Level) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        if let Some((pos, s)) = self.compost {
            self.store_composter(level, pos, s);
            return;
        }
        if let (Some(old), Some(&(pos, _))) = (&self.shown, self.parts.first()) {
            for (slot, (old, new)) in old.iter().zip(&self.items).enumerate() {
                if old != new {
                    set_container_slot(level, pos, slot, new.clone());
                }
            }
            self.shown = Some(self.items.clone());
            return;
        }
        let mut start = 0;
        for &(pos, size) in &self.parts {
            if let Some(be) = level.block_entity_mut(pos) {
                write_items(be, &self.items[start..start + size]);
            }
            start += size;
            let id = block_id(level.block(pos));
            crate::update::update_neighbour_for_output_signal(level, pos, id);
        }
    }

    /// Slots reachable from a side.
    pub fn slots_for_face(&self, dir: Dir) -> Vec<usize> {
        let k = self.kind.strip_prefix("minecraft:").unwrap_or(&self.kind);
        match (k, dir) {
            ("furnace" | "blast_furnace" | "smoker", Dir::Down) => vec![2, 1],
            ("furnace" | "blast_furnace" | "smoker", Dir::Up) => vec![0],
            ("furnace" | "blast_furnace" | "smoker", _) => vec![1],
            ("brewing_stand", Dir::Up) => vec![3],
            ("brewing_stand", Dir::Down) => vec![0, 1, 2, 3],
            ("brewing_stand", _) => vec![0, 1, 2, 4],
            ("composter", d) => {
                let lvl = self.compost.map_or(0, |(_, s)| state::int(s, "level"));
                match (lvl, d) {
                    (8, Dir::Down) => vec![0],
                    (0..=6, Dir::Up) => vec![0],
                    _ => Vec::new(),
                }
            }
            _ => (0..self.items.len()).collect(),
        }
    }

    fn worldly(&self) -> bool {
        matches!(
            self.kind.strip_prefix("minecraft:").unwrap_or(&self.kind),
            "furnace" | "blast_furnace" | "smoker" | "brewing_stand" | "composter"
        )
    }

    /// True when an item may be put into a slot through a side.
    pub fn can_place(&self, slot: usize, item: &ItemStack, dir: Option<Dir>) -> bool {
        let k = self.kind.strip_prefix("minecraft:").unwrap_or(&self.kind);
        match k {
            "furnace" | "blast_furnace" | "smoker" => match slot {
                2 => false,
                1 => {
                    let bucket = |s: &ItemStack| item_name(s.item) == "minecraft:bucket";
                    magnetite_inventory::stack::has(item, "cooking_fuel")
                        || bucket(item) && !self.items.get(slot).is_some_and(bucket)
                }
                _ => true,
            },
            // Plugin brewing choices count too.
            "brewing_stand" => match slot {
                3 => magnetite_inventory::recipes().accepts_reagent(item),
                4 => magnetite_inventory::stack::has(item, "brewing_fuel"),
                _ => {
                    magnetite_inventory::recipes().accepts_brew_input(item)
                        && self.items.get(slot).is_some_and(ItemStack::is_empty)
                }
            },
            "crafter" => self.crafter_takes(slot),
            "composter" => {
                dir == Some(Dir::Up)
                    && self.slots_for_face(Dir::Up).contains(&slot)
                    && has(item, "compostable")
            }
            "shulker_box" => !is_shulker_box(item),
            "jukebox" => has(item, "jukebox_playable") && self.items[slot].is_empty(),
            "chiseled_bookshelf" => {
                let books = "minecraft:bookshelf_books";
                self.items[slot].is_empty()
                    && crate::items::stack::in_tag("minecraft:item", books, item.item)
            }
            "shelf" => self.items[slot].is_empty() || self.items[slot].count < max_stack(item),
            _ => true,
        }
    }

    // A crafter fills its open slots evenly.
    fn crafter_takes(&self, slot: usize) -> bool {
        let here = &self.items[slot];
        if self.disabled.contains(&slot) {
            return false;
        }
        if here.is_empty() {
            return true;
        }
        let mut later = (slot + 1..self.items.len()).filter(|i| !self.disabled.contains(i));
        here.count < max_stack(here)
            && !later.any(|i| {
                let s = &self.items[i];
                s.is_empty() || s.count < here.count && same_stack(s, here)
            })
    }

    /// True when an item may go out of a slot through a side into other slots.
    pub fn can_take(&self, slot: usize, item: &ItemStack, dir: Dir, into: &[ItemStack]) -> bool {
        let k = self.kind.strip_prefix("minecraft:").unwrap_or(&self.kind);
        match k {
            "jukebox" => return into.iter().any(ItemStack::is_empty),
            "chiseled_bookshelf" => {
                return into.iter().any(|to| {
                    to.is_empty() || same_stack(item, to) && to.count + item.count <= max_stack(to)
                });
            }
            _ if !self.worldly() => return true,
            _ => {}
        }
        let name = item_name(item.item);
        match k {
            "composter" => {
                dir == Dir::Down
                    && self.slots_for_face(Dir::Down).contains(&slot)
                    && name == "minecraft:bone_meal"
            }
            "brewing_stand" => !(dir == Dir::Down && slot == 3) || name.ends_with("_bottle"),
            _ => {
                !(dir == Dir::Down && slot == 1)
                    || name == "minecraft:water_bucket"
                    || name == "minecraft:bucket"
            }
        }
    }

    /// True when all slots on a side hold full stacks.
    pub fn is_full(&self, dir: Dir) -> bool {
        self.slots_for_face(dir).into_iter().all(|s| {
            let it = &self.items[s];
            it.count > 0 && it.count >= max_stack(it)
        })
    }

    /// True when every slot is empty.
    pub fn is_empty(&self) -> bool {
        self.items.iter().all(|s| s.count <= 0)
    }

    /// Adds as much of a stack as fits.
    pub fn add_item(&mut self, mut stack: ItemStack, dir: Option<Dir>) -> ItemStack {
        let slots = match dir {
            Some(d) if self.worldly() => self.slots_for_face(d),
            _ => (0..self.items.len()).collect(),
        };
        for slot in slots {
            if stack.count <= 0 {
                break;
            }
            if !self.can_place(slot, &stack, dir) {
                continue;
            }
            let one_slot = self.compost.is_some();
            let cur = &mut self.items[slot];
            if cur.count <= 0 && one_slot {
                // A composter holds one item at a time.
                *cur = stack.clone();
                cur.count = 1;
                stack.count -= 1;
                self.dirty = true;
            } else if cur.count <= 0 {
                *cur = stack;
                stack = ItemStack::empty();
                self.dirty = true;
            } else if cur.item == stack.item && cur.components == stack.components {
                let space = max_stack(&stack) - cur.count;
                let n = stack.count.min(space);
                if n > 0 {
                    stack.count -= n;
                    cur.count += n;
                    self.dirty = true;
                }
            }
        }
        if stack.count <= 0 {
            ItemStack::empty()
        } else {
            stack
        }
    }

    /// Takes one item from a slot.
    pub fn take_one(&mut self, slot: usize) -> ItemStack {
        let cur = &mut self.items[slot];
        if cur.count <= 0 {
            return ItemStack::empty();
        }
        let mut one = cur.clone();
        one.count = 1;
        cur.count -= 1;
        if cur.count <= 0 {
            *cur = ItemStack::empty();
        }
        self.dirty = true;
        one
    }

    /// Redstone signal from how full the container is.
    pub fn signal(&self) -> i32 {
        signal_of(&self.items)
    }
}

/// Redstone signal from how full slots are.
pub fn signal_of(items: &[ItemStack]) -> i32 {
    let mut total = 0.0f32;
    let mut count = 0;
    for s in items {
        if s.count > 0 {
            total += s.count as f32 / max_stack(s) as f32;
            count += 1;
        }
    }
    total /= items.len() as f32;
    (total * 14.0).floor() as i32 + i32::from(count > 0)
}

/// Registry name of an item id.
pub fn item_name(id: i32) -> String {
    magnetite_data::registries::ITEM
        .name(id as u32)
        .unwrap_or("minecraft:air")
        .to_owned()
}

/// Comparator output of the container block at a position.
pub fn comparator_signal(level: &dyn Level, pos: Pos) -> Option<i32> {
    let be = level.block_entity(pos)?;
    container_size(&be.kind)?;
    Some(Cont::open(level, pos, false).map_or(0, |c| c.signal()))
}

// A block or a sitting cat keeps the lid shut.
fn chest_blocked(level: &dyn Level, pos: Pos) -> bool {
    super::is_conductor(level.block(offset(pos, Dir::Up))) || crate::blocks::cat_above(level, pos)
}
