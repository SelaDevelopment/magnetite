// Animals that eat from a hand.

use crate::entity::{Effect, Entity};
use crate::entity_events::regain;
use crate::item::new_item;
use crate::missile::particles;
use crate::mob::equip::MAINHAND;
use magnetite_data::entity_data::{goat, ocelot, panda, tamable_animal};
use magnetite_protocol::types::{ItemStack, MetaValue};

/// Ticks a fed baby sparkles.
const SPARKLES: i32 = 40;

/// True if a mob type eats an item.
pub fn is_food(name: &str, item: &str) -> bool {
    let family = match name {
        "mooshroom" => "cow",
        "donkey" | "mule" | "skeleton_horse" => "horse",
        "trader_llama" => "llama",
        "zombie_nautilus" => "nautilus",
        "tadpole" => "frog",
        // Seeds tame a parrot and never feed it.
        "parrot" => return false,
        _ => name,
    };
    magnetite_data::registries::ITEM.id(item).is_some_and(|id| {
        super::sulfur::item_in_tag(&format!("minecraft:{family}_food"), id as i32)
    })
}

/// What one bite does for a mount.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Meal {
    /// Health it gives back.
    pub heal: f32,
    /// Seconds a baby grows.
    pub grow: i32,
    /// Patience it gains.
    pub temper: i32,
    /// It puts a tamed mount in love.
    pub love: bool,
}

/// The meal a mount makes of an item.
pub fn mount_meal(name: &str, item: &str) -> Meal {
    let meal = |heal, grow, temper, love| Meal {
        heal,
        grow,
        temper,
        love,
    };
    match (name, item) {
        ("camel" | "camel_husk", _) => meal(2.0, 10, 0, true),
        ("llama" | "trader_llama", "wheat") => meal(2.0, 10, 3, false),
        ("llama" | "trader_llama", "hay_block") => meal(10.0, 90, 6, true),
        ("llama" | "trader_llama", _) => Meal::default(),
        (_, "wheat") => meal(2.0, 20, 3, false),
        (_, "sugar") => meal(1.0, 30, 3, false),
        (_, "hay_block") => meal(20.0, 180, 0, false),
        (_, "apple" | "carrot") => meal(3.0, 60, 3, false),
        (_, "red_mushroom") => meal(3.0, 0, 3, false),
        (_, "golden_carrot") => meal(4.0, 60, 5, true),
        (_, "golden_apple" | "enchanted_golden_apple") => meal(10.0, 240, 10, true),
        _ => Meal::default(),
    }
}

impl<P> Entity<P> {
    /// True if the mob takes an item as food.
    pub fn eats(&self, item: &ItemStack) -> bool {
        // Wild nautiluses are picky.
        if self.is_nautilus() {
            return self.nautilus_food(item);
        }
        let name = magnetite_data::registries::ITEM.name(item.item as u32);
        !item.is_empty() && name.is_some_and(|n| is_food(self.short_name(), n))
    }

    /// True for a baby that still grows.
    pub fn can_age_up(&self) -> bool {
        self.mob().is_some_and(|m| m.x.age < 0) && !self.age_locked()
    }

    /// A baby gets older by some seconds. A fed one sparkles.
    pub fn age_up(&mut self, seconds: i32, fed: bool) {
        let old = self.m().x.age;
        let new = (old + seconds * 20).min(0);
        self.apply_age(new);
        let x = &mut self.m().x;
        if fed {
            x.forced_age += new - old;
            if x.sparkles == 0 {
                x.sparkles = SPARKLES;
            }
        }
        // It rests for as long as the food saved.
        if new == 0 {
            let rest = x.forced_age;
            self.apply_age(rest);
        }
    }

    /// Seconds a bite takes off the time a baby needs to grow.
    pub fn bite_seconds(&self) -> i32 {
        let left = self.mob().map_or(0, |m| -m.x.age);
        ((left / 20) as f32 * 0.1) as i32
    }

    // A fed baby sparkles for a while.
    pub(crate) fn tick_sparkles(&mut self, fx: &mut Vec<Effect>) {
        let left = self.m().x.sparkles;
        if left <= 0 {
            return;
        }
        self.m().x.sparkles = left - 1;
        if left % 4 == 0 {
            let size = self.size();
            let mut side = || (2.0 * self.rng.next_double() - 1.0) * f64::from(size.width);
            let (x, z) = (side(), side());
            let up = f64::from(size.height) * self.rng.next_double() + 0.5;
            let at = self.pos + crate::math::Vec3::new(x, up, z);
            particles("minecraft:happy_villager", at, 1, 0.0, 0.0, fx);
        }
    }

    /// True for a living mob that lost health.
    pub fn can_heal(&self) -> bool {
        self.mob()
            .is_some_and(|m| m.health > 0.0 && m.health < m.max_health)
    }

    /// Food gives a mob health back.
    pub fn heal_by_food(&mut self, amount: f32) {
        if amount > 0.0 && self.can_heal() {
            self.heal_mob(amount, regain::EATING);
        }
    }

    /// The sound of an animal that ate.
    pub fn eating_sound(&mut self, fx: &mut Vec<Effect>) {
        let name = self.short_name();
        let set = || self.set_sound("eat_sound");
        let sound = match name {
            "nautilus" | "zombie_nautilus" => return self.nautilus_eat_sound(fx),
            "pig" | "cat" => set(),
            "armadillo" => Some("minecraft:entity.armadillo.eat"),
            "fox" => Some("minecraft:entity.fox.eat"),
            "frog" => Some("minecraft:entity.frog.eat"),
            "sniffer" => Some("minecraft:entity.sniffer.eat"),
            "goat" => {
                let at = goat::DATA_IS_SCREAMING_GOAT.index;
                Some(match self.meta.get(at) {
                    Some(MetaValue::Boolean(true)) => "minecraft:entity.goat.screaming.eat",
                    _ => "minecraft:entity.goat.eat",
                })
            }
            _ => None,
        };
        let Some(sound) = sound else { return };
        let (volume, pitch) = match name {
            "pig" | "armadillo" => (self.voice_volume(), self.voice_pitch()),
            "frog" => (2.0, 1.0),
            "goat" | "sniffer" => (1.0, 0.8 + self.rng.next_float() * 0.4),
            _ => (1.0, 1.0),
        };
        self.play_sound(sound, volume, pitch, fx);
    }

    /// A bite with a slightly random pitch.
    pub fn bite_sound(&mut self, sound: &str, fx: &mut Vec<Effect>) {
        let pitch = 1.0 + (self.rng.next_float() - self.rng.next_float()) * 0.2;
        self.play_sound(sound, 1.0, pitch, fx);
    }

    /// True while the mob walks after a player with food.
    pub fn follows_food(&self) -> bool {
        self.mob().is_some_and(|m| m.goals.tempted())
    }

    /// True for a wolf, cat, parrot or nautilus someone tamed.
    pub fn is_tame(&self) -> bool {
        let at = tamable_animal::DATA_FLAGS_ID.index;
        super::nbt::is_tamable(self.kind.name)
            && matches!(self.meta.get(at), Some(MetaValue::Byte(b)) if b & 4 != 0)
    }

    /// An ocelot starts or stops to trust players.
    pub fn set_trusting(&mut self, on: bool) {
        let at = ocelot::DATA_TRUSTING.index;
        self.meta.set(at, MetaValue::Boolean(on));
    }

    /// A pet sits down or stands up and forgets what it was doing.
    pub fn order_sit(&mut self, on: bool) {
        if self.m().x.sitting != on && !crate::body_hooks::sit(self, on) {
            self.sit(on);
        }
    }

    /// The mob stops where it is.
    pub fn stay_put(&mut self) {
        super::goals::halt(self);
    }

    /// A panda sits down and eats what a player offers. False when it is busy.
    pub fn panda_takes_food(
        &mut self,
        food: ItemStack,
        keeps_old: bool,
        fx: &mut Vec<Effect>,
    ) -> bool {
        if self.panda_sits() || self.in_water {
            return false;
        }
        self.panda_sit_down();
        self.panda_set_bites(1);
        let had = self.equipment(MAINHAND);
        if !had.is_empty() && !keeps_old {
            let rng = crate::entity::entity_rng();
            self.drop_by(new_item(0, self.pos, had, None, 10, rng), fx);
        }
        self.set_equipment(MAINHAND, food);
        true
    }

    /// A panda on its back rolls over.
    pub fn panda_stand_up(&mut self) {
        let flags = self.panda_flags() & !super::loot_goals::PANDA_LIES;
        let at = panda::DATA_ID_FLAGS.index;
        self.meta.set(at, MetaValue::Byte(flags));
    }

    /// True for a panda that lies on its back.
    pub fn panda_on_back(&self) -> bool {
        self.panda_flags() & super::loot_goals::PANDA_LIES != 0
    }
}

#[cfg(test)]
#[path = "feed_tests.rs"]
mod tests;
