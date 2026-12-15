// Filling the grid of a menu from the recipe book.

use crate::layout::{grid_of, grid_slots};
use crate::menu::{Event, Kind as MenuKind, Menu};
use crate::recipe::{Cook, Grid, Ingredient, Kind, Recipe};
use crate::stack::{self, max_stack, same_stack, split};
use magnetite_protocol::types::ItemStack;

/// Inventory slots the recipe book takes items from.
const MAIN: usize = 36;

// The slot order of a recipe in a grid with narrow recipes in the middle.
fn cells(r: &Recipe, gw: usize, gh: usize) -> Option<Vec<(usize, &Ingredient)>> {
    let (w, h, entries): (usize, usize, Vec<Option<&Ingredient>>) = match &r.kind {
        Kind::Shaped(s) => (s.w, s.h, s.cells.iter().map(Option::as_ref).collect()),
        _ => (gw, gh, r.ingredients().into_iter().map(Some).collect()),
    };
    if entries.is_empty() || w > gw || h > gh || entries.len() > gw * gh {
        return None;
    }
    let middle = |size: usize, grid: usize| {
        if 2 * size < grid {
            (grid - size) / 2
        } else {
            0
        }
    };
    let (left, top) = (middle(w, gw), middle(h, gh));
    let at = |n: usize| (top + n / w) * gw + left + n % w;
    let filled = entries.into_iter().enumerate();
    Some(filled.filter_map(|(n, i)| Some((at(n), i?))).collect())
}

// Whether the recipe book may spend a stack on an ingredient.
fn accepts(want: &Ingredient, s: &ItemStack) -> bool {
    let plain = stack::damage(s) == 0 && !stack::is_enchanted(s) && stack::custom_name(s).is_none();
    let exact = !want.exact.is_empty() || want.predicate.is_some();
    want.test(s) && (plain || exact)
}

// The items a recipe may use with one entry per kind of stack.
struct Piles<'a> {
    all: Vec<(ItemStack, i32)>,
    wants: Vec<&'a Ingredient>,
}

impl Piles<'_> {
    fn add(&mut self, s: &ItemStack) {
        if s.is_empty() {
            return;
        }
        match self.all.iter_mut().find(|(p, _)| same_stack(p, s)) {
            Some(p) => p.1 += s.count,
            None => self.all.push((s.clone(), s.count)),
        }
    }

    // Finds a pile for an ingredient and moves earlier ingredients to other piles when needed.
    fn find(&self, want: usize, times: i32, seen: &mut [bool], users: &mut [Vec<usize>]) -> bool {
        for p in 0..self.all.len() {
            if seen[p] || !accepts(self.wants[want], &self.all[p].0) {
                continue;
            }
            seen[p] = true;
            if users[p].len() < (self.all[p].1 / times) as usize {
                users[p].push(want);
                return true;
            }
            for n in 0..users[p].len() {
                if self.find(users[p][n], times, seen, users) {
                    users[p][n] = want;
                    return true;
                }
            }
        }
        false
    }

    // The pile of each ingredient for this many crafts.
    fn assign(&self, times: i32) -> Option<Vec<usize>> {
        let mut users = vec![Vec::new(); self.all.len()];
        for want in 0..self.wants.len() {
            let mut seen = vec![false; self.all.len()];
            if !self.find(want, times, &mut seen, &mut users) {
                return None;
            }
        }
        let mut out = vec![0; self.wants.len()];
        for (p, list) in users.iter().enumerate() {
            for &want in list {
                out[want] = p;
            }
        }
        Some(out)
    }

    // How many crafts the items allow at most.
    fn most(&self) -> i32 {
        let best = |want: &&Ingredient| {
            let fit = self.all.iter().filter(|(s, _)| accepts(want, s));
            fit.map(|p| p.1).max().unwrap_or(0)
        };
        let (mut low, mut high) = (0, self.wants.iter().map(best).min().unwrap_or(0));
        while low < high {
            let middle = (low + high + 1) / 2;
            if self.assign(middle).is_some() {
                low = middle;
            } else {
                high = middle - 1;
            }
        }
        low
    }
}

// Where a stack goes back to in the inventory.
fn home(inv: &[ItemStack], s: &ItemStack, selected: usize) -> Option<usize> {
    let room = |&i: &usize| {
        inv.get(i).is_some_and(|there| {
            same_stack(there, s) && stack::is_stackable(there) && there.count < max_stack(there)
        })
    };
    [selected, crate::menu::OFFHAND]
        .into_iter()
        .chain(0..MAIN)
        .find(room)
        .or_else(|| (0..MAIN).find(|&i| inv[i].is_empty()))
}

// Puts a stack back into the inventory and returns what finds no room.
fn put_back(inv: &mut [ItemStack], mut s: ItemStack, selected: usize) -> ItemStack {
    while !s.is_empty() {
        let Some(i) = home(inv, &s, selected) else {
            break;
        };
        let there = if inv[i].is_empty() { 0 } else { inv[i].count };
        let space = max_stack(&s) - there;
        let part = split(&mut s, space);
        inv[i] = stack::with_count(&part, there + part.count);
    }
    s
}

// The grid size, the input slots and the slots a new recipe empties.
fn layout(m: &Menu, r: &Recipe) -> Option<(usize, usize, Vec<usize>, Vec<usize>)> {
    match (m.kind, &r.kind) {
        (
            MenuKind::Inventory | MenuKind::Crafting,
            Kind::Shaped(_) | Kind::Shapeless(_) | Kind::Transmute { .. },
        ) => {
            let side = if m.kind == MenuKind::Inventory { 2 } else { 3 };
            let slots = grid_slots(m);
            Some((side, side, slots.clone(), slots))
        }
        (MenuKind::Furnace(n), Kind::Cooking { station, .. }) => {
            let fits = match station {
                Cook::Smelting => n == 0,
                Cook::Blasting => n == 1,
                Cook::Smoking => n == 2,
                Cook::Campfire => false,
            };
            fits.then(|| (1, 1, vec![0], vec![0, 2]))
        }
        _ => None,
    }
}

// Whether the input slots already hold the recipe.
fn placed(m: &Menu, r: &Recipe) -> bool {
    if let Kind::Cooking { ingredient, .. } = &r.kind {
        return ingredient.test(m.get(0));
    }
    let (w, cells) = grid_of(m);
    r.matches(&Grid {
        w,
        h: cells.len() / w,
        cells: &cells,
    })
}

impl Menu {
    /// Puts a recipe of the recipe book into the grid. True when the player lacks items for it.
    pub fn place_recipe(&mut self, r: &Recipe, most: bool, selected: usize) -> bool {
        let Some((w, h, inputs, clear)) = layout(self, r) else {
            return false;
        };
        let Some(cells) = cells(r, w, h) else {
            return false;
        };
        // Nothing moves when the old items of the grid have no place to go.
        let mut emptied = self.inv.clone();
        let mut rest = Vec::new();
        for &i in &clear {
            rest.push(put_back(&mut emptied, self.get(i).clone(), selected));
        }
        rest.retain(|s| !s.is_empty());
        if !rest.is_empty() && !self.creative {
            return false;
        }
        let mut piles = Piles {
            all: Vec::new(),
            wants: cells.iter().map(|c| c.1).collect(),
        };
        for s in emptied.iter().take(MAIN) {
            piles.add(s);
        }
        let possible = piles.most();
        let placed = placed(self, r);
        let mut times = match (most, placed) {
            (true, _) => possible,
            (_, true) => {
                let counts = inputs.iter().map(|&i| self.get(i));
                let least = counts.filter(|s| !s.is_empty()).map(|s| s.count).min();
                least.map_or(1, |n| n + 1)
            }
            _ => 1,
        };
        let full = |&i: &usize| {
            let s = self.get(i);
            !s.is_empty() && possible.min(max_stack(s)) < s.count + 1
        };
        if possible > 0 && placed && inputs.iter().any(full) {
            return false;
        }
        let mut from = piles.assign(times.max(1)).unwrap_or_default();
        let stacks = from.iter().map(|&p| max_stack(&piles.all[p].0));
        let limit = stacks.min().unwrap_or(times);
        if limit < times {
            times = limit;
            from = piles.assign(times).unwrap_or_default();
        }
        for s in rest {
            self.events.push(Event::Drop(s));
        }
        for &i in &clear {
            self.put_quiet(i, ItemStack::empty());
        }
        self.inv = emptied;
        for (&(cell, _), &pile) in cells.iter().zip(&from) {
            let kind = piles.all[pile].0.clone();
            let mut left = times;
            for s in self.inv.iter_mut().take(MAIN) {
                if left > 0 && same_stack(s, &kind) {
                    left -= split(s, left).count;
                    if s.count <= 0 {
                        *s = ItemStack::empty();
                    }
                }
            }
            self.put_quiet(inputs[cell], stack::with_count(&kind, times - left));
        }
        self.slots_changed();
        from.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use crate::stack::{item_name, make};
    use crate::{Kind, Menu, inventory_menu, new_menu, recipes};
    use magnetite_protocol::types::ItemStack;
    use magnetite_text::Component;

    fn table(items: &[(&str, i32)]) -> Menu {
        let mut m = new_menu(1, Kind::Crafting, Component::text("Crafting"));
        for (i, (name, count)) in items.iter().enumerate() {
            m.inv[i] = make(name, *count);
        }
        m
    }

    fn shown(m: &Menu) -> Vec<(usize, &'static str, i32)> {
        let filled = (0..10).filter(|&i| !m.get(i).is_empty());
        filled
            .map(|i| (i, item_name(m.get(i).item), m.get(i).count))
            .collect()
    }

    #[test]
    fn a_second_click_adds_one_more() {
        let r = recipes().get("minecraft:stick").expect("sticks");
        let mut m = table(&[("minecraft:oak_planks", 5)]);
        assert!(!m.place_recipe(r, false, 0));
        // A recipe one wide sits in the middle column.
        let planks = "minecraft:oak_planks";
        assert_eq!(
            shown(&m),
            [(0, "minecraft:stick", 4), (2, planks, 1), (5, planks, 1)]
        );
        assert!(!m.place_recipe(r, false, 0));
        assert_eq!(m.get(2).count, 2);
        assert_eq!(m.inv[0].count, 1);
        assert!(!m.place_recipe(r, false, 0), "one plank is not enough");
        assert_eq!(m.get(2).count, 2);
    }

    #[test]
    fn a_shift_click_fills_the_grid() {
        let r = recipes().get("minecraft:crafting_table").expect("a table");
        let mut m = table(&[("minecraft:oak_planks", 64), ("minecraft:birch_planks", 64)]);
        assert!(!m.place_recipe(r, true, 0));
        let total: i32 = (1..10).map(|i| m.get(i).count).sum();
        assert_eq!(total, 128);
        assert!(m.inv[..2].iter().all(ItemStack::is_empty));
    }

    #[test]
    fn missing_items_empty_the_grid_and_show_a_ghost() {
        let sticks = recipes().get("minecraft:stick").expect("sticks");
        let furnace = recipes().get("minecraft:furnace").expect("a furnace");
        let mut m = table(&[("minecraft:oak_planks", 2)]);
        m.place_recipe(sticks, false, 0);
        assert!(m.place_recipe(furnace, false, 0));
        assert!(shown(&m).is_empty());
        assert_eq!(m.inv[0].count, 2);
    }

    #[test]
    fn large_recipes_do_not_fit_the_inventory_grid() {
        let r = recipes().get("minecraft:furnace").expect("a furnace");
        let mut m = inventory_menu(0);
        m.inv[0] = make("minecraft:cobblestone", 64);
        assert!(!m.place_recipe(r, false, 0));
        assert_eq!(m.inv[0].count, 64);
    }

    #[test]
    fn furnaces_take_their_recipes() {
        let r = recipes().get("minecraft:glass").expect("glass");
        let mut m = new_menu(1, Kind::Furnace(0), Component::text("Furnace"));
        m.inv[3] = make("minecraft:sand", 10);
        assert!(!m.place_recipe(r, true, 0));
        assert_eq!(
            (item_name(m.get(0).item), m.get(0).count),
            ("minecraft:sand", 10)
        );
        let mut m = new_menu(1, Kind::Furnace(2), Component::text("Smoker"));
        m.inv[3] = make("minecraft:sand", 10);
        assert!(!m.place_recipe(r, true, 0));
        assert!(m.get(0).is_empty(), "a smoker melts no sand");
    }

    #[test]
    fn named_and_damaged_items_stay_in_the_inventory() {
        let r = recipes().get("minecraft:stick").expect("sticks");
        let mut m = table(&[("minecraft:oak_planks", 2)]);
        let name = magnetite_protocol::types::ComponentValue::Text(Component::text("Keep"));
        crate::stack::set_component(&mut m.inv[0], "custom_name", name);
        assert!(m.place_recipe(r, false, 0));
        assert_eq!(m.inv[0].count, 2);
    }
}
