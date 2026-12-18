// State of wolves, ravagers, armadillos and turtles.

pub use super::armadillo::{IDLE, ROLLING, Roll, SCARED, UNROLLING};
pub use super::ravager::{STUN_TICKS, Stun};
pub use super::turtle::Home;
pub use super::wet::Shake;
use crate::damage_source::hit_cause;
use crate::entity::{DamageSource, Effect, Entity, Level};
use crate::math::{Rng, Vec3};
use magnetite_nbt::{Compound, Tag};

/// Extra state of the few mobs that need more than the common fields.
#[derive(Debug, Clone)]
pub enum Behaviour {
    /// Wet fur of a wolf.
    Wolf(Shake),
    /// Attack, stun and roar timers of a ravager.
    Ravager(Stun),
    /// Rolling state and brain of an armadillo.
    Armadillo(Box<Roll>),
    /// Home beach of a turtle.
    Turtle(Home),
    /// Still timeout, home, goals and baby brain of a happy ghast.
    HappyGhast(Box<super::happy_ghast::GhastState>),
    /// Explored spots, digging and sniffing memories of a sniffer.
    Sniffer(Box<super::sniffer::SnifferBrain>),
    /// Weathering, chest work and memories of a copper golem.
    CopperGolem(Box<super::copper_golem::GolemState>),
    /// Swimming of a drowned.
    Drowned {
        /// It looks for the surface and land.
        searching: bool,
    },
    /// Home of a guardian.
    Guardian(super::guardian::Lair),
    /// Counters of a puffer fish.
    PufferFish(super::pufferfish::Puff),
    /// Flight of a bat.
    Bat {
        /// Block it flies to.
        target: Option<[i32; 3]>,
    },
    /// Flight of a phantom.
    Phantom(super::sky::Glide),
    /// How a blaze keeps above its target.
    Blaze(super::sky::Hover),
    /// Prey a frog cannot reach.
    Frog(super::frog_acts::Lost),
}

impl Behaviour {
    /// State of a new mob of a kind.
    pub(crate) fn new(name: &str, pos: Vec3, rng: &mut Rng) -> Option<Box<Self>> {
        Some(Box::new(match name {
            "wolf" => Behaviour::Wolf(Shake::default()),
            "ravager" => Behaviour::Ravager(Stun::default()),
            "armadillo" => Behaviour::Armadillo(Box::new(Roll::new(rng))),
            "turtle" => Behaviour::Turtle(Home::at(pos)),
            "happy_ghast" => Behaviour::HappyGhast(Box::default()),
            "sniffer" => Behaviour::Sniffer(Box::default()),
            "drowned" => Behaviour::Drowned { searching: false },
            "pufferfish" => Behaviour::PufferFish(Default::default()),
            "guardian" | "elder_guardian" => Behaviour::Guardian(Default::default()),
            "bat" => Behaviour::Bat { target: None },
            "phantom" => Behaviour::Phantom(Default::default()),
            "blaze" => Behaviour::Blaze(Default::default()),
            "frog" => Behaviour::Frog(Default::default()),
            "copper_golem" => {
                Behaviour::CopperGolem(Box::new(super::copper_golem::GolemState::new(rng)))
            }
            _ => return None,
        }))
    }
}

/// Mobs hurt by water and rain.
pub fn sensitive_to_water(name: &str) -> bool {
    matches!(name, "enderman" | "blaze" | "snow_golem" | "strider")
}

impl<P> Entity<P> {
    fn behaviour(&mut self) -> Option<&mut Behaviour> {
        self.mob_mut()?.x.behaviour.as_deref_mut()
    }

    fn behaviour_ref(&self) -> Option<&Behaviour> {
        self.mob()?.x.behaviour.as_deref()
    }

    /// Wet fur of a wolf.
    pub fn shake_state(&self) -> Option<&Shake> {
        match self.behaviour_ref()? {
            Behaviour::Wolf(s) => Some(s),
            _ => None,
        }
    }

    pub(crate) fn shake_mut(&mut self) -> Option<&mut Shake> {
        match self.behaviour()? {
            Behaviour::Wolf(s) => Some(s),
            _ => None,
        }
    }

    /// Timers of a ravager.
    pub fn stun_state(&self) -> Option<&Stun> {
        match self.behaviour_ref()? {
            Behaviour::Ravager(s) => Some(s),
            _ => None,
        }
    }

    pub(crate) fn stun_mut(&mut self) -> Option<&mut Stun> {
        match self.behaviour()? {
            Behaviour::Ravager(s) => Some(s),
            _ => None,
        }
    }

    /// Rolling state of an armadillo.
    pub fn roll_state(&self) -> Option<&Roll> {
        match self.behaviour_ref()? {
            Behaviour::Armadillo(s) => Some(s),
            _ => None,
        }
    }

    pub(crate) fn roll_mut(&mut self) -> Option<&mut Roll> {
        match self.behaviour()? {
            Behaviour::Armadillo(s) => Some(s),
            _ => None,
        }
    }

    /// Home of a turtle.
    pub fn home_state(&self) -> Option<&Home> {
        match self.behaviour_ref()? {
            Behaviour::Turtle(s) => Some(s),
            _ => None,
        }
    }

    pub(crate) fn home_mut(&mut self) -> Option<&mut Home> {
        match self.behaviour()? {
            Behaviour::Turtle(s) => Some(s),
            _ => None,
        }
    }

    /// True while a horse rears or grazes or a ravager bites or staggers.
    pub(crate) fn immobile(&self) -> bool {
        let rears = self.mob().and_then(|m| m.x.horse.as_ref());
        rears.is_some_and(|h| h.standing > 0)
            || self.grazing()
            || self
                .stun_state()
                .is_some_and(|s| s.attack > 0 || s.stunned > 0 || s.roar > 0)
    }

    /// Feeding puts the animal in love.
    pub fn can_fall_in_love(&self) -> bool {
        self.mob().is_some_and(|m| m.x.love <= 0)
            && !self.has_egg()
            && !self.armadillo_scared()
            && !self.is_happy_ghast()
    }

    /// Kind work at the end of the living tick.
    pub(crate) fn after_ai_step(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        if self.removed {
            return;
        }
        if sensitive_to_water(self.m().x.name) {
            self.water_hurt(level, fx);
        }
        if self.m().x.name == "snow_golem" && level.snow_golems_melt(self.pos) {
            let heat = DamageSource::plain("minecraft:on_fire").with_cause(hit_cause::MELTING);
            self.hurt(&heat, 1.0, level.tick(), fx);
        }
        self.tick_vex_life(level.tick(), fx);
        match self.behaviour_ref() {
            Some(Behaviour::Wolf(_)) => {
                self.wolf_start_shake(fx);
                self.wolf_shake_tick(level, fx);
            }
            Some(Behaviour::Ravager(_)) => self.ravager_tail(level, fx),
            Some(Behaviour::Armadillo(_)) => {
                if let Some(r) = self.roll_mut() {
                    r.in_state += 1;
                }
            }
            Some(Behaviour::Turtle(_)) => {
                self.turtle_grow_drop(level, fx);
                self.turtle_digging(level, fx);
            }
            Some(Behaviour::HappyGhast(_)) => self.happy_ghast_tick(level, fx),
            Some(Behaviour::Sniffer(_)) => self.sniffer_tick(fx),
            Some(Behaviour::CopperGolem(_)) => self.golem_weathering(level, fx),
            Some(
                Behaviour::Drowned { .. }
                | Behaviour::PufferFish(_)
                | Behaviour::Guardian(_)
                | Behaviour::Bat { .. }
                | Behaviour::Phantom(_)
                | Behaviour::Blaze(_)
                | Behaviour::Frog(_),
            )
            | None => {}
        }
    }

    /// Kind work when a mob turns baby or grows up.
    pub(crate) fn age_boundary_reached(&mut self) {
        match self.kind.name {
            "minecraft:hoglin" => self.hoglin_age_boundary(),
            "minecraft:turtle" => self.turtle_age_boundary(),
            "minecraft:goat" => self.goat_grows(),
            "minecraft:happy_ghast" => self.happy_ghast_age_boundary(),
            _ => {}
        }
    }

    /// Writes the kind fields.
    pub(crate) fn save_behaviour(&self, tag: &mut Compound) {
        match self.behaviour_ref() {
            Some(Behaviour::Ravager(s)) => {
                tag.insert("AttackTick".into(), Tag::Int(s.attack));
                tag.insert("StunTick".into(), Tag::Int(s.stunned));
                tag.insert("RoarTick".into(), Tag::Int(s.roar));
            }
            Some(Behaviour::Armadillo(r)) => {
                tag.insert("scute_time".into(), Tag::Int(r.scute_time));
            }
            Some(Behaviour::Turtle(h)) => {
                tag.insert("home_pos".into(), Tag::IntArray(h.pos.to_vec()));
            }
            Some(Behaviour::HappyGhast(_)) => self.save_happy_ghast(tag),
            Some(Behaviour::Guardian(_)) => self.save_lair(tag),
            Some(Behaviour::Sniffer(_)) => self.save_sniffer(tag),
            Some(Behaviour::CopperGolem(_)) => self.save_golem(tag),
            _ => {}
        }
        self.save_horse_trap(tag);
    }

    /// Reads the kind fields save_behaviour wrote.
    pub(crate) fn load_behaviour(&mut self, tag: &Compound) {
        let int = |k: &str| tag.get(k).and_then(Tag::as_i64).map(|v| v as i32);
        let pos = match tag.get("home_pos") {
            Some(Tag::IntArray(a)) if a.len() == 3 => Some([a[0], a[1], a[2]]),
            _ => None,
        };
        match self.behaviour() {
            Some(Behaviour::Ravager(s)) => {
                s.attack = int("AttackTick").unwrap_or(0);
                s.stunned = int("StunTick").unwrap_or(0);
                s.roar = int("RoarTick").unwrap_or(0);
            }
            Some(Behaviour::Armadillo(r)) => {
                if let Some(t) = int("scute_time") {
                    r.scute_time = t;
                }
            }
            Some(Behaviour::Turtle(h)) => {
                // Without a saved home the turtle calls its current block home.
                if let Some(p) = pos {
                    h.pos = p;
                }
            }
            Some(Behaviour::HappyGhast(_)) => self.load_happy_ghast(tag),
            Some(Behaviour::Guardian(_)) => self.load_lair(tag),
            Some(Behaviour::Sniffer(_)) => self.load_sniffer(tag),
            Some(Behaviour::CopperGolem(_)) => self.load_golem(tag),
            _ => {}
        }
        self.zoglin_loaded();
        self.load_horse_trap(tag);
    }
}
