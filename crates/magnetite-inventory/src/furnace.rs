// Furnace and brewing stand ticking over plain state, plus block entity item lists.

use crate::layout::{fuel_speed, fuel_ticks};
use crate::recipe::{Cook, recipes};
use crate::stack::{self, is, make};
use magnetite_entity::{item_from_nbt, item_to_nbt};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::ItemStack;

/// Reads the Items list of a block entity into a fixed number of slots.
pub fn read_items(data: &Compound, size: usize) -> Vec<ItemStack> {
    let mut out = vec![ItemStack::empty(); size];
    if let Some(Tag::List(list)) = data.get("Items") {
        for t in list {
            let Some(c) = t.as_compound() else { continue };
            let slot = c.get("Slot").and_then(Tag::as_i64).unwrap_or(-1);
            if let (Some(s), Ok(i)) = (item_from_nbt(c), usize::try_from(slot))
                && i < size
            {
                out[i] = s;
            }
        }
    }
    out
}

/// Writes the non empty slots as the Items list.
pub fn write_items(data: &mut Compound, items: &[ItemStack]) {
    let list: Vec<Tag> = items
        .iter()
        .enumerate()
        .filter(|(_, s)| !s.is_empty())
        .map(|(i, s)| {
            let mut c = item_to_nbt(s);
            c.insert("Slot".into(), Tag::Byte(i as i8));
            Tag::Compound(c)
        })
        .collect();
    data.insert("Items".into(), Tag::List(list));
}

/// Furnace state of a furnace, blast furnace or smoker.
#[derive(Debug, Clone, Default)]
pub struct Furnace {
    /// Input, fuel and result.
    pub items: Vec<ItemStack>,
    /// Burn ticks left.
    pub lit_time: i32,
    /// Burn ticks of the current fuel.
    pub lit_total: i32,
    /// Cooking progress.
    pub cook: i32,
    /// Ticks the current recipe needs.
    pub cook_total: i32,
    /// Speed of the current fuel.
    pub speed: f32,
    /// Recipes used since the experience was taken.
    pub used: Vec<(String, i32)>,
}

/// What a furnace tick did.
#[derive(Debug, Default)]
pub struct FurnaceTick {
    /// The block entity changed.
    pub changed: bool,
    /// New lit state when it flipped.
    pub lit: Option<bool>,
    /// Stacks to drop at the furnace.
    pub drops: Vec<ItemStack>,
}

fn int(data: &Compound, k: &str) -> i32 {
    int_or(data, k, 0)
}

fn int_or(data: &Compound, k: &str, default: i32) -> i32 {
    data.get(k)
        .and_then(Tag::as_i64)
        .map_or(default, |v| v as i32)
}

impl Furnace {
    /// Reads a furnace from block entity data.
    pub fn load(data: &Compound) -> Furnace {
        let used = match data.get("RecipesUsed") {
            Some(Tag::Compound(c)) => c
                .iter()
                .filter_map(|(k, v)| Some((k.clone(), v.as_i64()? as i32)))
                .collect(),
            _ => Vec::new(),
        };
        Furnace {
            items: read_items(data, 3),
            lit_time: int(data, "lit_time_remaining"),
            lit_total: int(data, "lit_total_time"),
            cook: int(data, "cooking_time_spent"),
            cook_total: int(data, "cooking_total_time"),
            speed: match data.get("speed_multiplier") {
                Some(Tag::Float(f)) => *f,
                Some(Tag::Double(f)) => *f as f32,
                _ => 1.0,
            },
            used,
        }
    }

    /// Writes the furnace into block entity data.
    pub fn save(&self, data: &mut Compound) {
        write_items(data, &self.items);
        data.insert("cooking_time_spent".into(), Tag::Int(self.cook));
        data.insert("cooking_total_time".into(), Tag::Int(self.cook_total));
        data.insert("lit_time_remaining".into(), Tag::Int(self.lit_time));
        data.insert("lit_total_time".into(), Tag::Int(self.lit_total));
        data.insert("speed_multiplier".into(), Tag::Float(self.speed));
        let used: Compound = self
            .used
            .iter()
            .map(|(k, v)| (k.clone(), Tag::Int(*v)))
            .collect();
        data.insert("RecipesUsed".into(), Tag::Compound(used));
    }

    fn total_time(&self, kind: u8) -> i32 {
        let station = station(kind);
        match recipes().cook(station, &self.items[0]) {
            Some(r) => match &r.kind {
                crate::recipe::Kind::Cooking { time, .. } => cook_time(*time, self.speed),
                _ => 200,
            },
            None => 200,
        }
    }

    /// Call after the input slot changed to restart the recipe timer.
    pub fn input_changed(&mut self, kind: u8) {
        self.cook_total = self.total_time(kind);
        self.cook = 0;
    }

    fn can_burn(&self, result: &ItemStack) -> bool {
        let out = &self.items[2];
        if out.is_empty() {
            return true;
        }
        if !stack::same_stack(out, result) {
            return false;
        }
        out.count + result.count <= stack::max_stack(result).min(64)
    }

    /// One server tick.
    pub fn tick(&mut self, kind: u8) -> FurnaceTick {
        let mut t = FurnaceTick::default();
        let (was_lit, mut is_lit);
        if self.lit_time > 0 {
            was_lit = true;
            self.lit_time -= 1;
            is_lit = self.lit_time > 0;
        } else {
            was_lit = false;
            is_lit = false;
        }
        let has_ing = !self.items[0].is_empty();
        let has_fuel = !self.items[1].is_empty();
        if is_lit || (has_fuel && has_ing) {
            if has_ing {
                let recipe = recipes()
                    .cook(station(kind), &self.items[0])
                    .map(|r| (r.id.clone(), r.result.clone(), cook_base(r)));
                if let Some((id, result, base)) = recipe {
                    if !result.is_empty() && self.can_burn(&result) {
                        if !is_lit {
                            let fuel = self.items[1].clone();
                            let new_lit = fuel_ticks(&fuel, kind);
                            self.lit_time = new_lit;
                            self.lit_total = new_lit;
                            self.speed = fuel_speed(kind);
                            if self.cook_total > 0 && self.cook < self.cook_total {
                                let ratio = self.cook as f32 / self.cook_total as f32;
                                self.cook_total = cook_time(base, self.speed);
                                self.cook = (ratio * self.cook_total as f32).ceil() as i32;
                            }
                            if new_lit > 0 {
                                self.consume_fuel(&mut t);
                                is_lit = true;
                                t.changed = true;
                            }
                        }
                        if is_lit {
                            self.cook += 1;
                            if self.cook >= self.cook_total {
                                self.cook = 0;
                                self.cook_total = cook_time(base, self.speed);
                                self.burn(result);
                                match self.used.iter_mut().find(|u| u.0 == id) {
                                    Some(u) => u.1 += 1,
                                    None => self.used.push((id, 1)),
                                }
                                t.changed = true;
                            }
                        } else {
                            self.cook = 0;
                        }
                    } else {
                        self.cook = 0;
                    }
                }
            } else {
                self.cook = 0;
            }
        } else if self.cook > 0 {
            self.cook = (self.cook - 2).clamp(0, self.cook_total);
        }
        if was_lit != is_lit {
            t.changed = true;
            t.lit = Some(is_lit);
        }
        t
    }

    fn consume_fuel(&mut self, t: &mut FurnaceTick) {
        let fuel = self.items[1].clone();
        let rem = crate::recipe::remainder_of(&fuel);
        let mut f = fuel;
        f.count -= 1;
        if f.count <= 0 {
            self.items[1] = if rem.is_empty() {
                ItemStack::empty()
            } else {
                rem
            };
        } else {
            self.items[1] = f;
            if !rem.is_empty() {
                t.drops.push(rem);
            }
        }
    }

    fn burn(&mut self, result: ItemStack) {
        if self.items[2].is_empty() {
            self.items[2] = result;
        } else {
            self.items[2].count += result.count;
        }
        if is(&self.items[0], "minecraft:wet_sponge") && is(&self.items[1], "minecraft:bucket") {
            self.items[1] = make("minecraft:water_bucket", 1);
        }
        self.items[0].count -= 1;
        if self.items[0].count <= 0 {
            self.items[0] = ItemStack::empty();
        }
    }
}

fn station(kind: u8) -> Cook {
    match kind {
        0 => Cook::Smelting,
        1 => Cook::Blasting,
        _ => Cook::Smoking,
    }
}

fn cook_base(r: &crate::recipe::Recipe) -> i32 {
    match &r.kind {
        crate::recipe::Kind::Cooking { time, .. } => *time,
        _ => 200,
    }
}

fn cook_time(base: i32, speed: f32) -> i32 {
    if speed > 0.0 {
        (base as f32 / speed).ceil() as i32
    } else {
        base
    }
}

/// Brewing stand state.
#[derive(Debug, Clone, Default)]
pub struct Brewing {
    /// Bottles, ingredient and fuel.
    pub items: Vec<ItemStack>,
    /// Ticks left of the current brew.
    pub brew_time: i32,
    /// Blaze powder charges.
    pub fuel: i32,
    /// Ingredient the brew started with.
    pub ingredient: i32,
    /// Ticks the current brew takes in all.
    pub total: i32,
    /// Charges the last fuel item gave.
    pub total_fuel: i32,
    /// Brewing speed, a plugin or a data pack fuel may change it.
    pub speed: f32,
}

/// Ticks a brew takes at normal speed.
const BREW_TICKS: i32 = 400;
/// Charges one blaze powder gives.
const FUEL_USES: i32 = 20;

/// What a brewing tick did.
#[derive(Debug, Default)]
pub struct BrewTick {
    /// The block entity changed.
    pub changed: bool,
    /// A brew finished.
    pub finished: bool,
}

impl Brewing {
    /// Reads the stand from block entity data.
    pub fn load(data: &Compound) -> Brewing {
        Brewing {
            items: read_items(data, 5),
            brew_time: int(data, "BrewTime"),
            fuel: int(data, "Fuel"),
            ingredient: 0,
            total: int_or(data, "total_brew_time", BREW_TICKS),
            total_fuel: int_or(data, "total_fuel", FUEL_USES),
            speed: match data.get("speed_multiplier") {
                Some(Tag::Float(f)) => *f,
                Some(Tag::Double(d)) => *d as f32,
                _ => 1.0,
            },
        }
    }

    /// Writes the stand into block entity data.
    pub fn save(&self, data: &mut Compound) {
        write_items(data, &self.items);
        data.insert("BrewTime".into(), Tag::Int(self.brew_time));
        data.insert("Fuel".into(), Tag::Int(self.fuel));
        data.insert("total_brew_time".into(), Tag::Int(self.total));
        data.insert("total_fuel".into(), Tag::Int(self.total_fuel));
        data.insert("speed_multiplier".into(), Tag::Float(self.speed));
    }

    /// Bits for which bottle slots are filled.
    pub fn bottles(&self) -> [bool; 3] {
        [
            !self.items[0].is_empty(),
            !self.items[1].is_empty(),
            !self.items[2].is_empty(),
        ]
    }

    fn brewable(&self) -> bool {
        let ing = &self.items[3];
        if ing.is_empty() {
            return false;
        }
        (0..3).any(|i| recipes().brew(&self.items[i], ing).is_some())
    }

    /// One tick.
    pub fn tick(&mut self) -> BrewTick {
        let mut t = BrewTick::default();
        if self.fuel <= 0 && is(&self.items[4], "minecraft:blaze_powder") {
            self.fuel = FUEL_USES;
            self.total_fuel = FUEL_USES;
            self.speed = 1.0;
            self.items[4].count -= 1;
            if self.items[4].count <= 0 {
                self.items[4] = ItemStack::empty();
            }
            t.changed = true;
        }
        let brewable = self.brewable();
        let was = self.brew_time > 0;
        if was {
            self.brew_time -= 1;
            let done = self.brew_time == 0;
            if done && brewable {
                self.finish();
                t.finished = true;
            } else if !brewable || self.items[3].item != self.ingredient {
                self.brew_time = 0;
            }
            t.changed = true;
        } else if brewable && self.fuel > 0 {
            self.fuel -= 1;
            let speed = if self.speed > 0.0 { self.speed } else { 1.0 };
            self.brew_time = (BREW_TICKS as f32 / speed).ceil() as i32;
            self.total = self.brew_time;
            self.ingredient = self.items[3].item;
            t.changed = true;
        }
        t
    }

    fn finish(&mut self) {
        let ing = self.items[3].clone();
        for i in 0..3 {
            if let Some(out) = recipes().brew(&self.items[i], &ing) {
                self.items[i] = out;
            }
        }
        let rem = crate::recipe::remainder_of(&ing);
        self.items[3].count -= 1;
        if self.items[3].count <= 0 {
            self.items[3] = if rem.is_empty() {
                ItemStack::empty()
            } else {
                rem
            };
        }
    }
}

/// Campfire cooking state of the four slots.
#[derive(Debug, Clone, Default)]
pub struct Campfire {
    /// Items on the fire.
    pub items: Vec<ItemStack>,
    /// Ticks each item has cooked.
    pub times: [i32; 4],
    /// Ticks each item needs.
    pub totals: [i32; 4],
    /// Slots a plugin stopped, they do not cook on.
    pub stopped: [bool; 4],
}

/// Saved flags of the stopped campfire slots.
const STOPPED: &str = "Paper.StopCooking";

impl Campfire {
    /// Reads the campfire from block entity data.
    pub fn load(data: &Compound) -> Campfire {
        let arr = |k: &str| {
            let mut out = [0; 4];
            if let Some(Tag::IntArray(v)) = data.get(k) {
                for (i, x) in v.iter().take(4).enumerate() {
                    out[i] = *x;
                }
            }
            out
        };
        Campfire {
            items: read_items(data, 4),
            times: arr("CookingTimes"),
            totals: arr("CookingTotalTimes"),
            stopped: match data.get(STOPPED) {
                Some(Tag::ByteArray(v)) => {
                    std::array::from_fn(|i| v.get(i).is_some_and(|&b| b == 1))
                }
                _ => [false; 4],
            },
        }
    }

    /// Writes the campfire into block entity data.
    pub fn save(&self, data: &mut Compound) {
        write_items(data, &self.items);
        data.insert("CookingTimes".into(), Tag::IntArray(self.times.to_vec()));
        data.insert(
            "CookingTotalTimes".into(),
            Tag::IntArray(self.totals.to_vec()),
        );
    }

    /// Puts one item on the fire when a campfire recipe takes it.
    pub fn place(&mut self, s: &ItemStack) -> bool {
        let Some(r) = recipes().cook(Cook::Campfire, s) else {
            return false;
        };
        let time = match &r.kind {
            crate::recipe::Kind::Cooking { time, .. } => *time,
            _ => 600,
        };
        let Some(i) = self.items.iter().position(ItemStack::is_empty) else {
            return false;
        };
        self.totals[i] = time;
        self.times[i] = 0;
        self.items[i] = stack::with_count(s, 1);
        true
    }

    /// One tick, returns the finished results.
    pub fn tick(&mut self, lit: bool) -> (Vec<ItemStack>, bool) {
        let mut done = Vec::new();
        let mut changed = false;
        for i in 0..4 {
            if lit {
                if self.items[i].is_empty() {
                    continue;
                }
                if !self.stopped[i] {
                    self.times[i] += 1;
                }
                if self.times[i] >= self.totals[i] {
                    let out = recipes()
                        .cook(Cook::Campfire, &self.items[i])
                        .map_or_else(|| self.items[i].clone(), |r| r.result.clone());
                    done.push(out);
                    self.items[i] = ItemStack::empty();
                    self.times[i] = 0;
                    changed = true;
                }
            } else if self.times[i] > 0 {
                self.times[i] = (self.times[i] - 2).clamp(0, self.totals[i]);
            }
        }
        (done, changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smelts_iron() {
        let mut f = Furnace {
            items: vec![
                make("minecraft:raw_iron", 1),
                make("minecraft:coal", 1),
                ItemStack::empty(),
            ],
            ..Default::default()
        };
        f.input_changed(0);
        assert_eq!(f.cook_total, 200);
        let mut lit_changed = false;
        for _ in 0..205 {
            lit_changed |= f.tick(0).lit == Some(true);
        }
        assert!(lit_changed);
        assert_eq!(stack::item_name(f.items[2].item), "minecraft:iron_ingot");
        assert!(f.items[0].is_empty());
        assert_eq!(f.used.len(), 1);
    }

    #[test]
    fn campfire_cooks_beef() {
        let mut c = Campfire {
            items: vec![ItemStack::empty(); 4],
            ..Default::default()
        };
        assert!(c.place(&make("minecraft:beef", 1)));
        assert!(!c.place(&make("minecraft:stone", 1)));
        let mut out = Vec::new();
        for _ in 0..610 {
            out.extend(c.tick(true).0);
        }
        assert_eq!(stack::item_name(out[0].item), "minecraft:cooked_beef");
    }

    #[test]
    fn blast_furnace_is_faster() {
        let mut f = Furnace {
            items: vec![
                make("minecraft:raw_iron", 1),
                make("minecraft:coal", 1),
                ItemStack::empty(),
            ],
            ..Default::default()
        };
        f.input_changed(1);
        for _ in 0..105 {
            f.tick(1);
        }
        assert_eq!(f.items[2].count, 1);
    }

    #[test]
    fn brews_awkward_potion() {
        let water = {
            let mut s = make("minecraft:potion", 1);
            crate::recipe::set_potion(
                &mut s,
                magnetite_data::registries::POTION
                    .id("minecraft:water")
                    .unwrap() as i32,
            );
            s
        };
        let mut b = Brewing {
            items: vec![
                water,
                ItemStack::empty(),
                ItemStack::empty(),
                make("minecraft:nether_wart", 1),
                make("minecraft:blaze_powder", 1),
            ],
            ..Default::default()
        };
        for _ in 0..410 {
            b.tick();
        }
        let p = crate::recipe::potion_of(&b.items[0]).unwrap();
        assert_eq!(
            magnetite_data::registries::POTION.name(p as u32),
            Some("minecraft:awkward")
        );
    }
}
