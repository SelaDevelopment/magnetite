// Arrows and tridents that hit an entity.

use crate::Gone;
use crate::entity::{DamageSource, Effect, Entity, Level, NearEntity};
use crate::item_info::{self, enchantment_level, item_name};
use crate::math::Vec3;
use crate::mob::equip::{MAINHAND, OFFHAND};
use crate::potion::{EffectApply, EffectSpec};
use crate::thing::{Pickup, Thing, ThingKind};
use magnetite_protocol::types::{EffectDetails, ItemStack, MetaValue, StatusEffectInstance};

// Ticks an arrow of a flame bow burns.
const FLAME_TICKS: i32 = 2000;

/// An arrow or trident that met an entity.
pub struct Strike {
    /// The arrow or trident.
    pub arrow: i32,
    /// Entity it met.
    pub target: i32,
    /// Damage with the shooter as attacker.
    pub src: DamageSource,
    /// Damage for each unit of speed.
    pub base: f64,
    /// Speed of the arrow.
    pub speed: f64,
    /// Adds random damage.
    pub crit: bool,
    /// A thrown trident.
    pub trident: bool,
    /// Strength of the push along the flight.
    pub punch: i32,
    /// The arrow may go through the target.
    pub pierces: bool,
    /// What shot it.
    pub weapon: Option<Box<ItemStack>>,
    /// Seconds the target burns.
    pub ignite: Option<f32>,
    /// What follows when the target took the hit.
    pub then: Vec<Effect>,
}

impl Thing {
    /// Gives an arrow what the weapon that shot it adds.
    pub fn fire_from(&mut self, held: &ItemStack) {
        let ThingKind::Arrow {
            punch,
            pierce,
            flame,
            loyalty,
            weapon,
            killed,
            ..
        } = &mut self.kind
        else {
            return;
        };
        *flame = enchantment_level(held, "flame") > 0;
        *loyalty = enchantment_level(held, "loyalty");
        *punch = enchantment_level(held, "punch");
        *pierce = enchantment_level(held, "piercing");
        if *pierce > 0 {
            *killed = Some(Vec::new());
        }
        *weapon = Some(Box::new(held.clone()));
    }

    /// Keeps the item an arrow was shot from.
    pub fn shot_as(&mut self, ammo: &ItemStack) {
        let mut one = ammo.clone();
        one.count = 1;
        self.api.item = Some(one);
    }
}

impl<P> Entity<P> {
    /// An arrow or trident meets an entity.
    pub(crate) fn strikes(&mut self, n: &NearEntity, fx: &mut Vec<Effect>) {
        let Some(t) = self.thing() else {
            return;
        };
        let ThingKind::Arrow {
            base_damage,
            crit,
            trident,
            punch,
            pierce,
            flame,
            weapon,
            ..
        } = &t.kind
        else {
            return;
        };
        let name = if *trident {
            "minecraft:trident"
        } else {
            "minecraft:arrow"
        };
        let (owner, by_player) = (t.owner, t.owner_is_player);
        let mut src = DamageSource::projectile(name, owner, by_player, self.pos).dealt_by(self.id);
        src.note.crit = *crit;
        src.note.pierces = *pierce > 0;
        let mut strike = Strike {
            arrow: self.id,
            target: n.id,
            src,
            base: *base_damage,
            speed: if *trident { 1.0 } else { self.vel.length() },
            crit: *crit,
            trident: *trident,
            punch: *punch,
            pierces: *pierce > 0,
            weapon: weapon.clone(),
            ignite: None,
            then: Vec::new(),
        };
        let (burns, channels) = (
            *flame || self.projectile_burning(),
            *trident
                && weapon
                    .as_deref()
                    .is_some_and(|w| enchantment_level(w, "channeling") > 0),
        );
        let glow = t.api.glow_ticks.unwrap_or(200);
        if burns {
            strike.ignite = crate::entity_events::combust_by(self, n, 5.0);
        }
        let then = &mut strike.then;
        if self.kind.name == "minecraft:spectral_arrow"
            && crate::entity::is_living_kind(n.kind)
            && let Some(glowing) = magnetite_data::registries::MOB_EFFECT.id("glowing")
        {
            then.push(Effect::MobEffect(EffectApply {
                target: n.id,
                spec: spec(glowing as i32, glow),
                scale: 1.0,
                source: owner,
                origin: Some(self.id),
                cause: crate::entity_events::cause::ARROW,
            }));
        }
        if let Some(owner) = owner.filter(|_| crate::entity::is_living_kind(n.kind)) {
            then.push(Effect::Game(crate::entity::GameOp::NoteVictim {
                attacker: owner,
                victim: n.id,
            }));
        }
        if let (true, Some(owner)) = (by_player, owner) {
            then.push(Effect::ArrowHit {
                arrow: self.id,
                owner,
                victim: n.id,
            });
            if channels {
                then.push(Effect::Game(crate::entity::GameOp::Channel {
                    pos: self.pos,
                    owner,
                }));
            }
        }
        if !strike.trident {
            let sound = self.arrow_hit_sound();
            let pitch = 1.2 / (self.rng.next_float() * 0.2 + 0.9);
            self.sound_at(&sound, 1.0, pitch, then);
        }
        fx.push(Effect::Strike(Box::new(strike)));
    }

    /// Ends the hit of an arrow or trident.
    pub fn arrow_struck(&mut self, target: i32, hurt: bool, fx: &mut Vec<Effect>) {
        let Some(t) = self.thing_mut() else {
            return;
        };
        let ThingKind::Arrow {
            trident, pierce, ..
        } = &mut t.kind
        else {
            return;
        };
        if *pierce > 0 {
            t.api.struck.push(target);
        }
        if *trident || !hurt {
            self.arrow_bounce(fx);
        } else if *pierce > 0 {
            *pierce -= 1;
        } else {
            self.remove(Gone::Hit, fx);
        }
        if !self.removed {
            self.arrow_inertia();
        }
    }

    /// Lets an arrow and a stinger fall out of the body from time to time.
    pub(crate) fn shed_darts(&mut self) {
        use magnetite_data::entity_data::living_entity::{
            DATA_ARROW_COUNT_ID, DATA_STINGER_COUNT_ID,
        };
        for (slot, stinger) in [
            (DATA_ARROW_COUNT_ID.index, false),
            (DATA_STINGER_COUNT_ID.index, true),
        ] {
            let Some(&MetaValue::Int(count)) = self.meta.get(slot) else {
                continue;
            };
            if count <= 0 {
                continue;
            }
            let state = self.plugin_state_mut();
            let timer = if stinger {
                &mut state.stinger_timer
            } else {
                &mut state.arrow_timer
            };
            if *timer <= 0 {
                *timer = 20 * (30 - count);
            }
            *timer -= 1;
            if *timer > 0 {
                continue;
            }
            let left = if stinger {
                Some(count - 1)
            } else {
                crate::body_hooks::arrows(self, count, count - 1, false)
            };
            if let Some(left) = left {
                self.meta.set(slot, MetaValue::Int(left));
            }
        }
    }

    // The arrow a mob holds in its other hand.
    fn arrow_ammo(&self) -> ItemStack {
        let held = self.equipment(OFFHAND);
        let arrows = ["arrow", "tipped_arrow", "spectral_arrow"];
        if !held.is_empty() && arrows.contains(&item_name(held.item)) {
            return held;
        }
        magnetite_data::registries::ITEM
            .id("arrow")
            .map_or_else(ItemStack::empty, |a| ItemStack::new(a as i32, 1))
    }

    /// Shoots an arrow of the held bow or crossbow at a target.
    pub(crate) fn shoot_arrow_at(
        &mut self,
        t: &crate::entity::NearPlayer,
        level: &impl Level,
        fx: &mut Vec<Effect>,
    ) {
        let pos = self.pos + Vec3::new(0.0, self.eye_height() - 0.1, 0.0);
        let (dx, dz) = (t.pos.x - pos.x, t.pos.z - pos.z);
        let dy = t.pos.y + 0.6 - pos.y;
        let far = (dx * dx + dz * dz).sqrt();
        let bow = self.equipment(MAINHAND);
        let crossbow = item_name(bow.item) == "crossbow";
        let mut ammo = self.arrow_ammo();
        let spectral = item_name(ammo.item) == "spectral_arrow";
        let name = if spectral {
            "minecraft:spectral_arrow"
        } else {
            "minecraft:arrow"
        };
        let difficulty = i32::from(level.difficulty());
        let mut arrow = crate::thing::shoot_arrow(
            0,
            name,
            pos,
            Vec3::new(dx, dy + far * 0.2, dz),
            1.6,
            (14 - 4 * difficulty) as f32,
            Some(self.id),
            false,
            Pickup::Yes,
            false,
            crate::entity::entity_rng(),
        );
        let tip = match self.kind.name {
            "minecraft:stray" => Some(("slowness", 600)),
            "minecraft:bogged" => Some(("poison", 100)),
            "minecraft:parched" => Some(("weakness", 600)),
            _ => None,
        };
        if let Some((effect, ticks)) = tip.filter(|_| !spectral) {
            add_effect(&mut ammo, effect, ticks);
        }
        let more = arrow.rng.triangle(f64::from(difficulty) * 0.11, 0.57425);
        if let Some(thing) = arrow.thing_mut() {
            thing.fire_from(&bow);
            thing.shot_as(&ammo);
            if let ThingKind::Arrow {
                base_damage, flame, ..
            } = &mut thing.kind
            {
                if !crossbow {
                    *base_damage += more;
                }
                *flame |= self.kind.name == "minecraft:wither_skeleton";
            }
        }
        arrow.show_flame();
        // A cancelled shot takes the arrow away and makes no sound.
        let flying = if crate::projectile_hooks::shoot_bow_listening() {
            let shot = crate::projectile_hooks::Shot {
                shooter: crate::projectile_hooks::Named::of(self),
                bow: &bow,
                ammo: &ammo,
                hand: 0,
                force: if crossbow { 1.0 } else { 0.8 },
                consume: true,
            };
            let Some(loosed) = crate::projectile_hooks::shoot_bow(&shot, arrow) else {
                return;
            };
            loosed.projectile
        } else {
            Some(arrow)
        };
        if let Some(arrow) = flying {
            fx.push(Effect::Spawn(Box::new(arrow)));
        }
        let name = format!("minecraft:entity.{}.shoot", self.m().x.name);
        let pitch = 1.0 / (self.rng.next_float() * 0.4 + 0.8);
        self.play_sound(&name, 1.0, pitch, fx);
    }

    /// Fire ticks of an entity that is no mob. None for other ones.
    pub fn burn_ticks(&self) -> Option<i32> {
        self.burns_alone().then_some(self.burn)
    }

    // True when the entity keeps its fire ticks here.
    fn burns_alone(&self) -> bool {
        !self.is_player() && self.mob().is_none() && self.stand().is_none()
    }

    /// Sets the fire ticks of an entity that is no mob. False for other ones.
    pub fn set_burn(&mut self, ticks: i32) -> bool {
        if !self.burns_alone() {
            return false;
        }
        self.burn = ticks;
        if ticks <= 0
            && let Some(ThingKind::Arrow { flame, .. }) = self.thing_mut().map(|t| &mut t.kind)
        {
            *flame = false;
        }
        self.set_shared_flag(0, ticks > 0);
        true
    }

    /// Burns one tick down.
    pub(crate) fn tick_burn(&mut self) {
        if self.burn > 0 {
            self.set_burn(self.burn - 1);
        }
    }

    /// Shows the flames of an arrow that burns.
    pub fn show_flame(&mut self) {
        if matches!(
            self.thing().map(|t| &t.kind),
            Some(ThingKind::Arrow { flame: true, .. })
        ) {
            self.burn = FLAME_TICKS;
            self.meta.init(0, MetaValue::Byte(1));
        }
    }
}

fn spec(effect: i32, duration: i32) -> EffectSpec {
    EffectSpec {
        effect,
        amplifier: 0,
        duration,
        ambient: false,
        visible: true,
        icon: true,
        hidden: None,
    }
}

// Adds an effect of the first level to the potion contents of an item.
fn add_effect(item: &mut ItemStack, name: &str, ticks: i32) {
    let Some(effect) = magnetite_data::registries::MOB_EFFECT.id(name) else {
        return;
    };
    let mut contents = item_info::potion_contents(item);
    contents.custom_effects.push(StatusEffectInstance {
        effect: effect as i32,
        details: EffectDetails {
            amplifier: 0,
            duration: ticks,
            ambient: false,
            show_particles: true,
            show_icon: true,
            hidden: None,
        },
    });
    item_info::set_potion_contents(item, contents);
}

#[cfg(test)]
#[path = "strike_tests.rs"]
mod tests;
