// What a click is about to do by the names plugins know.

use crate::bundle::Bundle;
use crate::menu::{Menu, OFFHAND, OUTSIDE};
use crate::stack::{max_stack, same_item, same_stack};
use magnetite_protocol::types::ItemStack;

const NOTHING: &str = "NOTHING";

// The name by how much of a stack fits into a bundle.
fn into_bundle(
    bundle: &Bundle,
    s: &ItemStack,
    all: &'static str,
    some: &'static str,
) -> &'static str {
    match bundle.room(s) {
        0 => NOTHING,
        n if n >= s.count => all,
        _ => some,
    }
}

impl Menu {
    /// The plugin name of what a click is about to do.
    pub fn action(&self, slot: i32, button: i32, input: i32) -> &'static str {
        let i = usize::try_from(slot).ok().filter(|&i| i < self.slots.len());
        match input {
            0 if slot == OUTSIDE => match (self.carried.is_empty(), button) {
                (true, _) => NOTHING,
                (false, 0) => "DROP_ALL_CURSOR",
                (false, _) => "DROP_ONE_CURSOR",
            },
            0 => i.map_or(NOTHING, |i| self.pickup_action(i, button == 0)),
            1 => match i {
                Some(i) if self.may_pickup(i) && !self.get(i).is_empty() => {
                    "MOVE_TO_OTHER_INVENTORY"
                }
                _ => NOTHING,
            },
            2 => i.map_or(NOTHING, |i| self.swap_action(i, button)),
            3 => match i {
                Some(i) if self.creative && self.carried.is_empty() && !self.get(i).is_empty() => {
                    "CLONE_STACK"
                }
                _ => NOTHING,
            },
            4 => match i {
                Some(i) if self.may_pickup(i) && !self.get(i).is_empty() => {
                    if button == 0 {
                        "DROP_ONE_SLOT"
                    } else {
                        "DROP_ALL_SLOT"
                    }
                }
                _ => NOTHING,
            },
            6 => {
                let held = &self.carried;
                let alike = |s: &ItemStack| same_item(s, held);
                if i.is_some() && (0..self.len()).any(|k| alike(self.get(k))) {
                    "COLLECT_TO_CURSOR"
                } else {
                    NOTHING
                }
            }
            _ => "UNKNOWN",
        }
    }

    fn pickup_action(&self, i: usize, primary: bool) -> &'static str {
        let (there, held) = (self.get(i), &self.carried);
        if there.is_empty() {
            return match (held.is_empty(), primary) {
                (true, _) => NOTHING,
                (_, true) => "PLACE_ALL",
                _ => match Bundle::open(held) {
                    Some(b) if b.items.is_empty() => NOTHING,
                    Some(_) => "PLACE_FROM_BUNDLE",
                    None => "PLACE_ONE",
                },
            };
        }
        if !self.may_pickup(i) {
            return NOTHING;
        }
        if held.is_empty() {
            return match (primary, Bundle::open(there)) {
                (true, _) => "PICKUP_ALL",
                (_, Some(b)) if b.items.is_empty() => NOTHING,
                (_, Some(_)) => "PICKUP_FROM_BUNDLE",
                _ => "PICKUP_HALF",
            };
        }
        if !self.may_place(i, held) {
            let fits = there.count + held.count <= max_stack(held);
            return if same_stack(there, held) && fits {
                "PICKUP_ALL"
            } else {
                NOTHING
            };
        }
        if same_stack(there, held) {
            let wanted = if primary { held.count } else { 1 };
            return match wanted.min(self.slot_max(i, there) - there.count) {
                0 => NOTHING,
                1 => "PLACE_ONE",
                -1 => "PICKUP_ONE",
                n if n < 0 => "PICKUP_SOME",
                n if n == held.count => "PLACE_ALL",
                _ => "PLACE_SOME",
            };
        }
        if primary && let Some(b) = Bundle::open(held) {
            return into_bundle(
                &b,
                there,
                "PICKUP_ALL_INTO_BUNDLE",
                "PICKUP_SOME_INTO_BUNDLE",
            );
        }
        if primary && let Some(b) = Bundle::open(there) {
            return into_bundle(&b, held, "PLACE_ALL_INTO_BUNDLE", "PLACE_SOME_INTO_BUNDLE");
        }
        if held.count <= self.slot_max(i, held) {
            "SWAP_WITH_CURSOR"
        } else {
            NOTHING
        }
    }

    fn swap_action(&self, i: usize, button: i32) -> &'static str {
        if !(0..9).contains(&button) && button != OFFHAND as i32 {
            return "UNKNOWN";
        }
        let key = &self.inv[button as usize];
        let moves = if key.is_empty() {
            !self.get(i).is_empty()
        } else {
            self.may_place(i, key)
        };
        if moves && self.may_pickup(i) {
            "HOTBAR_SWAP"
        } else {
            NOTHING
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::stack::make;
    use crate::{Kind, Menu, new_menu};
    use magnetite_protocol::types::ItemStack;
    use magnetite_text::Component;

    fn chest(there: ItemStack, held: ItemStack) -> Menu {
        let mut m = new_menu(1, Kind::Generic(3), Component::text("Chest"));
        m.put(0, there);
        m.carried = held;
        m
    }

    #[test]
    fn clicks_have_the_names_plugins_know() {
        let stone = |n| make("minecraft:stone", n);
        let none = ItemStack::empty;
        let of = |there, held, button, input| chest(there, held).action(0, button, input);
        assert_eq!(of(stone(5), none(), 0, 0), "PICKUP_ALL");
        assert_eq!(of(stone(5), none(), 1, 0), "PICKUP_HALF");
        assert_eq!(of(none(), stone(5), 0, 0), "PLACE_ALL");
        assert_eq!(of(none(), stone(5), 1, 0), "PLACE_ONE");
        assert_eq!(of(stone(62), stone(5), 0, 0), "PLACE_SOME");
        assert_eq!(of(stone(64), stone(5), 0, 0), "NOTHING");
        let dirt = make("minecraft:dirt", 1);
        assert_eq!(of(dirt, stone(5), 0, 0), "SWAP_WITH_CURSOR");
        assert_eq!(of(stone(5), none(), 0, 1), "MOVE_TO_OTHER_INVENTORY");
        assert_eq!(of(none(), none(), 0, 1), "NOTHING");
        assert_eq!(of(stone(5), none(), 3, 2), "HOTBAR_SWAP");
        assert_eq!(of(none(), none(), 3, 2), "NOTHING");
        assert_eq!(of(stone(5), none(), 0, 4), "DROP_ONE_SLOT");
        assert_eq!(of(stone(5), none(), 1, 4), "DROP_ALL_SLOT");
        assert_eq!(of(stone(5), stone(1), 0, 6), "COLLECT_TO_CURSOR");
        assert_eq!(of(stone(5), none(), 2, 3), "NOTHING");
        let m = chest(none(), stone(5));
        assert_eq!(m.action(-999, 0, 0), "DROP_ALL_CURSOR");
        assert_eq!(m.action(-999, 1, 0), "DROP_ONE_CURSOR");
    }

    #[test]
    fn bundles_have_their_own_actions() {
        let stone = || make("minecraft:stone", 5);
        let bundle = || make("minecraft:bundle", 1);
        let swords = make("minecraft:diamond_sword", 1);
        let mut m = chest(stone(), bundle());
        assert_eq!(m.action(0, 0, 0), "PICKUP_ALL_INTO_BUNDLE");
        m.click(0, 0, 0);
        assert!(m.get(0).is_empty());
        assert_eq!(m.action(0, 1, 0), "PLACE_FROM_BUNDLE");
        m.put(0, make("minecraft:dirt", 64));
        assert_eq!(m.action(0, 0, 0), "PICKUP_SOME_INTO_BUNDLE");
        m.put(0, swords);
        assert_eq!(m.action(0, 0, 0), "NOTHING");
        let mut m = chest(bundle(), stone());
        assert_eq!(m.action(0, 0, 0), "PLACE_ALL_INTO_BUNDLE");
        m.click(0, 0, 0);
        assert_eq!(m.action(0, 1, 0), "PICKUP_FROM_BUNDLE");
    }
}
