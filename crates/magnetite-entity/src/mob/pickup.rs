// Which items mobs take from the floor and where they put them.

use super::equip::{BODY, FEET, HEAD, MAINHAND, OFFHAND, is_ominous_banner};
use super::sulfur::item_in_tag;
use crate::entity::{Effect, Entity, GameOp, Level};
use crate::item_info::{self, item_name, slot_matches};
use crate::math::Vec3;
use magnetite_protocol::types::ItemStack;

// Equipment slot names by index.
const NAMES: [&str; 8] = [
    "mainhand", "offhand", "feet", "legs", "chest", "head", "body", "saddle",
];
/// Drop chance of an item a mob took.
const KEEPS: f32 = 2.0;

// What a mob does with an item it takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    // Wears or holds it in a slot.
    Wear(usize),
    // A sulfur cube swallows it.
    Swallow,
    // A raider puts on the banner of a wave without a leader.
    Banner,
    // A piglin admires, eats, holds or stows it.
    Piglin,
    // Held in the mouth or the paws.
    Carry,
    // Kept in the inventory.
    Stash,
}

/// An item a mob is about to take from the floor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pickup {
    /// How many of the stack it takes.
    pub taken: i32,
    /// The count plugins hear stays behind.
    pub left: i32,
    way: Way,
}

/// True for the types that always pick items up.
pub(super) fn always_picks_up(name: &str) -> bool {
    matches!(
        name,
        "piglin" | "piglin_brute" | "fox" | "dolphin" | "panda"
    )
}

/// True for food that can be eaten.
pub(super) fn edible(s: &ItemStack) -> bool {
    let has = |n: &str| {
        item_info::patched(s, n).is_some() || item_info::default_component(s, n).is_some()
    };
    !s.is_empty() && has("food") && has("consumable")
}

fn is(s: &ItemStack, name: &str) -> bool {
    !s.is_empty() && item_name(s.item) == name
}

// Attribute value a stack gives in a slot over a base.
fn attribute_with(s: &ItemStack, name: &str, base: f64, slot: usize) -> f64 {
    let mut value = base;
    for m in item_info::attribute_modifiers(s) {
        if m.attribute != name || !slot_matches(&m.slot, NAMES[slot]) {
            continue;
        }
        value += match m.op {
            0 => m.amount,
            1 => m.amount * base,
            _ => m.amount * value,
        };
    }
    value
}

// More enchantments.
fn better_equal(new: &ItemStack, old: &ItemStack) -> bool {
    let count = |s: &ItemStack| item_info::enchantments(s).len();
    if count(new) != count(old) {
        return count(new) > count(old);
    }
    let (a, b) = (item_info::damage(new), item_info::damage(old));
    if a != b {
        return a < b;
    }
    let named = |s: &ItemStack| item_info::patched(s, "custom_name").is_some();
    named(new) && !named(old)
}

/// Counts an item a mob picked up for the player who threw it.
pub fn count_thrown(
    level: &impl Level,
    mob: i32,
    (stack, thrower): (&ItemStack, Option<uuid::Uuid>),
    fx: &mut Vec<Effect>,
) {
    let Some(player) = thrower.and_then(|t| level.online(t)) else {
        return;
    };
    fx.push(Effect::Trigger {
        player,
        trigger: "minecraft:thrown_item_picked_up_by_entity",
        args: vec![
            ("item", crate::TArg::Item(stack.clone())),
            ("entity", crate::TArg::Ent(mob)),
        ],
    });
}

impl<P> Entity<P> {
    // The item tag of the weapons the mob likes most.
    fn favorite_weapons(&self) -> Option<&'static str> {
        Some(match self.mob()?.x.name {
            "skeleton" | "stray" | "bogged" | "parched" => "skeleton_preferred_weapons",
            "drowned" => "drowned_preferred_weapons",
            "frostbite" => "frostbite_preferred_weapons",
            "pillager" => "pillager_preferred_weapons",
            "piglin" if !self.is_young() => "piglin_preferred_weapons",
            _ => return None,
        })
    }

    // Items the mob leaves on the floor whatever it holds.
    fn refuses(&self, s: &ItemStack) -> bool {
        let Some(m) = self.mob() else {
            return true;
        };
        let young_rider = self.is_young() && self.vehicle.is_some();
        let tag = |t: &str| item_in_tag(t, s.item);
        match m.x.name {
            "zombified_piglin" => young_rider && tag("eggs"),
            "zombie" | "husk" | "zombie_villager" | "frostbite" => {
                is(s, "glow_ink_sac") || young_rider && tag("eggs")
            }
            "drowned" => is(s, "glow_ink_sac") || tag("spears") || young_rider && tag("eggs"),
            "skeleton" | "stray" | "bogged" | "parched" => tag("spears"),
            "wither_skeleton" => tag("spears") || tag("wither_skeleton_disliked_weapons"),
            "piglin_brute" => !is(s, "golden_axe"),
            _ => false,
        }
    }

    /// True when a new item takes the place of the one in a slot.
    pub(super) fn replaces(&self, new: &ItemStack, old: &ItemStack, slot: usize) -> bool {
        let name = self.mob().map_or("", |m| m.x.name);
        if name == "drowned" && is(old, "nautilus_shell") {
            return false;
        }
        if name == "piglin" {
            if crate::enchant_fx::has_component(old, "prevent_armor_change") {
                return false;
            }
            let wanted = |s: &ItemStack| {
                self.piglin_loves(s)
                    || !s.is_empty()
                        && self
                            .favorite_weapons()
                            .is_some_and(|t| item_in_tag(t, s.item))
            };
            let (new_wanted, old_wanted) = (wanted(new), wanted(old));
            if new_wanted != old_wanted {
                return new_wanted;
            }
        }
        if old.is_empty() {
            return true;
        }
        match slot {
            FEET..=HEAD | BODY => self.better_armor(new, old, slot),
            MAINHAND => self.better_weapon(new, old),
            _ => false,
        }
    }

    fn base_of(&self, name: &str) -> f64 {
        self.mob_attribute(name).map_or(0.0, |(a, _)| a.base)
    }

    fn better_armor(&self, new: &ItemStack, old: &ItemStack, slot: usize) -> bool {
        if crate::enchant_fx::has_component(old, "prevent_armor_change") {
            return false;
        }
        for name in ["armor", "armor_toughness"] {
            let base = self.base_of(name);
            let (a, b) = (
                attribute_with(new, name, base, slot),
                attribute_with(old, name, base, slot),
            );
            if a != b {
                return a > b;
            }
        }
        better_equal(new, old)
    }

    fn better_weapon(&self, new: &ItemStack, old: &ItemStack) -> bool {
        if let Some(tag) = self.favorite_weapons() {
            let (a, b) = (item_in_tag(tag, new.item), item_in_tag(tag, old.item));
            if a != b {
                return a;
            }
        }
        let base = self.base_of("attack_damage");
        let (a, b) = (
            attribute_with(new, "attack_damage", base, MAINHAND),
            attribute_with(old, "attack_damage", base, MAINHAND),
        );
        if a != b {
            a > b
        } else {
            better_equal(new, old)
        }
    }

    // The slot an item would go to.
    fn wear_slot(&self, s: &ItemStack) -> Option<usize> {
        let slot = self.slot_for_item(s);
        if !crate::sight::fits(s, NAMES[slot], self.kind.id) {
            return None;
        }
        if self.replaces(s, &self.equipment(slot), slot) {
            return Some(slot);
        }
        let armor = matches!(slot, FEET..=HEAD | BODY);
        (armor && self.equipment(MAINHAND).is_empty()).then_some(MAINHAND)
    }

    /// True when the item is better than what is in its slot.
    pub(super) fn would_replace(&self, s: &ItemStack) -> bool {
        let slot = self.slot_for_item(s);
        self.replaces(s, &self.equipment(slot), slot)
    }

    /// What the mob would take of a stack on the floor.
    pub fn plan_pickup(&mut self, stack: &ItemStack) -> Option<Pickup> {
        if stack.is_empty() || !self.is_alive() {
            return None;
        }
        let name = self.mob()?.x.name;
        let one = |way| Pickup {
            taken: 1,
            left: stack.count - 1,
            way,
        };
        let all = |way| Pickup {
            taken: stack.count,
            left: 0,
            way,
        };
        if name == "sulfur_cube" {
            return self.sulfur_can_pickup(stack).then(|| one(Way::Swallow));
        }
        if name == "allay" {
            let taken = self.allay_room(stack);
            return (taken > 0).then_some(Pickup {
                taken,
                left: stack.count - taken,
                way: Way::Stash,
            });
        }
        if !self.mob()?.x.equip.pickup {
            return None;
        }
        let free = self.equipment(MAINHAND).is_empty();
        match name {
            "piglin" => {
                let way = if is(stack, "gold_nugget") {
                    all(Way::Piglin)
                } else {
                    one(Way::Piglin)
                };
                return self.piglin_wants(stack).then_some(way);
            }
            "fox" => {
                let hungry = || {
                    let eaten = self.mob().is_some_and(|m| m.x.eaten > 0);
                    eaten && edible(stack) && !edible(&self.equipment(MAINHAND))
                };
                return (free || hungry()).then(|| one(Way::Carry));
            }
            "dolphin" => return free.then(|| all(Way::Carry)),
            "panda" => {
                let eats = item_in_tag("panda_eats_from_ground", stack.item);
                return (free && eats).then(|| all(Way::Carry));
            }
            "pillager" if !item_name(stack.item).ends_with("_banner") => return None,
            _ => {}
        }
        if self.wants_banner(stack) {
            return Some(all(Way::Banner));
        }
        if self.refuses(stack) {
            return None;
        }
        self.wear_slot(stack).map(|slot| Pickup {
            taken: if slot <= OFFHAND { stack.count } else { 1 },
            left: 0,
            way: Way::Wear(slot),
        })
    }

    /// What a raider would take of the banner its wave misses.
    pub(super) fn plan_banner(&self, stack: &ItemStack) -> Option<Pickup> {
        self.wants_banner(stack).then_some(Pickup {
            taken: stack.count,
            left: 0,
            way: Way::Banner,
        })
    }

    fn wants_banner(&self, stack: &ItemStack) -> bool {
        self.mob().is_some_and(|m| m.x.leaderless) && is_ominous_banner(stack)
    }

    /// True when the mob wears the banner of raid captains.
    pub(super) fn wears_banner(&self) -> bool {
        is_ominous_banner(&self.equipment(HEAD))
    }

    /// Takes the planned part of a stack.
    pub fn take_pickup(
        &mut self,
        plan: &Pickup,
        stack: &ItemStack,
        level: &impl Level,
        fx: &mut Vec<Effect>,
    ) {
        let mut taken = stack.clone();
        taken.count = plan.taken;
        match plan.way {
            Way::Wear(slot) => self.put_on(slot, taken, fx),
            Way::Swallow => {
                self.sulfur_pickup(&taken);
            }
            Way::Piglin => self.piglin_takes(taken, level, fx),
            Way::Banner => {
                self.shed_for_new(HEAD, fx);
                let old = self.equipment(HEAD);
                self.set_equipment(HEAD, taken);
                fx.extend(self.slot_sound(HEAD, &old));
                self.m().x.leaderless = false;
                self.set_patrol_leader();
                fx.push(Effect::Game(GameOp::RaidLeader { mob: self.id }));
            }
            Way::Stash => {
                self.carry_more(taken);
            }
            Way::Carry => {
                let held = self.equipment(MAINHAND);
                if self.m().x.name == "fox" {
                    self.spit_out(held, fx);
                    self.m().x.eaten = 0;
                }
                self.hold(MAINHAND, taken);
            }
        }
    }

    /// Wears or holds an item when it is better than what is there.
    pub(super) fn equip_if_possible(&mut self, s: &ItemStack, fx: &mut Vec<Effect>) -> bool {
        if s.is_empty() {
            return false;
        }
        let Some(slot) = self.wear_slot(s) else {
            return false;
        };
        let mut taken = s.clone();
        if slot > OFFHAND {
            taken.count = 1;
        }
        self.put_on(slot, taken, fx);
        true
    }

    // Puts an item in a slot it always drops from.
    fn put_on(&mut self, slot: usize, item: ItemStack, fx: &mut Vec<Effect>) {
        self.shed_for_new(slot, fx);
        let old = self.equipment(slot);
        self.hold(slot, item);
        fx.extend(self.slot_sound(slot, &old));
        self.m().x.persistent = true;
    }

    /// Puts an item in a slot it always drops from.
    pub fn hold(&mut self, slot: usize, item: ItemStack) {
        let none = item.is_empty();
        self.set_equipment(slot, item);
        if none {
            return;
        }
        if let Some(d) = self.m().x.equip.drop.get_mut(slot) {
            *d = KEEPS;
        }
    }

    // The old item of a slot falls down with its drop chance.
    fn shed_for_new(&mut self, slot: usize, fx: &mut Vec<Effect>) {
        let old = self.equipment(slot);
        if old.is_empty() {
            return;
        }
        let chance = self.m().x.equip.drop.get(slot).copied().unwrap_or(KEEPS);
        if (self.rng.next_float() - 0.1).max(0.0) < chance {
            self.drop_here(old, fx);
        }
    }

    /// Drops a stack at the feet.
    pub(super) fn drop_here(&self, stack: ItemStack, fx: &mut Vec<Effect>) {
        if stack.is_empty() {
            return;
        }
        let rng = crate::entity::entity_rng();
        self.drop_by(crate::item::new_item(0, self.pos, stack, None, 10, rng), fx);
    }

    // A fox lets go of what it has in its mouth.
    fn spit_out(&mut self, stack: ItemStack, fx: &mut Vec<Effect>) {
        if stack.is_empty() {
            return;
        }
        let look = crate::math::mth::view_vector(self.yaw, self.pitch);
        let at = self.pos + Vec3::new(look.x, 1.0, look.z);
        let mut it = crate::item::new_item(0, at, stack, None, 40, crate::entity::entity_rng());
        if let Some(d) = it.item_mut() {
            d.thrower = Some(self.uuid);
        }
        self.play_sound("minecraft:entity.fox.spit", 1.0, 1.0, fx);
        self.drop_by(it, fx);
    }
}

#[cfg(test)]
#[path = "pickup_tests.rs"]
pub(super) mod tests;
