// Per mob state shared by every species.

use super::Species;
use crate::birth::SpawnReason;
use crate::entity::{DamageSource, Effect, Entity, GameOp, Level};
use crate::math::Rng;
use crate::orb::{Award, OrbReason};
use magnetite_data::entity_data::{ageable_mob, entity, piglin, zoglin, zombie};
use magnetite_data::entity_facts;
use magnetite_nbt::Tag;
use magnetite_protocol::types::{ItemStack, MetaValue};

/// Age of a newborn.
pub const BABY_AGE: i32 = -24000;

/// Age of a new baby of a type.
pub fn baby_age(name: &str) -> i32 {
    if name == "minecraft:sniffer" {
        2 * BABY_AGE
    } else {
        BABY_AGE
    }
}
/// Ticks of love after feeding.
pub const LOVE_TICKS: i32 = 600;
/// Cooldown after breeding.
pub const BREED_COOLDOWN: i32 = 6000;
// Most cubes a split event may ask for.
const MAX_SPLIT: i32 = 256;
/// Ticks on fire from a sunburn.
const SUN_FIRE: i32 = 160;

/// State every mob carries beyond the basics.
#[derive(Debug, Clone)]
pub struct MobState {
    /// Entity name without the namespace.
    pub name: &'static str,
    /// Current attack target.
    pub target: Option<i32>,
    /// Ticks left on fire.
    pub fire_ticks: i32,
    /// Raising its arms or otherwise attacking.
    pub aggressive: bool,
    /// Creeper fuse counter.
    pub swell: i32,
    /// Creeper fuse direction.
    pub swell_dir: i32,
    /// Creeper lit with flint and steel.
    pub ignited: bool,
    /// Who lit the creeper.
    pub igniter: Option<i32>,
    /// Charged creeper.
    pub powered: bool,
    /// Ticks a creeper swells before it blows.
    pub max_swell: i32,
    /// Blast power of a creeper before charging.
    pub blast_radius: i32,
    /// Growing age, negative for babies and positive during the breeding cooldown.
    pub age: i32,
    /// Ticks of love left.
    pub love: i32,
    /// The food that put it in love.
    pub love_food: Option<Box<ItemStack>>,
    /// Never despawns.
    pub persistent: bool,
    /// Plugin choice of burning in daylight.
    pub sun_sensitive: Option<bool>,
    /// Anger of neutral mobs that keep one.
    pub anger: Option<Box<super::anger::Anger>>,
    /// Cube mob size.
    pub size: i32,
    /// Melee damage.
    pub attack: f32,
    /// Movement mode.
    pub fly_mode: u8,
    /// Point a flying or swimming mob steers toward.
    pub fly_to: Option<crate::math::Vec3>,
    /// Part of its speed a flying or swimming mob uses.
    pub fly_speed: f64,
    /// The treasure a dolphin leads to.
    pub treasure: super::dolphin::Treasure,
    /// Entity id of the owner of a tamed animal.
    pub owner: Option<i32>,
    /// Sitting tamed animal.
    pub sitting: bool,
    /// Drowned that throws tridents.
    pub trident: bool,
    /// Trading state of villagers.
    pub trading: Option<Box<super::villager::Trading>>,
    /// Brain of villagers.
    pub villager: Option<Box<super::brain::VillagerBrain>>,
    /// The mob does not think or move on its own.
    pub no_ai: bool,
    /// Ticks an axolotl plays dead.
    pub play_dead: i32,
    /// What a piglin or hoglin is busy with.
    pub mood: u8,
    /// Bee behaviour state.
    pub bee: Option<Box<super::bee::BeeState>>,
    /// The raid a raider fights for.
    pub raid: Option<super::raider::InRaid>,
    /// How often an idle raider was seen outside of the village.
    pub outside_raid: i32,
    /// A mob in the front seat leads this mob.
    pub led: bool,
    /// Leads the mob it rides.
    pub leads: bool,
    /// The wave a raider fights in has no leader.
    pub leaderless: bool,
    /// What a piglin remembers about items.
    pub piglin: Option<Box<super::piglin::PiglinState>>,
    /// What a piglin or hoglin holds against others.
    pub feud: Option<Box<super::feud::Feud>>,
    /// Ticks since a fox ate or took an item.
    pub eaten: i32,
    /// How deep a fox crouches.
    pub crouch: f32,
    /// Worn and held items.
    pub equip: super::equip::Equipment,
    /// State of a wither.
    pub boss: Option<Box<super::boss::Boss>>,
    /// State of an ender dragon.
    pub dragon: Option<Box<super::dragon::Dragon>>,
    /// Sitting and dashing of camels.
    pub camel: Option<Box<super::camel::CamelState>>,
    /// Dancing, duplication and note block memory of allays.
    pub allay: Option<Box<super::allay::AllayState>>,
    /// Villager memory and cure of zombie villagers.
    pub zombie_villager: Option<Box<super::cure::ZombieVillagerState>>,
    /// Temper, owner and rearing of horses.
    pub horse: Option<Box<super::mount::HorseState>>,
    /// Chest items of a donkey, mule or llama.
    pub mount_items: Vec<magnetite_protocol::types::ItemStack>,
    /// Inventory of a piglin, pillager or wandering trader.
    pub carried: Vec<magnetite_protocol::types::ItemStack>,
    /// Tick a steering rider last moved the mob.
    pub driven: u64,
    /// A frog that carries spawn.
    pub pregnant: bool,
    /// Ticks into a pig or strider boost and its length.
    pub boost: Option<(i32, i32)>,
    /// Vibration listener of wardens and allays.
    pub vibrations: Option<Box<crate::gameevent::Vibrations>>,
    /// Warden memories, anger and running behaviours.
    pub warden: Option<Box<super::warden::WardenBrain>>,
    /// Teleport attempts an enderman or shulker owes.
    pub teleports: i32,
    /// Shake, stun, roll or home state of wolves.
    pub behaviour: Option<Box<super::kinds::Behaviour>>,
    /// Swallowed block archetype.
    pub sulfur: Option<Box<super::sulfur::SulfurState>>,
    /// Spells of evokers, potions of witches and the life of summoned vexes.
    pub caster: Option<Box<super::spells::CasterState>>,
    /// A llama spat or a panda bit and calms down.
    pub struck_back: bool,
    /// Age from which a panda may be sad about missing bamboo again.
    pub sulks_until: u32,
    /// Ticks feeding has saved a baby.
    pub forced_age: i32,
    /// Ticks a fed baby keeps sparkling.
    pub sparkles: i32,
    /// Memories and running behaviours of a breeze.
    pub breeze: Option<Box<super::breeze::BreezeBrain>>,
    /// Target, walk and freeze state of a creaking.
    pub creaking: Option<Box<super::creaking::CreakingBrain>>,
    /// Dash cooldown of a nautilus or zombie nautilus.
    pub nautilus: Option<Box<super::nautilus::NautilusState>>,
    /// Conversion counters of mobs that turn into others on their own.
    pub convert: Option<Box<super::convert::ConvertState>>,
    /// Age at which an enderman last got a target.
    pub(crate) provoked: u32,
    /// Steering of slimes and magma cubes.
    pub(crate) cube: Option<Box<super::cube::CubeSteer>>,
    /// Raised spear and the entities it stabbed.
    pub charge: Option<Box<super::spear::Charge>>,
    /// Ticks of particles after the age was locked or unlocked.
    pub lock_show: i32,
    /// A shulker that a bullet hit may make another one.
    pub duplicates: bool,
    /// The shell of a shulker.
    pub shell: super::shulker::Shell,
    /// A roll of a panda.
    pub panda: Option<Box<super::panda::PandaState>>,
    /// Caravan of a llama or school of a fish.
    pub links: Option<Box<super::herd::Links>>,
    /// Strokes of a squid.
    pub squid: Option<Box<super::squid::SquidState>>,
    /// Flies through the air on a leap.
    pub leaps: bool,
    /// Hops of a rabbit.
    pub hops: Option<Box<super::rabbit::Hops>>,
    /// Age from which a polar bear roars again.
    pub roars_at: u32,
}

impl MobState {
    pub(crate) fn new(name: &'static str) -> Self {
        Self {
            name,
            target: None,
            fire_ticks: 0,
            aggressive: false,
            swell: 0,
            swell_dir: -1,
            ignited: false,
            powered: false,
            max_swell: 30,
            igniter: None,
            blast_radius: 3,
            age: 0,
            love: 0,
            love_food: None,
            persistent: name == "elder_guardian",
            sun_sensitive: None,
            anger: super::anger::state_for(name),
            size: 1,
            attack: 2.0,
            fly_mode: 0,
            fly_to: None,
            fly_speed: 1.0,
            treasure: Default::default(),
            owner: None,
            sitting: false,
            trident: false,
            trading: None,
            villager: None,
            no_ai: false,
            play_dead: 0,
            mood: 0,
            bee: None,
            raid: None,
            outside_raid: 0,
            led: false,
            leads: false,
            leaderless: false,
            piglin: (name == "piglin").then(Box::default),
            feud: super::feud::state_for(name),
            eaten: 0,
            crouch: 0.0,
            equip: super::equip::Equipment::of(name),
            boss: None,
            dragon: None,
            camel: None,
            allay: None,
            zombie_villager: None,
            horse: None,
            mount_items: Vec::new(),
            carried: Vec::new(),
            driven: 0,
            pregnant: false,
            boost: None,
            vibrations: None,
            warden: None,
            teleports: 0,
            behaviour: None,
            sulfur: None,
            provoked: 0,
            cube: None,
            caster: None,
            struck_back: false,
            sulks_until: 0,
            forced_age: 0,
            sparkles: 0,
            breeze: None,
            creaking: None,
            nautilus: None,
            convert: super::convert::state_for(name),
            charge: None,
            lock_show: 0,
            duplicates: false,
            shell: Default::default(),
            panda: None,
            links: None,
            squid: None,
            leaps: false,
            hops: None,
            roars_at: 0,
        }
    }
}

/// Behaviour class of an entity type.
pub fn species_of(name: &str) -> Option<Species> {
    Some(match name {
        "cow" => Species::Cow,
        "pig" => Species::Pig,
        "sheep" => Species::Sheep,
        "chicken" => Species::Chicken,
        "zombie" | "husk" | "drowned" | "frostbite" | "zombie_villager" | "spider"
        | "cave_spider" | "silverfish" | "endermite" | "vindicator" | "piglin_brute"
        | "wither_skeleton" | "zoglin" | "hoglin" | "ravager" | "giant" | "parched" | "warden"
        | "creaking" | "breeze" => Species::Melee,
        "zombified_piglin" | "polar_bear" | "wolf" | "panda" | "goat" | "iron_golem" | "llama"
        | "trader_llama" | "enderman" | "piglin" => Species::Neutral,
        "skeleton" | "stray" | "bogged" | "pillager" => Species::Archer,
        "creeper" => Species::Creeper,
        "slime" | "magma_cube" | "sulfur_cube" => Species::Cube,
        "ghast" | "blaze" | "phantom" | "vex" | "bat" | "allay" | "bee" => Species::Flyer,
        "nautilus" | "zombie_nautilus" | "squid" | "glow_squid" | "cod" | "salmon"
        | "tropical_fish" | "pufferfish" | "dolphin" | "tadpole" | "guardian"
        | "elder_guardian" | "axolotl" => Species::Swimmer,
        "witch" | "evoker" | "illusioner" | "shulker" => Species::Caster,
        "ender_dragon" | "wither" => Species::Boss,
        "mooshroom" | "horse" | "donkey" | "mule" | "rabbit" | "cat" | "ocelot" | "fox"
        | "turtle" | "armadillo" | "camel" | "sniffer" | "frog" | "villager"
        | "wandering_trader" | "snow_golem" | "skeleton_horse" | "zombie_horse" | "camel_husk"
        | "copper_golem" | "parrot" | "strider" | "mannequin" | "happy_ghast" => Species::Animal,
        _ => return None,
    })
}

/// True for mobs that breed.
pub fn can_breed(name: &str) -> bool {
    matches!(
        name,
        "cow"
            | "sheep"
            | "mooshroom"
            | "goat"
            | "pig"
            | "chicken"
            | "horse"
            | "donkey"
            | "mule"
            | "rabbit"
            | "cat"
            | "ocelot"
            | "wolf"
            | "llama"
            | "trader_llama"
            | "panda"
            | "fox"
            | "turtle"
            | "armadillo"
            | "camel"
            | "sniffer"
            | "frog"
            | "bee"
            | "nautilus"
            | "axolotl"
            | "strider"
            | "hoglin"
    )
}

/// True for two mob types that have babies together.
pub(crate) fn mates(a: &str, b: &str) -> bool {
    let steeds = ["minecraft:horse", "minecraft:donkey"];
    let llamas = ["minecraft:llama", "minecraft:trader_llama"];
    let barren = matches!(
        a,
        "minecraft:mule" | "minecraft:skeleton_horse" | "minecraft:zombie_horse"
    );
    a == b && !barren
        || steeds.contains(&a) && steeds.contains(&b)
        || llamas.contains(&a) && llamas.contains(&b)
}

/// True for animals that sit and follow once someone tamed them.
pub(crate) fn only_tame(kind: &str) -> bool {
    matches!(
        kind,
        "minecraft:wolf" | "minecraft:cat" | "minecraft:parrot"
    )
}

/// True for mobs whose brain walks after a grown one.
pub(crate) fn follows_by_brain(name: &str) -> bool {
    matches!(
        name,
        "goat" | "camel" | "camel_husk" | "armadillo" | "axolotl" | "hoglin"
    )
}

impl<P> Entity<P> {
    /// True when the age of this mob lets it drop experience.
    pub(crate) fn gives_xp(&self) -> bool {
        let facts = entity_facts::of(self.kind.id);
        if self.is_young() {
            facts.baby_gives_xp
        } else {
            facts.gives_xp
        }
    }

    /// Experience a kill of this mob is worth.
    pub(crate) fn base_xp(&mut self) -> i32 {
        let facts = entity_facts::of(self.kind.id);
        let baby = self.is_young();
        let jockey = matches!(self.kept("IsChickenJockey"), Some(Tag::Byte(1)));
        let fixed = match self.m().x.name {
            "sulfur_cube" if baby => return 0,
            "sulfur_cube" => return 1 + self.rng.next_int(2),
            "chicken" if jockey => return 10,
            "hoglin" if baby => return 3,
            "hoglin" | "piglin" => return facts.xp,
            "slime" | "magma_cube" => self.m().x.size,
            n if baby && super::nbt::ZOMBIES.contains(&n) => (facts.xp as f32 * 2.5) as i32,
            _ if facts.xp == 0 && facts.xp_by_chance => return 1 + self.rng.next_int(3),
            _ => facts.xp,
        };
        if fixed == 0 {
            return 0;
        }
        // Gear that may stay behind is worth a little more.
        let equip = &self.m().x.equip;
        let worn = equip
            .slots
            .iter()
            .zip(equip.drop)
            .filter(|(s, chance)| !s.is_empty() && *chance <= 1.0)
            .count();
        (0..worn).fold(fixed, |sum, _| sum + 1 + self.rng.next_int(3))
    }

    /// Lets experience burst out of this entity.
    pub(crate) fn award_xp(
        &self,
        amount: i32,
        reason: OrbReason,
        trigger: Option<i32>,
        fx: &mut Vec<Effect>,
    ) {
        let award = Award::new(self.pos, amount, reason).by(trigger, Some(self.uuid));
        fx.push(Effect::Game(GameOp::Award(award)));
    }

    // The baby flag of a mob that never grows up.
    fn baby_slot(&self) -> Option<u8> {
        let name = self
            .kind
            .name
            .strip_prefix("minecraft:")
            .unwrap_or(self.kind.name);
        match name {
            "piglin" => Some(piglin::DATA_BABY_ID.index),
            "zoglin" => Some(zoglin::DATA_BABY_ID.index),
            n if super::nbt::ZOMBIES.contains(&n) => Some(zombie::DATA_BABY_ID.index),
            _ => None,
        }
    }

    /// True for a baby.
    pub fn is_young(&self) -> bool {
        match self.baby_slot() {
            Some(slot) => matches!(self.meta.get(slot), Some(MetaValue::Boolean(true))),
            None => self.mob().is_some_and(|m| m.x.age < 0),
        }
    }

    /// Turns a new mob into a baby. False for a type without babies.
    pub fn make_baby(&mut self) -> bool {
        if self.baby_slot().is_some() || super::nbt::saves_age(self.kind.name) {
            self.apply_age(baby_age(self.kind.name));
        }
        self.is_young()
    }

    /// Sets the growing age and the baby flag. Mobs that never grow up only take the flag.
    pub fn apply_age(&mut self, age: i32) {
        let baby = age < 0;
        if let Some(slot) = self.baby_slot() {
            self.meta.set(slot, MetaValue::Boolean(baby));
            return;
        }
        let m = self.m();
        let was = m.x.age < 0;
        m.x.age = age;
        if was != baby || self.meta.get(ageable_mob::DATA_BABY_ID.index).is_none() && baby {
            self.meta
                .set(ageable_mob::DATA_BABY_ID.index, MetaValue::Boolean(baby));
        }
        if was != baby {
            self.age_boundary_reached();
        }
    }

    /// Ticks the age, love and fire of a mob.
    pub(crate) fn tick_life(&mut self, level: &impl Level, tick: u64, fx: &mut Vec<Effect>) {
        self.resolve_mob_owner(level);
        let (age, love) = {
            let m = self.m();
            (m.x.age, m.x.love)
        };
        // Only ageable mobs grow up.
        let locked = matches!(
            self.meta.get(ageable_mob::AGE_LOCKED.index),
            Some(MetaValue::Boolean(true))
        );
        if !super::nbt::saves_age(self.kind.name) {
        } else if age < 0 && !locked {
            self.apply_age(age + 1);
        } else if age > 0 {
            self.apply_age(age - 1);
        }
        if love > 0 {
            self.m().x.love = love - 1;
            if love % 10 == 0 && self.rng.next_int(1) == 0 {
                self.broadcast_event(18, fx);
            }
        }
        self.tick_age_lock(fx);
        self.tick_sparkles(fx);
        self.tick_fire(level, tick, fx);
        self.tick_freezing(level, tick, fx);
        self.tick_air(level, fx);
        self.tick_special(level, fx);
        self.tick_conversion(level, fx);
    }

    // Snow golem trail and the darkness pulse of the warden.
    // Leaves snow in the four spots around the feet of a golem.
    fn snow_trail(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let floor = crate::math::mth::floor;
        let y = floor(self.pos.y);
        let mut last = None;
        for i in 0..4 {
            let x = floor(self.pos.x + f64::from(i % 2 * 2 - 1) * 0.25);
            let z = floor(self.pos.z + f64::from(i / 2 * 2 - 1) * 0.25);
            let empty = |y: i32| magnetite_data::blocks::is_air_state(level.block(x, y, z));
            if last != Some([x, z]) && empty(y) && !empty(y - 1) {
                let by = self.id;
                fx.push(Effect::Game(GameOp::PlaceSnow { pos: [x, y, z], by }));
            }
            last = Some([x, z]);
        }
    }

    fn tick_special(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        if !self.is_alive() {
            return;
        }
        let name = self.m().x.name;
        match name {
            "camel" | "camel_husk" => {
                self.tick_stable(level);
                self.tick_camel(level, fx);
            }
            "allay" => self.tick_allay(level),
            "dolphin" => self.tick_dolphin(level, fx),
            "zombie_villager" => self.tick_zombie_villager(level, fx),
            n if super::mount::HORSES.contains(&n) => {
                self.tick_stable(level);
                self.tick_horse(level, fx);
            }
            "pig" | "strider" => self.tick_boost(level.tick()),
            "cod" | "salmon" | "tropical_fish" => self.tick_school(level),
            "sulfur_cube" => self.sulfur_tick(level, fx),
            "nautilus" | "zombie_nautilus" => self.tick_nautilus(level, fx),
            "wandering_trader" => self.tick_trader(level, fx),
            "villager" => self.tick_villager(level),
            "snow_golem" => self.snow_trail(level, fx),
            // A mob without its mind curses nobody.
            "elder_guardian" | "warden" if self.m().x.no_ai => {}
            "elder_guardian" if (self.age as i64 + i64::from(self.id)) % 1200 == 0 => {
                fx.push(Effect::Game(GameOp::ElderCurse { mob: self.id }));
            }
            "warden" if self.age.is_multiple_of(120) => {
                let Some(darkness) = magnetite_data::registries::MOB_EFFECT.id("darkness") else {
                    return;
                };
                let mut near = Vec::new();
                level.entities_near(&self.bbox().inflate(20.0, 20.0, 20.0), &mut near);
                for n in near
                    .iter()
                    .filter(|n| n.is_player && n.alive && n.attackable)
                {
                    if n.pos.distance_sqr(self.pos) > 400.0 {
                        continue;
                    }
                    fx.push(Effect::MobEffect(crate::potion::EffectApply {
                        target: n.id,
                        spec: crate::potion::EffectSpec {
                            effect: darkness as i32,
                            amplifier: 0,
                            duration: 260,
                            ambient: false,
                            visible: true,
                            icon: true,
                            hidden: None,
                        },
                        scale: 1.0,
                        source: Some(self.id),
                        origin: Some(self.id),
                        cause: crate::entity_events::cause::WARDEN,
                    }));
                }
            }
            _ => {}
        }
    }

    /// A frog that ate a magma cube spits out a froglight of its variant.
    pub(crate) fn drop_froglight(&mut self, fx: &mut Vec<Effect>) {
        let variant = match self
            .meta
            .get(magnetite_data::entity_data::frog::DATA_VARIANT_ID.index)
        {
            Some(MetaValue::FrogVariant(v)) => *v as u32,
            _ => 0,
        };
        let reg = magnetite_data::network::registry("minecraft:frog_variant");
        let is = |n: &str| reg.and_then(|r| r.id_of(n)) == Some(variant);
        // Temperate frogs give ochre, cold ones verdant and warm ones pearlescent.
        let name = if is("minecraft:warm") {
            "pearlescent_froglight"
        } else if is("minecraft:cold") {
            "verdant_froglight"
        } else {
            "ochre_froglight"
        };
        if let Some(id) = magnetite_data::registries::ITEM.id(name) {
            let it = crate::item::new_item(
                0,
                self.pos,
                magnetite_protocol::types::ItemStack::new(id as i32, 1),
                None,
                10,
                crate::entity::entity_rng(),
            );
            fx.push(Effect::Spawn(Box::new(it)));
        }
    }

    /// Players near a fighting axolotl get a short regeneration.
    pub(crate) fn help_regeneration(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let Some(regen) = magnetite_data::registries::MOB_EFFECT.id("regeneration") else {
            return;
        };
        let mut near = Vec::new();
        level.entities_near(&self.bbox().inflate(16.0, 16.0, 16.0), &mut near);
        for n in near.iter().filter(|n| n.is_player && n.alive) {
            fx.push(Effect::MobEffect(crate::potion::EffectApply {
                target: n.id,
                spec: crate::potion::EffectSpec {
                    effect: regen as i32,
                    amplifier: 0,
                    duration: 100,
                    ambient: false,
                    visible: true,
                    icon: true,
                    hidden: None,
                },
                scale: 1.0,
                source: Some(self.id),
                origin: Some(self.id),
                cause: crate::entity_events::cause::AXOLOTL,
            }));
        }
    }

    /// Sets the frog variant by name.
    pub fn set_frog_variant(&mut self, name: &str) {
        let id = magnetite_data::network::registry("minecraft:frog_variant")
            .and_then(|r| r.id_of(&format!("minecraft:{name}")));
        if let Some(id) = id {
            self.meta.set(
                magnetite_data::entity_data::frog::DATA_VARIANT_ID.index,
                MetaValue::FrogVariant(id as i32),
            );
        }
    }

    /// A hurt axolotl may play dead for a while and regenerate.
    pub(crate) fn maybe_play_dead(&mut self) {
        let m = self.m();
        if m.x.name == "axolotl" && m.x.play_dead == 0 && m.health < m.max_health * 0.5 {
            m.x.play_dead = 200;
            self.meta.set(
                magnetite_data::entity_data::axolotl::DATA_PLAYING_DEAD.index,
                MetaValue::Boolean(true),
            );
        }
    }

    fn tick_fire(&mut self, level: &impl Level, tick: u64, fx: &mut Vec<Effect>) {
        let alive = self.is_alive();
        if !alive {
            return;
        }
        if self.burns_in_daylight() {
            self.burn_undead(level, fx);
        }
        if self.in_lava && !self.fireproof() {
            let at = self.lava_contact(level);
            // Only a mob that does not burn yet asks plugins.
            if self.m().x.fire_ticks <= 0 {
                self.combust_mob(300, crate::entity_events::Burner::Block(at));
            } else {
                self.ignite(300);
            }
            let lava = DamageSource::plain("minecraft:lava").by_block(at);
            self.hurt(&lava, 4.0, tick, fx);
        }
        let fire = self.m().x.fire_ticks;
        if fire > 0 {
            if self.in_water || self.fireproof() {
                self.extinguish();
                return;
            }
            self.m().x.fire_ticks = fire - 1;
            if fire % 20 == 0 {
                self.hurt(&DamageSource::plain("minecraft:on_fire"), 1.0, tick, fx);
            }
            if fire == 1 {
                self.extinguish();
            }
        }
    }

    /// True when the mob burns in daylight.
    pub fn burns_in_daylight(&self) -> bool {
        let chosen = self.mob().and_then(|m| m.x.sun_sensitive);
        chosen.unwrap_or_else(|| {
            crate::ext::in_entity_tag(self.kind.id, "minecraft:burn_in_daylight")
        })
    }

    // A sunlit mob wears down its sun blocker or catches fire.
    fn burn_undead(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        if !self.sun_burn_tick(level) {
            return;
        }
        // Mounts shade themselves with body armor.
        let slot = match self.kind.name {
            "minecraft:zombie_horse" | "minecraft:zombie_nautilus" => super::equip::BODY,
            _ => super::equip::HEAD,
        };
        let mut blocker = self.equipment(slot);
        if blocker.is_empty() {
            self.combust_mob(SUN_FIRE, crate::entity_events::Burner::Nothing);
            return;
        }
        if crate::item_info::max_damage(&blocker) <= 0 {
            return;
        }
        let wear = self.rng.next_int(2);
        let mut rng = Rng::new(self.rng.next_long() as u64);
        if crate::enchant_fx::wear_of(self, &mut blocker, wear, &mut rng) {
            self.leave_equipment(slot, magnetite_protocol::types::ItemStack::empty());
            let event = if slot == super::equip::BODY { 65 } else { 49 };
            self.broadcast_event(event, fx);
        } else if wear > 0 {
            self.set_equipment(slot, blocker);
        }
    }

    // True on a tick the sun may burn the mob.
    fn sun_burn_tick(&mut self, level: &impl Level) -> bool {
        if !level.monsters_burn(self.pos) {
            return false;
        }
        let eye = [
            crate::math::mth::floor(self.pos.x),
            crate::math::mth::floor(self.pos.y + self.eye_height()),
            crate::math::mth::floor(self.pos.z),
        ];
        let br = level.brightness(eye[0], eye[1], eye[2]);
        let old = self.old_pos;
        let was_in_snow = {
            let p = [old.x, old.y, old.z].map(crate::math::mth::floor);
            super::convert::powder_snow().contains(&level.block(p[0], p[1], p[2]))
        };
        let shaded = self.in_water_or_rain(level) || self.in_powder_snow(level) || was_in_snow;
        br > 0.5
            && self.rng.next_float() * 30.0 < (br - 0.4) * 2.0
            && !shaded
            && level.sees_sky(eye[0], eye[1], eye[2])
    }

    /// Sets the mob on fire for ticks scaled by its burning time.
    pub fn ignite(&mut self, ticks: i32) {
        if self.fireproof() {
            return;
        }
        let burn = self.mob_attribute("burning_time").map_or(1.0, |(_, v)| v);
        let ticks = (f64::from(ticks) * burn).ceil() as i32;
        let m = self.m();
        if m.x.fire_ticks < ticks {
            m.x.fire_ticks = ticks;
        }
        self.thaw();
        let m = self.m();
        if m.x.fire_ticks > 0 {
            let shown = self.fire_shown(true);
            self.set_shared_flag(0, shown);
        }
    }

    /// Puts a burning mob out.
    pub fn extinguish(&mut self) {
        self.m().x.fire_ticks = 0;
        let shown = self.fire_shown(false);
        self.set_shared_flag(0, shown);
    }

    /// Sets a bit of the shared entity flags byte.
    pub fn set_shared_flag(&mut self, bit: u8, on: bool) {
        let idx = entity::DATA_SHARED_FLAGS_ID.index;
        let cur = match self.meta.get(idx) {
            Some(MetaValue::Byte(b)) => *b,
            _ => 0,
        };
        let new = if on {
            cur | (1 << bit)
        } else {
            cur & !(1 << bit)
        };
        self.meta.set(idx, MetaValue::Byte(new));
    }
}

impl DamageSource {
    /// Damage with no attacker.
    pub fn plain(name: &str) -> Self {
        Self {
            kind: DamageSource::kind_of(name),
            attacker: None,
            source_pos: None,
            by_player: false,
            bypasses_cooldown: false,
            creative: false,
            direct: None,
            note: Default::default(),
        }
    }
}

impl MobState {
    /// True for a mob that flies or swims straight to a point.
    pub(crate) fn steers(&self) -> bool {
        matches!(self.fly_mode, 1 | 2)
    }
}

/// Starts the cooldown after breeding and ends the love state.
pub fn finish_breeding<P>(e: &mut Entity<P>) {
    e.apply_age(BREED_COOLDOWN);
    if let Some(m) = e.mob_mut() {
        m.x.love = 0;
    }
}

impl<P> Entity<P> {
    /// Broadcasts an entity status such as taming hearts or smoke.
    pub fn broadcast_status(&self, event: i8, fx: &mut Vec<Effect>) {
        self.broadcast_event(event, fx);
    }

    /// Broadcasts the heart particles of an animal in love.
    pub fn broadcast_love(&self, fx: &mut Vec<Effect>) {
        self.broadcast_event(18, fx);
    }
}

impl<P> Entity<P> {
    /// Steering for flying and swimming mobs.
    pub(crate) fn fly_move(&mut self, level: &impl Level, tick: u64, fx: &mut Vec<Effect>) {
        let mode = self.m().x.fly_mode;
        let alive = self.is_alive();
        self.flop(fx);
        let max = (self.kind.attribute("flying_speed").unwrap_or(0.05))
            .max(self.m().movement_speed())
            * 1.2
            * self.m().x.fly_speed;
        if alive && let Some(t) = self.m().x.fly_to {
            let d = t - self.pos;
            let len = d.length();
            if len < 0.6 {
                self.m().x.fly_to = None;
            } else {
                self.vel = self.vel + d * (max * 0.1 / len);
            }
        }
        let in_fluid = self.in_water;
        if mode == 2 && !in_fluid {
            // Water mobs fall and flop out of the water.
            self.vel.y -= self.gravity();
            self.vel = self.vel.multiply(0.9, 0.98, 0.9);
        } else if mode == 2 {
            self.vel = self.vel * 0.9;
        } else {
            self.vel = self.vel * 0.91;
        }
        let speed = self.vel.length();
        if speed > max {
            self.vel = self.vel * (max / speed);
        }
        self.update_fluids(level);
        let (moved, landed) = self.move_self(level, self.vel, 0.0, true);
        let landed = self.count_landing(landed, tick);
        self.landing_events(level, landed, fx);
        self.movement_events(level, moved.movement, fx);
        if landed > 3.0 && mode != 2 {
            self.hurt(
                &DamageSource::fall(),
                (landed - 3.0).floor() as f32,
                tick,
                fx,
            );
        }
        if self.vel.horizontal_distance_sqr() > 1.0e-4 {
            let yaw = (-self.vel.x.atan2(self.vel.z) * 57.2957763671875) as f32;
            self.yaw = crate::math::mth::rotate_towards(self.yaw, yaw, 20.0);
            self.body_yaw = self.yaw;
        }
        self.needs_sync = self.needs_sync || speed > 0.05;
    }

    /// Splits a dead cube mob into smaller ones.
    pub(crate) fn split_cube(&mut self, fx: &mut Vec<Effect>) {
        let (size, dead) = {
            let m = self.m();
            (m.x.size, m.species == Species::Cube)
        };
        if !dead || size <= 1 {
            return;
        }
        let half = size / 2;
        let sulfur = self.m().x.name == "sulfur_cube";
        let mut count = if !sulfur {
            2 + self.rng.next_int(3)
        } else if self.sulfur_primed() {
            0
        } else {
            2
        };
        // Paper asks the split event first.
        let listening = crate::life_events::listening_transform();
        if count > 0 && listening {
            match crate::life_events::slime_split(crate::entity_events::Who::of(self), count) {
                Some(n) if n > 0 => count = n.min(MAX_SPLIT),
                _ => return,
            }
        }
        let mut cubes = Vec::new();
        for i in 0..count {
            let off = ((i % 2) as f64 - 0.5) * size as f64 / 4.0;
            let off2 = ((i / 2) as f64 - 0.5) * size as f64 / 4.0;
            let pos = self.pos + crate::math::Vec3::new(off, 0.5, off2);
            if let Some(mut child) = super::new_mob(0, self.kind, pos, crate::entity::entity_rng())
            {
                if sulfur {
                    child.apply_age(BABY_AGE);
                }
                child.set_cube_size(half);
                child.birth.reason = SpawnReason::SlimeSplit;
                cubes.push(child);
            }
        }
        // Then the transform event names every new cube at once.
        if listening && !cubes.is_empty() {
            let me = crate::entity_events::Who::of(self);
            let (left, denied) = crate::fresh::show_all(None, cubes, |names| {
                let into: Vec<_> = names
                    .iter()
                    .map(|n| crate::entity_events::Who::named(*n))
                    .collect();
                crate::life_events::transform(me, crate::life_events::reason::SPLIT, &into)
            });
            if denied == Some(true) {
                return;
            }
            cubes = left;
        }
        for c in cubes {
            fx.push(Effect::Spawn(Box::new(c)));
        }
    }

    /// Sets the size of a cube mob with its health, speed and damage.
    pub fn set_cube_size(&mut self, size: i32) {
        let m = self.m();
        let sulfur = m.x.name == "sulfur_cube";
        m.x.size = size;
        let health = if sulfur { 4 * size } else { size * size };
        let attack = if sulfur { 0 } else { size };
        self.set_own_value("max_health", f64::from(health));
        self.set_own_value("movement_speed", 0.2 + 0.1 * f64::from(size));
        self.set_own_value("attack_damage", f64::from(attack));
        let m = self.m();
        m.health = m.max_health;
        let h = m.health;
        self.meta.set(
            magnetite_data::entity_data::abstract_cube_mob::ID_SIZE.index,
            MetaValue::Int(size),
        );
        self.meta.set(
            magnetite_data::entity_data::living_entity::DATA_HEALTH_ID.index,
            MetaValue::Float(h),
        );
    }

    /// Tames the mob for a player.
    pub fn tame(&mut self, owner: i32) -> bool {
        let name = self.m().x.name;
        if !matches!(
            name,
            "wolf" | "cat" | "parrot" | "nautilus" | "zombie_nautilus"
        ) || self.m().x.owner.is_some()
            || self.owner_uuid().is_some()
        {
            return false;
        }
        self.m().x.owner = Some(owner);
        // A tamed nautilus stays near its home instead of following.
        if name.ends_with("nautilus") {
            self.set_tamable_flag(4, true);
            return true;
        }
        self.set_tame(true);
        true
    }

    /// Marks a mob as tame or wild. A wolf turns stronger when tamed.
    pub fn set_tame(&mut self, on: bool) {
        self.set_tamable_flag(4, on);
        if self.m().x.name != "wolf" {
            return;
        }
        let health = if on { 40.0 } else { 8.0 };
        self.set_mob_attribute_base("max_health", health);
        if on {
            self.set_health(health as f32);
        }
    }

    /// Shows a pet sitting without an order to sit.
    pub(super) fn sit_pose(&mut self, on: bool) {
        self.set_tamable_flag(1, on);
    }

    /// True for a pet that shows its sitting pose.
    pub fn is_sitting(&self) -> bool {
        let slot = magnetite_data::entity_data::tamable_animal::DATA_FLAGS_ID.index;
        matches!(self.meta.get(slot), Some(MetaValue::Byte(b)) if b & 1 != 0)
    }

    /// Sets a bit of the tamable animal flags.
    pub fn set_tamable_flag(&mut self, bit: i8, on: bool) {
        let idx = magnetite_data::entity_data::tamable_animal::DATA_FLAGS_ID.index;
        let cur = match self.meta.get(idx) {
            Some(MetaValue::Byte(b)) => *b,
            _ => 0,
        };
        self.meta.set(
            idx,
            MetaValue::Byte(if on { cur | bit } else { cur & !bit }),
        );
    }

    /// Toggles sitting of a tamed animal unless plugins refuse.
    pub fn toggle_sit(&mut self) {
        let sit = !self.m().x.sitting;
        if !crate::body_hooks::sit(self, sit) {
            self.sit(sit);
        }
    }

    // Wolves and parrots and pandas stand up when something hurts them.
    pub(super) fn stand_when_hurt(&mut self) {
        let (name, sitting) = (self.m().x.name, self.m().x.sitting);
        match name {
            "panda" => self.panda_set_sitting(false),
            "wolf" | "parrot" if sitting => self.toggle_sit(),
            _ => {}
        }
    }

    /// Sits a tamed animal down or lets it stand.
    pub fn sit(&mut self, on: bool) {
        self.m().x.sitting = on;
        self.set_tamable_flag(1, on);
    }
}
