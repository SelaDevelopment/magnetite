// Mobs that change blocks like the vanilla enderman, silverfish, rabbit and fox goals.

use super::nav;
use crate::entity::{DamageSource, Effect, Entity, GameOp, Level};
use crate::entity_events::{Who, change_block, listening_change_block};
use crate::gameevent::{GameEvent, center, containing};
use crate::math::{Aabb, Rng, Vec3, mth};
use crate::physics::clip_box;
use magnetite_data::blocks::{self, BlockInfo};
use magnetite_data::entity_data::{enderman, fox};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ItemStack, MetaValue};
use std::sync::OnceLock;

/// Block work of mobs that the game carries out after the entity stage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Grief {
    /// An enderman picks up a block it reached, like EndermanTakeBlockGoal.
    Take {
        /// Enderman id.
        enderman: i32,
        /// Block position.
        pos: [i32; 3],
        /// State the block must still hold.
        state: u32,
    },
    /// An enderman tries to put its block down at a spot it picked, like EndermanLeaveBlockGoal.
    Place {
        /// Enderman id.
        enderman: i32,
        /// Block position.
        pos: [i32; 3],
    },
    /// A silverfish hides in a block, like SilverfishMergeWithStoneGoal.
    Merge {
        /// Silverfish id.
        silverfish: i32,
        /// Host block position.
        pos: [i32; 3],
        /// Host state the block must still hold.
        host: u32,
    },
    /// A hurt silverfish wakes the silverfish hiding around it, like SilverfishWakeUpFriendsGoal.
    Wake {
        /// Silverfish id.
        silverfish: i32,
    },
    /// A rabbit nibbles a carrot that plugins allowed, set without neighbour updates.
    Nibble {
        /// Crop position.
        pos: [i32; 3],
        /// State the crop must still hold.
        from: u32,
        /// The younger crop or air.
        to: u32,
    },
    /// A fox picks the berries of a bush or a cave vine, like FoxEatBerriesGoal.
    Berries {
        /// Fox id.
        fox: i32,
        /// Bush or vine position.
        pos: [i32; 3],
    },
    /// An end crystal lights the air it stands in, like EndCrystal tick.
    Kindle {
        /// Crystal id.
        crystal: i32,
        /// Block position.
        pos: [i32; 3],
    },
    /// A zombie breaks the turtle eggs it trampled, like RemoveBlockGoal removeBlock.
    RemoveBlock {
        /// Block position.
        pos: [i32; 3],
        /// State the block must still hold.
        from: u32,
    },
    /// A zombie breaks a wooden door, like BreakDoorGoal.
    BreakDoor {
        /// Zombie id.
        mob: i32,
        /// Upper half of the door.
        pos: [i32; 3],
        /// State the door must still hold.
        from: u32,
    },
}

/// Rolls the drops of a block state at a place as if an entity mined it with a tool.
pub type BlockDrops =
    fn((u8, [i32; 3]), u32, &ItemStack, crate::loot::KillerGear, i64) -> Vec<ItemStack>;

static BLOCK_DROPS: OnceLock<BlockDrops> = OnceLock::new();

/// Installs the block drops roll the carried block of a dead enderman uses. The first call wins.
pub fn set_block_drops(roll: BlockDrops) {
    let _ = BLOCK_DROPS.set(roll);
}

// The diamond axe an enderman drops its block with, enchanted like ENDERMAN_LOOT_DROP.
fn silk_touch_axe() -> ItemStack {
    let mut ench = Compound::new();
    ench.insert("minecraft:silk_touch".into(), Tag::Int(1));
    let mut comps = Compound::new();
    comps.insert("minecraft:enchantments".into(), Tag::Compound(ench));
    let mut tool = Compound::new();
    tool.insert("id".into(), Tag::from("minecraft:diamond_axe"));
    tool.insert("count".into(), Tag::Int(1));
    tool.insert("components".into(), Tag::Compound(comps));
    crate::item_from_nbt(&tool).unwrap_or_else(ItemStack::empty)
}

// Goal ticks are halved because goals update every other tick.
fn reduced(ticks: i32) -> i32 {
    (ticks + 1) / 2
}

fn push(fx: &mut Vec<Effect>, g: Grief) {
    fx.push(Effect::Game(GameOp::Grief(g)));
}

// Host blocks and their infested blocks, in the order of the InfestedBlock registrations.
const HOSTS: [&str; 7] = [
    "stone",
    "cobblestone",
    "stone_bricks",
    "cracked_stone_bricks",
    "mossy_stone_bricks",
    "chiseled_stone_bricks",
    "deepslate",
];

struct Pair {
    host: &'static BlockInfo,
    infested: &'static BlockInfo,
}

fn pairs() -> &'static [Pair] {
    static P: OnceLock<Vec<Pair>> = OnceLock::new();
    P.get_or_init(|| {
        HOSTS
            .iter()
            .filter_map(|h| {
                Some(Pair {
                    host: blocks::by_name(h)?,
                    infested: blocks::by_name(&format!("infested_{h}"))?,
                })
            })
            .collect()
    })
}

fn within(state: u32, b: &BlockInfo) -> bool {
    (b.first_state..b.first_state + b.state_count).contains(&state)
}

// The same state of another block, both blocks share their properties.
fn moved(state: u32, from: &BlockInfo, to: &BlockInfo) -> u32 {
    if from.state_count == to.state_count {
        to.first_state + (state - from.first_state)
    } else {
        to.default_state
    }
}

/// True for a block a silverfish may hide in, like InfestedBlock isCompatibleHostBlock.
pub fn is_infestable(state: u32) -> bool {
    pairs().iter().any(|p| within(state, p.host))
}

/// True for an infested block, like an instance of InfestedBlock.
pub fn is_infested(state: u32) -> bool {
    pairs().iter().any(|p| within(state, p.infested))
}

/// The infested block of a host with the same properties, like infestedStateByHost.
pub fn infested_by_host(state: u32) -> Option<u32> {
    let p = pairs().iter().find(|p| within(state, p.host))?;
    Some(moved(state, p.host, p.infested))
}

/// The host block of an infested block with the same properties, like hostStateByInfested.
pub fn host_by_infested(state: u32) -> Option<u32> {
    let p = pairs().iter().find(|p| within(state, p.infested))?;
    Some(moved(state, p.infested, p.host))
}

/// The block an enderman carries, zero for none.
pub fn carried_block<P>(e: &Entity<P>) -> u32 {
    match e.meta.get(enderman::DATA_CARRY_STATE.index) {
        Some(MetaValue::OptionalBlockState(s)) if *s > 0 => *s as u32,
        _ => 0,
    }
}

/// Sets the block an enderman carries, zero for none, like setCarriedBlock.
pub fn set_carried_block<P>(e: &mut Entity<P>, state: u32) {
    e.meta.set(
        enderman::DATA_CARRY_STATE.index,
        MetaValue::OptionalBlockState(state as i32),
    );
}

// Blocks whose outline is empty although they are not air, like liquids.
fn no_outline(state: u32) -> bool {
    blocks::block_of_state(state).is_some_and(|b| {
        matches!(
            b.name,
            "minecraft:water" | "minecraft:lava" | "minecraft:bubble_column" | "minecraft:light"
        )
    })
}

// True when a ray meets a block outline. Collision boxes stand in for it, else a whole block.
fn ray_hits(level: &impl Level, p: [i32; 3], from: Vec3, to: Vec3) -> bool {
    let s = level.block(p[0], p[1], p[2]);
    if blocks::is_air_state(s) || (to - from).length_sqr() < 1.0e-7 {
        return false;
    }
    const WHOLE: [[f64; 6]; 1] = [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]];
    let boxes = blocks::collision_boxes(s);
    let boxes = if !boxes.is_empty() {
        boxes
    } else if no_outline(s) {
        return false;
    } else {
        &WHOLE[..]
    };
    let o = Vec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
    boxes.iter().any(|b| {
        let a = Aabb::new(
            o + Vec3::new(b[0], b[1], b[2]),
            o + Vec3::new(b[3], b[4], b[5]),
        );
        clip_box(from, to, &a).is_some()
    })
}

/// The block a ray meets first like Level clip. A miss ends in the block holding its end.
pub(crate) fn clip_block(level: &impl Level, from: Vec3, to: Vec3) -> [i32; 3] {
    let miss = containing(to.to_array());
    if from == to {
        return miss;
    }
    let lerp = |d: f64, a: f64, b: f64| a + d * (b - a);
    let end = [
        lerp(-1.0e-7, to.x, from.x),
        lerp(-1.0e-7, to.y, from.y),
        lerp(-1.0e-7, to.z, from.z),
    ];
    let start = [
        lerp(-1.0e-7, from.x, to.x),
        lerp(-1.0e-7, from.y, to.y),
        lerp(-1.0e-7, from.z, to.z),
    ];
    let mut cur = start.map(mth::floor);
    if ray_hits(level, cur, from, to) {
        return cur;
    }
    let mut sign = [0; 3];
    let mut step = [0.0; 3];
    let mut t = [0.0; 3];
    for a in 0..3 {
        let d = end[a] - start[a];
        sign[a] = if d > 0.0 {
            1
        } else if d < 0.0 {
            -1
        } else {
            0
        };
        step[a] = if sign[a] == 0 {
            f64::MAX
        } else {
            f64::from(sign[a]) / d
        };
        let frac = start[a] - start[a].floor();
        t[a] = step[a] * if sign[a] > 0 { 1.0 - frac } else { frac };
    }
    while t[0] <= 1.0 || t[1] <= 1.0 || t[2] <= 1.0 {
        let a = if t[0] < t[1] {
            if t[0] < t[2] { 0 } else { 2 }
        } else if t[1] < t[2] {
            1
        } else {
            2
        };
        cur[a] += sign[a];
        t[a] += step[a];
        if ray_hits(level, cur, from, to) {
            return cur;
        }
    }
    miss
}

/// Walking to a block, like vanilla MoveToBlockGoal.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct MoveTo {
    next_start: i32,
    try_ticks: i32,
    max_stay: i32,
    target: [i32; 3],
    reached: bool,
}

/// Numbers of a move to block goal.
pub(crate) struct Walk {
    /// Speed modifier.
    pub speed: f64,
    /// Search range to the sides.
    pub range: i32,
    /// Search range up and down.
    pub vertical: i32,
    /// Distance that counts as there.
    pub accepted: f64,
    /// Ticks between new paths.
    pub repath: i32,
}

// RaidGardenGoal, a move to block goal with its defaults.
const GARDEN: Walk = Walk {
    speed: 0.699999988079071,
    range: 16,
    vertical: 1,
    accepted: 1.0,
    repath: 40,
};

// ZombieAttackTurtleEggGoal, a wide and deep search that stops a little further away.
const EGG_WALK: Walk = Walk {
    speed: 1.0,
    range: 24,
    vertical: 3,
    accepted: 1.14,
    repath: 40,
};

// FoxEatBerriesGoal, which waits closer and repaths less often.
const BERRY_WALK: Walk = Walk {
    speed: 1.2000000476837158,
    range: 12,
    vertical: 1,
    accepted: 2.0,
    repath: 100,
};

fn bottom_center(p: [i32; 3]) -> Vec3 {
    Vec3::new(
        f64::from(p[0]) + 0.5,
        f64::from(p[1]),
        f64::from(p[2]) + 0.5,
    )
}

// Vanilla closerToCenterThan, the block center lies within a distance.
fn near_center(p: [i32; 3], to: Vec3, dist: f64) -> bool {
    Vec3::from_array(center(p)).distance_sqr(to) < dist * dist
}

impl MoveTo {
    /// The block it found.
    pub(crate) fn target(&self) -> [i32; 3] {
        self.target
    }

    /// Vanilla canUse, a search every ten to twenty seconds.
    pub(crate) fn can_use<P>(
        &mut self,
        e: &mut Entity<P>,
        w: &Walk,
        valid: impl FnMut([i32; 3]) -> bool,
    ) -> bool {
        if self.next_start > 0 {
            self.next_start -= 1;
            return false;
        }
        self.next_start = reduced(200 + e.rng.next_int(200));
        self.find(e, w, valid)
    }

    // Vanilla findNearestBlock, rings outward one layer at a time.
    fn find<P>(
        &mut self,
        e: &Entity<P>,
        w: &Walk,
        mut valid: impl FnMut([i32; 3]) -> bool,
    ) -> bool {
        let m = containing(e.pos.to_array());
        let mut y = 0;
        while y <= w.vertical {
            for r in 0..w.range {
                let mut x = 0;
                while x <= r {
                    let mut z = if x < r && x > -r { r } else { 0 };
                    while z <= r {
                        let p = [m[0] + x, m[1] + y - 1, m[2] + z];
                        if valid(p) {
                            self.target = p;
                            return true;
                        }
                        z = if z > 0 { -z } else { 1 - z };
                    }
                    x = if x > 0 { -x } else { 1 - x };
                }
            }
            y = if y > 0 { -y } else { 1 - y };
        }
        false
    }

    /// Vanilla canContinueToUse with whether the block still fits.
    pub(crate) fn can_continue(&self, valid: bool) -> bool {
        self.try_ticks >= -self.max_stay && self.try_ticks <= 1200 && valid
    }

    /// Vanilla start, the mob sets off.
    pub(crate) fn start<P>(&mut self, e: &mut Entity<P>, level: &impl Level, w: &Walk) {
        let t = self.target;
        nav::keep_moving_to(e, level, bottom_center([t[0], t[1] + 1, t[2]]), w.speed);
        self.try_ticks = 0;
        let inner = e.rng.next_int(1200) + 1200;
        self.max_stay = e.rng.next_int(inner) + 1200;
    }

    /// Vanilla tick, a new path now and then until it is there.
    pub(crate) fn tick<P>(&mut self, e: &mut Entity<P>, level: &impl Level, w: &Walk) {
        let t = self.target;
        let above = [t[0], t[1] + 1, t[2]];
        if near_center(above, e.pos, w.accepted) {
            self.reached = true;
            self.try_ticks -= 1;
        } else {
            self.reached = false;
            self.try_ticks += 1;
            if self.try_ticks % w.repath == 0 {
                nav::keep_moving_to(e, level, bottom_center(above), w.speed);
            }
        }
    }
}

/// The block changing goals, like the vanilla goal classes they are named after.
pub(crate) enum GriefGoal {
    /// An enderman puts its block down, like EndermanLeaveBlockGoal.
    LeaveBlock,
    /// An enderman picks a block up, like EndermanTakeBlockGoal.
    TakeBlock,
    /// A silverfish hides in a block or strolls, like SilverfishMergeWithStoneGoal.
    Merge {
        /// Host block it hides in, none while it strolls.
        merge: Option<[i32; 3]>,
        /// Stroll target.
        wanted: Vec3,
    },
    /// A hurt silverfish wakes others, like SilverfishWakeUpFriendsGoal.
    WakeFriends {
        /// Ticks until it calls.
        look_for_friends: i32,
    },
    /// A rabbit eats ripe carrots, like RaidGardenGoal.
    RaidGarden {
        /// The walk to the farmland.
        walk: MoveTo,
        /// The rabbit was hungry when the search started.
        wants: bool,
        /// The search found ripe carrots.
        can_raid: bool,
        /// Ticks until the rabbit wants more carrots, like moreCarrotTicks.
        more_carrots: i32,
        /// Ticks the rabbit had lived when the carrot count was last brought up to date.
        counted: u32,
    },
    /// A fox picks berries off a bush or vine, like FoxEatBerriesGoal.
    EatBerries {
        /// The walk to the bush.
        walk: MoveTo,
        /// Ticks spent waiting next to it.
        waited: i32,
    },
    /// A zombie tramples turtle eggs, like ZombieAttackTurtleEggGoal.
    BreakEggs {
        /// The walk to the eggs.
        walk: MoveTo,
        /// Ticks since it reached them.
        reached: i32,
    },
}

/// Block changing goals of a type with priority and the move and jump flags, in vanilla order.
pub(crate) fn goals_for(name: &str) -> Vec<(i32, bool, bool, GriefGoal)> {
    match name {
        "enderman" => vec![
            (10, false, false, GriefGoal::LeaveBlock),
            (11, false, false, GriefGoal::TakeBlock),
        ],
        "silverfish" => vec![
            (
                3,
                false,
                false,
                GriefGoal::WakeFriends {
                    look_for_friends: 0,
                },
            ),
            (
                5,
                true,
                false,
                GriefGoal::Merge {
                    merge: None,
                    wanted: Vec3::ZERO,
                },
            ),
        ],
        "rabbit" => vec![(
            5,
            true,
            true,
            GriefGoal::RaidGarden {
                walk: MoveTo::default(),
                wants: false,
                can_raid: false,
                more_carrots: 0,
                counted: 0,
            },
        )],
        "fox" => vec![(
            10,
            true,
            true,
            GriefGoal::EatBerries {
                walk: MoveTo::default(),
                waited: 0,
            },
        )],
        _ => Vec::new(),
    }
}

impl GriefGoal {
    /// A fresh turtle egg goal of a zombie.
    pub(crate) fn break_eggs() -> Self {
        GriefGoal::BreakEggs {
            walk: MoveTo::default(),
            reached: 0,
        }
    }

    /// The vanilla class name, for the goal selector debug value.
    pub(crate) fn debug_name(&self) -> &'static str {
        match self {
            GriefGoal::LeaveBlock => "EndermanLeaveBlockGoal",
            GriefGoal::TakeBlock => "EndermanTakeBlockGoal",
            GriefGoal::Merge { .. } => "SilverfishMergeWithStoneGoal",
            GriefGoal::WakeFriends { .. } => "SilverfishWakeUpFriendsGoal",
            GriefGoal::RaidGarden { .. } => "RaidGardenGoal",
            GriefGoal::EatBerries { .. } => "FoxEatBerriesGoal",
            GriefGoal::BreakEggs { .. } => "ZombieAttackTurtleEggGoal",
        }
    }

    /// The Paper VanillaGoal key name of the goal.
    pub(crate) fn paper_key(&self) -> &'static str {
        match self {
            GriefGoal::LeaveBlock => "enderman_leave_block",
            GriefGoal::TakeBlock => "enderman_take_block",
            GriefGoal::Merge { .. } => "silverfish_merge_with_stone",
            GriefGoal::WakeFriends { .. } => "silverfish_wake_up_friends",
            GriefGoal::RaidGarden { .. } => "rabbit_raid_garden",
            GriefGoal::EatBerries { .. } => "fox_eat_berries",
            GriefGoal::BreakEggs { .. } => "zombie_attack_turtle_egg",
        }
    }

    /// Move to block goals tick every tick.
    pub(crate) fn every_tick(&self) -> bool {
        matches!(
            self,
            GriefGoal::RaidGarden { .. }
                | GriefGoal::EatBerries { .. }
                | GriefGoal::BreakEggs { .. }
        )
    }

    /// A silverfish was hurt, it calls its friends soon, like notifyHurt.
    pub(crate) fn notify_hurt(&mut self) {
        if let GriefGoal::WakeFriends { look_for_friends } = self
            && *look_for_friends == 0
        {
            *look_for_friends = reduced(20);
        }
    }
}

// Ripe carrots on farmland for a hungry rabbit that found none yet, like RaidGardenGoal.
fn garden_valid(level: &impl Level, p: [i32; 3], wants: bool, can_raid: &mut bool) -> bool {
    let s = level.block(p[0], p[1], p[2]);
    if !super::control::in_block_tag(s, "minecraft:supports_crops") || !wants || *can_raid {
        return false;
    }
    let above = level.block(p[0], p[1] + 1, p[2]);
    if is_block(above, "minecraft:carrots") && prop(above, "age") == Some("7") {
        *can_raid = true;
        return true;
    }
    false
}

fn is_block(state: u32, name: &str) -> bool {
    blocks::block_of_state(state).is_some_and(|b| b.name == name)
}

/// One property of a block state.
pub(crate) fn prop(state: u32, key: &str) -> Option<&'static str> {
    let b = blocks::block_of_state(state)?;
    let mut idx = state - b.first_state;
    for (name, vals) in b.properties.iter().rev() {
        let n = vals.len() as u32;
        if *name == key {
            return Some(vals[(idx % n) as usize]);
        }
        idx /= n;
    }
    None
}

// The state with one property set, unchanged when the value is unknown.
fn with_prop(state: u32, key: &str, value: &str) -> u32 {
    let Some(b) = blocks::block_of_state(state) else {
        return state;
    };
    let mut stride = 1;
    let idx = state - b.first_state;
    for (name, vals) in b.properties.iter().rev() {
        let n = vals.len() as u32;
        if *name == key {
            let Some(new) = vals.iter().position(|v| *v == value) else {
                return state;
            };
            let cur = (idx / stride) % n;
            return b.first_state + idx - cur * stride + new as u32 * stride;
        }
        stride *= n;
    }
    state
}

/// True for a block that still holds berries, like CaveVines hasGlowBerries.
pub fn has_glow_berries(state: u32) -> bool {
    prop(state, "berries") == Some("true")
}

// A ripe sweet berry bush or a vine with berries, like FoxEatBerriesGoal isValidTarget.
fn berries_valid(level: &impl Level, p: [i32; 3]) -> bool {
    let s = level.block(p[0], p[1], p[2]);
    let ripe = is_block(s, "minecraft:sweet_berry_bush")
        && prop(s, "age").and_then(|a| a.parse::<i32>().ok()) >= Some(2);
    ripe || has_glow_berries(s)
}

fn fox_flags<P>(e: &Entity<P>) -> i8 {
    match e.meta.get(fox::DATA_FLAGS_ID.index) {
        Some(MetaValue::Byte(b)) => *b,
        _ => 0,
    }
}

// The carrot count after the ticks the rabbit lived since the last look, up to two per tick.
fn carrots_left(mut more: i32, mut counted: u32, age: u32, rng: &mut Rng) -> i32 {
    while more > 0 && counted < age {
        more = (more - rng.next_int(3)).max(0);
        counted += 1;
    }
    more
}

// The rabbit wants more carrots once its count ran out.
fn wants_more_food<P>(e: &mut Entity<P>, more: &mut i32, counted: &mut u32) -> bool {
    *more = carrots_left(*more, *counted, e.age, &mut e.rng);
    *counted = e.age;
    *more <= 0
}

/// Vanilla canUse of a block changing goal.
pub(crate) fn can_use<P>(g: &mut GriefGoal, e: &mut Entity<P>, level: &impl Level) -> bool {
    match g {
        GriefGoal::LeaveBlock => {
            carried_block(e) != 0 && level.mob_griefing() && e.rng.next_int(reduced(2000)) == 0
        }
        GriefGoal::TakeBlock => {
            carried_block(e) == 0 && level.mob_griefing() && e.rng.next_int(reduced(20)) == 0
        }
        GriefGoal::Merge { merge, wanted } => {
            if e.m().x.target.is_some() || !e.m().nav.is_done() {
                return false;
            }
            if level.mob_griefing() && e.rng.next_int(reduced(10)) == 0 {
                let dir = e.rng.next_int(6);
                let p = merge_pos(e, dir);
                if is_infestable(level.block(p[0], p[1], p[2])) {
                    *merge = Some(p);
                    return true;
                }
            }
            *merge = None;
            // Otherwise a random stroll, like RandomStrollGoal with an interval of ten.
            if e.m().no_action_time >= 100 || e.rng.next_int(reduced(10)) != 0 {
                return false;
            }
            match nav::random_pos(e, level, 10, 7, false) {
                Some(p) => {
                    *wanted = p;
                    true
                }
                None => false,
            }
        }
        GriefGoal::WakeFriends { look_for_friends } => *look_for_friends > 0,
        GriefGoal::RaidGarden {
            walk,
            wants,
            can_raid,
            more_carrots,
            counted,
        } => {
            if walk.next_start <= 0 {
                if !level.mob_griefing() {
                    return false;
                }
                *can_raid = false;
                *wants = wants_more_food(e, more_carrots, counted);
            }
            let w = *wants;
            walk.can_use(e, &GARDEN, |p| garden_valid(level, p, w, can_raid))
        }
        GriefGoal::EatBerries { walk, .. } => {
            fox_flags(e) & 32 == 0 && walk.can_use(e, &BERRY_WALK, |p| berries_valid(level, p))
        }
        GriefGoal::BreakEggs { walk, .. } => {
            if !level.mob_griefing() {
                return false;
            }
            if walk.next_start > 0 {
                walk.next_start -= 1;
                return false;
            }
            // A found nest is searched again soon, a miss waits like MoveToBlockGoal.
            if walk.find(e, &EGG_WALK, |p| egg_valid(level, p)) {
                walk.next_start = reduced(20);
                true
            } else {
                walk.next_start = reduced(200 + e.rng.next_int(200));
                false
            }
        }
    }
}

/// Vanilla canContinueToUse of a block changing goal.
pub(crate) fn can_continue<P>(g: &mut GriefGoal, e: &mut Entity<P>, level: &impl Level) -> bool {
    match g {
        GriefGoal::LeaveBlock | GriefGoal::TakeBlock | GriefGoal::WakeFriends { .. } => {
            can_use(g, e, level)
        }
        GriefGoal::Merge { merge, .. } => merge.is_none() && !e.m().nav.is_done(),
        GriefGoal::RaidGarden {
            walk,
            wants,
            can_raid,
            ..
        } => {
            let t = walk.target;
            *can_raid && walk.can_continue(garden_valid(level, t, *wants, can_raid))
        }
        GriefGoal::EatBerries { walk, .. } => walk.can_continue(berries_valid(level, walk.target)),
        GriefGoal::BreakEggs { walk, .. } => walk.can_continue(egg_valid(level, walk.target)),
    }
}

// A turtle egg with air twice above it, like the RemoveBlockGoal isValidTarget.
fn egg_valid(level: &impl Level, p: [i32; 3]) -> bool {
    is_block(level.block(p[0], p[1], p[2]), "minecraft:turtle_egg")
        && blocks::is_air_state(level.block(p[0], p[1] + 1, p[2]))
        && blocks::is_air_state(level.block(p[0], p[1] + 2, p[2]))
}

// The turtle egg the mob stands on or beside, like RemoveBlockGoal getPosWithBlock.
fn egg_near(level: &impl Level, p: [i32; 3]) -> Option<[i32; 3]> {
    let spots = [
        p,
        [p[0], p[1] - 1, p[2]],
        [p[0] - 1, p[1], p[2]],
        [p[0] + 1, p[1], p[2]],
        [p[0], p[1], p[2] - 1],
        [p[0], p[1], p[2] + 1],
        [p[0], p[1] - 2, p[2]],
    ];
    spots
        .into_iter()
        .find(|q| is_block(level.block(q[0], q[1], q[2]), "minecraft:turtle_egg"))
}

// The block next to a silverfish in a direction by vanilla index, from half its height.
fn merge_pos<P>(e: &Entity<P>, dir: i32) -> [i32; 3] {
    let b = containing([e.pos.x, e.pos.y + 0.5, e.pos.z]);
    let d = match dir {
        0 => [0, -1, 0],
        1 => [0, 1, 0],
        2 => [0, 0, -1],
        3 => [0, 0, 1],
        4 => [-1, 0, 0],
        _ => [1, 0, 0],
    };
    [b[0] + d[0], b[1] + d[1], b[2] + d[2]]
}

/// Vanilla start of a block changing goal.
pub(crate) fn start<P>(
    g: &mut GriefGoal,
    e: &mut Entity<P>,
    level: &impl Level,
    fx: &mut Vec<Effect>,
) {
    match g {
        GriefGoal::Merge { merge, wanted } => match *merge {
            None => {
                nav::move_to(e, level, *wanted, 1.0);
            }
            Some(p) => {
                let host = level.block(p[0], p[1], p[2]);
                if is_infestable(host) {
                    push(
                        fx,
                        Grief::Merge {
                            silverfish: e.id,
                            pos: p,
                            host,
                        },
                    );
                }
            }
        },
        GriefGoal::RaidGarden { walk, .. } => walk.start(e, level, &GARDEN),
        GriefGoal::BreakEggs { walk, reached } => {
            walk.start(e, level, &EGG_WALK);
            *reached = 0;
        }
        GriefGoal::EatBerries { walk, waited } => {
            *waited = 0;
            let flags = fox_flags(e);
            if flags & 1 != 0 {
                e.meta
                    .set(fox::DATA_FLAGS_ID.index, MetaValue::Byte(flags & !1));
            }
            walk.start(e, level, &BERRY_WALK);
        }
        _ => {}
    }
}

/// Vanilla stop of a block changing goal.
pub(crate) fn stop<P>(g: &mut GriefGoal, e: &mut Entity<P>) {
    match g {
        GriefGoal::Merge { .. } => e.m().nav.stop(),
        // The trampler lands softly once done, like RemoveBlockGoal stop.
        GriefGoal::BreakEggs { .. } => e.fall_distance = 1.0,
        _ => {}
    }
}

/// Vanilla tick of a block changing goal.
pub(crate) fn tick<P>(
    g: &mut GriefGoal,
    e: &mut Entity<P>,
    level: &impl Level,
    fx: &mut Vec<Effect>,
) {
    match g {
        GriefGoal::LeaveBlock => leave_tick(e, fx),
        GriefGoal::TakeBlock => take_tick(e, level, fx),
        GriefGoal::Merge { .. } => {}
        GriefGoal::WakeFriends { look_for_friends } => {
            *look_for_friends -= 1;
            if *look_for_friends <= 0 {
                push(fx, Grief::Wake { silverfish: e.id });
            }
        }
        GriefGoal::RaidGarden {
            walk,
            can_raid,
            more_carrots,
            counted,
            ..
        } => {
            walk.tick(e, level, &GARDEN);
            let t = walk.target;
            let look = Vec3::new(
                f64::from(t[0]) + 0.5,
                f64::from(t[1] + 1),
                f64::from(t[2]) + 0.5,
            );
            e.m().look.set_look_at(look);
            if !walk.reached {
                return;
            }
            let crop = [t[0], t[1] + 1, t[2]];
            let state = level.block(crop[0], crop[1], crop[2]);
            if *can_raid && is_block(state, "minecraft:carrots") {
                let age: i32 = prop(state, "age").and_then(|a| a.parse().ok()).unwrap_or(0);
                let to = if age == 0 {
                    0
                } else {
                    with_prop(state, "age", &(age - 1).to_string())
                };
                // Like Paper, a cancelled change keeps the crop and the goal as they are.
                if listening_change_block() && change_block(Who::of(e), crop, to) {
                    return;
                }
                push(
                    fx,
                    Grief::Nibble {
                        pos: crop,
                        from: state,
                        to,
                    },
                );
                if age > 0 {
                    e.game_event_at(GameEvent::BlockChange, center(crop), None, fx);
                    fx.push(Effect::Game(GameOp::LevelEvent {
                        event: 2001,
                        pos: crop,
                        data: state as i32,
                    }));
                }
                *more_carrots = 40;
                *counted = e.age;
            }
            *can_raid = false;
            walk.next_start = 10;
        }
        GriefGoal::EatBerries { walk, waited } => {
            if walk.reached {
                if *waited >= 40 {
                    if level.mob_griefing() {
                        push(
                            fx,
                            Grief::Berries {
                                fox: e.id,
                                pos: walk.target,
                            },
                        );
                    }
                } else {
                    *waited += 1;
                }
            } else if e.rng.next_float() < 0.05 {
                e.play_sound("minecraft:entity.fox.sniff", 1.0, 1.0, fx);
            }
            walk.tick(e, level, &BERRY_WALK);
        }
        GriefGoal::BreakEggs { walk, reached } => break_eggs_tick(walk, reached, e, level, fx),
    }
}

// Sound sources of the egg sounds, hostile for the zombie and blocks for the break.
const HOSTILE: i32 = 5;
const BLOCKS: i32 = 4;

// A zombie bobs on the eggs it reached and breaks them after three seconds, like RemoveBlockGoal tick.
fn break_eggs_tick<P>(
    walk: &mut MoveTo,
    reached: &mut i32,
    e: &mut Entity<P>,
    level: &impl Level,
    fx: &mut Vec<Effect>,
) {
    walk.tick(e, level, &EGG_WALK);
    let Some(eat) = egg_near(level, containing(e.pos.to_array())) else {
        return;
    };
    if !walk.reached {
        return;
    }
    let at = Vec3::new(
        f64::from(eat[0]) + 0.5,
        f64::from(eat[1]),
        f64::from(eat[2]) + 0.5,
    );
    if *reached > 0 {
        e.vel.y = 0.3;
        let spread = [0; 3].map(|_| (e.rng.next_float() - 0.5) * 0.08);
        let egg = magnetite_data::registries::ITEM.id("egg").unwrap_or(0) as i32;
        let item = magnetite_protocol::types::ParticleOptions::Item(
            magnetite_protocol::types::ItemStackTemplate::new(egg, 1),
        );
        let p = magnetite_protocol::types::Particle::named("minecraft:item", item);
        egg_particles(p, at + Vec3::new(0.0, 0.7, 0.0), 3, spread, fx);
    }
    if *reached % 2 == 0 {
        e.vel.y = -0.3;
        if *reached % 6 == 0 && !e.is_silent() {
            let pitch = 0.9 + e.rng.next_float() * 0.2;
            let t = walk.target;
            let pos = Vec3::new(
                f64::from(t[0]) + 0.5,
                f64::from(t[1]) + 0.5,
                f64::from(t[2]) + 0.5,
            );
            egg_sound(
                e,
                "minecraft:entity.zombie.destroy_egg",
                HOSTILE,
                pos,
                0.5,
                pitch,
                fx,
            );
        }
    }
    if *reached > 60 {
        let from = level.block(eat[0], eat[1], eat[2]);
        push(fx, Grief::RemoveBlock { pos: eat, from });
        for _ in 0..20 {
            let spread = [0; 3].map(|_| (e.rng.next_gaussian() * 0.02) as f32);
            let p = magnetite_protocol::types::Particle::named(
                "minecraft:poof",
                magnetite_protocol::types::ParticleOptions::None,
            );
            egg_particles(p, at, 1, spread, fx);
        }
        if !e.is_silent() {
            let roll = match level.level_rng() {
                Some(r) => r.borrow_mut().next_float(),
                None => e.rng.next_float(),
            };
            let pos = Vec3::new(at.x, at.y + 0.5, at.z);
            egg_sound(
                e,
                "minecraft:entity.turtle_egg.break",
                BLOCKS,
                pos,
                0.7,
                0.9 + roll * 0.2,
                fx,
            );
        }
    }
    *reached += 1;
}

// Particles a server sends at a spot with a spread and a speed of fifteen hundredths.
fn egg_particles(
    p: magnetite_protocol::types::Particle,
    at: Vec3,
    count: i32,
    spread: [f32; 3],
    fx: &mut Vec<Effect>,
) {
    use magnetite_protocol::Packet;
    let speed = 0.15f32;
    let packet = magnetite_protocol::packets::play::LevelParticles {
        particle: p,
        override_limiter: false,
        always_show: false,
        x: at.x,
        y: at.y,
        z: at.z,
        x_dist: spread[0],
        y_dist: spread[1],
        z_dist: spread[2],
        x_max_speed: speed,
        y_max_speed: speed,
        z_max_speed: speed,
        count,
        randomization: 0,
    };
    fx.push(Effect::Sound {
        pos: at,
        packet: std::sync::Arc::new(packet.to_bytes()),
    });
}

// A sound at a block for everyone around, like the level playSound of the goal.
fn egg_sound<P>(
    e: &mut Entity<P>,
    name: &str,
    source: i32,
    pos: Vec3,
    volume: f32,
    pitch: f32,
    fx: &mut Vec<Effect>,
) {
    let seed = e.rng.next_long();
    if let Some(packet) = crate::sound::sound_packet(name, source, pos, volume, pitch, seed) {
        fx.push(Effect::Sound { pos, packet });
    }
}

// Vanilla EndermanTakeBlockGoal tick, a block within reach of the column the enderman stands in.
fn take_tick<P>(e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
    let xt = mth::floor(e.pos.x - 2.0 + e.rng.next_double() * 4.0);
    let yt = mth::floor(e.pos.y + e.rng.next_double() * 3.0);
    let zt = mth::floor(e.pos.z - 2.0 + e.rng.next_double() * 4.0);
    let pos = [xt, yt, zt];
    let state = level.block(xt, yt, zt);
    let from = Vec3::new(
        f64::from(mth::floor(e.pos.x)) + 0.5,
        f64::from(yt) + 0.5,
        f64::from(mth::floor(e.pos.z)) + 0.5,
    );
    let to = Vec3::new(
        f64::from(xt) + 0.5,
        f64::from(yt) + 0.5,
        f64::from(zt) + 0.5,
    );
    if super::control::in_block_tag(state, "minecraft:enderman_holdable")
        && clip_block(level, from, to) == pos
    {
        push(
            fx,
            Grief::Take {
                enderman: e.id,
                pos,
                state,
            },
        );
    }
}

// Vanilla EndermanLeaveBlockGoal tick, a spot next to the enderman, checked by the game.
fn leave_tick<P>(e: &mut Entity<P>, fx: &mut Vec<Effect>) {
    let xt = mth::floor(e.pos.x - 1.0 + e.rng.next_double() * 2.0);
    let yt = mth::floor(e.pos.y + e.rng.next_double() * 2.0);
    let zt = mth::floor(e.pos.z - 1.0 + e.rng.next_double() * 2.0);
    if carried_block(e) != 0 {
        push(
            fx,
            Grief::Place {
                enderman: e.id,
                pos: [xt, yt, zt],
            },
        );
    }
}

impl<P> Entity<P> {
    /// A silverfish hurt by an entity or by magic calls its friends, like hurtServer.
    pub(crate) fn silverfish_hurt_note(&mut self, src: &DamageSource) {
        if src.attacker.is_some() || src.is("minecraft:always_triggers_silverfish") {
            self.m().goals.notify_hurt();
        }
    }

    /// Ticks until a rabbit wants carrots again, none for other mobs. Reads ahead on a copy.
    pub fn more_carrot_ticks(&self) -> Option<i32> {
        if self.kind.name != "minecraft:rabbit" {
            return None;
        }
        let left = self.mob()?.goals.griefs().find_map(|g| match g {
            GriefGoal::RaidGarden {
                more_carrots,
                counted,
                ..
            } => Some(carrots_left(
                *more_carrots,
                *counted,
                self.age,
                &mut self.rng.clone(),
            )),
            _ => None,
        });
        Some(left.unwrap_or(0))
    }

    /// Sets the ticks until a rabbit wants carrots again. False for other mobs.
    pub fn set_more_carrot_ticks(&mut self, ticks: i32) -> bool {
        if self.kind.name != "minecraft:rabbit" {
            return false;
        }
        let age = self.age;
        let Some(m) = self.mob_mut() else {
            return false;
        };
        for g in m.goals.griefs_mut() {
            if let GriefGoal::RaidGarden {
                more_carrots,
                counted,
                ..
            } = g
            {
                *more_carrots = ticks;
                *counted = age;
            }
        }
        true
    }

    /// Writes the carrot count of a rabbit, like Rabbit addAdditionalSaveData.
    pub(crate) fn save_grief(&self, tag: &mut Compound) {
        if let Some(ticks) = self.more_carrot_ticks() {
            tag.insert("MoreCarrotTicks".into(), Tag::Int(ticks));
        }
    }

    /// Reads the carrot count of a rabbit, like Rabbit readAdditionalSaveData.
    pub(crate) fn load_grief(&mut self, tag: &Compound) {
        let ticks = tag
            .get("MoreCarrotTicks")
            .and_then(Tag::as_i64)
            .unwrap_or(0);
        self.set_more_carrot_ticks(ticks as i32);
    }

    /// A dying enderman adds its carried block to the drops like dropCustomDeathLoot.
    pub(crate) fn enderman_death_drop(&self, drops: &mut Vec<ItemStack>) {
        let state = carried_block(self);
        if state == 0
            || self.kind.name != "minecraft:enderman"
            || self.mob().is_none_or(|m| m.world_facts.no_mob_drops)
        {
            return;
        }
        let Some(roll) = BLOCK_DROPS.get() else {
            return;
        };
        // A copy of the random seeds the roll, so the mob draws nothing vanilla would not.
        let seed = self.rng.clone().next_long();
        let at = containing(self.pos.to_array());
        let me = crate::loot::KillerGear {
            entity: self.loot_entity(),
            luck: 0.0,
            slots: crate::loot::slots_used().then(|| std::sync::Arc::new(self.slot_snapshot())),
        };
        let got = roll((self.dim, at), state, &silk_touch_axe(), me, seed);
        drops.extend(got.into_iter().filter(|s| !s.is_empty()));
    }

    /// An end crystal in a world with a dragon fight lights the air it stands in.
    pub(crate) fn crystal_tick(&self, level: &impl Level, fx: &mut Vec<Effect>) {
        let p = containing(self.pos.to_array());
        if blocks::is_air_state(level.block(p[0], p[1], p[2]))
            && magnetite_data::dims::type_of(self.dim).dragon_fight
        {
            push(
                fx,
                Grief::Kindle {
                    crystal: self.id,
                    pos: p,
                },
            );
        }
    }
}

#[cfg(test)]
#[path = "grief_tests.rs"]
mod tests;
