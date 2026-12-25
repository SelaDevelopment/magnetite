// Furnace and brewing stand ticking over plain state.

use crate::fuel::{brewing_fuel, fuel_speed, fuel_ticks};
use crate::recipe::{Cook, recipes};
use crate::stack::{self, is, make};
use magnetite_entity::{item_from_nbt, item_to_nbt, mth};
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

/// How a fuel item burns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Burn {
    /// Ticks it burns.
    pub ticks: i32,
    /// False keeps the furnace from lighting.
    pub lit: bool,
    /// Takes the item out of the fuel slot.
    pub consume: bool,
}

/// Watches the work of furnaces, brewing stands and campfires and may change it.
pub trait Watch {
    /// A fuel item is about to burn. None stops the furnace for this tick.
    fn burn(&mut self, _fuel: &ItemStack, ticks: i32) -> Option<Burn> {
        Some(Burn {
            ticks,
            lit: true,
            consume: true,
        })
    }

    /// A furnace starts to cook an item. Returns the ticks it takes when someone chose them.
    fn smelt(&mut self, _source: &ItemStack, _recipe: &str, _ticks: i32) -> Option<i32> {
        None
    }

    /// An item is cooked. None keeps the source.
    fn cooked(
        &mut self,
        _source: &ItemStack,
        _recipe: &str,
        result: ItemStack,
    ) -> Option<ItemStack> {
        Some(result)
    }

    /// A fuel item is about to go into a brewing stand. Returns the brews it gives and whether the item is used up.
    fn brewing_fuel(&mut self, _fuel: &ItemStack, uses: i32) -> Option<(i32, bool)> {
        Some((uses, true))
    }

    /// A brew starts. Returns the ticks left and the ticks in all.
    fn brew(&mut self, _reagent: &ItemStack, ticks: i32) -> (i32, i32) {
        (ticks, ticks)
    }

    /// A brew is done. None keeps the bottles.
    fn brewed(&mut self, results: Vec<ItemStack>, _fuel: i32) -> Option<Vec<ItemStack>> {
        Some(results)
    }
}

/// Changes nothing.
impl Watch for () {}

/// The experience of the recipes a furnace used. The rolls decide about the fractions.
pub fn experience(used: &[(String, i32)], mut roll: impl FnMut() -> f32) -> Vec<i32> {
    let all = recipes();
    let worth = used.iter().filter_map(|(id, count)| {
        let crate::recipe::Kind::Cooking { xp, .. } = &all.get(id)?.kind else {
            return None;
        };
        let sum = *count as f32 * xp;
        let rest = sum - sum.floor();
        Some(sum.floor() as i32 + i32::from(rest > 0.0 && roll() < rest))
    });
    worth.collect()
}

// One item of a stack.
fn one(s: &ItemStack) -> ItemStack {
    stack::with_count(s, 1)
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
    /// Cooking speed that plugins set.
    pub own_speed: Option<f64>,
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

fn speed_of(data: &Compound) -> f32 {
    data.get("speed_multiplier")
        .and_then(Tag::as_f64)
        .map_or(1.0, |v| v as f32)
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
            own_speed: data.get("Paper.CookSpeedMultiplier").and_then(Tag::as_f64),
            speed: speed_of(data),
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

    // Ticks of a recipe at the speed of the fuel and the furnace.
    fn ticks(&self, base: i32) -> i32 {
        match self.own_speed {
            None => cook_time(base, self.speed),
            Some(own) if own <= 0.0 => i32::MAX,
            Some(own) => {
                let fuel = if self.speed > 0.0 { self.speed } else { 1.0 };
                (f64::from(base) / (f64::from(fuel) * own)).ceil() as i32
            }
        }
    }

    fn total_time(&self, kind: u8) -> i32 {
        let station = station(kind);
        match recipes().cook(station, &self.items[0]) {
            Some(r) => match &r.kind {
                crate::recipe::Kind::Cooking { time, .. } => self.ticks(*time),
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
        self.tick_with(kind, &mut ())
    }

    /// One server tick that a watcher may change.
    pub fn tick_with(&mut self, kind: u8, watch: &mut dyn Watch) -> FurnaceTick {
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
                            let Some(burn) = watch.burn(&one(&fuel), fuel_ticks(&fuel, kind))
                            else {
                                if was_lit {
                                    t.changed = true;
                                    t.lit = Some(false);
                                }
                                return t;
                            };
                            self.lit_time = burn.ticks;
                            self.lit_total = burn.ticks;
                            self.speed = fuel_speed(&fuel, kind);
                            if self.cook_total > 0 && self.cook < self.cook_total {
                                let ratio = self.cook as f32 / self.cook_total as f32;
                                self.cook_total = self.ticks(base);
                                self.cook = (ratio * self.cook_total as f32).ceil() as i32;
                            }
                            if burn.ticks > 0 && burn.lit {
                                if burn.consume {
                                    t.drops.extend(use_one(&mut self.items[1]));
                                }
                                is_lit = true;
                                t.changed = true;
                            }
                        }
                        if is_lit {
                            if self.cook == 0 {
                                let source = one(&self.items[0]);
                                let ticks = self.ticks(base);
                                if let Some(ticks) = watch.smelt(&source, &id, ticks) {
                                    self.cook_total = ticks;
                                }
                            }
                            self.cook = self.cook.saturating_add(1);
                            if self.cook >= self.cook_total {
                                self.cook = 0;
                                self.cook_total = self.ticks(base);
                                let source = one(&self.items[0]);
                                let made = watch.cooked(&source, &id, result);
                                if made.is_some_and(|result| self.burn(result)) {
                                    match self.used.iter_mut().find(|u| u.0 == id) {
                                        Some(u) => u.1 += 1,
                                        None => self.used.push((id, 1)),
                                    }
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
            self.cook = mth::clamp(self.cook - 2, 0, self.cook_total);
        }
        if was_lit != is_lit {
            t.changed = true;
            t.lit = Some(is_lit);
        }
        t
    }

    // False when the result does not fit on the one that lies there.
    fn burn(&mut self, result: ItemStack) -> bool {
        if self.items[2].is_empty() {
            self.items[2] = result;
        } else if !result.is_empty() {
            if !stack::same_stack(&self.items[2], &result) {
                return false;
            }
            self.items[2].count += result.count;
        }
        if is(&self.items[0], "minecraft:wet_sponge") && is(&self.items[1], "minecraft:bucket") {
            self.items[1] = make("minecraft:water_bucket", 1);
        }
        self.items[0].count -= 1;
        if self.items[0].count <= 0 {
            self.items[0] = ItemStack::empty();
        }
        true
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
    /// Brewing speed.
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
    /// Stacks to drop at the stand.
    pub drops: Vec<ItemStack>,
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
            speed: speed_of(data),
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
        self.tick_with(&mut ())
    }

    /// One tick that a watcher may change.
    pub fn tick_with(&mut self, watch: &mut dyn Watch) -> BrewTick {
        let mut t = BrewTick::default();
        if self.fuel <= 0
            && let Some((uses, speed)) = brewing_fuel(&self.items[4])
        {
            let Some((uses, consume)) = watch.brewing_fuel(&one(&self.items[4]), uses) else {
                return t;
            };
            self.fuel = uses;
            self.total_fuel = uses;
            self.speed = speed;
            if uses > 0 && consume {
                t.drops.extend(use_one(&mut self.items[4]));
            }
            t.changed = true;
        }
        let brewable = self.brewable();
        let was = self.brew_time > 0;
        if was {
            self.brew_time -= 1;
            let done = self.brew_time == 0;
            if done && brewable {
                t.finished = self.finish(watch, &mut t.drops);
            } else if !brewable || self.items[3].item != self.ingredient {
                self.brew_time = 0;
            }
            t.changed = true;
        } else if brewable && self.fuel > 0 {
            self.fuel -= 1;
            let speed = if self.speed > 0.0 { self.speed } else { 1.0 };
            let ticks = (BREW_TICKS as f32 / speed).ceil() as i32;
            (self.brew_time, self.total) = watch.brew(&one(&self.items[3]), ticks);
            self.ingredient = self.items[3].item;
            t.changed = true;
        }
        t
    }

    // False when the watcher kept the bottles.
    fn finish(&mut self, watch: &mut dyn Watch, drops: &mut Vec<ItemStack>) -> bool {
        let mixed = self.items[..3]
            .iter()
            .map(|b| {
                recipes()
                    .brew(b, &self.items[3])
                    .unwrap_or_else(|| b.clone())
            })
            .collect();
        let Some(results) = watch.brewed(mixed, self.fuel) else {
            return false;
        };
        let mut results = results.into_iter();
        for bottle in &mut self.items[..3] {
            *bottle = results.next().unwrap_or_else(ItemStack::empty);
        }
        drops.extend(use_one(&mut self.items[3]));
        true
    }
}

// Takes one item off a stack. Returns what it leaves behind when that does not fit in the slot.
fn use_one(slot: &mut ItemStack) -> Option<ItemStack> {
    let rest = crate::recipe::remainder_of(slot);
    slot.count -= 1;
    if slot.count > 0 {
        return (!rest.is_empty()).then_some(rest);
    }
    *slot = rest;
    None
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
    /// Slots a plugin stopped.
    pub stopped: [bool; 4],
}

/// Saved flags of the stopped campfire slots.
const STOPPED: &str = "Paper.StopCooking";

/// Id of the campfire recipe that takes an item.
pub fn campfire_recipe(s: &ItemStack) -> Option<&'static str> {
    Some(&recipes().cook(Cook::Campfire, s)?.id)
}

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

    /// Puts one item on the fire when a campfire recipe takes it. Returns its slot.
    pub fn place(&mut self, s: &ItemStack) -> Option<usize> {
        let r = recipes().cook(Cook::Campfire, s)?;
        let time = match &r.kind {
            crate::recipe::Kind::Cooking { time, .. } => *time,
            _ => 600,
        };
        let i = self.items.iter().position(ItemStack::is_empty)?;
        self.totals[i] = time;
        self.times[i] = 0;
        self.items[i] = stack::with_count(s, 1);
        Some(i)
    }

    /// One tick.
    pub fn tick(&mut self, lit: bool) -> (Vec<ItemStack>, bool) {
        self.tick_with(lit, &mut ())
    }

    /// One tick that a watcher may change.
    pub fn tick_with(&mut self, lit: bool, watch: &mut dyn Watch) -> (Vec<ItemStack>, bool) {
        let mut done = Vec::new();
        let mut changed = false;
        for i in 0..4 {
            if lit {
                if self.items[i].is_empty() {
                    continue;
                }
                if !self.stopped[i] {
                    self.times[i] = self.times[i].saturating_add(1);
                }
                if self.times[i] >= self.totals[i] {
                    let (recipe, out) = match recipes().cook(Cook::Campfire, &self.items[i]) {
                        Some(r) => (r.id.clone(), r.result.clone()),
                        None => (String::new(), self.items[i].clone()),
                    };
                    let Some(out) = watch.cooked(&self.items[i], &recipe, out) else {
                        return (done, changed);
                    };
                    done.push(out);
                    self.items[i] = ItemStack::empty();
                    self.times[i] = 0;
                    changed = true;
                }
            } else if self.times[i] > 0 {
                self.times[i] = mth::clamp(self.times[i] - 2, 0, self.totals[i]);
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
        assert_eq!(c.place(&make("minecraft:beef", 1)), Some(0));
        assert_eq!(c.place(&make("minecraft:stone", 1)), None);
        let mut out = Vec::new();
        for _ in 0..610 {
            out.extend(c.tick(true).0);
        }
        assert_eq!(stack::item_name(out[0].item), "minecraft:cooked_beef");
    }

    #[test]
    fn any_saved_total_lets_a_cold_block_lose_its_progress() {
        let raw = || make("minecraft:raw_iron", 1);
        for (cook, total) in [(5, -1), (i32::MAX, i32::MIN), (1, 0), (9, 200)] {
            let mut f = Furnace {
                items: vec![raw(), ItemStack::empty(), ItemStack::empty()],
                cook,
                cook_total: total,
                ..Default::default()
            };
            f.tick(0);
            assert_eq!(f.cook, (cook - 2).min(total).max(0));
            let mut c = Campfire {
                items: vec![make("minecraft:beef", 1); 4],
                ..Default::default()
            };
            (c.times[2], c.totals[2]) = (cook, total);
            c.tick(false);
            assert_eq!(c.times[2], (cook - 2).min(total).max(0));
            (c.times[2], c.totals[2]) = (i32::MAX, i32::MAX);
            c.tick(true);
            assert!(c.items[2].is_empty(), "it is done at the largest total");
        }
    }

    #[test]
    fn plugins_change_the_cooking_speed() {
        let time = |own_speed| {
            let mut f = Furnace {
                items: vec![
                    make("minecraft:raw_iron", 1),
                    ItemStack::empty(),
                    ItemStack::empty(),
                ],
                speed: 1.0,
                own_speed,
                ..Default::default()
            };
            f.input_changed(0);
            f.cook_total
        };
        assert_eq!(time(None), 200);
        assert_eq!(time(Some(1.0)), 200);
        assert_eq!(time(Some(4.0)), 50);
        assert_eq!(time(Some(0.0)), i32::MAX);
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
    /// Writes down what happens and changes it.
    #[derive(Default)]
    struct Boss {
        seen: Vec<String>,
        keep: bool,
    }

    impl Watch for Boss {
        fn burn(&mut self, fuel: &ItemStack, ticks: i32) -> Option<Burn> {
            self.seen.push(format!("burn {} {ticks}", fuel.count));
            Some(Burn {
                ticks: 30,
                lit: true,
                consume: false,
            })
        }
        fn smelt(&mut self, _source: &ItemStack, recipe: &str, ticks: i32) -> Option<i32> {
            self.seen.push(format!("smelt {recipe} {ticks}"));
            Some(5)
        }
        fn cooked(&mut self, s: &ItemStack, _r: &str, out: ItemStack) -> Option<ItemStack> {
            let (from, to) = (stack::item_name(s.item), stack::item_name(out.item));
            self.seen.push(format!("cooked {from} {to}"));
            (!self.keep).then(|| make("minecraft:gold_ingot", 2))
        }
        fn brewing_fuel(&mut self, _fuel: &ItemStack, uses: i32) -> Option<(i32, bool)> {
            self.seen.push(format!("fuel {uses}"));
            Some((7, false))
        }
        fn brew(&mut self, _reagent: &ItemStack, ticks: i32) -> (i32, i32) {
            self.seen.push(format!("brew {ticks}"));
            (3, 9)
        }
        fn brewed(&mut self, r: Vec<ItemStack>, fuel: i32) -> Option<Vec<ItemStack>> {
            self.seen.push(format!("brewed {} {fuel}", r.len()));
            (!self.keep).then(|| vec![make("minecraft:honey_bottle", 1)])
        }
    }

    #[test]
    fn a_watcher_changes_what_a_furnace_does() {
        let mut f = Furnace {
            items: vec![
                make("minecraft:raw_iron", 2),
                make("minecraft:coal", 1),
                ItemStack::empty(),
            ],
            ..Default::default()
        };
        f.input_changed(0);
        let mut boss = Boss::default();
        for _ in 0..5 {
            f.tick_with(0, &mut boss);
        }
        assert_eq!((f.items[0].count, f.items[1].count), (1, 1));
        assert_eq!(f.items[2], make("minecraft:gold_ingot", 2));
        assert_eq!(
            boss.seen,
            [
                "burn 1 1600",
                "smelt minecraft:iron_ingot_from_smelting_raw_iron 200",
                "cooked minecraft:raw_iron minecraft:iron_ingot"
            ]
        );
        boss.keep = true;
        for _ in 0..5 {
            f.tick_with(0, &mut boss);
        }
        assert_eq!((f.items[0].count, f.items[2].count), (1, 2));
        assert_eq!(f.used[0].1, 1);
    }

    #[test]
    fn a_watcher_changes_what_a_brewing_stand_does() {
        let water = {
            let id = magnetite_data::registries::POTION.id("minecraft:water");
            let mut s = make("minecraft:potion", 1);
            crate::recipe::set_potion(&mut s, id.unwrap() as i32);
            s
        };
        let mut b = Brewing {
            items: vec![
                water.clone(),
                water.clone(),
                ItemStack::empty(),
                make("minecraft:nether_wart", 2),
                make("minecraft:blaze_powder", 1),
            ],
            ..Default::default()
        };
        let mut boss = Boss {
            keep: true,
            ..Default::default()
        };
        b.tick_with(&mut boss);
        assert_eq!((b.brew_time, b.total, b.fuel), (3, 9, 6));
        assert_eq!(b.items[4].count, 1);
        for _ in 0..3 {
            assert!(!b.tick_with(&mut boss).finished);
        }
        assert_eq!((&b.items[0], b.items[3].count), (&water, 2));
        boss.keep = false;
        for _ in 0..4 {
            b.tick_with(&mut boss);
        }
        assert_eq!(b.items[0], make("minecraft:honey_bottle", 1));
        assert!(b.items[1].is_empty());
        assert_eq!(b.items[3].count, 1);
        let seen = [
            "fuel 20",
            "brew 400",
            "brewed 3 6",
            "brew 400",
            "brewed 3 5",
        ];
        assert_eq!(boss.seen, seen);
    }

    #[test]
    fn a_watcher_changes_what_a_campfire_gives() {
        let mut c = Campfire {
            items: vec![ItemStack::empty(); 4],
            ..Default::default()
        };
        c.place(&make("minecraft:beef", 1));
        c.totals[0] = 2;
        let mut boss = Boss {
            keep: true,
            ..Default::default()
        };
        let cooked = |c: &mut Campfire, boss: &mut Boss| -> usize {
            (0..3).map(|_| c.tick_with(true, boss).0.len()).sum()
        };
        assert_eq!(cooked(&mut c, &mut boss), 0);
        assert!(!c.items[0].is_empty());
        boss.keep = false;
        assert_eq!(cooked(&mut c, &mut boss), 1);
        assert!(c.items[0].is_empty());
    }
}
