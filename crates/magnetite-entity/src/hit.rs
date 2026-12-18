use crate::DamageSource;
use crate::entity::{Effect, GameOp};

/// A share of a hit that a raised item takes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Share {
    /// Damage it always takes.
    pub base: f32,
    /// Part of the damage it takes.
    pub factor: f32,
}

/// The armor a hit meets.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plating {
    pub armor: f32,
    pub toughness: f32,
    /// What the weapon of the attacker multiplies the armor share by.
    pub scale: f32,
    /// What the weapon of the attacker adds to the armor share.
    pub shift: f32,
}

/// Everything that stands between a hit and the health of a living victim.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HitMath {
    /// Damage of the last hit while it still protects.
    pub last: Option<f32>,
    /// Times a freezing hit counts.
    pub freezing: Option<f32>,
    /// Part of the hit a helmet lets through.
    pub helmet: Option<f32>,
    /// Shares of a raised item. Only players have them.
    pub block: Option<Vec<Share>>,
    /// None when the hit bypasses armor.
    pub plating: Option<Plating>,
    /// Level of the resistance effect that counts.
    pub resistance: i32,
    /// Protection points of worn enchantments.
    pub protection: f32,
    /// Part of the hit that the magic of the victim lets through.
    pub magic: f32,
    /// Absorption hearts.
    pub absorption: f32,
}

/// The parts of a hit in the order plugin events list them.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct HitParts {
    pub base: f64,
    pub invulnerable: f64,
    pub freezing: f64,
    pub helmet: f64,
    pub blocking: f64,
    pub armor: f64,
    pub resistance: f64,
    pub magic: f64,
    pub absorption: f64,
}

impl HitParts {
    /// A hit that nothing reduces.
    pub fn whole(amount: f32) -> Self {
        Self {
            base: f64::from(amount),
            ..Self::default()
        }
    }

    /// The parts as a list.
    pub fn list(&self) -> [f64; 9] {
        [
            self.base,
            self.invulnerable,
            self.freezing,
            self.helmet,
            self.blocking,
            self.armor,
            self.resistance,
            self.magic,
            self.absorption,
        ]
    }

    /// The parts from a list.
    pub fn of(l: [f64; 9]) -> Self {
        Self {
            base: l[0],
            invulnerable: l[1],
            freezing: l[2],
            helmet: l[3],
            blocking: l[4],
            armor: l[5],
            resistance: l[6],
            magic: l[7],
            absorption: l[8],
        }
    }

    /// Health the victim loses.
    pub fn dealt(&self) -> f32 {
        self.list().iter().sum::<f64>() as f32
    }

    /// Size the next hit has to beat.
    pub fn size(&self) -> f32 {
        (self.base + self.freezing + self.helmet + self.blocking) as f32
    }

    /// Damage that wears the helmet.
    pub fn on_helmet(&self) -> f32 {
        (self.base + self.invulnerable + self.freezing + self.blocking) as f32
    }

    /// Damage that wears the armor.
    pub fn on_armor(&self) -> f32 {
        (self.base + self.invulnerable + self.freezing + self.helmet + self.blocking) as f32
    }

    /// Damage a raised item took.
    pub fn blocked(&self) -> f32 {
        (-self.blocking).max(0.0) as f32
    }

    /// Damage the absorption hearts took.
    pub fn absorbed(&self) -> f32 {
        (-self.absorption).max(0.0) as f32
    }

    /// Damage a resistance effect took.
    pub fn resisted(&self) -> f32 {
        (-self.resistance).max(0.0) as f32
    }

    /// Tells a player what took part of the damage it dealt.
    pub fn tell_dealer(&self, src: &DamageSource, resisted: f32, fx: &mut Vec<Effect>) {
        let absorbed = self.absorbed();
        if src.by_player
            && let Some(by) = src.attacker
            && (resisted > 0.0 || absorbed > 0.0)
        {
            fx.push(Effect::Game(GameOp::DealtLess {
                by,
                resisted,
                absorbed,
            }));
        }
    }
}

impl HitMath {
    /// True when the last hit protects from one of this size.
    pub fn safe(&self, raw: f32) -> bool {
        self.last.is_some_and(|last| raw <= last)
    }

    /// Damage a raised item takes from a hit.
    pub fn blocks(&self, damage: f32) -> f32 {
        let damage = damage.max(0.0);
        let shares = self.block.iter().flatten();
        let taken: f32 = shares
            .map(|s| (s.base + s.factor * damage).max(0.0).min(damage))
            .sum();
        taken.min(damage)
    }

    fn past_armor(&self, damage: f32) -> f32 {
        let Some(p) = self.plating else {
            return damage;
        };
        let low = p.armor * 0.2;
        let real = (p.armor - damage / (2.0 + p.toughness / 4.0))
            .max(low)
            .min(20.0);
        let share = (real / 25.0 * p.scale + p.shift).clamp(0.0, 1.0);
        damage * (1.0 - share)
    }

    fn past_resistance(&self, damage: f32) -> f32 {
        if self.resistance <= 0 {
            return damage;
        }
        (damage * (25 - self.resistance * 5) as f32 / 25.0).max(0.0)
    }

    fn past_magic(&self, damage: f32) -> f32 {
        if damage <= 0.0 {
            return damage;
        }
        damage * (1.0 - self.protection.clamp(0.0, 20.0) / 25.0) * self.magic
    }

    /// Splits a hit into its parts.
    pub fn parts(&self, raw: f32) -> HitParts {
        let mut left = raw;
        let mut cut = |after: f32| {
            let part = f64::from(after) - f64::from(left);
            left = after;
            (part, after)
        };
        let last = self.last.filter(|&last| raw >= last).unwrap_or(0.0);
        let (invulnerable, d) = cut(raw - last);
        let (freezing, d) = cut(d * self.freezing.unwrap_or(1.0));
        let (helmet, d) = cut(d * self.helmet.unwrap_or(1.0));
        let (blocking, d) = cut(d - self.blocks(d));
        let (armor, d) = cut(self.past_armor(d));
        let (resistance, d) = cut(self.past_resistance(d));
        let (magic, d) = cut(self.past_magic(d));
        let (absorption, _) = cut((d - self.absorption).max(0.0));
        HitParts {
            base: f64::from(raw),
            invulnerable,
            freezing,
            helmet,
            blocking,
            armor,
            resistance,
            magic,
            absorption,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain() -> HitMath {
        HitMath {
            magic: 1.0,
            ..HitMath::default()
        }
    }

    #[test]
    fn the_parts_add_up_to_what_the_victim_loses() {
        let math = HitMath {
            plating: Some(Plating {
                armor: 20.0,
                toughness: 8.0,
                scale: 1.0,
                shift: 0.0,
            }),
            resistance: 1,
            protection: 10.0,
            absorption: 1.0,
            ..plain()
        };
        let p = math.parts(10.0);
        assert!((p.armor + 7.0).abs() < 1e-5, "{p:?}");
        assert!((p.resistance + 0.6).abs() < 1e-5, "{p:?}");
        assert!((p.magic + 0.96).abs() < 1e-5, "{p:?}");
        assert!((p.absorption + 1.0).abs() < 1e-5, "{p:?}");
        assert!((p.dealt() - 0.44).abs() < 1e-5, "{p:?}");
        assert_eq!(p.size(), 10.0);
    }

    #[test]
    fn a_protected_victim_only_takes_the_rest() {
        let math = HitMath {
            last: Some(5.0),
            ..plain()
        };
        assert!(math.safe(5.0) && !math.safe(5.5));
        let p = math.parts(8.0);
        assert_eq!((p.invulnerable, p.dealt(), p.size()), (-5.0, 3.0, 8.0));
    }

    #[test]
    fn a_raised_item_takes_its_shares_and_never_more() {
        let share = |base, factor| Share { base, factor };
        let with = |l: Vec<Share>| HitMath {
            block: Some(l),
            ..plain()
        };
        assert_eq!(with(vec![share(0.0, 1.0)]).parts(6.0).dealt(), 0.0);
        assert_eq!(with(vec![share(1.0, 0.5)]).parts(6.0).blocked(), 4.0);
        let both = with(vec![share(0.0, 1.0), share(5.0, 0.0)]);
        assert_eq!(both.parts(6.0).blocked(), 6.0);
        assert_eq!(with(Vec::new()).parts(6.0).blocked(), 0.0);
    }

    #[test]
    fn a_weapon_can_weaken_the_armor() {
        let of = |shift| HitMath {
            plating: Some(Plating {
                armor: 20.0,
                toughness: 0.0,
                scale: 1.0,
                shift,
            }),
            ..plain()
        };
        assert!((of(0.0).parts(1.0).dealt() - 0.22).abs() < 1e-5);
        assert!((of(-0.6).parts(1.0).dealt() - 0.82).abs() < 1e-5);
        assert_eq!(of(-9.0).parts(1.0).dealt(), 1.0);
    }

    #[test]
    fn full_resistance_leaves_nothing() {
        let math = HitMath {
            resistance: 9,
            ..plain()
        };
        assert_eq!(math.parts(7.0).dealt(), 0.0);
    }
}
