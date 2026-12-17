// What a baby gets from its parents.

use super::state::{baby_age, can_breed, mates};
use crate::entity::{Entity, entity_rng};
use crate::math::Rng;
use magnetite_data::entities;
use magnetite_data::entity_data as data;
use magnetite_protocol::types::MetaValue;
use std::convert::Infallible;

/// Bounds of the speed of a born horse.
const SPEED: [f64; 2] = [0.112_499_997_019_767_76, 0.337_500_005_960_464_5];
/// Bounds of the jump strength of a born horse.
const JUMP: [f64; 2] = [0.400_000_005_960_464_5, 1.0];
/// Bounds of the health of a born horse.
const HEALTH: [f64; 2] = [15.0, 30.0];

/// What the world adds to a birth.
pub struct Cradle<'a> {
    /// The dye two dyes make by their color numbers.
    pub mix: &'a dyn Fn(u8, u8) -> Option<u8>,
    /// The type of a wild rabbit born here.
    pub rabbit: &'a dyn Fn(&mut Rng) -> i32,
}

impl Cradle<'static> {
    /// A birth outside of any world.
    pub fn plain() -> Self {
        Self {
            mix: &|_, _| None,
            rabbit: &|_| 0,
        }
    }
}

/// Baby of two parents in love.
pub fn breed_child<P>(a: &Entity<P>, b: &Entity<P>, at: &Cradle<'_>) -> Option<Entity<Infallible>> {
    let name = a.mob()?.x.name;
    b.mob()?;
    if !can_breed(name) || !mates(a.kind.name, b.kind.name) {
        return None;
    }
    let kind = if a.kind.id == b.kind.id || name.ends_with("llama") {
        a.kind
    } else {
        entities::by_name("minecraft:mule")?
    };
    let mut child = super::new_mob(0, kind, a.pos, entity_rng())?;
    child.apply_age(baby_age(kind.name));
    if let Some(m) = child.mob_mut() {
        // Babies are born without gear.
        m.x.equip.done = true;
        m.x.persistent |= matches!(name, "axolotl" | "hoglin");
    }
    let mut rng = Rng::new(child.rng.next_long() as u64);
    child.take_looks(name, a, b, at, &mut rng);
    if matches!(name, "horse" | "donkey" | "llama" | "trader_llama") {
        for (what, range) in [
            ("max_health", HEALTH),
            ("jump_strength", JUMP),
            ("movement_speed", SPEED),
        ] {
            let of = |e: &Entity<P>| e.mob_attribute(what).map_or(range[0], |(a, _)| a.base);
            child.set_mob_attribute_base(what, between(of(a), of(b), range, &mut rng));
        }
        let full = child.mob().map_or(0.0, |m| m.max_health);
        child.set_health(full);
    }
    // Babies of tamed parents are born tamed by the same owner.
    if matches!(name, "wolf" | "cat" | "nautilus")
        && let Some(owner) = a.owner_uuid()
    {
        child.set_owner_uuid(owner);
        child.m().x.owner = a.mob()?.x.owner;
        if name != "nautilus" {
            child.set_tame(true);
        }
    }
    Some(child)
}

// A value around those of both parents.
fn between(a: f64, b: f64, [low, high]: [f64; 2], rng: &mut Rng) -> f64 {
    let (a, b) = (a.clamp(low, high), b.clamp(low, high));
    let range = (a - b).abs() + 0.15 * (high - low) * 2.0;
    let luck = (rng.next_double() + rng.next_double() + rng.next_double()) / 3.0 - 0.5;
    let new = (a + b) / 2.0 + range * luck;
    if new > high {
        high - (new - high)
    } else if new < low {
        low + (low - new)
    } else {
        new
    }
}

/// A random panda gene.
pub fn panda_gene(rng: &mut Rng) -> i8 {
    match rng.next_int(16) {
        0 => 1,
        1 => 2,
        2 => 3,
        4 => 6,
        n if n < 9 => 5,
        n if n < 11 => 4,
        _ => 0,
    }
}

impl<P> Entity<P> {
    fn byte(&self, at: u8) -> i8 {
        match self.meta.get(at) {
            Some(MetaValue::Byte(b)) => *b,
            _ => 0,
        }
    }

    fn number(&self, at: u8) -> i32 {
        match self.meta.get(at) {
            Some(MetaValue::Int(n)) => *n,
            _ => 0,
        }
    }

    /// Gives a weak or lazy panda its health or speed.
    pub fn build_panda(&mut self) {
        let main = self.byte(data::panda::MAIN_GENE_ID.index);
        let hidden = self.byte(data::panda::HIDDEN_GENE_ID.index);
        if main == 5 && hidden == 5 {
            self.set_mob_attribute_base("max_health", 10.0);
            let full = self.mob().map_or(10.0, |m| m.max_health);
            self.set_health(full);
        }
        if main == 1 {
            self.set_mob_attribute_base("movement_speed", 0.07000000029802322);
        }
    }

    /// A fox trusts a player from now on.
    pub fn fox_trust(&mut self, who: uuid::Uuid) {
        let slots = [
            data::fox::DATA_TRUSTED_ID_0.index,
            data::fox::DATA_TRUSTED_ID_1.index,
        ];
        let taken = matches!(
            self.meta.get(slots[0]),
            Some(MetaValue::OptionalLivingEntity(Some(_)))
        );
        self.meta.set(
            slots[usize::from(taken)],
            MetaValue::OptionalLivingEntity(Some(who)),
        );
    }

    // The colors and types a baby gets.
    fn take_looks<Q>(
        &mut self,
        name: &str,
        a: &Entity<Q>,
        b: &Entity<Q>,
        at: &Cradle<'_>,
        rng: &mut Rng,
    ) {
        // One of both parents passes its value on.
        let either = |e: &mut Self, slot: u8, rng: &mut Rng| {
            let from = if rng.next_bool() { a } else { b };
            if let Some(v) = from.meta.get(slot) {
                e.meta.set(slot, v.clone());
            }
        };
        let dye = |x: u8, y: u8, rng: &mut Rng| {
            (at.mix)(x, y).unwrap_or(if rng.next_bool() { x } else { y })
        };
        match name {
            "cow" => either(self, data::cow::DATA_VARIANT_ID.index, rng),
            "pig" => either(self, data::pig::DATA_VARIANT_ID.index, rng),
            "chicken" => either(self, data::chicken::DATA_VARIANT_ID.index, rng),
            "fox" => either(self, data::fox::DATA_TYPE_ID.index, rng),
            "cat" | "wolf" => {
                let (variant, collar) = if name == "cat" {
                    (data::cat::DATA_VARIANT_ID, data::cat::DATA_COLLAR_COLOR)
                } else {
                    (data::wolf::DATA_VARIANT_ID, data::wolf::DATA_COLLAR_COLOR)
                };
                either(self, variant.index, rng);
                if a.owner_uuid().is_some() {
                    let of = |e: &Entity<Q>| match e.meta.get(collar.index) {
                        Some(MetaValue::Int(n)) => *n as u8,
                        _ => 14,
                    };
                    let color = dye(of(a), of(b), rng);
                    self.meta
                        .set(collar.index, MetaValue::Int(i32::from(color)));
                }
                if name == "wolf"
                    && let Some(r) =
                        magnetite_data::network::registry("minecraft:wolf_sound_variant")
                    && !r.entries.is_empty()
                {
                    let n = rng.next_int(r.entries.len() as i32);
                    self.meta.set(
                        data::wolf::DATA_SOUND_VARIANT_ID.index,
                        MetaValue::WolfSoundVariant(n),
                    );
                }
            }
            "mooshroom" => {
                let slot = data::mushroom_cow::DATA_TYPE.index;
                let (x, y) = (a.number(slot), b.number(slot));
                if x == y && rng.next_int(1024) == 0 {
                    self.meta.set(slot, MetaValue::Int(1 - x.clamp(0, 1)));
                } else {
                    either(self, slot, rng);
                }
            }
            "sheep" => {
                let of = |e: &Entity<Q>| e.mob().map_or(0, |m| m.sheep_color & 15);
                let color = dye(of(a), of(b), rng);
                if let Some(m) = self.mob_mut() {
                    m.sheep_color = color;
                }
                self.meta.set(
                    data::sheep::DATA_WOOL_ID.index,
                    MetaValue::Byte(color as i8),
                );
            }
            "rabbit" => {
                let slot = data::rabbit::DATA_TYPE_ID.index;
                if rng.next_int(20) == 0 {
                    self.meta.set(slot, MetaValue::Int((at.rabbit)(rng)));
                } else {
                    either(self, slot, rng);
                }
            }
            "axolotl" => {
                let slot = data::axolotl::DATA_VARIANT.index;
                if rng.next_int(1200) == 0 {
                    self.meta.set(slot, MetaValue::Int(4));
                } else {
                    either(self, slot, rng);
                }
            }
            "goat" => {
                let slot = data::goat::DATA_IS_SCREAMING_GOAT.index;
                let from = if rng.next_bool() { a } else { b };
                let loud = matches!(from.meta.get(slot), Some(MetaValue::Boolean(true)));
                let loud = loud || rng.next_double() < 0.02;
                self.meta.set(slot, MetaValue::Boolean(loud));
            }
            "panda" => {
                let slots = [
                    data::panda::MAIN_GENE_ID.index,
                    data::panda::HIDDEN_GENE_ID.index,
                ];
                let (x, y) = if rng.next_bool() { (a, b) } else { (b, a) };
                for (slot, from) in slots.into_iter().zip([x, y]) {
                    let gene = from.byte(slots[usize::from(!rng.next_bool())]);
                    self.meta.set(slot, MetaValue::Byte(gene));
                }
                for slot in slots {
                    if rng.next_int(32) == 0 {
                        self.meta.set(slot, MetaValue::Byte(panda_gene(rng)));
                    }
                }
                self.build_panda();
            }
            "horse" if self.kind.name == "minecraft:horse" => {
                let slot = data::horse::DATA_ID_TYPE_VARIANT.index;
                let (x, y) = (a.number(slot), b.number(slot));
                let color = match rng.next_int(9) {
                    n if n < 4 => x & 0xff,
                    n if n < 8 => y & 0xff,
                    _ => rng.next_int(7),
                };
                let marks = match rng.next_int(5) {
                    n if n < 2 => x >> 8 & 0xff,
                    n if n < 4 => y >> 8 & 0xff,
                    _ => rng.next_int(5),
                };
                self.meta.set(slot, MetaValue::Int(color | marks << 8));
            }
            "llama" | "trader_llama" => {
                let slot = data::llama::DATA_STRENGTH_ID.index;
                let most = a.number(slot).max(b.number(slot)).max(1);
                let mut strength = rng.next_int(most) + 1;
                if rng.next_float() < 0.03 {
                    strength += 1;
                }
                self.meta.set(slot, MetaValue::Int(strength.min(5)));
                either(self, data::llama::DATA_VARIANT_ID.index, rng);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
#[path = "offspring_tests.rs"]
mod tests;
