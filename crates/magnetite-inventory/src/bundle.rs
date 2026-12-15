// Bundles and the items inside them.

use crate::menu::{Event, Menu};
use crate::stack::{self, same_stack};
use magnetite_protocol::types::{ComponentValue, ItemStack, ItemStackTemplate};

/// The component with the items of a bundle.
const CONTENTS: &str = "bundle_contents";

// A part of the space in a bundle. One is the whole bundle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Weight {
    up: i64,
    down: i64,
}

impl Weight {
    const NONE: Weight = Weight { up: 0, down: 1 };
    const FULL: Weight = Weight { up: 1, down: 1 };
    const NESTED: Weight = Weight { up: 1, down: 16 };

    // The shortest form. None when the numbers grow too large.
    fn of(up: i64, down: i64) -> Option<Weight> {
        let (mut a, mut b) = (up.abs(), down);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        let (up, down) = (up / a.max(1), down / a.max(1));
        let fits = up.abs() <= i64::from(i32::MAX) && down <= i64::from(i32::MAX);
        fits.then_some(Weight { up, down })
    }

    fn plus(self, o: Weight) -> Option<Weight> {
        Weight::of(self.up * o.down + o.up * self.down, self.down * o.down)
    }

    fn minus(self, o: Weight) -> Option<Weight> {
        self.plus(Weight {
            up: -o.up,
            down: o.down,
        })
    }

    fn times(self, n: i32) -> Option<Weight> {
        Weight::of(self.up * i64::from(n), self.down)
    }

    // How many of another weight fit into this one.
    fn fits(self, o: Weight) -> i32 {
        let n = (self.up * o.down) / (self.down * o.up).max(1);
        n.clamp(0, i64::from(i32::MAX)) as i32
    }
}

// The items of a bundle. None for other items.
fn items_of(s: &ItemStack) -> Option<Vec<ItemStack>> {
    if s.is_empty() || !stack::has(s, CONTENTS) {
        return None;
    }
    let Some(ComponentValue::TemplateList(list)) = stack::component(s, CONTENTS) else {
        return Some(Vec::new());
    };
    let item = |t: &ItemStackTemplate| ItemStack {
        item: t.item,
        count: t.count,
        components: t.components.clone(),
    };
    Some(list.iter().map(item).collect())
}

// The space one item of a stack takes.
fn weight_of(s: &ItemStack) -> Option<Weight> {
    if let Some(items) = items_of(s) {
        return total(&items)?.plus(Weight::NESTED);
    }
    if let Some(ComponentValue::Bees(bees)) = stack::component(s, "bees")
        && !bees.is_empty()
    {
        return Some(Weight::FULL);
    }
    Weight::of(1, i64::from(stack::max_stack(s)))
}

fn total(items: &[ItemStack]) -> Option<Weight> {
    items.iter().try_fold(Weight::NONE, |sum, s| {
        sum.plus(weight_of(s)?.times(s.count)?)
    })
}

// Shulker boxes do not go into bundles.
fn may_hold(s: &ItemStack) -> bool {
    !s.is_empty() && !stack::item_name(s.item).ends_with("shulker_box")
}

/// The contents of one bundle.
#[derive(Debug, Clone)]
pub struct Bundle {
    /// The items with the newest first.
    pub items: Vec<ItemStack>,
    weight: Weight,
}

impl Bundle {
    /// Opens a bundle. None for other items.
    pub fn open(s: &ItemStack) -> Option<Bundle> {
        let items = items_of(s)?;
        Some(match total(&items) {
            Some(weight) => Bundle { items, weight },
            None => Bundle {
                items: Vec::new(),
                weight: Weight::NONE,
            },
        })
    }

    /// Writes the contents back into the bundle.
    pub fn close(self, s: &mut ItemStack) {
        let items = self.items.into_iter().map(|s| ItemStackTemplate {
            item: s.item,
            count: s.count,
            components: s.components,
        });
        let value = ComponentValue::TemplateList(items.collect());
        stack::set_component(s, CONTENTS, value);
    }

    /// How many items of a stack still fit.
    pub fn room(&self, s: &ItemStack) -> i32 {
        if !may_hold(s) {
            return 0;
        }
        let left = Weight::FULL.minus(self.weight);
        match (left, weight_of(s)) {
            (Some(left), Some(one)) => left.fits(one),
            _ => 0,
        }
    }

    /// Moves what fits from a stack into the bundle and returns how many that are.
    pub fn insert(&mut self, s: &mut ItemStack) -> i32 {
        let n = self.room(s).min(s.count);
        let added = weight_of(s).and_then(|w| self.weight.plus(w.times(n)?));
        let (true, Some(weight)) = (n > 0, added) else {
            return 0;
        };
        self.weight = weight;
        let mut top = stack::split(s, n);
        if s.count <= 0 {
            *s = ItemStack::empty();
        }
        let same = self.items.iter().position(|i| same_stack(i, &top));
        if let Some(at) = same.filter(|_| stack::is_stackable(&top)) {
            top.count += self.items.remove(at).count;
        }
        self.items.insert(0, top);
        n
    }

    /// Takes out the picked stack or the newest one.
    pub fn remove(&mut self, pick: Option<usize>) -> Option<ItemStack> {
        let at = pick.filter(|&i| i < self.items.len()).unwrap_or(0);
        if self.items.is_empty() {
            return None;
        }
        let out = self.items.remove(at);
        self.weight = total(&self.items).unwrap_or(Weight::NONE);
        Some(out)
    }
}

fn sound(m: &mut Menu, name: &'static str, varied: bool) {
    m.events.push(Event::Bundle(name, varied));
}

fn inserted(m: &mut Menu, n: i32) {
    if n > 0 {
        sound(m, "minecraft:item.bundle.insert", true);
    } else {
        sound(m, "minecraft:item.bundle.insert_fail", false);
    }
}

/// A click with a bundle on the cursor or in the slot. True when it did the work of the click.
pub(crate) fn click(m: &mut Menu, i: usize, primary: bool) -> bool {
    carried_click(m, i, primary) || slot_click(m, i, primary)
}

// The bundle on the cursor takes the stack of the slot or puts one there.
fn carried_click(m: &mut Menu, i: usize, primary: bool) -> bool {
    let Some(mut bundle) = Bundle::open(&m.carried) else {
        return false;
    };
    let there = m.get(i).clone();
    if primary == there.is_empty() {
        return false;
    }
    if primary {
        let room = bundle.room(&there);
        let mut taken = match room {
            0 => ItemStack::empty(),
            _ => m.safe_take(i, there.count, room),
        };
        let n = bundle.insert(&mut taken);
        inserted(m, n);
    } else if let Some(out) = bundle.remove(None) {
        let count = out.count;
        let mut rest = m.safe_insert(i, out, count);
        if rest.is_empty() {
            sound(m, "minecraft:item.bundle.remove_one", true);
        } else {
            bundle.insert(&mut rest);
        }
    }
    bundle.close(&mut m.carried);
    m.slots_changed();
    true
}

// The bundle in the slot takes the stack on the cursor or gives one to it.
fn slot_click(m: &mut Menu, i: usize, primary: bool) -> bool {
    let mut held = m.get(i).clone();
    let Some(mut bundle) = Bundle::open(&held) else {
        return false;
    };
    let pick = m.picked(i);
    m.bundle_pick = None;
    if primary == m.carried.is_empty() {
        return false;
    }
    let allowed = m.allow_modification(i);
    if primary {
        let mut carried = m.carried.clone();
        let n = if allowed {
            bundle.insert(&mut carried)
        } else {
            0
        };
        m.carried = carried;
        inserted(m, n);
    } else if allowed && let Some(out) = bundle.remove(pick) {
        sound(m, "minecraft:item.bundle.remove_one", true);
        m.carried = out;
    }
    bundle.close(&mut held);
    m.put(i, held);
    m.slots_changed();
    true
}

/// A pick of an item inside a bundle.
#[derive(Debug, Clone, PartialEq)]
pub struct Pick {
    /// The bundle.
    pub bundle: ItemStack,
    /// The picked item and its place before. Minus one is none.
    pub before: (i32, ItemStack),
    /// The picked item and its place now. Minus one is none.
    pub now: (i32, ItemStack),
    /// Number of stacks in the bundle.
    pub size: usize,
}

impl Menu {
    // The place picked in the bundle of a slot.
    fn picked(&self, i: usize) -> Option<usize> {
        self.bundle_pick.filter(|p| p.0 == i).map(|p| p.1)
    }

    /// The player scrolls to an item in the bundle of a slot. Picking it again drops the pick.
    pub fn pick_in_bundle(&mut self, slot: i32, index: i32) -> Option<Pick> {
        let i = usize::try_from(slot)
            .ok()
            .filter(|&i| i < self.slots.len())?;
        let held = self.get(i).clone();
        let items = items_of(&held)?;
        let old = self.picked(i);
        let new = usize::try_from(index)
            .ok()
            .filter(|&n| n < items.len() && Some(n) != old);
        self.bundle_pick = new.map(|n| (i, n));
        let of = |n: Option<usize>| match n.and_then(|n| Some((n, items.get(n)?))) {
            Some((n, s)) => (n as i32, s.clone()),
            None => (-1, ItemStack::empty()),
        };
        Some(Pick {
            before: of(old),
            now: of(new),
            size: items.len(),
            bundle: held,
        })
    }
}

#[cfg(test)]
#[path = "bundle_tests.rs"]
mod tests;
