use crate::Gone;
use crate::ext::Ext;
use crate::fall::Fall;
use crate::hit::{HitMath, HitParts};
use crate::item::ItemData;
use crate::math::{Aabb, Rng, Vec3, mth};
use crate::meta::Meta;
use crate::mob::Mob;
use crate::mob::control::in_block_tag;
use crate::orb::OrbData;
use crate::physics::{self, BlockView, MoveResult, Shaper};
use crate::seqlock::PubState;
use crate::size::Size;
use crate::thing::Thing;
use magnetite_data::blocks::{self, Fluid};
use magnetite_data::entities::{self, EntityTypeInfo};
use magnetite_protocol::types::ItemStack;
use magnetite_world::ChunkPos;
use std::cell::Cell;
use std::convert::Infallible;
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use uuid::Uuid;

/// Registry name of an entity type id.
pub fn kind_name(kind: u32) -> &'static str {
    if kind == crate::mob::PART_KIND {
        return "minecraft:ender_dragon";
    }
    entities::by_id(kind).map_or("", |k| k.name)
}

/// True for living entity types.
pub fn is_living_kind(kind: u32) -> bool {
    entities::by_id(kind).is_some_and(|k| k.is_living())
}

/// Reach of a creative player attack.
pub const PLAYER_ATTACK_RANGE: f64 = 3.0 + 2.0 + 3.0;
/// Farthest way on one axis in one move.
const MAX_STEP: f64 = 512.0;
/// Most blocks in the box of one move.
const MAX_ROOM: f64 = 32.0 * 32.0 * 32.0;

// Shortens a move whose box would hold too many blocks to look at.
fn limited(delta: Vec3) -> Vec3 {
    let fits = |v: Vec3| {
        let ways = v.to_array().map(f64::abs);
        let room: f64 = ways.iter().map(|n| n.max(1.0)).product();
        room <= MAX_ROOM && ways.iter().all(|n| *n <= MAX_STEP)
    };
    if fits(delta) {
        return delta;
    }
    if !delta.to_array().iter().all(|n| n.is_finite()) {
        return Vec3::ZERO;
    }
    // The direction stays the same.
    let most = delta
        .to_array()
        .iter()
        .fold(0.0, |a: f64, n| a.max(n.abs()));
    let mut step = delta * (MAX_STEP / most).min(1.0);
    while !fits(step) {
        step = step * 0.9;
    }
    step
}

/// The world as seen by an entity during its tick.
pub trait Level: BlockView {
    /// Current server tick.
    fn tick(&self) -> u64;
    /// World game time that clients count with.
    fn game_time(&self) -> i64 {
        self.tick() as i64
    }
    /// Nearest living player within a range of a point. Never a spectator.
    fn nearest_player(&self, pos: Vec3, range: f64) -> Option<NearPlayer>;
    /// Squared distance to the nearest player that keeps mobs around. None without one.
    fn nearest_spawner(&self, pos: Vec3) -> Option<f64> {
        let near = self.nearest_player(pos, 4096.0);
        near.map(|p| p.pos.distance_sqr(pos))
    }
    /// A player by id.
    fn player(&self, id: i32) -> Option<NearPlayer>;
    /// Nearest living player within a range of a point that passes a test.
    fn nearest_player_where(
        &self,
        pos: Vec3,
        range: f64,
        test: &dyn Fn(&NearPlayer) -> bool,
    ) -> Option<NearPlayer> {
        self.nearest_player(pos, range).filter(|p| test(p))
    }
    /// Nearest living player a hostile mob may attack within a range of a point.
    fn nearest_attackable(&self, pos: Vec3, range: f64) -> Option<NearPlayer> {
        self.nearest_player_where(pos, range, &|p| p.attackable)
    }
    /// True while an entity swims.
    fn swimming(&self, _id: i32) -> bool {
        false
    }
    /// Ticks a wandering trader still stays. None for others.
    fn trader_stay(&self, _id: i32) -> Option<i32> {
        None
    }
    /// The player that steers a vehicle.
    fn driver(&self, _vehicle: i32) -> Option<i32> {
        None
    }
    /// A player as the pilot of what it rides.
    fn pilot(&self, _player: i32) -> Option<Pilot> {
        None
    }
    /// An entity by its id.
    fn entity(&self, id: i32) -> Option<NearEntity> {
        let at = self.living(id).or_else(|| self.player(id))?.pos;
        let mut near = Vec::new();
        self.entities_near(&Aabb::new(at, at).inflate(0.5, 0.5, 0.5), &mut near);
        near.into_iter().find(|n| n.id == id)
    }
    /// A synched value of an entity.
    fn meta_of(&self, _id: i32, _index: u8) -> Option<magnetite_protocol::types::MetaValue> {
        None
    }
    /// Whom a living entity in loaded chunks the caller owns fought lately.
    fn fights(&self, _id: i32) -> Option<Fights> {
        None
    }
    /// True when two entities are allies.
    fn allied(&self, _a: i32, _b: i32) -> bool {
        false
    }
    /// UUID of the owner of a tamed mob.
    fn owner_of(&self, _id: i32) -> Option<Uuid> {
        None
    }
    /// What a villager thinks of a player.
    fn reputation(&self, _villager: i32, _player: i32) -> i32 {
        0
    }
    /// Dropped items in an area as id, position and item registry id.
    fn items_near(&self, _area: &Aabb, _out: &mut Vec<(i32, Vec3, i32)>) {}
    /// The stack of a dropped item nearby.
    fn item_stack(&self, _id: i32) -> Option<ItemStack> {
        None
    }
    /// A dropped item as mobs that look for one see it.
    fn seen_item(&self, _id: i32) -> Option<SeenItem> {
        None
    }
    /// Takes a dropped item out of the reach of others. False when somebody else has it.
    fn claim_item(&self, _id: i32) -> bool {
        true
    }
    /// True if a player wears any golden armor.
    fn wears_gold(&self, _id: i32) -> bool {
        false
    }
    /// True if a player is sneaking and makes no vibrations.
    fn quiet(&self, _id: i32) -> bool {
        false
    }
    /// True when an entity out of sight lives in another world and none when it is gone.
    fn away(&self, _id: i32) -> Option<bool> {
        None
    }
    /// Any living entity by id in loaded chunks the caller owns.
    fn living(&self, _id: i32) -> Option<NearPlayer> {
        None
    }
    /// Entities whose box may touch an area.
    fn entities_near(&self, _area: &Aabb, _out: &mut Vec<NearEntity>) {}
    /// The part of an entity a blow can hit. Riders hide their legs behind what they ride.
    fn hitbox(&self, id: i32) -> Option<Aabb> {
        self.entity(id).map(|n| n.bbox())
    }
    /// True when a player may harm another player.
    fn can_harm_player(&self, _attacker: i32, _victim: i32) -> bool {
        true
    }
    /// True for an entity in a team.
    fn teamed(&self, _id: i32) -> bool {
        false
    }
    /// False when two entities share a team without friendly fire.
    fn teams_allow(&self, _a: i32, _b: i32) -> bool {
        true
    }
    /// Light level at a block including sky light.
    fn light_at(&self, _x: i32, _y: i32, _z: i32) -> i32 {
        15
    }
    /// A player as the loot of a kill sees it.
    fn loot_party(&self, _id: i32) -> Option<crate::loot::KillerGear> {
        None
    }
    /// True for an entity touching water.
    fn in_water(&self, _id: i32) -> bool {
        false
    }
    /// True for an entity that makes no sounds.
    fn silent(&self, _id: i32) -> bool {
        false
    }
    /// Collision context of an entity.
    fn shaper(&self, _id: i32) -> Shaper {
        Shaper::NONE
    }
    /// True if the block position sees the open sky.
    fn sees_sky(&self, _x: i32, _y: i32, _z: i32) -> bool {
        false
    }
    /// Light at a block curved to zero to one with the dimension ambient light.
    fn brightness(&self, x: i32, y: i32, z: i32) -> f32 {
        let v = self.light_at(x, y, z) as f32 / 15.0;
        v / (4.0 - 3.0 * v)
    }
    /// True where the monsters_burn environment attribute holds.
    fn monsters_burn(&self, _pos: Vec3) -> bool {
        self.is_day()
    }
    /// True where the bees_stay_in_hive environment attribute holds.
    fn bees_stay(&self, _pos: Vec3) -> bool {
        false
    }
    /// True where the snow_golem_melts environment attribute holds.
    fn snow_golems_melt(&self, _pos: Vec3) -> bool {
        false
    }
    /// True when rain falls on a block.
    fn rain_at(&self, _x: i32, _y: i32, _z: i32) -> bool {
        false
    }
    /// True when rain or snow falls on a block.
    fn weather_at(&self, x: i32, y: i32, z: i32) -> bool {
        self.rain_at(x, y, z)
    }
    /// The flow of the fluid in a block.
    fn fluid_flow(&self, _x: i32, _y: i32, _z: i32) -> Vec3 {
        Vec3::ZERO
    }
    /// True in worlds where lava flows fast.
    fn fast_lava(&self) -> bool {
        false
    }
    /// True when a player sprints or rides something.
    fn sprints_or_rides(&self, _id: i32) -> bool {
        false
    }
    /// True when another hanging entity blocks one in an area.
    fn hanging_conflict(
        &self,
        _area: &Aabb,
        _dir: u8,
        _painting: bool,
        _any_dir: bool,
        _me: i32,
    ) -> bool {
        false
    }
    /// True during daylight.
    fn is_day(&self) -> bool {
        false
    }
    /// True in a thunderstorm.
    fn thundering(&self) -> bool {
        false
    }
    /// True while it rains in the world.
    fn raining(&self) -> bool {
        false
    }
    /// True when the block at a position can be seen.
    fn in_view(&self, _pos: [i32; 3]) -> bool {
        true
    }
    /// UUID of an entity in loaded chunks the caller owns.
    fn uuid_of(&self, _id: i32) -> Option<Uuid> {
        None
    }
    /// Entity type registry id of an entity by id.
    fn kind_of(&self, _id: i32) -> Option<u32> {
        None
    }
    /// Position and entity type registry id of an entity by id.
    fn place_of(&self, _id: i32) -> Option<(Vec3, u32)> {
        None
    }
    /// The owner of a projectile wherever it is in this world.
    fn shooter(&self, id: i32) -> Option<Shooter> {
        let player = self.player(id);
        let is_player = player.is_some();
        let n = player.or_else(|| self.living(id))?;
        Some(Shooter {
            eye: n.pos + Vec3::new(0.0, n.eye_height, 0.0),
            width: 0.6,
            is_player,
            takes_back: !self.spectator(id),
        })
    }
    /// True when an ender pearl goes with its dead owner.
    fn pearl_lost(&self, _owner: i32) -> bool {
        false
    }
    /// True when two entities sit on the same stack of vehicles.
    fn same_ride(&self, a: i32, b: i32) -> bool {
        a == b
    }
    /// Parts of dragons that touch an area.
    fn parts_near(&self, _area: &Aabb, _out: &mut Vec<NearEntity>) {}
    /// True for an entity nothing hits.
    fn untouchable(&self, _id: i32) -> bool {
        false
    }
    /// True for an armor stand without gravity.
    fn floating_stand(&self, _id: i32) -> bool {
        false
    }
    /// Id of an entity with a UUID near a point.
    fn find_uuid(&self, _near: Vec3, _uuid: Uuid) -> Option<i32> {
        None
    }
    /// The player with this uuid in any world.
    fn online(&self, _uuid: Uuid) -> Option<i32> {
        None
    }
    /// Knockback resistance of a living entity.
    fn knockback_resistance(&self, _id: i32) -> f64 {
        0.0
    }
    /// World difficulty.
    fn difficulty(&self) -> u8 {
        2
    }
    /// True when a player holds an item in either hand that passes a test on its item id.
    fn holds(&self, _id: i32, _test: &dyn Fn(i32) -> bool) -> bool {
        false
    }
    /// Speed of the last move of a player and whether it rides something.
    fn player_motion(&self, _id: i32) -> Option<(f64, bool)> {
        None
    }
    /// Place and type of the lowest vehicle under an entity.
    fn carrier(&self, _id: i32) -> Option<(Vec3, u32)> {
        None
    }
    /// Where the keys of a player point.
    fn move_intent(&self, _id: i32) -> Vec3 {
        Vec3::ZERO
    }
    /// Health of a living entity in loaded chunks the caller owns.
    fn health_of(&self, _id: i32) -> Option<f32> {
        None
    }
    /// True when a living entity has a mob effect.
    fn has_effect(&self, _id: i32, _effect: &str) -> bool {
        false
    }
    /// Wool color id of a sheep.
    fn sheep_color(&self, _id: i32) -> Option<u8> {
        None
    }
    /// True when a tamable animal has an owner.
    fn tamed(&self, _id: i32) -> bool {
        false
    }
    /// Head yaw and pitch of an entity in degrees.
    fn look_of(&self, _id: i32) -> Option<(f32, f32)> {
        None
    }
    /// Uuid of the creaking a creaking heart at a block guards.
    fn heart_protector(&self, _pos: [i32; 3]) -> Option<Uuid> {
        None
    }
    /// True when a player wears a carved pumpkin or another gaze disguise.
    fn disguised(&self, _id: i32) -> bool {
        false
    }
    /// Points of interest of a type tag within a radius.
    fn pois_in_range(&self, _tag: &str, _center: [i32; 3], _radius: i32) -> Option<Vec<[i32; 3]>> {
        None
    }
    /// True when the hive at a position takes no more bees.
    fn hive_full(&self, _pos: [i32; 3]) -> Option<bool> {
        None
    }
    /// Points of interest within a radius in the vanilla search order.
    fn pois_near(&self, _center: [i32; 3], _radius: i32, _out: &mut Vec<PoiHit>) {}
    /// The point of interest at a block.
    fn poi_at(&self, _pos: [i32; 3]) -> Option<PoiHit> {
        None
    }
    /// Claimed points of interest of a village within a radius in the vanilla search order.
    fn village_points(&self, _center: [i32; 3], _radius: i32, _out: &mut Vec<[i32; 3]>) {}
    /// Sea level of the world.
    fn sea_level(&self) -> i32 {
        63
    }
    /// Sections holding an occupied village point within a section radius.
    fn village_sections(&self, _center: [i32; 3], _radius: i32, _out: &mut Vec<[i32; 3]>) {}
    /// Day time of the overworld clock.
    fn day_time(&self) -> i64 {
        self.game_time()
    }
    /// What another raider in loaded chunks the caller owns does.
    fn raider(&self, _id: i32) -> Option<RaiderFacts> {
        None
    }
    /// Height a walking mob stands at in a column with leaves left out.
    fn walk_height(&self, _x: i32, _z: i32) -> Option<i32> {
        None
    }
    /// The raid within ninety six blocks of a position.
    fn raid_at(&self, _pos: [i32; 3]) -> Option<RaidFacts> {
        None
    }
    /// True when the mob griefing rule lets mobs change blocks and take items.
    fn mob_griefing(&self) -> bool {
        true
    }
    /// The most entities that can touch an area.
    fn most_touching(&self, _area: &Aabb) -> usize {
        usize::MAX
    }
    /// Entities in an area that take part in pushing.
    fn touching(&self, _area: &Aabb, _me: i32, _out: &mut Vec<crate::push::Touch>) {}
    /// False when the collision rules of two teams keep them apart.
    fn may_push(&self, _a: i32, _b: i32) -> bool {
        true
    }
    /// How many entities may touch one another before they get hurt.
    fn max_cramming(&self) -> i32 {
        24
    }
    /// True when a state suffocates entities inside it.
    fn suffocates(&self, state: u32) -> bool {
        blocks::is_solid(state)
    }
    /// True when the mob drops rule lets mobs drop loot and experience.
    fn mob_drops(&self) -> bool {
        true
    }
    /// True when angry neutral mobs go for every player.
    fn universal_anger(&self) -> bool {
        false
    }
    /// Brain facts of another villager in loaded chunks the caller owns.
    fn villager(&self, _id: i32) -> Option<crate::mob::brain::VillagerFacts> {
        None
    }
    /// Caravan, school and lead of a mob.
    fn traveller(&self, _id: i32) -> Option<crate::mob::herd::Traveller> {
        None
    }
    /// True for a player on whose shoulder a parrot may land.
    fn carries_parrots(&self, _id: i32) -> bool {
        false
    }
    /// True for a player in spectator mode.
    fn spectator(&self, _id: i32) -> bool {
        false
    }
    /// How a player sleeps.
    fn sleeper(&self, _player: i32) -> Option<Sleeper> {
        None
    }
    /// The merchant whose trading screen a player has open.
    fn merchant_of(&self, _player: i32) -> Option<i32> {
        None
    }
    /// Velocity of an entity in loaded chunks the caller owns.
    fn velocity_of(&self, _id: i32) -> Option<Vec3> {
        None
    }
    /// Item registry id of what a living entity holds in its main hand.
    fn main_hand(&self, _id: i32) -> Option<i32> {
        None
    }
    /// How far an entity is seen by a looker type. One when unknown.
    fn visibility(&self, _id: i32, _looker: u32) -> f64 {
        1.0
    }
    /// The random of the level for this stage. None means use the entity random.
    fn level_rng(&self) -> Option<&std::cell::RefCell<Rng>> {
        None
    }
    /// True when a block column lies inside the world border.
    fn within_border(&self, x: i32, z: i32) -> bool {
        self.border().is_none_or(|b| b.holds_block(x, z))
    }
    /// True when a whole box lies inside the world border.
    fn border_holds(&self, b: &Aabb) -> bool {
        self.border().is_none_or(|e| e.holds_box(b))
    }
    /// True when the chunk column holding a block is loaded.
    fn has_chunk_at(&self, _x: i32, _z: i32) -> bool {
        true
    }
    /// Chests within a box around a block.
    fn containers_near(&self, _center: [i32; 3], _h: i32, _v: i32, _out: &mut Vec<ContainerFacts>) {
    }
    /// The chest at a block with both halves of a double chest.
    fn container_at(&self, _pos: [i32; 3]) -> Option<ContainerFacts> {
        None
    }
    /// True when a chest holds an item of a kind or anything at all.
    fn container_holds(&self, _pos: [i32; 3], _item: Option<i32>) -> bool {
        false
    }
}

/// A chest as a copper golem sees it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ContainerFacts {
    /// Block position.
    pub pos: [i32; 3],
    /// Block state.
    pub state: u32,
    /// Players and mobs that have it open.
    pub viewers: i32,
    /// Locked with a key item.
    pub locked: bool,
    /// The other half of a double chest.
    pub other: Option<[i32; 3]>,
    /// The lid cannot open under a solid block.
    pub blocked: bool,
}

/// A point of interest found by a query.
#[derive(Debug, Clone, Copy)]
pub struct PoiHit {
    /// Block position.
    pub pos: [i32; 3],
    /// Point of interest type.
    pub kind: &'static magnetite_data::poi::PoiType,
    /// Tickets villagers may still claim.
    pub free: i32,
}

/// What raiders know about another one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RaiderFacts {
    /// Fights for a raid in loaded chunks.
    pub in_raid: bool,
    /// May join a raid.
    pub joins: bool,
}

/// What villagers know about a nearby raid.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RaidFacts {
    /// Still running.
    pub active: bool,
    /// The first wave came.
    pub started: bool,
    /// Waiting for the next wave.
    pub between_waves: bool,
    /// The village won.
    pub victory: bool,
    /// The raiders won.
    pub loss: bool,
    /// Stopped early.
    pub stopped: bool,
}

/// An entity found by an area query.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NearEntity {
    /// Network id.
    pub id: i32,
    /// Entity type registry id.
    pub kind: u32,
    /// How large it is now.
    pub size: Size,
    /// Feet position.
    pub pos: Vec3,
    /// Not dead or dying.
    pub alive: bool,
    /// False for creative and spectator players.
    pub attackable: bool,
    /// True for players.
    pub is_player: bool,
    /// In love and ready to breed.
    pub love: bool,
    /// Fully grown.
    pub adult: bool,
}

impl NearEntity {
    /// The bounding box.
    pub fn bbox(&self) -> Aabb {
        self.size.at(self.pos)
    }
}

/// How a player sleeps.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sleeper {
    /// Lies in a bed.
    pub asleep: bool,
    /// Ticks in bed and shortly after it.
    pub ticks: i32,
}

/// Whom a living entity fought lately.
#[derive(Debug, Clone, Copy, Default)]
pub struct Fights {
    /// The last damage it took with the tick.
    pub hurt: Option<(DamageSource, u64)>,
    /// The living entity that hurt it last with the tick.
    pub hurt_by: Option<(i32, u64)>,
    /// The living entity it hit last with the tick.
    pub victim: Option<(i32, u64)>,
    /// The target it goes for.
    pub target: Option<i32>,
}

/// A dropped item a mob looks at.
#[derive(Debug, Clone, PartialEq)]
pub struct SeenItem {
    /// Where it lies.
    pub pos: Vec3,
    /// What it is.
    pub stack: ItemStack,
    /// Nobody may pick it up yet.
    pub waits: bool,
    /// It floats in water.
    pub in_water: bool,
    /// Who threw it.
    pub thrower: Option<Uuid>,
}

/// A player found by a proximity query.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NearPlayer {
    /// Network id.
    pub id: i32,
    /// Feet position.
    pub pos: Vec3,
    /// Eye height above the feet.
    pub eye_height: f64,
    /// False for creative and spectator players.
    pub attackable: bool,
}

/// The owner of a projectile.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shooter {
    /// Position of the eyes.
    pub eye: Vec3,
    /// Width of the body.
    pub width: f64,
    /// True for players.
    pub is_player: bool,
    /// False for the dead and for spectators.
    pub takes_back: bool,
}

/// A player that steers what it rides.
#[derive(Debug, Clone, Copy)]
pub struct Pilot {
    /// Feet position.
    pub pos: Vec3,
    /// Where it looks.
    pub yaw: f32,
    /// True when it moved along the ground in its last step.
    pub moving: bool,
}

/// Work an entity tick asks the game to do.
pub enum Effect {
    /// Packet for players tracking an entity.
    Tracking {
        /// Entity id.
        id: i32,
        /// Encoded packet.
        packet: Arc<Vec<u8>>,
    },
    /// Sound heard around a point.
    Sound {
        /// Source position.
        pos: Vec3,
        /// Encoded packet.
        packet: Arc<Vec<u8>>,
    },
    /// Sound for everyone in earshot but the player whose client already plays it.
    SoundExcept {
        /// Source position.
        pos: Vec3,
        /// Encoded packet.
        packet: Arc<Vec<u8>>,
        /// Player that does not get the packet.
        player: i32,
    },
    /// New entity added in the commit phase.
    Spawn(Box<Entity<Infallible>>),
    /// An item a player lets go of.
    Toss {
        /// The player.
        player: i32,
        /// The item entity.
        item: Box<Entity<Infallible>>,
    },
    /// Entity removed in the commit phase.
    Remove(i32, Gone),
    /// Damage dealt to a player.
    HurtPlayer {
        /// Player entity id.
        id: i32,
        /// Cause.
        src: DamageSource,
        /// Damage before armor.
        amount: f32,
    },
    /// Packet sent to every player.
    Broadcast(Arc<Vec<u8>>),
    /// A living entity died.
    Killed(Box<Kill>),
    /// Respawns a dead player in the commit phase.
    Respawn(i32),
    /// Damage dealt to an entity by id in the commit phase.
    Hurt {
        /// Victim id.
        target: i32,
        /// Cause.
        src: DamageSource,
        /// Damage before armor.
        amount: f32,
    },
    /// Explosion carried out by the world in the commit phase.
    Explode(Explosion),
    /// Two animals in love breed in the commit phase.
    Breed {
        /// First parent.
        a: i32,
        /// Second parent.
        b: i32,
    },
    /// Adds velocity to another entity in the commit phase.
    Push {
        /// Entity id.
        target: i32,
        /// Added velocity.
        vel: Vec3,
    },
    /// A projectile hit a block.
    BlockHit {
        /// Hit point.
        hit: Vec3,
        /// Direction the projectile travelled.
        dir: Vec3,
        /// Blocks it flew in the tick of the hit.
        speed: f64,
        /// Projectile entity type name.
        kind: &'static str,
        /// Entity that fired the projectile.
        owner: Option<i32>,
        /// Projectile entity id.
        projectile: i32,
    },
    /// Mob effect to put on an entity in the commit phase.
    MobEffect(crate::potion::EffectApply),
    /// A potion broke in the commit phase.
    Splash(Box<crate::potion::SplashHit>),
    /// Sets an entity on fire in the commit phase.
    Ignite {
        /// Entity id.
        target: i32,
        /// Seconds of fire.
        seconds: f32,
    },
    /// Lightning adds a tick of fire to an entity.
    Singe {
        /// Entity id.
        target: i32,
    },
    /// Riding change applied in the commit phase.
    Vehicle(crate::ride::VehicleOp),
    /// A bee flies into a hive.
    HiveEnter {
        /// Hive block.
        pos: [i32; 3],
        /// The bee carries nectar.
        nectar: bool,
        /// Saved bee.
        data: Box<magnetite_nbt::Compound>,
    },
    /// Work only the game can do.
    Game(GameOp),
    /// Moves a spectator to its camera.
    Teleport {
        /// Entity id.
        target: i32,
        /// Destination.
        pos: Vec3,
    },
    /// An arrow or trident met an entity.
    Strike(Box<crate::strike::Strike>),
    /// An arrow of a player hit an entity.
    ArrowHit {
        /// Arrow entity id.
        arrow: i32,
        /// Player that fired it.
        owner: i32,
        /// Entity hit.
        victim: i32,
    },
    /// An advancement trigger of a player.
    Trigger {
        /// Player entity id.
        player: i32,
        /// Trigger name.
        trigger: &'static str,
        /// Facts of the event.
        args: Vec<(&'static str, TArg)>,
    },
    /// A game event that vibration listeners hear in the commit phase.
    GameEvent(Box<crate::gameevent::Emission>),
    /// An enchantment effect that fired.
    Enchanted(Box<crate::enchant_fx::Fired>),
    /// A projectile hit whose item enchantments run once it hurt a living target.
    ItemHit(Box<ItemHit>),
    /// A hit landed and may count for advancements.
    HitLanded(Box<HitLanded>),
    /// Mobs without a target take on the one a neighbour of their kind was hurt by.
    AlertOthers {
        /// The mob that calls.
        from: i32,
        /// The attacker to take on.
        target: i32,
        /// Mobs that may answer.
        mobs: Vec<i32>,
    },
}

/// A hit that got past everything that stops one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HitLanded {
    /// Entity that was hit.
    pub victim: i32,
    /// Where the hit came from.
    pub src: DamageSource,
    /// Damage before anything took from it.
    pub dealt: f32,
    /// Damage a shield let through.
    pub taken: f32,
    /// A shield stopped at least a part.
    pub blocked: bool,
}

/// A hit by a projectile with its item.
#[derive(Debug, Clone)]
pub struct ItemHit {
    /// Entity that was hit.
    pub target: i32,
    /// Damage with the thrower as attacker.
    pub src: DamageSource,
    /// Damage dealt.
    pub amount: f32,
    /// The projectile itself.
    pub direct: i32,
    /// The item the projectile carries.
    pub item: ItemStack,
}

/// A fact of an advancement trigger from an entity tick.
#[derive(Debug, Clone)]
pub enum TArg {
    /// A number.
    Num(f64),
    /// An id such as a block or a potion.
    Str(String),
    /// A position.
    Pos([f64; 3]),
    /// An entity looked up when the event is judged.
    Ent(i32),
    /// Several entities looked up when the event is judged.
    Ents(Vec<i32>),
    /// An item stack.
    Item(ItemStack),
    /// Several item stacks.
    Items(Vec<ItemStack>),
    /// A block position and state.
    Loc([i32; 3], u32),
    /// A block position and state with the item used there.
    Tool([i32; 3], u32, ItemStack),
}

/// World changes a mob asks the game for in the commit phase.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GameOp {
    /// Comparators around an item frame read it again.
    Comparators([i32; 3]),
    /// Experience orbs appear.
    Award(crate::Award),
    /// A charged creeper made the one skull it may make.
    SkullDropped(i32),
    /// A villager remembers what somebody did.
    Reputation {
        /// Villager that remembers.
        villager: i32,
        /// Who did it.
        by: i32,
        /// What happened.
        deed: Deed,
    },
    /// A dragon is gone for good.
    DragonKilled(Uuid),
    /// An end crystal broke.
    CrystalBroke {
        /// The crystal.
        id: i32,
        /// UUID of the crystal.
        uuid: Uuid,
        /// Where it stood.
        pos: Vec3,
        /// What broke it.
        src: DamageSource,
    },
    /// A projectile that hit the sitting dragon catches fire.
    Singe {
        /// The projectile.
        id: i32,
    },
    /// A level event for everyone in the world.
    GlobalEvent {
        /// Event type.
        event: i32,
        /// Where it happens.
        pos: Vec3,
    },
    /// A pet jumps to its owner far away.
    JoinOwner(i32),
    /// A player opens the written book in a hand.
    OpenBook {
        /// Who reads.
        player: i32,
        /// Zero for the main hand and one for the off hand.
        hand: u8,
    },
    /// A player asks for the profile of a player or a mannequin.
    ShowProfile {
        /// Who asks.
        player: i32,
        /// Whose profile.
        avatar: i32,
    },
    /// A dolphin looks for treasure.
    FindTreasure(i32),
    /// An ender pearl landed.
    PearlLanded {
        /// The pearl.
        pearl: i32,
        /// Who threw it.
        owner: i32,
        /// Where the owner goes.
        to: Vec3,
    },
    /// Teleports an entity to a random spot near it.
    Stray {
        /// The entity.
        id: i32,
        /// Width of the area around it.
        diameter: f32,
        /// Particles show the way.
        directed: bool,
    },
    /// The riders of an entity take its fall.
    RidersFall {
        /// The entity.
        id: i32,
        /// The fall.
        fall: Fall,
    },
    /// Something took part of the damage a player dealt.
    DealtLess {
        /// Player that hit.
        by: i32,
        /// Damage a resistance effect took.
        resisted: f32,
        /// Damage absorption hearts took.
        absorbed: f32,
    },
    /// An arrow of an entity hit another one.
    NoteVictim {
        /// Who shot.
        attacker: i32,
        /// Who was hit.
        victim: i32,
    },
    /// A hurt zombie calls for help against an entity.
    Reinforce {
        /// The hurt zombie.
        zombie: i32,
        /// Whom the help goes for.
        target: i32,
    },
    /// Lays a snow layer at a block when the ground allows it.
    PlaceSnow {
        /// Where the snow goes.
        pos: [i32; 3],
        /// The golem.
        by: i32,
    },
    /// A lightning bolt lights the ground and charges what it struck.
    LightningFire {
        /// Bolt entity id.
        bolt: i32,
        /// Strike position.
        pos: Vec3,
        /// The first flash of the bolt.
        first: bool,
        /// The bolt may light fires.
        lights: bool,
    },
    /// A lightning bolt ended its strike.
    LightningEnd {
        /// Bolt entity id.
        bolt: i32,
        /// Strike position.
        pos: Vec3,
    },
    /// A player threw an eye of ender.
    EyeOfEnder {
        /// Player entity id.
        player: i32,
        /// Hand.
        hand: u8,
    },
    /// A villager reached another one and hears its gossip.
    VillagerGossip {
        /// Villager that listens.
        villager: i32,
        /// Villager that talks.
        target: i32,
    },
    /// A player tamed a horse by riding it.
    HorseTamed {
        /// Horse id.
        horse: i32,
        /// Rider id.
        player: i32,
    },
    /// A raider takes on the target of another one.
    Rally {
        /// The raider that hears the call.
        mob: i32,
        /// Whom it goes for.
        target: i32,
        /// It also raises its weapon.
        angry: bool,
    },
    /// A raider joins the raid of another one.
    JoinRaid {
        /// The raider that joins.
        mob: i32,
        /// The raider that called it.
        leader: i32,
    },
    /// A raider follows its patrol captain to a block.
    FollowPatrol {
        /// The raider.
        mob: i32,
        /// The block.
        to: [i32; 3],
    },
    /// A raider put on the captain banner and leads its wave.
    RaidLeader {
        /// The raider.
        mob: i32,
    },
    /// A neutral mob forgets its target and turns on every player.
    UniversalAnger {
        /// The mob that turns.
        mob: i32,
    },
    /// A piglin or hoglin hears a call of another one.
    Feud {
        /// The mob that hears it.
        mob: i32,
        /// What it hears.
        call: crate::mob::feud::Call,
    },
    /// A piglin wants to hunt a hoglin with the others.
    HuntHoglin {
        /// The piglin.
        piglin: i32,
        /// The hoglin.
        hoglin: i32,
    },
    /// Something moves what stands in its way.
    Shove {
        /// The entity that pushes.
        by: i32,
        /// Where it pushes.
        area: Aabb,
        /// How far it pushes.
        step: Vec3,
    },
    /// A map left its item frame.
    Unframe {
        /// Map id.
        map: i32,
        /// Item frame.
        frame: i32,
        /// Block of the frame.
        block: [i32; 3],
    },
    /// A player opened or broke something piglins guard.
    Robbery {
        /// The player.
        player: i32,
        /// Only piglins that see the player mind.
        seen: bool,
    },
    /// A geyser lifts an entity.
    GeyserLift {
        /// The entity.
        target: i32,
        /// The potent sulfur below.
        sulfur: [i32; 3],
        /// The block above the water.
        mouth: [i32; 3],
        /// Upward speed it stops pushing at.
        most: f64,
    },
    /// A player lies down in a bed.
    LieDown {
        /// Player entity id.
        player: i32,
        /// Head half of the bed.
        bed: [i32; 3],
    },
    /// A player got up from a bed.
    LeaveBed {
        /// Player entity id.
        player: i32,
        /// Head half of the bed.
        bed: [i32; 3],
    },
    /// A spectator clicked a portal.
    ClickPortal {
        /// Player entity id.
        player: i32,
        /// The portal block.
        at: [i32; 3],
    },
    /// A player used a bed somebody sleeps in.
    BedTaken {
        /// Player entity id.
        player: i32,
        /// Head half of the bed.
        bed: [i32; 3],
    },
    /// A player died.
    PlayerDied {
        /// The player.
        uuid: Uuid,
        /// Where it died.
        pos: Vec3,
    },
    /// A zombie villager finished its cure and turns into a villager.
    CureZombieVillager {
        /// Zombie villager id.
        zombie: i32,
    },
    /// A level event such as particles.
    LevelEvent {
        /// Event type.
        event: i32,
        /// Block position.
        pos: [i32; 3],
        /// Event data.
        data: i32,
    },
    /// A sheep eats the grass it stands in or on.
    Graze {
        /// Block the sheep stands in.
        pos: [i32; 3],
    },
    /// A creaking was hurt by a player.
    CreakingHurt {
        /// Heart block.
        heart: [i32; 3],
    },
    /// A puffed up puffer fish touches an entity.
    Sting {
        /// Puffer fish id.
        fish: i32,
        /// Entity it touches.
        target: i32,
        /// How blown up it is.
        state: i32,
    },
    /// An axolotl thanks the player that killed its prey.
    AxolotlSaves {
        /// Axolotl id.
        axolotl: i32,
        /// Prey id.
        prey: i32,
    },
    /// A frog pulls its prey closer or swallows it.
    Tongue {
        /// Frog id.
        frog: i32,
        /// Prey id.
        prey: i32,
        /// Damage of the bite when it swallows.
        bite: Option<f32>,
    },
    /// A cat hisses at a phantom.
    Hiss {
        /// Cat id.
        cat: i32,
    },
    /// An elder guardian curses the players around it.
    ElderCurse {
        /// Elder guardian id.
        mob: i32,
    },
    /// An evoker turns a blue sheep red.
    Wololo {
        /// Sheep id.
        sheep: i32,
    },
    /// A sulfur cube with an explosive block lights its fuse.
    PrimeSulfur {
        /// Sulfur cube id.
        cube: i32,
        /// A short random fuse.
        imminent: bool,
        /// Only when the block it sits in gets redstone power.
        powered_only: bool,
    },
    /// A wind charge burst.
    WindBurst {
        /// Center.
        pos: Vec3,
        /// Wind charge entity id.
        source: i32,
        /// Entity that fired the charge.
        owner: Option<i32>,
        /// True when a player fired it.
        by_player: bool,
        /// Fired by a breeze.
        breeze: bool,
        /// Radius and whether it sets fires.
        size: (f32, bool),
    },
    /// Breaks the blocks of an area that a block tag does not protect.
    BreakBlocks {
        /// Area to clear.
        area: Aabb,
        /// Block tag of blocks that survive.
        immune: &'static str,
        /// Drops items.
        drops: bool,
        /// Entity that breaks them.
        by: Option<i32>,
    },
    /// A mob breaks a block that still holds the expected state.
    DestroyBlock {
        /// Block position.
        pos: [i32; 3],
        /// State it must hold.
        from: u32,
        /// Entity that breaks it.
        by: Option<i32>,
    },
    /// A villager claims a ticket of a point of interest for one of its memories.
    PoiTake {
        /// Villager id.
        villager: i32,
        /// Point of interest.
        pos: [i32; 3],
        /// Memory slot the claim fills.
        memory: u8,
        /// Shows happy particles on success.
        event: bool,
    },
    /// A villager gives back the ticket of a point of interest.
    PoiRelease {
        /// Point of interest.
        pos: [i32; 3],
    },
    /// A brain change one villager asks of another.
    VillagerNote {
        /// Villager that changes.
        villager: i32,
        /// The change.
        note: crate::mob::brain::Note,
    },
    /// Sets a block that still holds the expected state.
    SetBlock {
        /// Block position.
        pos: [i32; 3],
        /// State it must hold.
        from: u32,
        /// New state.
        to: u32,
    },
    /// Marks a bed taken or free.
    BedOccupied {
        /// Bed head position.
        pos: [i32; 3],
        /// Someone sleeps in it.
        occupied: bool,
    },
    /// A mob opens or closes a door it walks through.
    DoorOpen {
        /// Lower door half.
        pos: [i32; 3],
        /// Open it.
        open: bool,
        /// The mob.
        by: i32,
    },
    /// A farmer breaks a grown crop with its drops.
    Harvest {
        /// Crop position.
        pos: [i32; 3],
        /// The farmer.
        by: i32,
    },
    /// A villager rings a bell.
    RingBell {
        /// Bell position.
        pos: [i32; 3],
        /// The villager.
        by: i32,
    },
    /// Two villagers try for a baby.
    VillagerBreed {
        /// Villager whose behaviour ended.
        a: i32,
        /// Its partner.
        b: i32,
        /// Free bed the first one can reach.
        bed: Option<[i32; 3]>,
    },
    /// A villager asks the villagers around it to summon an iron golem.
    SummonGolem {
        /// Villager id.
        villager: i32,
        /// Villagers that must agree.
        needed: u8,
    },
    /// A projectile hit a ghast fireball or wind charge.
    Redirect {
        /// Projectile that was hit.
        target: i32,
        /// Owner of the projectile that hit it.
        owner: Option<i32>,
        /// Uuid of that owner.
        owner_uuid: Option<Uuid>,
        /// True when that owner is a player.
        by_player: bool,
    },
    /// A wither skull hit an entity.
    SkullHit {
        /// Entity hit.
        target: i32,
        /// Skull entity id.
        skull: i32,
        /// Owner of the skull.
        owner: Option<i32>,
        /// True when a player owns the skull.
        by_player: bool,
        /// Skull position.
        pos: Vec3,
    },
    /// A small fireball sets fire in an empty block next to the face it hit.
    Kindle {
        /// Block position.
        pos: [i32; 3],
        /// The fireball.
        by: i32,
    },
    /// Chest work and statues of copper golems and the skeleton horse trap.
    MobWork(crate::mob::copper_golem::MobWork),
    /// Blocks endermen, silverfish, rabbits and foxes change.
    Grief(crate::mob::grief::Grief),
    /// Something animals do to one another or to a player.
    Herd(crate::mob::herd::HerdOp),

    /// A mob turns into another type.
    Convert {
        mob: i32,
        /// Why.
        how: crate::mob::convert::Conversion,
    },
    /// A mob swings at its target.
    Melee {
        /// Attacking mob.
        attacker: i32,
        /// Its target.
        target: i32,
        /// Damage of its attack attribute and any special attack.
        damage: f32,
    },
    /// A mob holds its spear out for another tick.
    Charge {
        /// Charging mob.
        mob: i32,
        /// Ticks it used the spear before this one.
        used: i32,
    },
}

/// Request for a vanilla explosion.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Explosion {
    /// Center.
    pub pos: Vec3,
    /// Radius power.
    pub power: f32,
    /// Sets fires.
    pub fire: bool,
    pub breaks_blocks: bool,
    /// Entity that caused it.
    pub source: Option<i32>,
    /// Entity that blew up when that is not the source.
    pub direct: Option<i32>,
    /// True when a player started it.
    pub by_player: bool,
    /// Damage type registry id.
    pub damage_kind: i32,
    /// What the explosion may do to blocks.
    pub interaction: ExplosionInteraction,
    /// The block that blew up with its state.
    pub block: Option<([i32; 3], u32)>,
}

impl Explosion {
    /// The entity that blew up.
    pub fn direct_source(&self) -> Option<i32> {
        self.direct.or(self.source)
    }
}

/// What an explosion does to blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExplosionInteraction {
    /// Keeps blocks.
    None,
    /// Blocks like beds and anchors.
    Block,
    /// Mobs.
    Mob,
    /// Tnt.
    Tnt,
    /// Only triggers blocks like buttons.
    Trigger,
    /// Breaks blocks and keeps every drop.
    Standard,
}

/// A death with everything the game needs to credit it.
#[derive(Debug, Clone)]
pub struct Kill {
    /// Who died.
    pub victim: i32,
    /// Where it died.
    pub pos: Vec3,
    /// The killing blow.
    pub src: DamageSource,
    /// Who takes the credit.
    pub credit: Option<i32>,
    /// False when the killer keeps the body.
    pub drops: bool,
    /// Death message of a player as a chat packet.
    pub message: Option<Arc<Vec<u8>>>,
}

/// Cause of damage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DamageSource {
    /// Damage type registry id.
    pub kind: i32,
    /// Entity responsible.
    pub attacker: Option<i32>,
    /// Position the hit came from.
    pub source_pos: Option<Vec3>,
    /// True when a player caused it.
    pub by_player: bool,
    /// Bypasses the hurt cooldown.
    pub bypasses_cooldown: bool,
    /// A creative player caused it.
    pub creative: bool,
    /// Entity that dealt it when that is not the attacker.
    pub direct: Option<i32>,
    /// What else is known about the hit.
    pub note: crate::damage_source::HitNote,
}

/// What a villager remembers about somebody.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Deed {
    /// Traded with it.
    Trade,
    /// Hurt it.
    Hurt,
    /// Killed a villager it saw.
    Kill,
}

/// Facts about an entity that takes damage.
#[derive(Debug, Clone, Copy)]
pub struct HurtFacts {
    /// Network id.
    pub id: i32,
    /// Persistent UUID.
    pub uuid: Uuid,
    /// Entity type name.
    pub kind: &'static str,
    /// Feet position.
    pub pos: Vec3,
    /// Health before the hit.
    pub health: f32,
}

/// Hooks the host installs so plugins see damage and deaths of mobs and things.
pub struct HurtHooks {
    /// Runs before damage. Returns the parts to use.
    pub damage: fn(&HurtFacts, &DamageSource, f32, Option<&HitMath>) -> Option<HitParts>,
    /// Runs once when the hit killed the entity.
    pub death: fn(&HurtFacts, &DamageSource),
    /// Runs when a mob dies. Listeners may change what it leaves or save it.
    pub loot: fn(&HurtFacts, &DamageSource, &mut crate::passing::Passing),
    /// Writes who is behind a hit.
    pub source: fn(&DamageSource) -> Vec<u8>,
}

static HURT_HOOKS: std::sync::OnceLock<HurtHooks> = std::sync::OnceLock::new();

/// Installs the hurt hooks. The first call wins.
pub fn set_hurt_hooks(hooks: HurtHooks) {
    let _ = HURT_HOOKS.set(hooks);
}

/// Installed hurt hooks.
pub(crate) fn hurt_hooks() -> Option<&'static HurtHooks> {
    HURT_HOOKS.get()
}

fn damage_type(name: &str) -> i32 {
    magnetite_data::network::registry("minecraft:damage_type")
        .and_then(|r| r.id_of(name))
        .map_or(0, |i| i as i32)
}

fn damage_tag(tag: &str) -> &'static [i32] {
    magnetite_data::network::tags()
        .get("minecraft:damage_type")
        .and_then(|t| t.get(tag))
        .map_or(&[], |v| v.as_slice())
}

impl DamageSource {
    /// True for damage by the thorns of worn armor.
    pub(crate) fn by_thorns(&self) -> bool {
        static T: OnceLock<i32> = OnceLock::new();
        self.kind == *T.get_or_init(|| damage_type("minecraft:thorns"))
    }

    /// A melee hit by a player.
    pub fn player_attack(attacker: i32, pos: Vec3) -> Self {
        static T: OnceLock<i32> = OnceLock::new();
        Self {
            kind: *T.get_or_init(|| damage_type("minecraft:player_attack")),
            attacker: Some(attacker),
            source_pos: Some(pos),
            by_player: true,
            bypasses_cooldown: false,
            creative: false,
            direct: None,
            note: Default::default(),
        }
    }

    /// The kill command.
    pub fn generic_kill() -> Self {
        static T: OnceLock<i32> = OnceLock::new();
        Self {
            kind: *T.get_or_init(|| damage_type("minecraft:generic_kill")),
            attacker: None,
            source_pos: None,
            by_player: false,
            bypasses_cooldown: true,
            creative: false,
            direct: None,
            note: Default::default(),
        }
    }

    /// Landing after a fall.
    pub fn fall() -> Self {
        static T: OnceLock<i32> = OnceLock::new();
        Self {
            kind: *T.get_or_init(|| damage_type("minecraft:fall")),
            attacker: None,
            source_pos: None,
            by_player: false,
            bypasses_cooldown: false,
            creative: false,
            direct: None,
            note: Default::default(),
        }
    }

    /// Falling out of the world.
    pub fn out_of_world() -> Self {
        static T: OnceLock<i32> = OnceLock::new();
        Self {
            kind: *T.get_or_init(|| damage_type("minecraft:out_of_world")),
            attacker: None,
            source_pos: None,
            by_player: false,
            bypasses_cooldown: true,
            creative: false,
            direct: None,
            note: Default::default(),
        }
    }

    /// A hit from a mob.
    pub fn mob_attack(attacker: i32, pos: Vec3) -> Self {
        static T: OnceLock<i32> = OnceLock::new();
        Self {
            kind: *T.get_or_init(|| damage_type("minecraft:mob_attack")),
            attacker: Some(attacker),
            source_pos: Some(pos),
            by_player: false,
            bypasses_cooldown: false,
            creative: false,
            direct: None,
            note: Default::default(),
        }
    }

    /// A projectile hit. A player shooter counts as a player kill.
    pub fn projectile(name: &str, attacker: Option<i32>, by_player: bool, pos: Vec3) -> Self {
        Self {
            kind: damage_type(name),
            attacker,
            source_pos: Some(pos),
            by_player,
            bypasses_cooldown: false,
            creative: false,
            direct: None,
            note: Default::default(),
        }
    }

    /// Explosion damage of a damage type such as minecraft:explosion.
    pub fn explosion(kind: i32, attacker: Option<i32>, by_player: bool, pos: Vec3) -> Self {
        Self {
            kind,
            attacker,
            source_pos: Some(pos),
            by_player,
            bypasses_cooldown: false,
            creative: false,
            direct: None,
            note: Default::default(),
        }
    }

    /// The same source dealt by another entity than its attacker.
    pub fn dealt_by(mut self, direct: i32) -> Self {
        self.direct = Some(direct);
        self
    }

    /// The entity that dealt the damage.
    pub fn direct_entity(&self) -> Option<i32> {
        self.direct.or(self.attacker)
    }

    /// Damage type registry id by name.
    pub fn kind_of(name: &str) -> i32 {
        damage_type(name)
    }

    /// True if the damage type is in a damage type tag.
    pub fn is(&self, tag: &str) -> bool {
        damage_tag(tag).contains(&self.kind)
    }
}

/// Kind specific state.
pub enum Body<P> {
    /// A connected player.
    Player(P),
    /// A dropped item.
    Item(ItemData),
    /// A mob with AI.
    Mob(Box<Mob>),
    /// An experience orb.
    Orb(OrbData),
    /// A projectile, vehicle or other simple entity.
    Thing(Box<Thing>),
    /// A block that is falling.
    Falling(Box<crate::falling::FallingData>),
}

/// One entity of any kind.
pub struct Entity<P> {
    /// Network id.
    pub id: i32,
    /// Entity type.
    pub kind: &'static EntityTypeInfo,
    pub uuid: Uuid,
    /// Feet position.
    pub pos: Vec3,
    /// Position at the start of the tick.
    pub old_pos: Vec3,
    /// How far the last move of this tick wanted to go. Zero for a flight in a line.
    pub wish: Vec3,
    /// Velocity in blocks per tick.
    pub vel: Vec3,
    /// Yaw in degrees.
    pub yaw: f32,
    /// Pitch in degrees.
    pub pitch: f32,
    /// Head yaw in degrees.
    pub head_yaw: f32,
    /// Body yaw in degrees.
    pub body_yaw: f32,
    /// On the ground.
    pub on_ground: bool,
    /// Hit a wall during the last move.
    pub horizontal_collision: bool,
    /// Hit a floor or ceiling during the last move.
    pub vertical_collision: bool,
    /// Block the entity stands on.
    pub support: Option<[i32; 3]>,
    on_ground_no_blocks: bool,
    /// Distance fallen since last on the ground.
    pub fall_distance: f64,
    /// Tick of the last landing and the fall that counted.
    pub landed: (u64, f64),
    /// A spectator or sleeper pushes nobody.
    pub touchless: bool,
    /// Holds on to a ladder or something like it.
    pub climbs: bool,
    /// Touching water.
    pub in_water: bool,
    /// Touching lava.
    pub in_lava: bool,
    /// Water depth above the feet.
    pub water_height: f64,
    /// Lava depth above the feet.
    pub lava_height: f64,
    /// Chunk listing this entity.
    pub chunk: ChunkPos,
    /// Tick of the last simulation step.
    pub last_tick: u64,
    /// Ticks lived.
    pub age: u32,
    /// Server tick when the entity entered the world.
    pub spawn_tick: u64,
    /// Removed and waiting for the commit phase.
    pub removed: bool,
    /// Dead and waiting to respawn.
    pub dead: bool,
    /// Forces a position update to trackers.
    pub needs_sync: bool,
    /// Something put it elsewhere since the last update to trackers.
    pub teleported: bool,
    /// Sends velocity to trackers this tick.
    pub sync_velocity: bool,
    /// Ignores gravity.
    pub no_gravity: bool,
    /// The scale attribute.
    pub scale: f32,
    /// Size at the last tick.
    pub sized: Size,
    /// Synched data.
    pub meta: Meta,
    /// Random source.
    pub rng: Rng,
    /// Type specific data of the add entity packet.
    pub spawn_data: i32,
    /// Slowdown for the next move from blocks like cobwebs.
    pub stuck: Vec3,
    /// Vehicle this entity rides.
    pub vehicle: Option<i32>,
    /// Entities riding this one.
    pub passengers: Vec<i32>,
    /// True when the first passenger is a player.
    pub player_rider: bool,
    /// Ticks before this entity may board again.
    pub boarding_cooldown: u8,
    /// Running mob effects of a mob.
    pub mob_effects: Vec<crate::potion::EffectSpec>,
    /// Entity holding the lead this entity is tied to.
    pub leash: Option<i32>,
    /// Spin from the lead in degrees per tick.
    pub leash_spin: f32,
    /// Saved holder of the lead.
    pub leash_save: Option<LeashSave>,
    /// Ticks spent looking for the saved holder.
    pub leash_wait: u16,
    /// Dimension index.
    pub dim: u8,
    /// Saved fields this server does not model.
    pub nbt_rest: Option<Box<magnetite_nbt::Compound>>,
    /// Paper and Bukkit state a plugin set.
    pub plugin: Option<Box<crate::mob::PluginState>>,
    /// How the entity came into the world.
    pub birth: crate::birth::Birth,
    /// Fire ticks left of an entity that is no mob.
    pub burn: i32,
    /// Age from which a fire that goes out hisses again.
    pub hiss_from: u32,
    /// Walked and flown distances for step and flap events.
    pub walk: crate::gameevent::Walk,
    /// Kind specific state.
    pub body: Body<P>,
}

/// Who holds a saved lead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeashSave {
    /// A player or other entity by uuid.
    Uuid(Uuid),
    /// A leash knot on the fence at a block.
    Knot([i32; 3]),
}

thread_local! {
    static FIXED_SEED: Cell<Option<u64>> = const { Cell::new(None) };
}

/// Gives entities made on this thread the same random numbers on every run. For tests.
pub fn fix_entity_rng(seed: u64) {
    FIXED_SEED.set(Some(seed));
}

/// Seed for a fresh entity random source.
pub fn entity_rng() -> Rng {
    static SEED: AtomicU64 = AtomicU64::new(0);
    if let Some(n) = FIXED_SEED.get() {
        FIXED_SEED.set(Some(n.wrapping_add(1)));
        return Rng::new(n.wrapping_mul(0x9e37_79b9_7f4a_7c15));
    }
    let n = SEED.fetch_add(1, Ordering::Relaxed);
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    Rng::new(t ^ n.wrapping_mul(0x9e37_79b9_7f4a_7c15))
}

/// The player entity type.
pub fn player_type() -> &'static EntityTypeInfo {
    static T: OnceLock<&'static EntityTypeInfo> = OnceLock::new();
    T.get_or_init(|| entities::by_name("minecraft:player").expect("player type"))
}

/// Moves a spawned entity into the game's entity type.
pub fn spawned<P>(e: Entity<Infallible>) -> Entity<P> {
    let Ok(e) = retype::<_, _, Infallible>(e, |never| match never {});
    e
}

/// Moves an entity out of the game's entity type. None for players.
pub fn unspawned<P>(e: Entity<P>) -> Option<Entity<Infallible>> {
    retype(e, Err).ok()
}

// Rebuilds an entity around another player type.
fn retype<P, Q, F>(e: Entity<P>, player: impl FnOnce(P) -> Result<Q, F>) -> Result<Entity<Q>, F> {
    let body = match e.body {
        Body::Player(p) => Body::Player(player(p)?),
        Body::Item(i) => Body::Item(i),
        Body::Mob(m) => Body::Mob(m),
        Body::Orb(o) => Body::Orb(o),
        Body::Thing(t) => Body::Thing(t),
        Body::Falling(f) => Body::Falling(f),
    };
    Ok(Entity {
        id: e.id,
        kind: e.kind,
        uuid: e.uuid,
        pos: e.pos,
        old_pos: e.old_pos,
        wish: e.wish,
        vel: e.vel,
        yaw: e.yaw,
        pitch: e.pitch,
        head_yaw: e.head_yaw,
        body_yaw: e.body_yaw,
        on_ground: e.on_ground,
        horizontal_collision: e.horizontal_collision,
        vertical_collision: e.vertical_collision,
        support: e.support,
        on_ground_no_blocks: e.on_ground_no_blocks,
        fall_distance: e.fall_distance,
        landed: e.landed,
        touchless: e.touchless,
        climbs: e.climbs,
        in_water: e.in_water,
        in_lava: e.in_lava,
        water_height: e.water_height,
        lava_height: e.lava_height,
        chunk: e.chunk,
        last_tick: e.last_tick,
        age: e.age,
        spawn_tick: e.spawn_tick,
        removed: e.removed,
        dead: e.dead,
        needs_sync: e.needs_sync,
        teleported: e.teleported,
        sync_velocity: e.sync_velocity,
        no_gravity: e.no_gravity,
        scale: e.scale,
        sized: e.sized,
        meta: e.meta,
        rng: e.rng,
        spawn_data: e.spawn_data,
        stuck: e.stuck,
        vehicle: e.vehicle,
        passengers: e.passengers,
        player_rider: e.player_rider,
        boarding_cooldown: e.boarding_cooldown,
        mob_effects: e.mob_effects,
        leash: e.leash,
        leash_spin: e.leash_spin,
        leash_save: e.leash_save,
        leash_wait: e.leash_wait,
        dim: e.dim,
        nbt_rest: e.nbt_rest,
        plugin: e.plugin,
        birth: e.birth,
        burn: e.burn,
        hiss_from: e.hiss_from,
        walk: e.walk,
        body,
    })
}

impl<P> Entity<P> {
    /// New entity of a type at a position.
    pub fn new(kind: &'static EntityTypeInfo, id: i32, pos: Vec3, rng: Rng, body: Body<P>) -> Self {
        Self {
            id,
            kind,
            uuid: Uuid::new_v4(),
            pos,
            old_pos: pos,
            wish: Vec3::ZERO,
            vel: Vec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            head_yaw: 0.0,
            body_yaw: 0.0,
            on_ground: false,
            horizontal_collision: false,
            vertical_collision: false,
            support: None,
            on_ground_no_blocks: false,
            fall_distance: 0.0,
            landed: (0, 0.0),
            touchless: false,
            climbs: false,
            in_water: false,
            in_lava: false,
            water_height: 0.0,
            lava_height: 0.0,
            chunk: ChunkPos::of_block(pos.x, pos.z),
            last_tick: 0,
            age: 0,
            spawn_tick: 0,
            removed: false,
            dead: false,
            needs_sync: false,
            teleported: false,
            sync_velocity: false,
            no_gravity: false,
            scale: 1.0,
            sized: Size::default(),
            meta: Meta::default(),
            rng,
            spawn_data: 0,
            stuck: Vec3::ZERO,
            vehicle: None,
            passengers: Vec::new(),
            player_rider: false,
            boarding_cooldown: 0,
            mob_effects: Vec::new(),
            leash: None,
            leash_spin: 0.0,
            leash_save: None,
            leash_wait: 0,
            dim: 0,
            nbt_rest: None,
            plugin: None,
            birth: Default::default(),
            burn: 0,
            hiss_from: 0,
            walk: Default::default(),
            body,
        }
    }

    /// True for players.
    pub fn is_player(&self) -> bool {
        matches!(self.body, Body::Player(_))
    }

    /// Player data.
    pub fn player(&self) -> Option<&P> {
        match &self.body {
            Body::Player(p) => Some(p),
            _ => None,
        }
    }

    /// Mutable player data.
    pub fn player_mut(&mut self) -> Option<&mut P> {
        match &mut self.body {
            Body::Player(p) => Some(p),
            _ => None,
        }
    }

    /// Ticks lived with the time before the last load.
    pub fn lived(&self) -> i32 {
        self.birth.lived.wrapping_add(self.age as i32)
    }

    /// Sets the ticks lived.
    pub fn set_lived(&mut self, ticks: i32) {
        self.birth.lived = ticks.wrapping_sub(self.age as i32);
    }

    /// True unless dead.
    pub fn is_alive(&self) -> bool {
        !self.removed
            && !self.dead
            && match &self.body {
                Body::Mob(m) => !m.is_dead_or_dying(),
                _ => true,
            }
    }

    /// Bounding box at the size the entity has now.
    pub fn bbox(&self) -> Aabb {
        self.size().at(self.pos)
    }

    /// Eye height above the feet.
    pub fn eye_height(&self) -> f64 {
        f64::from(self.size().eye)
    }

    /// Chunk of the current position.
    pub fn chunk_of_pos(&self) -> ChunkPos {
        ChunkPos::of_block(self.pos.x, self.pos.z)
    }

    /// Ticks since the entity entered the world.
    pub fn tracked_ticks(&self, now: u64) -> u64 {
        now.saturating_sub(self.spawn_tick)
    }

    /// State other threads may read.
    pub fn pub_state(&self) -> PubState {
        PubState {
            size: self.size(),
            x: self.pos.x,
            y: self.pos.y,
            z: self.pos.z,
            yaw: self.yaw,
            pitch: self.pitch,
            head_yaw: self.head_yaw,
            on_ground: self.on_ground,
            chunk_x: self.chunk.x,
            chunk_z: self.chunk.z,
            vx: self.vel.x,
            vy: self.vel.y,
            vz: self.vel.z,
            kind: self.kind.id,
            dim: self.dim,
            alive: self.is_alive(),
            contact: self.contact(),
        }
    }

    /// Block position below that sets friction and speed.
    pub fn on_pos(&self, offset: f32) -> [i32; 3] {
        let y = mth::floor(self.pos.y - offset as f64);
        match self.support {
            Some(s) if offset > 1.0e-5 => [s[0], y, s[2]],
            Some(s) => s,
            None => [mth::floor(self.pos.x), y, mth::floor(self.pos.z)],
        }
    }

    pub(crate) fn block_pos(&self) -> [i32; 3] {
        [
            mth::floor(self.pos.x),
            mth::floor(self.pos.y),
            mth::floor(self.pos.z),
        ]
    }

    /// Speed factor of the block inside or below.
    pub fn block_speed_factor(&self, view: &impl BlockView) -> f32 {
        let factor = self.ground_speed(view);
        if factor == 1.0 {
            return factor;
        }
        let ease = self.mob_attribute("movement_efficiency");
        factor + ease.map_or(0.0, |(_, v)| v as f32) * (1.0 - factor)
    }

    // Speed factor of the block inside or below on its own.
    fn ground_speed(&self, view: &impl BlockView) -> f32 {
        let p = self.block_pos();
        let here = view.block(p[0], p[1], p[2]);
        let f = blocks::movement(here).speed_factor;
        let water = blocks::block_of_state(here)
            .is_some_and(|b| matches!(b.name, "minecraft:water" | "minecraft:bubble_column"));
        if water || f != 1.0 {
            return f;
        }
        let b = self.on_pos(0.500001);
        blocks::movement(view.block(b[0], b[1], b[2])).speed_factor
    }

    /// Jump factor of the block inside or below.
    pub fn block_jump_factor(&self, view: &impl BlockView) -> f32 {
        let p = self.block_pos();
        let here = blocks::movement(view.block(p[0], p[1], p[2])).jump_factor;
        if here != 1.0 {
            return here;
        }
        let b = self.on_pos(0.500001);
        blocks::movement(view.block(b[0], b[1], b[2])).jump_factor
    }

    pub(crate) fn check_supporting_block(
        &mut self,
        view: &impl BlockView,
        on_ground: bool,
        movement: Option<Vec3>,
    ) {
        if !on_ground {
            self.on_ground_no_blocks = false;
            self.support = None;
            return;
        }
        let b = self.bbox();
        let area = Aabb::new(
            Vec3::new(b.min.x, b.min.y - 1.0e-6, b.min.z),
            Vec3::new(b.max.x, b.min.y, b.max.z),
        );
        let shaper = self.shaper();
        let mut found = physics::supporting_block(view, &area, self.pos, &shaper);
        if found.is_some() || self.on_ground_no_blocks {
            self.support = found;
        } else if let Some(m) = movement {
            found = physics::supporting_block(
                view,
                &area.move_by(Vec3::new(-m.x, 0.0, -m.z)),
                self.pos,
                &shaper,
            );
            self.support = found;
        }
        self.on_ground_no_blocks = found.is_none();
    }

    /// Collision context of the entity. Player boots are up to the caller.
    pub fn shaper(&self) -> Shaper {
        static BOOTS: OnceLock<i32> = OnceLock::new();
        let boots = *BOOTS.get_or_init(|| {
            magnetite_data::registries::ITEM
                .id("leather_boots")
                .map_or(-1, |i| i as i32)
        });
        let feet = match &self.body {
            Body::Mob(m) => m.x.equip.slots.get(crate::mob::equip::FEET).map(|s| s.item),
            _ => self.stand_feet().map(|s| s.item),
        };
        Shaper {
            entity: true,
            kind: self.kind.id,
            bottom: self.pos.y,
            descending: self.shared_flag(1),
            placement: false,
            fall_distance: self.fall_distance,
            boots: feet == Some(boots),
            falling_block: matches!(self.body, Body::Falling(_)),
            lava_walker: self.kind.name == "minecraft:strider",
            id: self.id,
            vehicle: self.vehicle,
            vessel: matches!(self.ext(), Some(Ext::Boat(_) | Ext::Cart(_))),
        }
    }

    // Tells plugins about the block a move ran into.
    fn bump_block(&self, view: &impl BlockView, wanted: Vec3, moved: Vec3) {
        let (dx, dz) = if wanted.x != moved.x {
            (if wanted.x > moved.x { 1 } else { -1 }, 0)
        } else {
            (0, if wanted.z > moved.z { 1 } else { -1 })
        };
        let at = [
            mth::floor(self.pos.x) + dx,
            mth::floor(self.pos.y),
            mth::floor(self.pos.z) + dz,
        ];
        if !blocks::is_air_state(view.block(at[0], at[1], at[2])) {
            crate::work_hooks::vehicle_block(self, at, wanted);
        }
    }

    /// Moves with collision.
    pub fn move_self(
        &mut self,
        view: &impl BlockView,
        delta: Vec3,
        step_height: f32,
        living: bool,
    ) -> (MoveResult, f64) {
        if self.passes_blocks() {
            return self.drift(delta);
        }
        let mut delta = delta;
        if self.stuck.length_sqr() > 1.0e-7 {
            delta = delta.multiply(self.stuck.x, self.stuck.y, self.stuck.z);
            self.stuck = Vec3::ZERO;
            self.vel = Vec3::ZERO;
        }
        let delta = limited(delta);
        let shaper = self.shaper();
        let movement = physics::move_box_for(
            view,
            self.bbox(),
            delta,
            self.on_ground,
            step_height,
            &shaper,
        );
        let len = movement.length_sqr();
        if len > 1.0e-7 || delta.length_sqr() - len < 1.0e-7 {
            self.pos = self.pos + movement;
            self.wish = delta;
        }
        let x_col = !mth::equal(delta.x, movement.x);
        let z_col = !mth::equal(delta.z, movement.z);
        self.horizontal_collision = x_col || z_col;
        if self.horizontal_collision && crate::work_hooks::vehicle_block_listening() {
            self.bump_block(view, delta, movement);
        }
        let moved_vertically = delta.y.abs() > 0.0;
        // The server owns non player entities.
        self.vertical_collision = delta.y != movement.y;
        let below = self.vertical_collision && delta.y < 0.0;
        self.on_ground = below;
        self.check_supporting_block(view, below, Some(movement));
        let effect_pos = self.on_pos(0.2);
        let effect_state = view.block(effect_pos[0], effect_pos[1], effect_pos[2]);
        // Fall distance.
        let mut landed = 0.0;
        if !self.in_water && movement.y < 0.0 {
            self.fall_distance -= movement.y;
        }
        if self.in_lava {
            self.fall_distance *= 0.5;
        }
        if self.on_ground {
            landed = self.fall_distance;
            self.fall_distance = 0.0;
        }
        if moved_vertically && self.vertical_collision || self.horizontal_collision {
            self.restitute(effect_state, x_col, z_col, movement, living, below);
        }
        let f = self.block_speed_factor(view) as f64;
        self.vel = self.vel.multiply(f, 1.0, f);
        (MoveResult { movement }, landed)
    }

    /// Asks plugins about a fall that ended. Returns the fall that counts.
    pub fn count_landing(&mut self, fall: f64, tick: u64) -> f64 {
        if fall <= 0.0 {
            return 0.0;
        }
        let fall = crate::body_hooks::land(self, self.on_pos(0.2), fall);
        self.landed = (tick, fall);
        fall
    }

    /// Gravity per tick.
    pub fn gravity(&self) -> f64 {
        if self.no_gravity {
            return 0.0;
        }
        match &self.body {
            Body::Item(_) => 0.04,
            Body::Orb(_) => 0.03,
            Body::Mob(m) => m.gravity,
            Body::Thing(t) => t.gravity(),
            Body::Falling(_) => 0.04,
            Body::Player(_) => 0.08,
        }
    }

    // Bounce or stop after hitting blocks.
    fn restitute(
        &mut self,
        state: u32,
        x_col: bool,
        z_col: bool,
        movement: Vec3,
        living: bool,
        below: bool,
    ) {
        let still = self.shared_flag(1);
        let mut restitution = if still { 0.0 } else { self.entity_bounciness() };
        let mut bounced = restitution > 0.0 && (x_col || z_col);
        let cur = self.vel;
        let mut after = cur;
        if x_col {
            after.x = -cur.x * restitution;
        }
        if z_col {
            after.z = -cur.z * restitution;
        }
        if self.vertical_collision {
            if below {
                let gravity = self.gravity();
                let mut bounce = blocks::movement(state).bounce as f64;
                if !living {
                    bounce *= 0.8f32 as f64;
                }
                let soft = -cur.y <= gravity || still;
                restitution = if soft || in_block_tag(state, "minecraft:suppresses_bounce") {
                    0.0
                } else {
                    restitution.max(bounce)
                };
            }
            let (comp, drag) = if restitution > 0.0 {
                bounced = true;
                let portion = movement.y / cur.y;
                let drag = self.mob_air_drag() as f64;
                (portion * self.gravity(), 1.0 + portion * (drag - 1.0))
            } else {
                (0.0, 1.0)
            };
            after.y = (comp - cur.y) * drag * restitution;
        }
        self.walk.bounced |= bounced;
        self.needs_sync |= bounced;
        self.vel = after;
    }

    /// Refreshes water and lava contact.
    pub fn update_fluids(&mut self, view: &impl BlockView) {
        self.read_fluids(view, &self.bbox().deflate(0.001));
    }

    // Finds the fluids a box of the entity touches.
    pub(crate) fn read_fluids(&mut self, view: &impl BlockView, area: &Aabb) {
        let feet = self.bbox().min.y;
        match physics::fluid_height(view, area, feet, Fluid::Water) {
            Some(h) => {
                self.in_water = true;
                self.water_height = h;
                self.fall_distance = 0.0;
            }
            None => {
                self.in_water = false;
                self.water_height = 0.0;
            }
        }
        match physics::fluid_height(view, area, feet, Fluid::Lava) {
            Some(h) => {
                self.in_lava = true;
                self.lava_height = h;
            }
            None => {
                self.in_lava = false;
                self.lava_height = 0.0;
            }
        }
    }

    /// The lava block the entity touches.
    pub fn lava_contact(&self, view: &impl BlockView) -> [i32; 3] {
        let b = self.bbox();
        let lo = [b.min.x, b.min.y, b.min.z].map(|v| mth::floor(v + 0.001));
        let hi = [b.max.x, b.max.y, b.max.z].map(|v| mth::floor(v - 0.001));
        for y in lo[1]..=hi[1] {
            for x in lo[0]..=hi[0] {
                for z in lo[2]..=hi[2] {
                    if blocks::fluid(view.block(x, y, z)) == Fluid::Lava {
                        return [x, y, z];
                    }
                }
            }
        }
        self.block_pos()
    }

    /// Adds gravity to the velocity.
    pub fn apply_gravity(&mut self) {
        let g = self.gravity();
        if g != 0.0 {
            self.vel.y -= g;
        }
    }

    /// True if the box overlaps no block, no solid entity and not the world border.
    pub fn no_collision(&self, view: &impl BlockView, area: &Aabb) -> bool {
        let out = |b: crate::edge::Edges| b.stops(self.pos.x, self.pos.z, area);
        if view.border().is_some_and(out) {
            return false;
        }
        let shaper = self.shaper();
        let mut others = Vec::new();
        view.solids(area, &shaper, &mut others);
        others.is_empty() && physics::collect_boxes_for(view, area, &shaper).is_empty()
    }

    /// Fraction along a segment where it first hits a block as this entity sees it.
    pub fn clip(&self, view: &impl BlockView, from: Vec3, to: Vec3) -> Option<f64> {
        physics::clip_blocks_for(view, from, to, &self.shaper())
    }

    /// Pushes out of a block the entity is stuck in.
    pub fn move_towards_closest_space(&mut self, view: &impl BlockView, x: f64, y: f64, z: f64) {
        let p = [mth::floor(x), mth::floor(y), mth::floor(z)];
        let d = Vec3::new(x - p[0] as f64, y - p[1] as f64, z - p[2] as f64);
        let mut best = (crate::math::Axis::Y, 1.0f64, f64::MAX);
        let dirs = [
            ([0, 0, -1], crate::math::Axis::Z, -1.0),
            ([0, 0, 1], crate::math::Axis::Z, 1.0),
            ([-1, 0, 0], crate::math::Axis::X, -1.0),
            ([1, 0, 0], crate::math::Axis::X, 1.0),
            ([0, 1, 0], crate::math::Axis::Y, 1.0),
        ];
        for (o, axis, step) in dirs {
            let s = view.block(p[0] + o[0], p[1] + o[1], p[2] + o[2]);
            let full = blocks::collision_boxes(s) == [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]];
            if !full {
                let v = d.axis(axis);
                let oriented = if step > 0.0 { 1.0 - v } else { v };
                if oriented < best.2 {
                    best = (axis, step, oriented);
                }
            }
        }
        let speed = (self.rng.next_float() * 0.2 + 0.1) as f64;
        let m = self.vel * 0.75;
        self.vel = m.with_axis(best.0, best.1 * speed);
    }
}
