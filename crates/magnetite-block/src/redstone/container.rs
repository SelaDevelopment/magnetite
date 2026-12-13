// Container block entities read and written through their Items list.

use crate::level::{Dir, Level, Pos, offset};
use crate::state::{self, block_id};
use magnetite_data::items::max_stack_size;
use magnetite_entity::{item_from_nbt, item_to_nbt};
use magnetite_nbt::Tag;
use magnetite_protocol::types::ItemStack;
use magnetite_world::BlockEntity;

/// Number of slots of a container block entity type, none for other types.
pub fn container_size(kind: &str) -> Option<usize> {
    match kind.strip_prefix("minecraft:").unwrap_or(kind) {
        "chest" | "trapped_chest" | "barrel" | "shulker_box" | "copper_chest" => Some(27),
        "hopper" | "brewing_stand" => Some(5),
        "dispenser" | "dropper" | "crafter" => Some(9),
        "furnace" | "blast_furnace" | "smoker" => Some(3),
        _ => None,
    }
}

fn is_chest_kind(kind: &str) -> bool {
    matches!(
        kind.strip_prefix("minecraft:").unwrap_or(kind),
        "chest" | "trapped_chest" | "copper_chest"
    )
}

/// Items of a block entity in slot order, empty stacks for free slots.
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

/// A container that may span two chests, loaded into memory.
pub struct Cont {
    parts: Vec<(Pos, usize)>,
    // Composter position and state, it is a container without a block entity.
    compost: Option<(Pos, u32)>,
    /// Block entity type of the first part.
    pub kind: String,
    /// All slots in order.
    pub items: Vec<ItemStack>,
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
    /// Container at a position, none when the block has no container.
    pub fn at(level: &dyn Level, pos: Pos) -> Option<Cont> {
        Self::open(level, pos, true)
    }

    /// Container at a position, chests under a solid block read as none unless overridden.
    pub fn open(level: &dyn Level, pos: Pos, override_blocked: bool) -> Option<Cont> {
        let Some(be) = level.block_entity(pos) else {
            return Self::composter(level, pos);
        };
        let size = container_size(&be.kind)?;
        let s = level.block(pos);
        if !override_blocked && is_chest_kind(&be.kind) && chest_blocked(level, pos) {
            return None;
        }
        let mut parts = vec![(pos, size)];
        let mut items = read_items(be, size);
        if is_chest_kind(&be.kind)
            && let Some(other) = chest_partner(s, pos)
        {
            let os = level.block(other);
            if block_id(os) == block_id(s)
                && (override_blocked || !chest_blocked(level, other))
                && state::prop(os, "type") != state::prop(s, "type")
                && state::prop(os, "type") != Some("single")
                && let Some(ob) = level.block_entity(other)
            {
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
            items,
            dirty: false,
        })
    }

    // A composter as a container, like ComposterBlock.getContainer.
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
            dirty: false,
        })
    }

    // Composts what was put in or empties a taken composter, like the composter setChanged.
    fn store_composter(&mut self, level: &mut dyn Level, pos: Pos, s: u32) {
        let lvl = state::int(s, "level");
        if lvl == 8 {
            if self.items.first().is_some_and(|i| i.count <= 0) {
                crate::update::set_block(level, pos, state::with_int(s, "level", 0), 3);
                let at = [
                    pos[0] as f64 + 0.5,
                    pos[1] as f64 + 0.5,
                    pos[2] as f64 + 0.5,
                ];
                level.sound(at, "minecraft:block.composter.empty", 1.0, 1.0);
            }
            return;
        }
        let Some(item) = self.items.first().filter(|i| i.count > 0).cloned() else {
            return;
        };
        let chance = crate::blocks::compost_chance(item.item).unwrap_or(0) as f64 / 100.0;
        let mut new = s;
        if (lvl == 0 && chance > 0.0) || level.next_double() < chance {
            new = state::with_int(s, "level", lvl + 1);
            crate::update::set_block(level, pos, new, 3);
            if lvl + 1 == 7 {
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

    /// Writes the contents back and tells comparators, when something changed.
    pub fn store(&mut self, level: &mut dyn Level) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        if let Some((pos, s)) = self.compost {
            self.store_composter(level, pos, s);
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

    /// Slots reachable from a side, like vanilla getSlotsForFace.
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

    /// True when an item may be put into a slot through a side, like canPlaceItem.
    pub fn can_place(&self, slot: usize, item: &ItemStack, dir: Option<Dir>) -> bool {
        let k = self.kind.strip_prefix("minecraft:").unwrap_or(&self.kind);
        let name = item_name(item.item);
        match k {
            "furnace" | "blast_furnace" | "smoker" => match slot {
                2 => false,
                1 => is_fuel(&name),
                _ => true,
            },
            // Like the brewing stand canPlaceItem, plugin brewing choices included.
            "brewing_stand" => match slot {
                3 => magnetite_inventory::recipes().accepts_reagent(item),
                4 => magnetite_inventory::stack::has(item, "brewing_fuel"),
                _ => {
                    magnetite_inventory::recipes().accepts_brew_input(item)
                        && self.items.get(slot).is_some_and(ItemStack::is_empty)
                }
            },
            "crafter" => true,
            "composter" => {
                dir == Some(Dir::Up)
                    && self.slots_for_face(Dir::Up).contains(&slot)
                    && crate::blocks::compost_chance(item.item).is_some()
            }
            _ => true,
        }
    }

    /// True when an item may be taken out of a slot through a side.
    pub fn can_take(&self, slot: usize, item: &ItemStack, dir: Dir) -> bool {
        if !self.worldly() {
            return true;
        }
        let k = self.kind.strip_prefix("minecraft:").unwrap_or(&self.kind);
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
            it.count > 0 && it.count >= max_stack_size(it.item)
        })
    }

    /// True when every slot is empty.
    pub fn is_empty(&self) -> bool {
        self.items.iter().all(|s| s.count <= 0)
    }

    /// Adds as much of a stack as fits, giving back the rest, like vanilla addItem.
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
                let space = max_stack_size(stack.item) - cur.count;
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

    /// Redstone signal from how full the container is, like getRedstoneSignalFromContainer.
    pub fn signal(&self) -> i32 {
        let mut total = 0.0f32;
        let mut count = 0;
        for s in &self.items {
            if s.count > 0 {
                total += s.count as f32 / max_stack_size(s.item) as f32;
                count += 1;
            }
        }
        total /= self.items.len() as f32;
        (total * 14.0).floor() as i32 + i32::from(count > 0)
    }
}

/// Registry name of an item id.
pub fn item_name(id: i32) -> String {
    magnetite_data::registries::ITEM
        .name(id as u32)
        .unwrap_or("minecraft:air")
        .to_owned()
}

fn is_fuel(name: &str) -> bool {
    let n = name.strip_prefix("minecraft:").unwrap_or(name);
    n.ends_with("_planks")
        || n.ends_with("_log")
        || n.ends_with("_wood")
        || n.ends_with("_stem")
        || n.ends_with("_hyphae")
        || n.ends_with("_slab")
            && !n.contains("stone")
            && !n.contains("brick")
            && !n.contains("copper")
        || n.ends_with("_stairs")
            && !n.contains("stone")
            && !n.contains("brick")
            && !n.contains("copper")
        || n.ends_with("_boat")
        || n.ends_with("_sign")
        || n.ends_with("_door") && !n.contains("iron") && !n.contains("copper")
        || n.ends_with("_fence")
        || n.ends_with("_fence_gate")
        || n.ends_with("_pressure_plate") && !n.contains("stone") && !n.contains("weighted")
        || n.ends_with("_button") && !n.contains("stone")
        || n.ends_with("_trapdoor") && !n.contains("iron") && !n.contains("copper")
        || n.ends_with("_wool")
        || n.ends_with("_carpet")
        || matches!(
            n,
            "coal"
                | "charcoal"
                | "stick"
                | "blaze_rod"
                | "lava_bucket"
                | "coal_block"
                | "dried_kelp_block"
                | "bamboo"
                | "scaffolding"
                | "crafting_table"
                | "chest"
                | "trapped_chest"
                | "barrel"
                | "bookshelf"
                | "jukebox"
                | "note_block"
                | "ladder"
                | "bowl"
                | "wooden_sword"
                | "wooden_axe"
                | "wooden_pickaxe"
                | "wooden_shovel"
                | "wooden_hoe"
                | "bow"
                | "crossbow"
                | "fishing_rod"
                | "daylight_detector"
                | "lectern"
                | "composter"
                | "loom"
                | "cartography_table"
                | "fletching_table"
                | "smithing_table"
                | "carved_pumpkin"
                | "mangrove_roots"
                | "dead_bush"
                | "azalea"
                | "flowering_azalea"
                | "shield"
        )
        || n.ends_with("_sapling")
}

/// Comparator output of the container block at a position, none for other blocks.
pub fn comparator_signal(level: &dyn Level, pos: Pos) -> Option<i32> {
    let be = level.block_entity(pos)?;
    container_size(&be.kind)?;
    Some(Cont::open(level, pos, false).map_or(0, |c| c.signal()))
}

fn chest_blocked(level: &dyn Level, pos: Pos) -> bool {
    super::is_conductor(level.block(offset(pos, Dir::Up)))
}
