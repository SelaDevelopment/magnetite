// The villager brain, its memories, sensors, schedule and points of interest, like vanilla Villager.

use crate::entity::{Effect, Entity, GameOp, Level};
use crate::math::{Rng, Vec3, mth};
use magnetite_data::entity_data::{entity as base, living_entity, villager};
use magnetite_data::registries::{ITEM, VILLAGER_PROFESSION};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{BlockPos, ItemStack, MetaValue};
use std::sync::OnceLock;

/// Memory slot of the claimed bed.
pub const HOME: u8 = 0;
/// Memory slot of the claimed workstation.
pub const JOB_SITE: u8 = 1;
/// Memory slot of a workstation the villager walks to before it claims it.
pub const POTENTIAL_JOB_SITE: u8 = 2;
/// Memory slot of the bell the villager meets at.
pub const MEETING_POINT: u8 = 3;

const POI_KEYS: [&str; 4] = [
    "minecraft:home",
    "minecraft:job_site",
    "minecraft:potential_job_site",
    "minecraft:meeting_point",
];

/// Walk speed modifier of villager behaviours.
pub(crate) const SPEED: f32 = 0.5;
const SLEEP_POSE: i32 = 2;
const STANDING: i32 = 0;
const GOLEM_MEMORY: i64 = 599;
/// Search radius of points of interest.
pub(crate) const SCAN_RANGE: i32 = 48;
/// Longest path a villager plans, like setRequiredPathLength.
pub(crate) const PATH_RANGE: f64 = 48.0;

// Sensors in vanilla order with their scan rates.
pub(crate) const S_LIVING: usize = 0;
pub(crate) const S_ITEMS: usize = 1;
pub(crate) const S_BED: usize = 2;
pub(crate) const S_HURT: usize = 3;
pub(crate) const S_HOSTILES: usize = 4;
pub(crate) const S_BABIES: usize = 5;
pub(crate) const S_SECONDARY: usize = 6;
pub(crate) const S_GOLEM: usize = 7;
pub(crate) const S_PLAYERS: usize = 8;
pub(crate) const RATES: [i32; 9] = [20, 20, 20, 20, 20, 20, 40, 200, 20];

/// Activities of the schedule and the brain, like vanilla Activity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activity {
    /// Wandering and chatting.
    Idle,
    /// At the workstation.
    Work,
    /// Babies playing.
    Play,
    /// Going to bed and sleeping.
    Rest,
    /// Gathering at the bell.
    Meet,
    /// Fleeing danger.
    Panic,
    /// A raid is coming.
    PreRaid,
    /// A raid is on.
    Raid,
    /// Hiding after the bell rang.
    Hide,
}

impl Activity {
    fn from_id(id: &str) -> Option<Self> {
        Some(match id.strip_prefix("minecraft:").unwrap_or(id) {
            "idle" => Self::Idle,
            "work" => Self::Work,
            "play" => Self::Play,
            "rest" => Self::Rest,
            "meet" => Self::Meet,
            "panic" => Self::Panic,
            "pre_raid" => Self::PreRaid,
            "raid" => Self::Raid,
            "hide" => Self::Hide,
            _ => return None,
        })
    }
}

/// A remembered block in a dimension, like vanilla GlobalPos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlobalPos {
    /// Dimension index, zero overworld, one nether, two end.
    pub dim: u8,
    /// Block position.
    pub pos: [i32; 3],
}

const DIMS: [&str; 3] = [
    "minecraft:overworld",
    "minecraft:the_nether",
    "minecraft:the_end",
];

/// A position a behaviour follows, a block, a point or an entity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Track {
    Block([i32; 3]),
    Point(Vec3),
    Mob(i32),
}

/// Where a villager walks, like vanilla WalkTarget.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Walk {
    pub to: Track,
    pub speed: f32,
    pub close: i32,
}

/// A brain change one villager asks of another in the commit phase.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Note {
    /// Take over a workstation another villager yields.
    PotentialJob([i32; 3]),
    /// Lose the workstation to a competitor with more experience.
    LoseJobSite,
    /// Walk to and look at another villager.
    Meet(i32),
    /// The bell rang at a game time.
    Bell(i64),
    /// An iron golem was just summoned nearby.
    GolemSeen,
}

/// What other villagers may read of a villager brain.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VillagerFacts {
    /// Profession without the namespace.
    pub profession: &'static str,
    /// Trading experience.
    pub xp: i32,
    /// Claimed workstation.
    pub job_site: Option<[i32; 3]>,
    /// Workstation it walks to.
    pub potential_job_site: Option<[i32; 3]>,
    /// Villager or player it interacts with.
    pub interaction: Option<i32>,
    /// Fed enough and grown, like vanilla canBreed.
    pub can_breed: bool,
    /// Has less than twelve food points.
    pub wants_more_food: bool,
    /// Still a baby.
    pub baby: bool,
    /// Asleep in a bed.
    pub sleeping: bool,
    /// Path node it leaves and the one it walks to.
    pub moving: Option<([i32; 3], [i32; 3])>,
}

/// An entity a sensor saw.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Seen {
    pub id: i32,
    pub kind: u32,
    pub pos: Vec3,
    pub visible: bool,
    pub adult: bool,
}

// Retry delay of a point that could not be reached, like AcquirePoi JitteredLinearRetry.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Retry {
    pub pos: [i32; 3],
    pub previous: i64,
    pub next: i64,
    delay: i32,
}

impl Retry {
    pub(crate) fn new(pos: [i32; 3], rng: &mut Rng, now: i64) -> Self {
        let mut r = Retry {
            pos,
            previous: 0,
            next: 0,
            delay: 0,
        };
        r.mark(rng, now);
        r
    }

    pub(crate) fn mark(&mut self, rng: &mut Rng, now: i64) {
        self.previous = now;
        self.delay = (self.delay + rng.next_int(40) + 40).min(400);
        self.next = now + self.delay as i64;
    }
}

// State of one AcquirePoi behaviour.
#[derive(Debug, Clone, Default)]
pub(crate) struct Acquire {
    pub next_start: i64,
    pub retries: Vec<Retry>,
}

// MoveToTargetSink state.
#[derive(Debug, Clone, Default)]
pub(crate) struct Sink {
    pub running: bool,
    pub cooldown: i32,
    pub last_target: Option<[i32; 3]>,
    pub end: i64,
}

/// Child behaviours of the activity run one groups that last more than one tick.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Child {
    Nothing,
    WorkAtPoi,
    Harvest {
        target: Option<[i32; 3]>,
        spots: Vec<[i32; 3]>,
        worked: i32,
    },
    Bonemeal {
        target: Option<[i32; 3]>,
        next: i64,
        worked: i32,
    },
    JumpOnBed {
        bed: [i32; 3],
        reach_left: i32,
        jumps: i32,
        cooldown: i32,
    },
}

/// State of a villager brain.
#[derive(Debug, Clone)]
pub struct VillagerBrain {
    /// Claimed points of interest by memory slot.
    pub pois: [Option<GlobalPos>; 4],
    /// Game time it last fell asleep.
    pub last_slept: Option<i64>,
    /// Game time it last woke up.
    pub last_woken: Option<i64>,
    /// Game time it last worked at its workstation.
    pub last_worked: Option<i64>,
    /// Ticks left of the memory that an iron golem is near.
    pub golem_seen: i64,
    /// Food points eaten toward breeding.
    pub food: i32,
    /// The eight inventory slots.
    pub inventory: Vec<ItemStack>,
    /// Game time of the last restock.
    pub last_restock: i64,
    /// Restocks since the day began.
    pub restocks_today: i32,
    /// Bed it sleeps in.
    pub sleeping: Option<[i32; 3]>,
    /// Game time the bell was heard.
    pub heard_bell: Option<i64>,
    pub(crate) wake: bool,
    pub(crate) doors: Vec<[i32; 3]>,
    pub(crate) door_check: (Option<[i32; 3]>, i32),
    pub(crate) last_restock_day: i64,
    pub(crate) activity: Activity,
    pub(crate) default_activity: Activity,
    pub(crate) last_schedule: i64,
    pub(crate) baby: bool,
    pub(crate) timers: [i32; 9],
    pub(crate) near: Vec<Seen>,
    pub(crate) hostile: Option<(i32, Vec3)>,
    pub(crate) hurt: bool,
    pub(crate) hurt_by: Option<i32>,
    pub(crate) babies: Vec<i32>,
    pub(crate) nearest_bed: Option<[i32; 3]>,
    pub(crate) secondary: Vec<[i32; 3]>,
    pub(crate) wanted_item: Option<(i32, Vec3)>,
    pub(crate) walk: Option<Walk>,
    pub(crate) look: Option<Track>,
    pub(crate) interaction: Option<i32>,
    pub(crate) breed: Option<i32>,
    pub(crate) cant_reach_since: Option<i64>,
    pub(crate) hiding: Option<[i32; 3]>,
    pub(crate) sink: Sink,
    pub(crate) look_end: i64,
    pub(crate) panicking: bool,
    pub(crate) panic_end: i64,
    pub(crate) acquire: [Acquire; 3],
    pub(crate) go_job_end: Option<i64>,
    pub(crate) look_busy: i64,
    pub(crate) child: Option<(Child, i64)>,
    pub(crate) work_last_check: i64,
    pub(crate) harvest_next: i64,
    pub(crate) bonemeal_last: u32,
    pub(crate) strolls: [i64; 4],
    pub(crate) sleep_running: bool,
    pub(crate) sleep_next: i64,
    pub(crate) home_search: (i64, Vec<([i32; 3], i64)>),
    pub(crate) bed_search: (i64, Vec<([i32; 3], i64)>),
    pub(crate) trade: Option<(Vec<i32>, i64)>,
    pub(crate) love: Option<(i64, i64)>,
    pub(crate) hidden_ticks: i32,
    pub(crate) trade_follow: bool,
    pub(crate) nearest_player: Option<i32>,
    pub(crate) gifts: [super::brain_hero::Gift; 3],
    pub(crate) shows: [Option<super::brain_show::ShowTrades>; 3],
    pub(crate) celebrate: Option<super::brain_hero::Celebration>,
    // Stands in for the level random when the world keeps none, and shuffles lists.
    pub(crate) level_rng: Rng,
}

impl VillagerBrain {
    /// Name of the activity it does now, as the vanilla activity registry calls it.
    pub fn debug_activity(&self) -> &'static str {
        match self.activity {
            Activity::Idle => "idle",
            Activity::Work => "work",
            Activity::Play => "play",
            Activity::Rest => "rest",
            Activity::Meet => "meet",
            Activity::Panic => "panic",
            Activity::PreRaid => "pre_raid",
            Activity::Raid => "raid",
            Activity::Hide => "hide",
        }
    }

    /// A fresh brain with randomly delayed sensors.
    pub fn new(rng: &mut Rng) -> Self {
        let mut level_rng = crate::entity::entity_rng();
        let mut timers = [0; 9];
        for (t, r) in timers.iter_mut().zip(RATES).take(S_PLAYERS) {
            *t = rng.next_int(r);
        }
        timers[S_PLAYERS] = level_rng.next_int(RATES[S_PLAYERS]);
        Self {
            pois: [None; 4],
            last_slept: None,
            last_woken: None,
            last_worked: None,
            golem_seen: 0,
            food: 0,
            inventory: vec![ItemStack::empty(); 8],
            last_restock: 0,
            restocks_today: 0,
            sleeping: None,
            heard_bell: None,
            wake: false,
            doors: Vec::new(),
            door_check: (None, 0),
            last_restock_day: 0,
            activity: Activity::Idle,
            default_activity: Activity::Idle,
            last_schedule: i64::MIN / 2,
            baby: false,
            timers,
            near: Vec::new(),
            hostile: None,
            hurt: false,
            hurt_by: None,
            babies: Vec::new(),
            nearest_bed: None,
            secondary: Vec::new(),
            wanted_item: None,
            walk: None,
            look: None,
            interaction: None,
            breed: None,
            cant_reach_since: None,
            hiding: None,
            sink: Sink::default(),
            look_end: 0,
            panicking: false,
            panic_end: 0,
            acquire: Default::default(),
            go_job_end: None,
            look_busy: 0,
            child: None,
            work_last_check: 0,
            harvest_next: 0,
            bonemeal_last: 0,
            strolls: [0; 4],
            sleep_running: false,
            sleep_next: 0,
            home_search: (0, Vec::new()),
            bed_search: (0, Vec::new()),
            trade: None,
            love: None,
            hidden_ticks: 0,
            trade_follow: false,
            nearest_player: None,
            gifts: Default::default(),
            shows: Default::default(),
            celebrate: None,
            level_rng,
        }
    }

    /// The claimed point of a memory slot in a dimension.
    pub fn poi(&self, slot: u8, dim: u8) -> Option<[i32; 3]> {
        self.pois[slot as usize]
            .filter(|g| g.dim == dim)
            .map(|g| g.pos)
    }

    pub(crate) fn set_walk(&mut self, to: Track, speed: f32, close: i32) {
        self.walk = Some(Walk { to, speed, close });
    }

    pub(crate) fn walk_and_look(&mut self, to: Track, speed: f32, close: i32) {
        self.look = Some(to);
        self.set_walk(to, speed, close);
    }

    /// True while the activity has no requirement or meets it, like activityRequirementsAreMet.
    fn requirements(&self, a: Activity, dim: u8) -> bool {
        match a {
            Activity::Work => !self.baby && self.poi(JOB_SITE, dim).is_some(),
            Activity::Meet => self.pois[3].is_some(),
            Activity::Play => self.baby,
            _ => true,
        }
    }

    /// Switches to an activity when its requirements hold, else to the default one.
    pub(crate) fn set_activity(&mut self, a: Activity, dim: u8) {
        let a = if self.requirements(a, dim) {
            a
        } else {
            self.default_activity
        };
        self.activity = a;
    }

    /// Schedule check at most once a second, like updateActivityFromSchedule.
    pub(crate) fn update_schedule(&mut self, day_time: i64, now: i64, dim: u8) {
        if now - self.last_schedule > 20 {
            self.last_schedule = now;
            let wanted = scheduled(day_time, self.baby);
            if self.activity != wanted {
                self.set_activity(wanted, dim);
            }
        }
    }

    /// Food points in the inventory, like countFoodPointsInInventory.
    pub fn food_points(&self) -> i32 {
        self.inventory
            .iter()
            .filter(|s| !s.is_empty())
            .map(|s| s.count * villager_food(s))
            .sum()
    }

    /// Count of an item in the inventory.
    pub(crate) fn count(&self, item: i32) -> i32 {
        self.inventory
            .iter()
            .filter(|s| s.item == item && !s.is_empty())
            .map(|s| s.count)
            .sum()
    }

    /// True when a stack fits somewhere, like SimpleContainer canAddItem.
    pub fn can_add(&self, stack: &ItemStack) -> bool {
        self.inventory.iter().any(|s| {
            s.is_empty()
                || s.item == stack.item
                    && s.components == stack.components
                    && s.count < magnetite_data::items::max_stack_size(s.item)
        })
    }

    /// Adds a stack and returns what did not fit, like SimpleContainer addItem.
    pub fn add_item(&mut self, mut stack: ItemStack) -> ItemStack {
        let max = magnetite_data::items::max_stack_size(stack.item);
        for s in self.inventory.iter_mut() {
            if stack.count <= 0 {
                break;
            }
            if !s.is_empty() && s.item == stack.item && s.components == stack.components {
                let n = (max - s.count).min(stack.count).max(0);
                s.count += n;
                stack.count -= n;
            }
        }
        for s in self.inventory.iter_mut() {
            if stack.count <= 0 {
                break;
            }
            if s.is_empty() {
                *s = stack.clone();
                stack.count = 0;
            }
        }
        if stack.count <= 0 {
            ItemStack::empty()
        } else {
            stack
        }
    }

    /// Removes up to a count of an item, like removeItemType.
    pub(crate) fn remove_item(&mut self, item: i32, mut n: i32) {
        for s in self.inventory.iter_mut() {
            if n <= 0 {
                break;
            }
            if s.item == item && !s.is_empty() {
                let k = s.count.min(n);
                s.count -= k;
                n -= k;
                if s.count <= 0 {
                    *s = ItemStack::empty();
                }
            }
        }
    }

    /// Eats food items until twelve points, then uses twelve, like eatAndDigestFood.
    pub fn eat_and_digest(&mut self) {
        if self.food < 12 {
            'slots: for s in self.inventory.iter_mut() {
                let points = villager_food(s);
                if s.is_empty() || points <= 0 {
                    continue;
                }
                let mut used = 0;
                while used < s.count {
                    self.food += points;
                    used += 1;
                    if self.food >= 12 {
                        s.count -= used;
                        if s.count <= 0 {
                            *s = ItemStack::empty();
                        }
                        break 'slots;
                    }
                }
                *s = ItemStack::empty();
            }
        }
        self.food -= 12;
    }
}

/// Food points of a villager food stack item, zero for other items.
pub fn villager_food(stack: &ItemStack) -> i32 {
    if stack.is_empty() {
        return 0;
    }
    if let Some(magnetite_protocol::types::ComponentValue::VarInt(n)) =
        crate::item_info::patched(stack, "villager_food")
    {
        return *n;
    }
    crate::item_info::default_component(stack, "villager_food")
        .and_then(|v| v.get("nutrition"))
        .and_then(|v| v.as_i64())
        .unwrap_or(0) as i32
}

fn item_tag(item: i32, tag: &str) -> bool {
    magnetite_data::network::tags()
        .get("minecraft:item")
        .and_then(|t| t.get(tag))
        .is_some_and(|ids| ids.contains(&item))
}

/// Item registry id by plain name.
pub(crate) fn item_id(name: &str) -> i32 {
    ITEM.id(name).map_or(-1, |i| i as i32)
}

/// True for plantable seeds, like the villager_plantable_seeds tag.
pub(crate) fn is_seed(item: i32) -> bool {
    item_tag(item, "minecraft:villager_plantable_seeds")
}

/// Activity of the villager schedule at a day time, read from the vanilla timeline.
pub fn scheduled(day_time: i64, baby: bool) -> Activity {
    static KEYS: OnceLock<[Vec<(i64, Activity)>; 2]> = OnceLock::new();
    let keys = KEYS.get_or_init(|| {
        let json =
            magnetite_data::files::data_json("timeline/villager_schedule.json").unwrap_or_default();
        let read = |track: &str| -> Vec<(i64, Activity)> {
            json["tracks"][track]["keyframes"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|k| {
                            Some((
                                k["ticks"].as_i64()?,
                                Activity::from_id(k["value"].as_str()?)?,
                            ))
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        [
            read("minecraft:gameplay/villager_activity"),
            read("minecraft:gameplay/baby_villager_activity"),
        ]
    });
    let list = &keys[usize::from(baby)];
    let t = day_time.rem_euclid(24000);
    // Before the first keyframe the last one of the day still holds.
    list.iter()
        .rev()
        .find(|(k, _)| *k <= t)
        .or(list.last())
        .map_or(Activity::Idle, |(_, a)| *a)
}

fn acquirable_tag() -> &'static [String] {
    static T: OnceLock<Vec<String>> = OnceLock::new();
    T.get_or_init(|| {
        magnetite_data::files::data_json("tags/point_of_interest_type/acquirable_job_site.json")
            .and_then(|j| j["values"].as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect()
    })
}

/// True when a profession holds a workstation of a point of interest type.
pub fn holds_job(profession: &str, poi: &str) -> bool {
    !matches!(profession, "none" | "nitwit" | "")
        && poi.strip_prefix("minecraft:").unwrap_or(poi) == profession
}

/// True when a villager of a profession may claim a point of interest type.
pub fn can_acquire(profession: &str, poi: &str) -> bool {
    match profession {
        "none" | "" => acquirable_tag().iter().any(|t| t == poi),
        "nitwit" => false,
        p => holds_job(p, poi),
    }
}

/// Profession that holds a workstation type, like the first profession matching heldJobSite.
pub fn profession_for(poi: &str) -> Option<&'static str> {
    (0..VILLAGER_PROFESSION.len() as u32)
        .filter_map(|i| VILLAGER_PROFESSION.name(i))
        .map(|n| n.strip_prefix("minecraft:").unwrap_or(n))
        .find(|p| holds_job(p, poi))
}

pub(crate) fn block_of(p: Vec3) -> [i32; 3] {
    [mth::floor(p.x), mth::floor(p.y), mth::floor(p.z)]
}

pub(crate) fn center(p: [i32; 3]) -> Vec3 {
    Vec3::new(p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5)
}

pub(crate) fn bottom_center(p: [i32; 3]) -> Vec3 {
    Vec3::new(p[0] as f64 + 0.5, p[1] as f64, p[2] as f64 + 0.5)
}

pub(crate) fn manhattan(a: [i32; 3], b: [i32; 3]) -> i32 {
    (0..3).map(|i| (a[i] - b[i]).abs()).sum()
}

/// True when the block center is nearer than a distance, like closerToCenterThan.
pub(crate) fn near_center(p: [i32; 3], at: Vec3, d: f64) -> bool {
    center(p).distance_sqr(at) < d * d
}

pub(crate) fn dist_sqr(a: [i32; 3], b: [i32; 3]) -> i64 {
    (0..3).map(|i| i64::from(a[i] - b[i]).pow(2)).sum()
}

/// Entity type ids the brain compares against.
pub(crate) struct Kinds {
    pub villager: u32,
    pub golem: u32,
    pub cat: u32,
    pub player: u32,
}

pub(crate) fn kinds() -> &'static Kinds {
    static K: OnceLock<Kinds> = OnceLock::new();
    K.get_or_init(|| {
        let id = |n: &str| magnetite_data::entities::by_name(n).map_or(u32::MAX, |k| k.id);
        Kinds {
            villager: id("minecraft:villager"),
            golem: id("minecraft:iron_golem"),
            cat: id("minecraft:cat"),
            player: id("minecraft:player"),
        }
    })
}

// Distance at which a hostile scares villagers, like VillagerHostilesSensor.
pub(crate) fn hostile_range(kind: u32) -> Option<f64> {
    Some(match crate::entity::kind_name(kind) {
        "minecraft:drowned"
        | "minecraft:husk"
        | "minecraft:vex"
        | "minecraft:zombie"
        | "minecraft:zombie_villager" => 8.0,
        "minecraft:evoker" | "minecraft:illusioner" | "minecraft:ravager" => 12.0,
        "minecraft:pillager" => 15.0,
        "minecraft:vindicator" | "minecraft:zoglin" => 10.0,
        _ => return None,
    })
}

/// Bed state facts, occupied and whether villagers may sleep in it.
pub(crate) fn bed_free(state: u32) -> Option<bool> {
    if !super::control::in_block_tag(state, "minecraft:villagers_can_sleep_on_bed") {
        return None;
    }
    Some(crate::ext::prop(state, "occupied") != Some("true"))
}

/// The bed state with the occupied property changed.
pub fn with_occupied(state: u32, on: bool) -> u32 {
    let Some(b) = magnetite_data::blocks::block_of_state(state) else {
        return state;
    };
    let mut values: Vec<(&str, &str)> = Vec::new();
    for (name, _) in b.properties {
        if *name == "occupied" {
            values.push(("occupied", if on { "true" } else { "false" }));
        } else if let Some(v) = crate::ext::prop(state, name) {
            values.push((name, v));
        }
    }
    b.state_with(&values).unwrap_or(state)
}

// Direction steps by facing name.
pub(crate) fn step(facing: &str) -> [i32; 2] {
    match facing {
        "north" => [0, -1],
        "south" => [0, 1],
        "west" => [-1, 0],
        _ => [1, 0],
    }
}

impl<P> Entity<P> {
    /// The villager brain, for villagers.
    pub fn villager_brain(&self) -> Option<&VillagerBrain> {
        self.mob()?.x.villager.as_deref()
    }

    /// Mutable villager brain.
    pub fn villager_brain_mut(&mut self) -> Option<&mut VillagerBrain> {
        self.mob_mut()?.x.villager.as_deref_mut()
    }

    /// Profession of a villager without the namespace.
    pub fn profession(&self) -> &str {
        self.mob()
            .and_then(|m| m.x.trading.as_deref())
            .map_or("none", |t| t.profession.as_str())
    }

    /// What other villagers may read of this one.
    pub fn villager_facts(&self) -> Option<VillagerFacts> {
        let b = self.villager_brain()?;
        let t = self.mob()?.x.trading.as_deref()?;
        let prof = VILLAGER_PROFESSION
            .id(&t.profession)
            .and_then(|i| VILLAGER_PROFESSION.name(i))
            .map_or("none", |n| n.strip_prefix("minecraft:").unwrap_or(n));
        Some(VillagerFacts {
            profession: prof,
            xp: t.xp,
            job_site: b.poi(JOB_SITE, self.dim),
            potential_job_site: b.poi(POTENTIAL_JOB_SITE, self.dim),
            interaction: b.interaction,
            can_breed: self.villager_can_breed(),
            wants_more_food: b.food_points() < 12,
            baby: self.mob()?.x.age < 0,
            sleeping: b.sleeping.is_some(),
            moving: if b.sink.running {
                self.mob()?.nav.moving()
            } else {
                None
            },
        })
    }

    /// Shakes the head and says no, like vanilla Villager setUnhappy.
    pub fn villager_no(&mut self, fx: &mut Vec<Effect>) {
        if self.villager_brain().is_none() {
            return;
        }
        self.meta.set(
            magnetite_data::entity_data::abstract_villager::DATA_UNHAPPY_COUNTER.index,
            MetaValue::Int(40),
        );
        let pitch = self.voice_pitch();
        self.play_sound("minecraft:entity.villager.no", 1.0, pitch, fx);
    }

    /// Fed and grown enough to breed, like vanilla Villager canBreed.
    pub fn villager_can_breed(&self) -> bool {
        let Some(b) = self.villager_brain() else {
            return false;
        };
        b.food + b.food_points() >= 12
            && b.sleeping.is_none()
            && self.mob().is_some_and(|m| m.x.age == 0)
    }

    /// True when it slept within a day and saw no golem, like wantsToSpawnGolem.
    pub fn wants_golem(&self, now: i64) -> bool {
        self.villager_brain()
            .is_some_and(|b| b.last_slept.is_some_and(|t| now - t < 24000) && b.golem_seen <= 0)
    }

    /// Sets the profession, clearing offers when it changes, like setVillagerData.
    pub fn set_profession(&mut self, profession: &str) {
        let index = villager::DATA_VILLAGER_DATA.index;
        let (kind, level) = match self.meta.get(index) {
            Some(MetaValue::VillagerData(d)) => (d.kind, d.level),
            _ => (
                magnetite_data::registries::VILLAGER_TYPE
                    .id("plains")
                    .unwrap_or(2) as i32,
                1,
            ),
        };
        if let Some(t) = self.mob_mut().and_then(|m| m.x.trading.as_deref_mut())
            && t.profession != profession
        {
            t.profession = profession.to_owned();
            t.offers.clear();
        }
        self.meta.set(
            index,
            MetaValue::VillagerData(magnetite_protocol::types::VillagerData {
                kind,
                profession: VILLAGER_PROFESSION.id(profession).unwrap_or(0) as i32,
                level,
            }),
        );
    }

    /// Applies a memory filled in the commit phase, a claimed ticket or a note.
    pub fn villager_claimed(&mut self, slot: u8, pos: [i32; 3]) {
        let dim = self.dim;
        if let Some(b) = self.villager_brain_mut() {
            b.pois[slot as usize & 3] = Some(GlobalPos { dim, pos });
        }
    }

    /// Applies a brain change another villager asked for.
    pub fn villager_note(&mut self, note: Note) {
        let dim = self.dim;
        let Some(b) = self.villager_brain_mut() else {
            return;
        };
        match note {
            Note::PotentialJob(pos) => {
                b.walk_and_look(Track::Block(pos), SPEED, 1);
                b.pois[POTENTIAL_JOB_SITE as usize] = Some(GlobalPos { dim, pos });
            }
            Note::LoseJobSite => b.pois[JOB_SITE as usize] = None,
            Note::Meet(other) => b.walk_and_look(Track::Mob(other), SPEED, 2),
            Note::Bell(t) => b.heard_bell = Some(t),
            Note::GolemSeen => b.golem_seen = GOLEM_MEMORY,
        }
    }

    /// Wakes a villager hurt in its sleep on its next tick, like LivingEntity hurt.
    pub(crate) fn villager_hurt(&mut self) {
        if let Some(b) = self.villager_brain_mut()
            && b.sleeping.is_some()
        {
            b.wake = true;
        }
    }

    /// Gives back every claimed point when a villager dies, like releaseAllPois.
    pub(crate) fn villager_died(&mut self, fx: &mut Vec<Effect>) {
        // A dying merchant stops trading, like AbstractVillager die.
        self.set_trading_player(None);
        let dim = self.dim;
        let Some(b) = self.villager_brain_mut() else {
            return;
        };
        for slot in 0..4 {
            if let Some(g) = b.pois[slot].take().filter(|g| g.dim == dim) {
                fx.push(Effect::Game(GameOp::PoiRelease { pos: g.pos }));
            }
        }
        if let Some(bed) = b.sleeping.take() {
            fx.push(Effect::Game(GameOp::BedOccupied {
                pos: bed,
                occupied: false,
            }));
        }
    }

    fn set_sleep_pose(&mut self, pose: i32) {
        self.meta.set(base::DATA_POSE.index, MetaValue::Pose(pose));
    }

    /// Lies down in the bed at a position, like LivingEntity startSleeping.
    pub fn start_sleeping(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        bed: [i32; 3],
        fx: &mut Vec<Effect>,
    ) -> bool {
        let state = level.block(bed[0], bed[1], bed[2]);
        let top = magnetite_data::blocks::collision_boxes(state)
            .iter()
            .map(|c| c[4])
            .fold(f64::MIN, f64::max);
        if bed_free(state).is_none() || top == f64::MIN {
            return false;
        }
        self.pos = Vec3::new(
            bed[0] as f64 + 0.5,
            bed[1] as f64 + top,
            bed[2] as f64 + 0.5,
        );
        fx.push(Effect::Game(GameOp::BedOccupied {
            pos: bed,
            occupied: true,
        }));
        self.set_sleep_pose(SLEEP_POSE);
        self.meta.set(
            living_entity::SLEEPING_POS_ID.index,
            MetaValue::OptionalBlockPos(Some(BlockPos {
                x: bed[0],
                y: bed[1],
                z: bed[2],
            })),
        );
        self.vel = Vec3::ZERO;
        self.needs_sync = true;
        b.sleeping = Some(bed);
        self.m().nav.stop();
        true
    }

    /// Gets up next to the bed, like LivingEntity stopSleeping and Villager stopSleeping.
    pub fn stop_sleeping(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl crate::physics::BlockView,
        now: i64,
        fx: &mut Vec<Effect>,
    ) {
        b.wake = false;
        let Some(bed) = b.sleeping.take() else {
            return;
        };
        let state = level.block(bed[0], bed[1], bed[2]);
        if bed_free(state).is_some() {
            fx.push(Effect::Game(GameOp::BedOccupied {
                pos: bed,
                occupied: false,
            }));
            let facing = crate::ext::prop(state, "facing").unwrap_or("north");
            let stand = stand_up(level, bed, facing, self.yaw).unwrap_or(Vec3::new(
                bed[0] as f64 + 0.5,
                bed[1] as f64 + 1.1,
                bed[2] as f64 + 0.5,
            ));
            let look = (bottom_center(bed) - stand).normalize();
            self.yaw = mth::wrap_degrees((look.z.atan2(look.x) * 57.2957763671875 - 90.0) as f32);
            self.pitch = 0.0;
            self.pos = stand;
        }
        self.set_sleep_pose(STANDING);
        self.meta.set(
            living_entity::SLEEPING_POS_ID.index,
            MetaValue::OptionalBlockPos(None),
        );
        self.needs_sync = true;
        b.last_woken = Some(now);
    }
}

fn memory(value: Tag, ttl: Option<i64>) -> Tag {
    let mut c = Compound::new();
    c.insert("value".into(), value);
    if let Some(t) = ttl {
        c.insert("ttl".into(), Tag::Long(t));
    }
    Tag::Compound(c)
}

fn global_pos_tag(g: GlobalPos) -> Tag {
    let mut c = Compound::new();
    c.insert(
        "dimension".into(),
        Tag::from(DIMS.get(g.dim as usize).copied().unwrap_or(DIMS[0])),
    );
    c.insert("pos".into(), Tag::IntArray(g.pos.to_vec()));
    Tag::Compound(c)
}

fn global_pos_of(t: &Tag) -> Option<GlobalPos> {
    let c = t.as_compound()?;
    let dim = c.get("dimension")?.as_str()?;
    let dim = if dim.contains(':') {
        dim.to_owned()
    } else {
        format!("minecraft:{dim}")
    };
    let dim = DIMS.iter().position(|d| *d == dim)? as u8;
    match c.get("pos")? {
        Tag::IntArray(a) if a.len() == 3 => Some(GlobalPos {
            dim,
            pos: [a[0], a[1], a[2]],
        }),
        _ => None,
    }
}

impl<P> Entity<P> {
    /// Writes the brain memories and villager fields, like vanilla Villager addAdditionalSaveData.
    pub(crate) fn save_villager_brain(&self, tag: &mut Compound) {
        let Some(b) = self.villager_brain() else {
            return;
        };
        let mut mem = Compound::new();
        for (slot, key) in POI_KEYS.iter().enumerate() {
            if let Some(g) = b.pois[slot] {
                mem.insert((*key).into(), memory(global_pos_tag(g), None));
            }
        }
        for (key, v) in [
            ("minecraft:last_slept", b.last_slept),
            ("minecraft:last_woken", b.last_woken),
            ("minecraft:last_worked_at_poi", b.last_worked),
        ] {
            if let Some(t) = v {
                mem.insert(key.into(), memory(Tag::Long(t), None));
            }
        }
        if b.golem_seen > 0 {
            mem.insert(
                "minecraft:golem_detected_recently".into(),
                memory(Tag::from(true), Some(b.golem_seen)),
            );
        }
        let mut brain = Compound::new();
        brain.insert("memories".into(), Tag::Compound(mem));
        tag.insert("Brain".into(), Tag::Compound(brain));
        tag.insert("FoodLevel".into(), Tag::Byte(b.food as i8));
        let items: Vec<Tag> = b
            .inventory
            .iter()
            .filter(|s| !s.is_empty())
            .map(|s| Tag::Compound(crate::item_nbt::item_to_nbt(s)))
            .collect();
        tag.insert("Inventory".into(), Tag::List(items));
        tag.insert("LastRestock".into(), Tag::Long(b.last_restock));
        tag.insert("RestocksToday".into(), Tag::Int(b.restocks_today));
        let finalized = matches!(
            self.meta.get(villager::DATA_VILLAGER_DATA_FINALIZED.index),
            Some(MetaValue::Boolean(true))
        );
        tag.insert("VillagerDataFinalized".into(), Tag::from(finalized));
        if let Some(p) = b.sleeping {
            tag.insert("sleeping_pos".into(), Tag::IntArray(p.to_vec()));
        }
    }

    /// Reads what save_villager_brain wrote.
    pub(crate) fn load_villager_brain(&mut self, tag: &Compound) {
        let finalized = tag
            .get("VillagerDataFinalized")
            .and_then(Tag::as_i64)
            .is_some_and(|v| v != 0)
            || tag.contains_key("VillagerData");
        let sleeping = match tag.get("sleeping_pos") {
            Some(Tag::IntArray(a)) if a.len() == 3 => Some([a[0], a[1], a[2]]),
            _ => None,
        };
        let Some(b) = self.villager_brain_mut() else {
            return;
        };
        let mem = tag
            .get("Brain")
            .and_then(Tag::as_compound)
            .and_then(|c| c.get("memories"))
            .and_then(Tag::as_compound);
        if let Some(mem) = mem {
            let value = |key: &str| {
                mem.get(key)
                    .and_then(Tag::as_compound)
                    .and_then(|c| c.get("value"))
            };
            for (slot, key) in POI_KEYS.iter().enumerate() {
                b.pois[slot] = value(key).and_then(global_pos_of);
            }
            b.last_slept = value("minecraft:last_slept").and_then(Tag::as_i64);
            b.last_woken = value("minecraft:last_woken").and_then(Tag::as_i64);
            b.last_worked = value("minecraft:last_worked_at_poi").and_then(Tag::as_i64);
            b.golem_seen = mem
                .get("minecraft:golem_detected_recently")
                .and_then(Tag::as_compound)
                .map_or(0, |c| {
                    c.get("ttl").and_then(Tag::as_i64).unwrap_or(GOLEM_MEMORY)
                });
        }
        b.food = tag.get("FoodLevel").and_then(Tag::as_i64).unwrap_or(0) as i32;
        b.inventory = vec![ItemStack::empty(); 8];
        if let Some(Tag::List(list)) = tag.get("Inventory") {
            let stacks: Vec<ItemStack> = list
                .iter()
                .filter_map(Tag::as_compound)
                .filter_map(crate::item_nbt::item_from_nbt)
                .collect();
            for st in stacks {
                b.add_item(st);
            }
        }
        b.last_restock = tag.get("LastRestock").and_then(Tag::as_i64).unwrap_or(0);
        b.restocks_today = tag.get("RestocksToday").and_then(Tag::as_i64).unwrap_or(0) as i32;
        b.sleeping = sleeping;
        if finalized {
            self.meta.set(
                villager::DATA_VILLAGER_DATA_FINALIZED.index,
                MetaValue::Boolean(true),
            );
        }
        if let Some(p) = sleeping {
            self.set_sleep_pose(SLEEP_POSE);
            self.meta.set(
                living_entity::SLEEPING_POS_ID.index,
                MetaValue::OptionalBlockPos(Some(BlockPos {
                    x: p[0],
                    y: p[1],
                    z: p[2],
                })),
            );
        }
    }
}

// Where a sleeper gets up beside a bed, like AbstractBedBlock findStandUpPosition.
fn stand_up(
    level: &impl crate::physics::BlockView,
    bed: [i32; 3],
    facing: &str,
    yaw: f32,
) -> Option<Vec3> {
    let f = step(facing);
    let right = [-f[1], f[0]];
    let right_yaw = mth::wrap_degrees(
        (f64::from(right[1]).atan2(f64::from(right[0])) * 57.2957763671875 - 90.0) as f32,
    );
    let side = if mth::degrees_difference(yaw, right_yaw).abs() < 90.0 {
        [-right[0], -right[1]]
    } else {
        right
    };
    let offsets = [
        [side[0], side[1]],
        [side[0] - f[0], side[1] - f[1]],
        [side[0] - f[0] * 2, side[1] - f[1] * 2],
        [-f[0] * 2, -f[1] * 2],
        [-side[0] - f[0] * 2, -side[1] - f[1] * 2],
        [-side[0] - f[0], -side[1] - f[1]],
        [-side[0], -side[1]],
        [-side[0] + f[0], -side[1] + f[1]],
        [f[0], f[1]],
        [side[0] + f[0], side[1] + f[1]],
        [0, 0],
        [-f[0], -f[1]],
    ];
    for safe in [true, false] {
        for o in offsets {
            let p = [bed[0] + o[0], bed[1], bed[2] + o[1]];
            if let Some(v) = dismount_spot(level, p, safe) {
                return Some(v);
            }
        }
    }
    None
}

// A floor to stand on with room for a villager, like DismountHelper findSafeDismountLocation.
fn dismount_spot(level: &impl crate::physics::BlockView, p: [i32; 3], safe: bool) -> Option<Vec3> {
    for y in [p[1], p[1] + 1, p[1] - 1] {
        let below = level.block(p[0], y - 1, p[2]);
        let floor_top = magnetite_data::blocks::collision_boxes(below)
            .iter()
            .map(|c| c[4])
            .fold(f64::MIN, f64::max);
        let here = level.block(p[0], y, p[2]);
        let here_top = magnetite_data::blocks::collision_boxes(here)
            .iter()
            .map(|c| c[4])
            .fold(f64::MIN, f64::max);
        let (base_y, feet) = if here_top > f64::MIN && here_top <= 0.5 {
            (y as f64 + here_top, y)
        } else if here_top == f64::MIN && floor_top > f64::MIN {
            (y as f64 - 1.0 + floor_top, y - 1)
        } else {
            continue;
        };
        let room = (1..=2).all(|dy| {
            magnetite_data::blocks::collision_boxes(level.block(p[0], feet + dy, p[2])).is_empty()
        });
        let danger = magnetite_data::blocks::fluid(here) == magnetite_data::blocks::Fluid::Lava
            || magnetite_data::blocks::fluid(below) == magnetite_data::blocks::Fluid::Lava;
        if room && (!safe || !danger) {
            return Some(Vec3::new(p[0] as f64 + 0.5, base_y, p[2] as f64 + 0.5));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nbt::{entity_from_tag, entity_to_nbt};

    #[test]
    fn schedule_follows_the_vanilla_timeline() {
        assert_eq!(scheduled(5, false), Activity::Rest);
        assert_eq!(scheduled(1000, false), Activity::Idle);
        assert_eq!(scheduled(5000, false), Activity::Work);
        assert_eq!(scheduled(9500, false), Activity::Meet);
        assert_eq!(scheduled(11500, false), Activity::Idle);
        assert_eq!(scheduled(13000, false), Activity::Rest);
        assert_eq!(scheduled(24000 + 4000, true), Activity::Play);
        assert_eq!(scheduled(7000, true), Activity::Idle);
    }

    #[test]
    fn workstations_map_to_professions() {
        assert_eq!(profession_for("minecraft:lectern"), None);
        assert_eq!(profession_for("minecraft:librarian"), Some("librarian"));
        assert!(can_acquire("none", "minecraft:librarian"));
        assert!(!can_acquire("nitwit", "minecraft:librarian"));
        assert!(!can_acquire("farmer", "minecraft:librarian"));
        assert!(!can_acquire("none", "minecraft:home"));
    }

    #[test]
    fn food_is_eaten_for_breeding() {
        let mut b = VillagerBrain::new(&mut Rng::new(1));
        let bread = item_id("bread");
        b.add_item(ItemStack::new(bread, 6));
        assert_eq!(b.food_points(), 24);
        b.eat_and_digest();
        assert_eq!(b.food, 0);
        assert_eq!(b.count(bread), 3);
    }

    #[test]
    fn memories_save_in_the_vanilla_brain_format() {
        let mut tag = Compound::new();
        tag.insert("id".into(), Tag::from("minecraft:villager"));
        tag.insert(
            "Pos".into(),
            Tag::List(vec![Tag::Double(0.5), Tag::Double(64.0), Tag::Double(0.5)]),
        );
        let pos = |p: [i32; 3]| {
            let mut v = Compound::new();
            v.insert("dimension".into(), Tag::from("minecraft:overworld"));
            v.insert("pos".into(), Tag::IntArray(p.to_vec()));
            memory(Tag::Compound(v), None)
        };
        let mut mem = Compound::new();
        mem.insert("minecraft:home".into(), pos([1, 64, 2]));
        mem.insert("minecraft:job_site".into(), pos([3, 64, 4]));
        mem.insert("minecraft:last_slept".into(), memory(Tag::Long(77), None));
        mem.insert(
            "minecraft:golem_detected_recently".into(),
            memory(Tag::from(true), Some(120)),
        );
        let mut brain = Compound::new();
        brain.insert("memories".into(), Tag::Compound(mem));
        tag.insert("Brain".into(), Tag::Compound(brain));
        tag.insert("FoodLevel".into(), Tag::Byte(5));
        let e = entity_from_tag(&tag, 1).expect("villager loads");
        let b = e.villager_brain().expect("brain");
        assert_eq!(b.poi(HOME, 0), Some([1, 64, 2]));
        assert_eq!(b.poi(JOB_SITE, 0), Some([3, 64, 4]));
        assert_eq!(b.last_slept, Some(77));
        assert_eq!(b.golem_seen, 120);
        assert!(
            e.nbt_rest.as_ref().is_none_or(|r| !r.contains_key("Brain")),
            "modelled memories are not kept twice"
        );
        let out = entity_to_nbt(&e).expect("saves");
        let mem = out
            .get("Brain")
            .and_then(Tag::as_compound)
            .and_then(|c| c.get("memories"))
            .and_then(Tag::as_compound)
            .expect("memories");
        let home = mem
            .get("minecraft:home")
            .and_then(Tag::as_compound)
            .and_then(|c| c.get("value"))
            .and_then(global_pos_of);
        assert_eq!(
            home,
            Some(GlobalPos {
                dim: 0,
                pos: [1, 64, 2]
            })
        );
        let golem = mem
            .get("minecraft:golem_detected_recently")
            .and_then(Tag::as_compound)
            .expect("golem memory");
        assert_eq!(golem.get("ttl"), Some(&Tag::Long(120)));
        assert_eq!(out.get("FoodLevel"), Some(&Tag::Byte(5)));
    }
}
