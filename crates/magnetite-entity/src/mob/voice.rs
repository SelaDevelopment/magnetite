// The sounds a mob makes for its mood and its age and where it is.

use crate::entity::{DamageSource, Effect, Entity, Level};
use magnetite_data::entity_data::{cat, chicken, cow, enderman, goat, panda, pig, wolf};
use magnetite_data::entity_facts;
use magnetite_protocol::types::MetaValue;
use serde_json::Value;
use std::sync::OnceLock;

// Genes of a panda.
const WORRIED: i8 = 2;
pub(super) const AGGRESSIVE: i8 = 6;
// Health that a tame wolf whines below.
const SORE: f32 = 20.0;
const SCREECH_SOUND: &str = "minecraft:entity.fox.screech";
// Volume of a screeching fox.
const SCREECH: f32 = 2.0;
// Distance within which a player keeps a fox from screeching.
const SCREECH_ALONE: f64 = 16.0;

// Chance in each tick that a fighting brute shouts.
const BRUTE_ANGER: f32 = 0.0125;

const SETS: [&str; 5] = ["cow", "pig", "chicken", "cat", "wolf"];

/// A sound that does not depend on the surroundings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Voice {
    Hurt,
    Death,
}

// The sound sets of an animal by variant id.
fn sets(kind: usize) -> &'static [Value] {
    static ALL: OnceLock<Vec<Vec<Value>>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        let read = |kind: &str| {
            let dir = format!("{kind}_sound_variant");
            let registry = magnetite_data::network::registry(&format!("minecraft:{dir}"));
            let entries = registry.map_or(&[][..], |r| &r.entries);
            let file = |id: &str| {
                let path = id.strip_prefix("minecraft:").unwrap_or(id);
                magnetite_data::files::data_json(&format!("{dir}/{path}.json"))
            };
            entries
                .iter()
                .map(|e| file(&e.id).unwrap_or_default())
                .collect()
        };
        SETS.iter().map(|k| read(k)).collect()
    });
    &all[kind]
}

impl<P> Entity<P> {
    pub(super) fn short_name(&self) -> &'static str {
        let name = self.kind.name;
        name.strip_prefix("minecraft:").unwrap_or(name)
    }

    // The sound set this animal has.
    fn sound_set(&self) -> Option<&'static Value> {
        let (kind, slot, classic) = match self.short_name() {
            "cow" | "mooshroom" => (0, cow::DATA_SOUND_VARIANT_ID.index, "minecraft:cow"),
            "pig" => (1, pig::DATA_SOUND_VARIANT_ID.index, "minecraft:pig"),
            "chicken" => (2, chicken::DATA_SOUND_VARIANT_ID.index, "minecraft:chicken"),
            "cat" => (3, cat::DATA_SOUND_VARIANT_ID.index, "minecraft:cat"),
            "wolf" => (4, wolf::DATA_SOUND_VARIANT_ID.index, "minecraft:wolf"),
            _ => return None,
        };
        let held = match self.meta.get(slot) {
            Some(
                MetaValue::CowSoundVariant(v)
                | MetaValue::PigSoundVariant(v)
                | MetaValue::ChickenSoundVariant(v)
                | MetaValue::CatSoundVariant(v)
                | MetaValue::WolfSoundVariant(v),
            ) if self.kind.name != "minecraft:mooshroom" => Some(*v as usize),
            _ => super::default_variant_id(&format!("{classic}_sound_variant")).map(|v| v as usize),
        };
        let set = sets(kind).get(held?)?;
        let age = if self.is_young() {
            "baby_sounds"
        } else {
            "adult_sounds"
        };
        Some(set.get(age).unwrap_or(set))
    }

    pub(super) fn set_sound(&self, name: &str) -> Option<&'static str> {
        self.sound_set()?.get(name)?.as_str()
    }

    // True when its eyes are under water.
    fn eyes_wet(&self) -> bool {
        self.in_water && self.water_height > self.eye_height()
    }

    /// The sound of a hit or of the death of this mob.
    pub(crate) fn voice(&self, which: Voice) -> Option<&'static str> {
        let facts = entity_facts::of(self.kind.id);
        let hurt = which == Voice::Hurt;
        let pick = |a: &'static str, b: &'static str| Some(if hurt { a } else { b });
        let young = self.is_young();
        let tiny = self.mob().is_some_and(|m| m.x.size <= 1);
        match self.short_name() {
            "cow" | "mooshroom" | "pig" | "chicken" | "cat" | "wolf" => {
                self.set_sound(if hurt { "hurt_sound" } else { "death_sound" })
            }
            "horse" if young => pick(
                "minecraft:entity.baby_horse.hurt",
                "minecraft:entity.baby_horse.death",
            ),
            "turtle" if young => pick(
                "minecraft:entity.turtle.hurt_baby",
                "minecraft:entity.turtle.death_baby",
            ),
            "happy_ghast" if young => pick(
                "minecraft:entity.ghastling.hurt",
                "minecraft:entity.ghastling.death",
            ),
            "goat" if self.goat_screams() => pick(
                "minecraft:entity.goat.screaming.hurt",
                "minecraft:entity.goat.screaming.death",
            ),
            "nautilus" if young && self.eyes_wet() => pick(
                "minecraft:entity.baby_nautilus.hurt",
                "minecraft:entity.baby_nautilus.death",
            ),
            "nautilus" if young => pick(
                "minecraft:entity.baby_nautilus.hurt_land",
                "minecraft:entity.baby_nautilus.death_land",
            ),
            "nautilus" if self.eyes_wet() => pick(
                "minecraft:entity.nautilus.hurt",
                "minecraft:entity.nautilus.death",
            ),
            "zombie_nautilus" if self.eyes_wet() => pick(
                "minecraft:entity.zombie_nautilus.hurt",
                "minecraft:entity.zombie_nautilus.death",
            ),
            "guardian" if self.in_water => pick(
                "minecraft:entity.guardian.hurt",
                "minecraft:entity.guardian.death",
            ),
            "elder_guardian" if self.in_water => pick(
                "minecraft:entity.elder_guardian.hurt",
                "minecraft:entity.elder_guardian.death",
            ),
            "drowned" if self.in_water => pick(
                "minecraft:entity.drowned.hurt_water",
                "minecraft:entity.drowned.death_water",
            ),
            "copper_golem" => match self.golem_weather() {
                2 => pick(
                    "minecraft:entity.copper_golem_weathered.hurt",
                    "minecraft:entity.copper_golem_weathered.death",
                ),
                3 => pick(
                    "minecraft:entity.copper_golem_oxidized.hurt",
                    "minecraft:entity.copper_golem_oxidized.death",
                ),
                _ => pick(facts.hurt?, facts.death?),
            },
            "slime" if !tiny => pick(
                "minecraft:entity.slime.hurt",
                "minecraft:entity.slime.death",
            ),
            "magma_cube" if !tiny => pick(
                "minecraft:entity.magma_cube.hurt",
                "minecraft:entity.magma_cube.death",
            ),
            "sulfur_cube" if !tiny => pick(
                "minecraft:entity.sulfur_cube.hurt",
                "minecraft:entity.sulfur_cube.death",
            ),
            "shulker" if hurt && self.peek() != 0 => Some("minecraft:entity.shulker.hurt"),
            "armadillo" if hurt && self.armadillo_scared() => {
                Some("minecraft:entity.armadillo.hurt_reduced")
            }
            "creaking" if hurt && self.creaking_home().is_some() => {
                Some("minecraft:entity.creaking.sway")
            }
            _ if hurt => facts.hurt,
            _ => facts.death,
        }
    }

    pub(super) fn goat_screams(&self) -> bool {
        matches!(
            self.meta.get(goat::DATA_IS_SCREAMING_GOAT.index),
            Some(MetaValue::Boolean(true))
        )
    }

    pub(super) fn panda_gene(&self) -> i8 {
        match self.meta.get(panda::MAIN_GENE_ID.index) {
            Some(MetaValue::Byte(b)) => *b,
            _ => 0,
        }
    }

    /// True for a panda that fights on.
    pub(super) fn panda_aggressive(&self) -> bool {
        self.panda_gene() == AGGRESSIVE
    }

    /// True for a panda that fears others.
    pub fn panda_worried(&self) -> bool {
        self.panda_gene() == WORRIED
    }

    // The sound of an animal with a sound set.
    fn set_ambient(&mut self, level: &impl Level) -> Option<&'static str> {
        let tame = self.mob().is_some_and(|m| m.x.owner.is_some()) || self.owner_uuid().is_some();
        let name = match self.short_name() {
            "cat" if !tame => "stray_ambient_sound",
            "cat" if self.mob()?.x.love > 0 => "purr_sound",
            "cat" if self.rng.next_int(4) == 0 => "purreow_sound",
            "wolf" if self.raging(level) => "growl_sound",
            "wolf" if self.rng.next_int(3) == 0 => {
                if tame && self.mob()?.health < SORE {
                    "whine_sound"
                } else {
                    "pant_sound"
                }
            }
            _ => "ambient_sound",
        };
        self.set_sound(name)
    }

    /// The sound that tells how a mob feels now.
    pub(crate) fn ambient_voice(&mut self, level: &impl Level) -> Option<String> {
        let facts = entity_facts::of(self.kind.id);
        let young = self.is_young();
        let wet = self.in_water;
        let target = self.mob()?.x.target.is_some();
        let sound = match self.short_name() {
            "parrot" => return Some(self.parrot_ambient_sound(level)),
            "cow" | "mooshroom" | "pig" | "chicken" | "cat" | "wolf" => self.set_ambient(level)?,
            "bat" if self.bat_rests() && self.rng.next_int(4) != 0 => return None,
            "bat" => "minecraft:entity.bat.ambient",
            "allay" if !self.equipment(0).is_empty() => "minecraft:entity.allay.ambient_with_item",
            "armadillo" if self.armadillo_scared() => return None,
            "axolotl" if self.mob()?.x.play_dead > 0 => return None,
            "axolotl" if wet => "minecraft:entity.axolotl.idle_water",
            "dolphin" if wet => "minecraft:entity.dolphin.ambient_water",
            "horse" if young => "minecraft:entity.baby_horse.ambient",
            "skeleton_horse" if self.eyes_wet() => "minecraft:entity.skeleton_horse.ambient_water",
            "fox" if self.fox_flag(super::fox::SLEEPS) => "minecraft:entity.fox.sleep",
            "fox"
                if !level.is_day()
                    && self.rng.next_float() < 0.1
                    && level.nearest_player(self.pos, SCREECH_ALONE).is_none() =>
            {
                SCREECH_SOUND
            }
            "goat" if self.goat_screams() => "minecraft:entity.goat.screaming.ambient",
            "happy_ghast" if young => "minecraft:entity.ghastling.ambient",
            "nautilus" if young && self.eyes_wet() => "minecraft:entity.baby_nautilus.ambient",
            "nautilus" if young => "minecraft:entity.baby_nautilus.ambient_land",
            "nautilus" if self.eyes_wet() => "minecraft:entity.nautilus.ambient",
            "zombie_nautilus" if self.eyes_wet() => "minecraft:entity.zombie_nautilus.ambient",
            "panda" if self.panda_gene() == AGGRESSIVE => {
                "minecraft:entity.panda.aggressive_ambient"
            }
            "panda" if self.panda_gene() == WORRIED => "minecraft:entity.panda.worried_ambient",
            "polar_bear" if young => "minecraft:entity.polar_bear.ambient_baby",
            "sniffer" if self.sniffer_quiet() => return None,
            "turtle" if !wet && self.on_ground && !young => "minecraft:entity.turtle.ambient_land",
            "turtle" => return None,
            "guardian" if wet => "minecraft:entity.guardian.ambient",
            "elder_guardian" if wet => "minecraft:entity.elder_guardian.ambient",
            "enderman" if self.enderman_creepy() => "minecraft:entity.enderman.scream",
            "strider" if self.mob()?.goals.panicking() || self.follows_food() => return None,
            "zoglin" if target => "minecraft:entity.zoglin.angry",
            "breeze" if target && self.on_ground => return None,
            "breeze" if self.on_ground => "minecraft:entity.breeze.idle_ground",
            "creaking" if self.creaking_active() => return None,
            "hoglin" if self.zombifying() => "minecraft:entity.hoglin.retreat",
            "hoglin" if target => "minecraft:entity.hoglin.angry",
            "hoglin" if self.feud_voice().is_some() => "minecraft:entity.hoglin.retreat",
            "hoglin" => "minecraft:entity.hoglin.ambient",
            "piglin" if target && !self.admiring() => "minecraft:entity.piglin.angry",
            "piglin" if self.zombifying() => "minecraft:entity.piglin.retreat",
            "piglin" if self.admiring() => "minecraft:entity.piglin.admiring_item",
            "piglin" => match self.feud_voice() {
                Some("retreat") => "minecraft:entity.piglin.retreat",
                Some("celebrate") => "minecraft:entity.piglin.celebrate",
                Some(_) => "minecraft:entity.piglin.jealous",
                None => "minecraft:entity.piglin.ambient",
            },
            "shulker" if self.peek() == 0 => return None,
            "warden" => self.warden_ambient()?,
            "drowned" if wet => "minecraft:entity.drowned.ambient_water",
            "zombified_piglin" if self.raging(level) => "minecraft:entity.zombified_piglin.angry",
            "villager" if self.villager_brain().is_some_and(|b| b.sleeping.is_some()) => {
                return None;
            }
            "villager" | "wandering_trader" => match self.trade_ambient() {
                Some(trade) => trade,
                None => facts.ambient?,
            },
            _ => facts.ambient?,
        };
        Some(sound.to_owned())
    }

    /// Piglins and their kin speak up when their mood changes.
    pub(crate) fn mood_sound(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        const FIGHTS: u8 = 1;
        const ADMIRES: u8 = 2;
        const FLEES: u8 = 3;
        const PARTIES: u8 = 4;
        let name = self.short_name();
        if !matches!(name, "piglin" | "hoglin" | "zoglin" | "piglin_brute") {
            return;
        }
        let mood = if self.admiring() {
            ADMIRES
        } else if self.m().x.target.is_some() {
            FIGHTS
        } else if self.scared() {
            FLEES
        } else if self.parties() {
            PARTIES
        } else {
            0
        };
        let old = std::mem::replace(&mut self.m().x.mood, mood);
        if name == "piglin_brute" {
            if mood == FIGHTS && self.rng.next_float() < BRUTE_ANGER {
                self.speak("minecraft:entity.piglin_brute.angry", fx);
            }
        } else if old != mood
            && (name != "zoglin" || mood == FIGHTS)
            && let Some(sound) = self.ambient_voice(level)
        {
            self.speak(&sound, fx);
        }
    }

    fn enderman_creepy(&self) -> bool {
        matches!(
            self.meta.get(enderman::DATA_CREEPY.index),
            Some(MetaValue::Boolean(true))
        )
    }

    /// Ticks between two ambient sounds.
    pub(crate) fn ambient_interval(&self) -> i32 {
        let ticks = entity_facts::of(self.kind.id).ambient_interval;
        // A ridden happy ghast keeps quiet for longer.
        if self.kind.name == "minecraft:happy_ghast" && self.is_vehicle() {
            ticks * 6
        } else {
            ticks
        }
    }

    /// Volume of the voice of the mob.
    pub fn voice_volume(&self) -> f32 {
        let volume = entity_facts::of(self.kind.id).volume;
        match self.mob() {
            Some(m) if m.species == super::Species::Cube => volume * m.x.size.max(1) as f32,
            Some(_) if self.kind.name == "minecraft:happy_ghast" && self.is_young() => 1.0,
            _ => volume,
        }
    }

    /// A random pitch around the usual one of the mob.
    pub(crate) fn voice_pitch(&mut self) -> f32 {
        let name = self.short_name();
        if name == "happy_ghast" {
            return 1.0;
        }
        let roll = (self.rng.next_float() - self.rng.next_float()) * 0.2;
        match name {
            "parrot" => roll + 1.0,
            "zombie_villager" if self.is_young() => roll + 2.0,
            _ if self.is_young() => roll + 1.5,
            "bat" => (roll + 1.0) * 0.95,
            _ => roll + 1.0,
        }
    }

    /// Cries out from a hit or a death.
    pub(crate) fn cry(&mut self, which: Voice, src: &DamageSource, fx: &mut Vec<Effect>) {
        if let (Some(sound), volume, pitch) = self.own_or_usual(which, src) {
            self.play_sound(&sound, volume, pitch, fx);
        }
    }

    // The sound of a hit or a death with its volume and pitch.
    pub(super) fn own_or_usual(
        &mut self,
        which: Voice,
        src: &DamageSource,
    ) -> (Option<String>, f32, f32) {
        let own = self.own_voice(1 + i32::from(which == Voice::Death), Some(src));
        let own = own.unwrap_or_default();
        let sound = match own.usual {
            true => self.voice(which).map(str::to_owned),
            false => own.sound,
        };
        (
            sound,
            own.volume.unwrap_or_else(|| self.voice_volume()),
            own.pitch.unwrap_or_else(|| self.voice_pitch()),
        )
    }

    /// Makes the sound this mob makes from time to time.
    pub(super) fn chatter(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let own = self.own_voice(0, None).unwrap_or_default();
        let sound = match own.usual {
            true => self.ambient_voice(level),
            false => own.sound,
        };
        if let Some(sound) = sound {
            self.speak_as(&sound, (own.volume, own.pitch), fx);
        }
    }

    /// Hisses like a cat.
    pub fn hiss(&mut self, fx: &mut Vec<Effect>) {
        if let Some(sound) = self.set_sound("hiss_sound") {
            self.speak(sound, fx);
        }
    }

    /// Plays a sound with the voice of this mob.
    pub(crate) fn speak(&mut self, sound: &str, fx: &mut Vec<Effect>) {
        self.speak_as(sound, (None, None), fx);
    }

    // The volume and pitch of a plugin class come first.
    fn speak_as(
        &mut self,
        sound: &str,
        (volume, pitch): (Option<f32>, Option<f32>),
        fx: &mut Vec<Effect>,
    ) {
        let volume = volume.unwrap_or_else(|| {
            if sound == SCREECH_SOUND {
                SCREECH
            } else {
                self.voice_volume()
            }
        });
        let pitch = pitch.unwrap_or_else(|| self.voice_pitch());
        self.play_sound(sound, volume, pitch, fx);
    }

    /// Makes the sound this mob makes from time to time.
    pub fn first_voice(&mut self, fx: &mut Vec<Effect>) {
        if self.mob().is_none() {
            return;
        }
        let [ambient, ..] = self.voices();
        if !ambient.is_empty() {
            self.speak(ambient, fx);
        }
    }

    /// The ambient, hurt and death sounds that plugins see.
    pub fn voices(&self) -> [&'static str; 3] {
        let ambient = entity_facts::of(self.kind.id).ambient;
        let ambient = match self.sound_set() {
            Some(_) if self.kind.name == "minecraft:cat" => self.set_sound("stray_ambient_sound"),
            Some(_) => self.set_sound("ambient_sound"),
            None => ambient,
        };
        [ambient, self.voice(Voice::Hurt), self.voice(Voice::Death)].map(Option::unwrap_or_default)
    }
}

#[cfg(test)]
#[path = "voice_tests.rs"]
mod tests;
