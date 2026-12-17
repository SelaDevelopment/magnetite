mod age_lock;
mod air;
mod air_nav;
mod allay;
pub mod anger;
mod armadillo;
mod attrs;
mod avoid;
mod bat;
pub mod bee;
mod bee_goals;
mod boss;
pub mod brain;
mod brain_acts;
mod brain_hero;
mod brain_show;
mod brain_work;
mod breeze;
mod camel;
mod cat_rest;
pub(crate) mod control;
pub mod convert;
pub mod copper_golem;
mod creaking;
pub mod crossbow;
mod cube;
mod cure;
mod despawn;
pub mod dolphin;
mod dragon;
mod dragon_phases;
mod drowned;
pub mod equip;
pub mod feed;
pub mod feud;
mod feud_goals;
mod feud_home;
mod feud_ride;
pub mod fish_bucket;
mod flutter;
pub mod fox;
mod fox_hunt;
pub mod frog;
pub mod frost;
pub mod frostbite;
mod goals;
mod goat;
mod golem_walks;
pub mod grief;
pub mod guardian;
mod habits;
pub mod happy_ghast;
pub mod herd;
mod hoglin;
pub mod horse_trap;
pub mod infested;
pub mod kinds;
mod lava_walk;
mod living;
mod loot_goals;
mod mannequin;
pub mod memories;
mod mount;
mod mount_inv;
pub mod nautilus;
mod nav;
pub mod nbt;
mod offspring;
mod panda;
pub mod parrot;
mod persist;
mod pets;
pub mod pickup;
pub mod piglin;
mod plugin_api;
mod pufferfish;
mod rabbit;
pub mod raider;
mod random_pos;
mod ravager;
mod shulker;
pub mod sniffer;
pub mod spear;
mod spells;
mod squid;
mod stable;
mod stare;
pub mod state;
pub mod steer;
mod strider;
pub mod sulfur;
pub mod sulfur_bucket;
mod sun;
pub(crate) mod targets;
mod teleport;
mod tempt;
mod totem;
mod trader;
mod trades;
mod turtle;
mod village_walk;
pub mod villager;
mod voice;
mod warden;
mod wet;
pub mod wolf_armor;

pub use bee::BeeState;
pub use boss::{Boss, BossBar};
pub use dragon::{
    DEATH_EVENT, Dragon, DragonTouch, DragonView, FIRST_WORTH, FightFacts, PART_KIND, PARTS, Prey,
    block_in, part_box, part_size,
};
pub(crate) use dragon::{breath_cloud, harm};
pub use dragon_phases::{Phase, first_phases};
pub use mount::{HORSES, MountUse, is_mount};
pub use mount_inv::MOUNTS;
pub use offspring::{Cradle, breed_child, panda_gene};
pub use plugin_api::{PluginState, load_visual_fire, save_visual_fire};
pub use shulker::{along, lid_sweep};
pub use state::finish_breeding;

use crate::Gone;
use crate::entity::{Body, DamageSource, Effect, Entity, Level};
use crate::gameevent::GameEvent;
use crate::item::new_item;
use crate::math::{Rng, Vec3, mth};
use crate::sound::sound_packet;
use control::{BodyRotation, LookControl, MoveControl};
use goals::GoalSelector;
pub use goals::{ASKED_STAY, ASKED_USE, GoalCall, GoalInfo, PluginGoalState, plugin_event};
pub(crate) use living::fluid_falling;
use magnetite_data::entities::EntityTypeInfo;
use magnetite_data::entity_data::{chicken, cow, creeper, entity, living_entity, mob, pig, sheep};
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::EntityEvent;
use magnetite_protocol::types::MetaValue;
use nav::Navigation;
use std::convert::Infallible;
use std::sync::Arc;

/// Passive mobs with vanilla behaviour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Species {
    Cow,
    Pig,
    Sheep,
    Chicken,
    /// Other passive animals and villagers.
    Animal,
    /// Hostile melee mobs.
    Melee,
    /// Mobs that attack only when provoked.
    Neutral,
    /// Skeletons that shoot arrows.
    Archer,
    Creeper,
    /// Slime and magma cube.
    Cube,
    /// Flying mobs.
    Flyer,
    /// Water mobs.
    Swimmer,
    /// Mobs that attack from range with magic or beams.
    Caster,
    /// The ender dragon and the wither.
    Boss,
}

impl Species {
    /// Species of an entity type.
    pub fn of(kind: &EntityTypeInfo) -> Option<Self> {
        state::species_of(kind.name.strip_prefix("minecraft:").unwrap_or(kind.name))
    }
}

/// State of a mob.
pub struct Mob {
    pub species: Species,
    pub health: f32,
    pub max_health: f32,
    pub(crate) gravity: f64,
    movement_speed: f64,
    step_height: f32,
    jump_strength: f64,
    knockback_resistance: f64,
    safe_fall: f64,
    fall_multiplier: f64,
    pub(crate) follow_range: f64,
    fall_immune: bool,
    goals: GoalSelector,
    pub(crate) move_ctl: MoveControl,
    pub(crate) look: LookControl,
    body_rot: BodyRotation,
    pub(crate) nav: Navigation,
    pub(crate) jump_requested: bool,
    jumping: bool,
    no_jump_delay: i32,
    pub(crate) speed: f32,
    pub(crate) zza: f32,
    xxa: f32,
    /// Ticks of the red hurt tint left.
    pub hurt_time: i32,
    damage_cooldown: i32,
    /// Ticks the mob takes no damage.
    pub invulnerable_time: i32,
    /// Never takes damage but from sources that bypass invulnerability.
    pub invulnerable: bool,
    last_hurt: f32,
    dead: bool,
    /// Ticks since death.
    pub death_time: i32,
    pub(crate) last_damage: Option<(DamageSource, u64)>,
    /// Living entity that hurt this mob last with the tick.
    pub last_hurt_by: Option<(i32, u64)>,
    /// Living entity this mob hit last with the tick.
    pub last_victim: Option<(i32, u64)>,
    hurt_by_player_time: i32,
    /// The player that hurt this mob last.
    pub last_hurt_by_player: Option<i32>,
    pub(crate) no_action_time: i32,
    ambient_sound_time: i32,
    egg_time: i32,
    /// Sheep wool color id.
    pub sheep_color: u8,
    /// Sheep sheared.
    pub sheared: bool,
    /// Per mob state shared by every species.
    pub x: state::MobState,
    /// Attribute list.
    pub(crate) attrs: Option<Box<crate::Attributes>>,
    /// Vehicle and raid seen on the last tick.
    pub(crate) world_facts: crate::loot_entity::WorldFacts,
    /// The player that hurt it last as seen on the last tick.
    pub(crate) last_player: Option<Box<crate::loot::KillerGear>>,
    /// Drops of a villager that a zombie may still infect.
    pub(crate) estate: Option<Box<crate::passing::Estate>>,
}

impl Mob {
    /// Goals of the goal selector.
    pub fn debug_goals(&self) -> Vec<(i32, bool, &'static str)> {
        self.goals.debug_goals()
    }

    /// Goals of the goal and target selectors as the Paper MobGoals API lists them.
    pub fn goal_infos(&self) -> Vec<GoalInfo> {
        self.goals.infos(self.x.name)
    }

    /// Adds a goal a plugin runs from Java.
    pub fn add_plugin_goal(&mut self, id: i32, priority: i32, flags: u8) -> u32 {
        self.goals.add_plugin(id, priority, flags)
    }

    /// Makes a goat ram a living entity. False for mobs without a ram goal.
    pub fn ram(&mut self, victim: i32) -> bool {
        self.goals.ram(victim)
    }

    /// Removes goals by number.
    pub fn remove_goals(&mut self, uids: &[u32]) -> usize {
        self.goals.remove(uids)
    }

    /// Adds a removed vanilla goal back with a new priority.
    pub fn restore_goal(&mut self, uid: u32, priority: i32) -> bool {
        self.goals.restore(uid, priority)
    }

    /// Takes the events and asked answers of the plugin goals.
    pub fn drain_plugin_goals(&mut self) -> Vec<PluginGoalState> {
        self.goals.drain_plugin()
    }

    /// Stores the shouldActivate and shouldStayActive answers of a plugin goal.
    pub fn answer_plugin_goal(&mut self, id: i32, can_use: Option<bool>, can_stay: Option<bool>) {
        self.goals.answer_plugin(id, can_use, can_stay);
    }

    /// The path nodes and the index of the next one.
    pub fn debug_path(&self) -> (&[[i32; 3]], usize) {
        self.nav.debug_path()
    }

    /// Ticks until navigation next checks whether the mob is stuck.
    pub fn stuck_countdown(&self) -> i32 {
        self.nav.stuck_countdown()
    }

    /// True once health reached zero.
    pub fn is_dead_or_dying(&self) -> bool {
        self.health <= 0.0
    }

    pub(crate) fn set_cube_speed(&mut self, v: f64) {
        self.movement_speed = v;
    }

    /// Ticks the mob had nothing to do.
    pub fn idle_for(&self) -> i32 {
        self.no_action_time
    }

    pub(crate) fn jump_requested_now(&self) -> bool {
        self.jumping
    }

    pub(crate) fn movement_speed(&self) -> f64 {
        self.movement_speed
    }

    pub(crate) fn step_height(&self) -> f32 {
        self.step_height
    }
}

// Random sound variant.
fn pick_sound_variant(registry: &str, rng: &mut Rng) -> Option<u32> {
    let reg = magnetite_data::network::registry(registry)?;
    if reg.entries.is_empty() {
        return None;
    }
    Some(rng.next_int(reg.entries.len() as i32) as u32)
}

fn default_variant_id(registry: &str) -> Option<u32> {
    magnetite_data::network::registry(registry)?.id_of("minecraft:classic")
}

// Sheep wool color.
fn temperate_sheep_color(rng: &mut Rng) -> u8 {
    const WHITE: u8 = 0;
    const PINK: u8 = 6;
    const GRAY: u8 = 7;
    const LIGHT_GRAY: u8 = 8;
    const BROWN: u8 = 12;
    const BLACK: u8 = 15;
    let r = rng.next_int(100);
    match r {
        0..5 => BLACK,
        5..10 => GRAY,
        10..15 => LIGHT_GRAY,
        15..18 => BROWN,
        _ => {
            if rng.next_int(500) == 0 {
                PINK
            } else {
                WHITE
            }
        }
    }
}

pub(crate) const DYE_NAMES: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

/// New mob of a supported type.
pub fn new_mob(
    id: i32,
    kind: &'static EntityTypeInfo,
    pos: Vec3,
    mut rng: Rng,
) -> Option<Entity<Infallible>> {
    let species = Species::of(kind)?;
    let short = kind.name.strip_prefix("minecraft:").unwrap_or(kind.name);
    let attr = |n: &str, d: f64| kind.attribute(n).unwrap_or(d);
    let max_health = attr("max_health", 10.0) as f32;
    let yaw = mth::wrap_degrees(rng.next_float() * 360.0);
    let mut meta_variant = None;
    let registry = match species {
        Species::Cow => Some((
            "minecraft:cow_sound_variant",
            cow::DATA_SOUND_VARIANT_ID.index,
        )),
        Species::Pig => Some((
            "minecraft:pig_sound_variant",
            pig::DATA_SOUND_VARIANT_ID.index,
        )),
        Species::Chicken => Some((
            "minecraft:chicken_sound_variant",
            chicken::DATA_SOUND_VARIANT_ID.index,
        )),
        _ => None,
    };
    if let Some((reg, index)) = registry
        && let Some(vid) = pick_sound_variant(reg, &mut rng)
        && Some(vid) != default_variant_id(reg)
    {
        let v = vid as i32;
        meta_variant = Some((
            index,
            match species {
                Species::Cow => MetaValue::CowSoundVariant(v),
                Species::Pig => MetaValue::PigSoundVariant(v),
                _ => MetaValue::ChickenSoundVariant(v),
            },
        ));
    }
    let sheep_color = if species == Species::Sheep {
        temperate_sheep_color(&mut rng)
    } else {
        0
    };
    let left_handed = rng.next_float() < 0.05;
    let egg_time = rng.next_int(6000) + 6000;
    let fall_immune = magnetite_data::network::tags()
        .get("minecraft:entity_type")
        .and_then(|t| t.get("minecraft:fall_damage_immune"))
        .is_some_and(|ids| ids.contains(&(kind.id as i32)));
    let follow_range = attr("follow_range", 16.0) * (1.0 + rng.next_gaussian() * 0.05);
    let mut m = Mob {
        species,
        health: max_health,
        max_health,
        gravity: attr("gravity", 0.08),
        movement_speed: attr("movement_speed", 0.25),
        step_height: attr("step_height", 0.6) as f32,
        jump_strength: attr("jump_strength", 0.41999998688697815),
        knockback_resistance: attr("knockback_resistance", 0.0),
        safe_fall: attr("safe_fall_distance", 3.0),
        fall_multiplier: attr("fall_damage_multiplier", 1.0),
        follow_range,
        fall_immune,
        goals: GoalSelector::for_species(species, short),
        move_ctl: MoveControl::default(),
        look: LookControl::default(),
        body_rot: BodyRotation::default(),
        nav: Navigation::default(),
        jump_requested: false,
        jumping: false,
        no_jump_delay: 0,
        speed: 0.0,
        zza: 0.0,
        xxa: 0.0,
        hurt_time: 0,
        damage_cooldown: 0,
        invulnerable_time: 0,
        invulnerable: false,
        last_hurt: 0.0,
        dead: false,
        death_time: 0,
        last_damage: None,
        last_hurt_by: None,
        last_victim: None,
        hurt_by_player_time: 0,
        last_hurt_by_player: None,
        no_action_time: 0,
        ambient_sound_time: -magnetite_data::entity_facts::of(kind.id).ambient_interval,
        egg_time,
        sheep_color,
        sheared: false,
        x: state::MobState::new(short),
        attrs: None,
        world_facts: Default::default(),
        last_player: None,
        estate: None,
    };
    m.x.attack = attr("attack_damage", 2.0) as f32;
    m.x.behaviour = kinds::Behaviour::new(short, pos, &mut rng);
    match short {
        "wither" => m.x.boss = Some(Box::new(Boss::new())),
        "ender_dragon" => m.x.dragon = Some(Box::new(Dragon::new())),
        _ => {}
    }
    m.x.fly_mode = match species {
        Species::Flyer if short == "bee" => flutter::FLUTTERS,
        Species::Flyer if short != "bat" => 1,
        Species::Boss if short == "wither" => 1,
        Species::Animal if short == "parrot" => flutter::FLUTTERS,
        Species::Swimmer => 2,
        _ => 0,
    };
    if short == "drowned" && rng.next_float() < 0.0625 {
        m.x.trident = true;
        m.goals.add_trident();
    }
    let mut size = 0;
    if species == Species::Cube {
        size = 1 << rng.next_int(3);
        m.x.size = size;
        m.max_health = (size * size) as f32;
        m.health = m.max_health;
        m.movement_speed = 0.2 + 0.1 * size as f64;
        m.x.attack = size as f32;
    }
    let max_health = m.max_health;
    let mut e = Entity::new(kind, id, pos, rng, Body::Mob(Box::new(m)));
    if matches!(short, "villager" | "wandering_trader") {
        e.init_villager(short == "wandering_trader");
    }
    if short == "zombie_villager" {
        e.init_zombie_villager();
    }
    if size > 0 {
        e.meta.init(
            magnetite_data::entity_data::abstract_cube_mob::ID_SIZE.index,
            MetaValue::Int(size),
        );
    }
    e.yaw = yaw;
    e.head_yaw = yaw;
    e.body_yaw = yaw;
    e.meta.init(
        living_entity::DATA_HEALTH_ID.index,
        MetaValue::Float(max_health),
    );
    if left_handed {
        e.meta
            .init(mob::DATA_MOB_FLAGS_ID.index, MetaValue::Byte(2));
    }
    if let Some((index, v)) = meta_variant {
        e.meta.init(index, v);
    }
    if sheep_color != 0 {
        e.meta.init(
            sheep::DATA_WOOL_ID.index,
            MetaValue::Byte(sheep_color as i8),
        );
    }
    if short == "sulfur_cube" {
        e.init_sulfur();
    }
    if short == "bat" {
        e.set_bat_rests(true);
    }
    if short == "mannequin" {
        e.init_mannequin();
    }
    Some(e)
}

fn encode<T: Packet>(p: &T) -> Arc<Vec<u8>> {
    Arc::new(p.to_bytes())
}

impl<P> Entity<P> {
    /// Mob data.
    pub fn mob(&self) -> Option<&Mob> {
        match &self.body {
            Body::Mob(m) => Some(m),
            _ => None,
        }
    }

    /// Mutable mob data.
    pub fn mob_mut(&mut self) -> Option<&mut Mob> {
        match &mut self.body {
            Body::Mob(m) => Some(m),
            _ => None,
        }
    }

    pub(crate) fn m(&mut self) -> &mut Mob {
        self.mob_mut().expect("mob entity")
    }

    pub fn play_sound(&mut self, name: &str, volume: f32, pitch: f32, fx: &mut Vec<Effect>) {
        if self.meta_flag(entity::DATA_SILENT.index) {
            return;
        }
        let seed = self.rng.next_long();
        let source = if self.killer_rabbit() {
            crate::sound::HOSTILE
        } else {
            magnetite_data::entity_facts::of(self.kind.id).source
        };
        if let Some(packet) = sound_packet(name, source, self.pos, volume, pitch, seed) {
            fx.push(Effect::Sound {
                pos: self.pos,
                packet,
            });
        }
    }

    pub(crate) fn broadcast_event(&self, event: i8, fx: &mut Vec<Effect>) {
        fx.push(Effect::Tracking {
            id: self.id,
            packet: encode(&EntityEvent {
                entity_id: self.id,
                event,
            }),
        });
    }

    /// Sets the aggressive arms flag.
    pub(crate) fn set_aggressive(&mut self, on: bool) {
        self.m().x.aggressive = on;
        let idx = mob::DATA_MOB_FLAGS_ID.index;
        let cur = match self.meta.get(idx) {
            Some(MetaValue::Byte(b)) => *b,
            _ => 0,
        };
        let new = if on { cur | 4 } else { cur & !4 };
        self.meta.set(idx, MetaValue::Byte(new));
    }

    /// Creeper fuse direction.
    pub(crate) fn set_swell_dir(&mut self, dir: i32) {
        self.m().x.swell_dir = dir;
        self.meta
            .set(creeper::DATA_SWELL_DIR.index, MetaValue::Int(dir));
    }

    /// Lights the fuse of a creeper unless a plugin stops it.
    pub fn ignite_creeper(&mut self) {
        if self.mob().is_none_or(|m| m.x.ignited) {
            return;
        }
        let Some(lit) = crate::mob_hooks::creeper_ignite(self) else {
            return;
        };
        self.m().x.ignited = lit;
        self.meta
            .set(creeper::DATA_IS_IGNITED.index, MetaValue::Boolean(lit));
    }

    fn tick_creeper(&mut self, fx: &mut Vec<Effect>) {
        let (swell, dir, ignited, max) = {
            let x = &self.m().x;
            (x.swell, x.swell_dir, x.ignited, x.max_swell)
        };
        let dir = if ignited { 1 } else { dir };
        if ignited {
            self.set_swell_dir(1);
        }
        if dir > 0 && swell == 0 {
            self.play_sound("minecraft:entity.creeper.primed", 1.0, 0.5, fx);
            self.game_event(GameEvent::PrimeFuse, fx);
        }
        let swell = (swell + dir).max(0);
        if swell >= max {
            self.creeper_explode(fx);
            return;
        }
        self.m().x.swell = swell;
    }

    /// Blows the creeper up at once.
    pub fn creeper_explode(&mut self, fx: &mut Vec<Effect>) {
        let Some((powered, radius)) = self.mob().map(|m| (m.x.powered, m.x.blast_radius)) else {
            return;
        };
        let power = radius as f32 * if powered { 2.0 } else { 1.0 };
        // A cancelled prime event cools the creeper down and puts it out.
        let Some((power, fire)) = crate::life_events::prime_entity(self, power, false) else {
            self.m().x.swell = 0;
            self.m().x.ignited = false;
            self.meta
                .set(creeper::DATA_IS_IGNITED.index, MetaValue::Boolean(false));
            return;
        };
        fx.push(Effect::Explode(crate::entity::Explosion {
            pos: self.pos,
            power,
            fire,
            breaks_blocks: true,
            source: Some(self.id),
            direct: None,
            by_player: false,
            damage_kind: DamageSource::kind_of("minecraft:explosion"),
            interaction: crate::entity::ExplosionInteraction::Mob,
            block: None,
        }));
        if !self.mob_effects.is_empty() {
            let cloud = crate::potion::creeper_cloud(self.pos, self.mob_effects.clone());
            fx.push(Effect::Spawn(Box::new(cloud)));
        }
        self.m().dead = true;
        self.remove(Gone::Explode, fx);
    }

    /// Runs one method of a vanilla goal of this mob for a plugin. None for a mob without it.
    pub fn call_goal(
        &mut self,
        uid: u32,
        call: GoalCall,
        level: &impl Level,
        fx: &mut Vec<Effect>,
    ) -> Option<bool> {
        let mut goals = std::mem::take(&mut self.mob_mut()?.goals);
        let out = goals.call(uid, call, self, level, fx);
        if let Some(m) = self.mob_mut() {
            m.goals = goals;
        }
        out
    }

    /// True when peaceful removes this mob.
    pub fn despawns_in_peaceful(&self) -> bool {
        match self
            .kept(PEACEFUL_OVERRIDE)
            .and_then(magnetite_nbt::Tag::as_i64)
        {
            Some(v) => v != 0,
            None => !allowed_in_peaceful(self.kind.name),
        }
    }

    /// Throws a trident at a target.
    pub(crate) fn throw_trident_at(
        &mut self,
        t: &crate::entity::NearPlayer,
        level: &impl Level,
        fx: &mut Vec<Effect>,
    ) {
        let held = self.equipment(equip::MAINHAND);
        let item = if crate::item_info::item_name(held.item) == "trident" {
            held
        } else {
            match magnetite_data::registries::ITEM.id("trident") {
                Some(i) => magnetite_protocol::types::ItemStack::new(i as i32, 1),
                None => return,
            }
        };
        let from = Vec3::new(self.pos.x, self.pos.y + self.eye_height() - 0.1, self.pos.z);
        let height = level
            .kind_of(t.id)
            .and_then(magnetite_data::entities::by_id)
            .map_or(1.8, |k| f64::from(k.height));
        let dx = t.pos.x - self.pos.x;
        let dy = t.pos.y + height * 0.3333333333333333 - from.y;
        let dz = t.pos.z - self.pos.z;
        let dist = (dx * dx + dz * dz).sqrt();
        // Harder worlds throw straighter.
        let spread = (14 - 4 * i32::from(level.difficulty())) as f32;
        let mut trident = crate::thing::shoot_arrow(
            0,
            "minecraft:trident",
            from,
            Vec3::new(dx, dy + dist * 0.20000000298023224, dz),
            1.6,
            spread,
            Some(self.id),
            false,
            crate::thing::Pickup::No,
            false,
            crate::entity::entity_rng(),
        );
        if let Some(crate::thing::Thing {
            kind: crate::thing::ThingKind::Arrow {
                loyalty, weapon, ..
            },
            ..
        }) = trident.thing_mut()
        {
            *loyalty = crate::item_info::enchantment_level(&item, "loyalty");
            *weapon = Some(Box::new(item));
        }
        fx.push(Effect::Spawn(Box::new(trident)));
        let pitch = 1.0 / (self.rng.next_float() * 0.4 + 0.8);
        self.play_sound("minecraft:entity.drowned.shoot", 1.0, pitch, fx);
    }

    /// Throws a snowball at a target.
    pub(crate) fn throw_snowball_at(
        &mut self,
        t: &crate::entity::NearPlayer,
        fx: &mut Vec<Effect>,
    ) {
        let from = Vec3::new(self.pos.x, self.pos.y + self.eye_height() - 0.1, self.pos.z);
        let (dx, dz) = (t.pos.x - from.x, t.pos.z - from.z);
        let h = (dx * dx + dz * dz).sqrt();
        let dy = t.pos.y + t.eye_height - 1.1 - from.y + h * 0.2;
        let yaw = (-dx.atan2(dz) * 57.2957763671875) as f32;
        let pitch = (-dy.atan2(h) * 57.2957763671875) as f32;
        let ball = crate::thing::throw_item(
            0,
            crate::thing::Throwable::Snowball,
            from,
            yaw,
            pitch,
            1.6,
            Some(self.id),
            false,
            crate::entity::entity_rng(),
        );
        fx.push(Effect::Spawn(Box::new(ball)));
        self.play_sound("minecraft:entity.snow_golem.shoot", 1.0, 0.4, fx);
    }

    /// Fluid depth that lets the mob jump out.
    pub(crate) fn fluid_jump_threshold(&self) -> f64 {
        if self.eye_height() < 0.4 { 0.0 } else { 0.4 }
    }

    /// One mob tick.
    pub fn tick_mob(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        self.telling_moves(fx, |e, fx| e.tick_mob_body(level, fx));
    }

    fn tick_mob_body(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let tick = level.tick();
        self.age += 1;
        match self.kind.name {
            "minecraft:pufferfish" => self.tick_puff(fx),
            "minecraft:strider" => self.tick_strider(level, fx),
            _ => {}
        }
        self.make_room(level);
        self.shed_darts();
        self.old_pos = self.pos;
        self.sync_gear();
        self.tell_equipment();
        self.sound_out_equipment(fx);
        self.note_loot_world(level);
        if self.driven(tick) {
            self.update_fluids(level);
        } else {
            self.base_fluids(level);
        }
        self.drowned_update_swimming(level);
        if crate::void_damage::below_world(self.dim, self.pos.y) {
            let amount = crate::void_damage::amount(self.dim);
            self.hurt(&DamageSource::out_of_world(), amount, tick, fx);
        }
        if self.is_alive() && !self.passes_blocks() && self.in_wall(level, |s| level.suffocates(s))
        {
            self.hurt(&DamageSource::named("in_wall"), 1.0, tick, fx);
        }
        let alive = self.is_alive();
        let ambient = {
            let m = self.m();
            let t = m.ambient_sound_time;
            m.ambient_sound_time += 1;
            t
        };
        if alive && self.rng.next_int(1000) < ambient {
            self.m().ambient_sound_time = -self.ambient_interval();
            if let Some(sound) = self.ambient_voice(level) {
                self.speak(&sound, fx);
            }
        }
        if alive {
            self.mood_sound(level, fx);
        }
        {
            let m = self.m();
            if m.hurt_time > 0 {
                m.hurt_time -= 1;
            }
            if m.damage_cooldown > 0 {
                m.damage_cooldown -= 1;
            }
            if m.invulnerable_time > 0 {
                m.invulnerable_time -= 1;
            }
            if m.hurt_by_player_time > 0 {
                m.hurt_by_player_time -= 1;
            }
        }
        if self.m().is_dead_or_dying() {
            self.tick_death(fx);
        } else {
            self.tick_life(level, tick, fx);
            if self.m().species == Species::Creeper {
                self.tick_creeper(fx);
            }
            self.check_despawn(level, fx);
        }
        // The client of a steering rider moves the mount.
        if !self.removed && !self.driven(tick) {
            if self.kind.name == "minecraft:parrot" {
                self.parrot_tick(level, fx);
            }
            self.ai_step(level, tick, fx);
        }
        self.push_touching(level, fx);
        if !self.removed && self.kind.name == "minecraft:strider" {
            self.float_strider(level);
        }
        if !self.removed && self.kind.name == "minecraft:bat" {
            self.settle_bat();
        }
        if !self.removed && self.kind.name == "minecraft:frog" {
            self.lay_spawn(level, fx);
        }
        if !self.removed && self.kind.name == "minecraft:pufferfish" {
            self.puff_touch(level, fx);
        }
        if !self.removed && self.kind.name == "minecraft:shulker" {
            self.tick_shulker(level, fx);
        }
        self.tick_spear(fx);
        self.after_ai_step(level, fx);
        if !self.removed && self.hops() {
            self.cube_touch(level, fx);
        }
        if !self.is_dragon() {
            self.tick_body_rotation();
        }
    }

    fn tick_death(&mut self, fx: &mut Vec<Effect>) {
        if self.is_dragon() {
            self.dragon_death_tick(fx);
            return;
        }
        if self.creaking_tearing_down() {
            self.creaking_twitch_tick(fx);
            return;
        }
        let m = self.m();
        m.death_time += 1;
        if m.death_time >= 20 && !self.removed {
            self.broadcast_event(60, fx);
            self.remove(Gone::Death, fx);
        }
    }

    fn ai_step(&mut self, level: &impl Level, tick: u64, fx: &mut Vec<Effect>) {
        // The dragon moves in a step of its own.
        if self.is_dragon() {
            return;
        }
        {
            let m = self.m();
            if m.no_jump_delay > 0 {
                m.no_jump_delay -= 1;
            }
        }
        let v = self.vel;
        self.vel = Vec3::new(
            if v.x.abs() < 0.003 { 0.0 } else { v.x },
            if v.y.abs() < 0.003 { 0.0 } else { v.y },
            if v.z.abs() < 0.003 { 0.0 } else { v.z },
        );
        if self.m().is_dead_or_dying() || self.immobile() {
            let m = self.m();
            m.jumping = false;
            m.xxa = 0.0;
            m.zza = 0.0;
        } else {
            self.server_ai_step(level, fx);
        }
        if self.vehicle.is_some() {
            // A rider is carried by its vehicle.
            self.vel = Vec3::ZERO;
            return;
        }
        if self.stands_still() {
            if self.m().species == Species::Chicken {
                self.lay_egg(fx);
            }
            return;
        }
        if self.is_happy_ghast() {
            self.happy_ghast_travel(level, tick, fx);
            return;
        }
        if self.m().x.fly_mode == flutter::FLUTTERS {
            self.flutter(level, tick, fx);
            return;
        }
        if matches!(self.m().x.name, "squid" | "glow_squid") {
            self.squid_swim(level, tick, fx);
            return;
        }
        if self.m().x.boss.is_some() {
            self.wither_travel(level, tick, fx);
            return;
        }
        if self.m().x.fly_mode != 0 {
            self.fly_move(level, tick, fx);
            return;
        }
        // An immovable mannequin stays where it was put and a shulker clings to its block.
        if self.mannequin_immovable() || self.m().x.name == "shulker" {
            self.vel = Vec3::ZERO;
            return;
        }
        // Cube mobs only move while they are in the air.
        let sulfur = self.m().x.name == "sulfur_cube";
        if sulfur && self.on_ground && !self.m().jump_requested_now() {
            self.m().zza = 0.0;
        }
        self.handle_jump(level);
        // The delay is whole only right after a hop.
        if self.kind.name == "minecraft:rabbit" && self.m().no_jump_delay == 10 {
            self.broadcast_event(1, fx);
        }
        let input = {
            let m = self.m();
            Vec3::new(m.xxa as f64, 0.0, m.zza as f64)
        };
        self.travel(level, input, tick, fx);
        if self.m().species == Species::Chicken {
            if !self.on_ground && self.vel.y < 0.0 {
                self.vel.y *= 0.6;
            }
            self.lay_egg(fx);
        }
    }

    // True when a mob without a mind of its own stays where it was put.
    fn stands_still(&self) -> bool {
        self.kind.name != "minecraft:mannequin" && self.mob().is_some_and(|m| m.x.no_ai)
    }

    /// Ticks until a chicken lays its next egg.
    pub fn egg_time(&self) -> i32 {
        self.mob().map_or(0, |m| m.egg_time)
    }

    /// Sets the ticks until a chicken lays its next egg.
    pub fn set_egg_time(&mut self, ticks: i32) {
        if let Some(m) = self.mob_mut() {
            m.egg_time = ticks;
        }
    }

    fn lay_egg(&mut self, fx: &mut Vec<Effect>) {
        if !self.is_alive() {
            return;
        }
        let m = self.m();
        m.egg_time -= 1;
        if m.egg_time > 0 {
            return;
        }
        m.egg_time = 0;
        let next = self.rng.next_int(6000) + 6000;
        self.m().egg_time = next;
        if let Some(egg) = magnetite_data::registries::ITEM.id("egg") {
            let stack = magnetite_protocol::types::ItemStack::new(egg as i32, 1);
            let item = new_item(0, self.pos, stack, None, 10, crate::entity::entity_rng());
            self.drop_by(item, fx);
            let pitch = self.voice_pitch();
            self.play_sound("minecraft:entity.chicken.egg", 1.0, pitch, fx);
            self.game_event(GameEvent::EntityPlace, fx);
        }
    }

    fn server_ai_step(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        self.m().no_action_time += 1;
        if self.m().x.play_dead > 0 {
            let left = self.m().x.play_dead - 1;
            self.m().x.play_dead = left;
            if left == 0 {
                self.meta.set(
                    magnetite_data::entity_data::axolotl::DATA_PLAYING_DEAD.index,
                    MetaValue::Boolean(false),
                );
            } else if left % 20 == 0 {
                self.heal_mob(2.0, crate::entity_events::regain::MAGIC_REGEN);
            }
            self.m().x.fly_to = None;
            return;
        }
        // Pets that sit keep looking around.
        let sits = self.m().x.sitting && !super::mob::state::only_tame(self.kind.name);
        if sits || self.m().x.no_ai || !self.plugin_aware() {
            let m = self.m();
            m.nav.stop();
            m.zza = 0.0;
            m.jumping = false;
            return;
        }
        if self.m().x.name == "sulfur_cube" {
            self.sulfur_ai(level, fx);
            let m = self.m();
            m.jumping = m.jump_requested;
            m.jump_requested = false;
            return;
        }
        // A rolled up armadillo hides in its shell and does not walk.
        if self.m().x.name == "armadillo" && self.armadillo_ai(level, fx) {
            let m = self.m();
            m.nav.stop();
            m.zza = 0.0;
            m.xxa = 0.0;
            m.jumping = false;
            return;
        }
        if self.m().x.name == "warden" {
            self.warden_ai(level, fx);
        } else if self.m().x.name == "breeze" {
            self.breeze_ai(level, fx);
        } else if self.m().x.name == "creaking" {
            self.creaking_ai(level, fx);
        } else if self.m().x.name == "happy_ghast" {
            // Happy ghasts steer and look with their own controls.
            self.happy_ghast_ai(level, fx);
            let m = self.m();
            m.jumping = m.jump_requested;
            m.jump_requested = false;
            return;
        } else if self.m().x.villager.is_some() {
            self.villager_ai(level, fx);
        } else {
            // The sniffer and copper golem brains run next to their panic and breed goals.
            if self.m().x.name == "sniffer" {
                self.sniffer_ai(level, fx);
            }
            if self.m().x.name == "copper_golem" {
                self.copper_golem_ai(level, fx);
            }
            if raider::is_raider(self.m().x.name) {
                self.raider_tick(level);
            }
            self.guardian_tick();
            self.feud_tick(level, fx);
            match self.m().x.name {
                "piglin" => self.piglin_tick(level, fx),
                "fox" => {
                    self.fox_stir(level);
                    self.fox_tick(fx);
                    self.fox_crouch(level, fx);
                    let snowy = self.snow_fox();
                    self.m().goals.sort_fox(snowy);
                }
                "panda" => self.panda_tick(level, fx),
                _ => {}
            }
            self.sync_door_goal();
            self.sync_weapon_goal();
            let mut goals = std::mem::take(&mut self.m().goals);
            goals.set_led(self.m().x.led);
            let id_tick = self.age as i64 + self.id as i64;
            if id_tick % 2 != 0 && self.age > 1 {
                goals.tick_running(self, level, false, fx);
            } else {
                goals.tick(self, level, fx);
            }
            self.m().goals = goals;
        }
        self.caster_tick(level, level.tick(), fx);
        if self.m().x.name == "bee" {
            self.bee_ai(level, fx);
        }
        if self.m().x.boss.is_some() {
            self.wither_ai(level, fx);
        }
        if self.m().x.name == "bat" {
            self.bat_ai(level, fx);
        }
        if self.m().x.name == "pufferfish" {
            self.puff_ai(level);
        }
        if self.m().x.name == "allay" {
            self.allay_ai(level, fx);
            self.allay_vibrations(level, fx);
        }
        if matches!(self.m().x.name, "enderman" | "shulker") {
            self.teleport_tick(level, fx);
        }
        let leads = self.leads_mount();
        if !leads && !self.bee_pollinates() {
            nav::tick(self, level);
        }
        self.anger_tick(level, fx);
        if self.m().x.name == "ocelot" {
            self.ocelot_stance();
        }
        if !leads {
            if self.hops() {
                self.cube_steer(fx);
            } else if self.kind.name == "minecraft:rabbit" {
                self.rabbit_steer(level, fx);
            } else if self.kind.name != "minecraft:fox" || !self.fox_stays() {
                control::move_tick(self, level);
            }
        }
        control::look_tick(self);
        let m = self.m();
        m.jumping = m.jump_requested;
        m.jump_requested = false;
    }

    fn handle_jump(&mut self, level: &impl Level) {
        let (jumping, no_delay) = {
            let m = self.m();
            (m.jumping, m.no_jump_delay)
        };
        if !jumping {
            self.m().no_jump_delay = 0;
            return;
        }
        let height = if self.in_lava {
            self.lava_height
        } else {
            self.water_height
        };
        let in_water_deep = self.in_water && height > 0.0;
        let threshold = self.fluid_jump_threshold();
        if !in_water_deep || self.on_ground && height <= threshold {
            if !self.in_lava || self.on_ground && self.lava_height <= threshold {
                if (self.on_ground || in_water_deep && height <= threshold) && no_delay == 0 {
                    if crate::mob_hooks::jump(self) {
                        self.m().jumping = false;
                        return;
                    }
                    self.jump_from_ground(level);
                    self.m().no_jump_delay = 10;
                }
            } else if self.kind.name == "minecraft:magma_cube" {
                // A magma cube leaps out of lava.
                let size = self.m().x.size as f32;
                self.vel.y = f64::from(0.22 + size * 0.05);
                self.needs_sync = true;
            } else {
                self.vel.y += 0.03999999910593033;
            }
        } else {
            // Bees barely lift themselves out of the water.
            let bee = self.kind.name == "minecraft:bee";
            self.vel.y += if bee { 0.01 } else { 0.03999999910593033 };
        }
    }
}

#[cfg(test)]
mod animal_event_tests;
#[cfg(test)]
mod behaviour_tests;
#[cfg(test)]
mod company_tests;
#[cfg(test)]
mod frost_tests;
#[cfg(test)]
mod frostbite_tests;
#[cfg(test)]
mod golem_wolf_tests;
#[cfg(test)]
mod happy_ghast_tests;
#[cfg(test)]
mod hero_tests;
#[cfg(test)]
mod life_event_tests;
#[cfg(test)]
mod loot_party_tests;
#[cfg(test)]
mod meadow_tests;
#[cfg(test)]
mod mob_hook_tests;
#[cfg(test)]
mod show_tests;
#[cfg(test)]
mod tests;

/// Saved key of the Paper override for despawning in peaceful.
pub const PEACEFUL_OVERRIDE: &str = "Paper.DespawnInPeacefulOverride";

/// True unless the vanilla builder keeps the type out of peaceful.
pub fn allowed_in_peaceful(name: &str) -> bool {
    !matches!(
        name.strip_prefix("minecraft:").unwrap_or(name),
        "blaze"
            | "bogged"
            | "breeze"
            | "cave_spider"
            | "creaking"
            | "creeper"
            | "drowned"
            | "elder_guardian"
            | "enderman"
            | "endermite"
            | "evoker"
            | "frostbite"
            | "ghast"
            | "giant"
            | "guardian"
            | "hoglin"
            | "husk"
            | "illusioner"
            | "magma_cube"
            | "parched"
            | "phantom"
            | "piglin_brute"
            | "pillager"
            | "ravager"
            | "silverfish"
            | "skeleton"
            | "slime"
            | "spider"
            | "stray"
            | "vex"
            | "vindicator"
            | "warden"
            | "witch"
            | "wither"
            | "wither_skeleton"
            | "zoglin"
            | "zombie"
            | "zombie_villager"
            | "zombified_piglin"
    )
}
