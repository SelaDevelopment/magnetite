use super::goat::Pause;
use super::mount::Wild;
use super::nav;
use super::path::Path;
use super::stable::RandomStand;
use crate::entity::{DamageSource, Effect, Entity, Level, NearEntity, NearPlayer};
use crate::entity_events::reason;
use crate::gameevent::containing;
use crate::math::{Aabb, Vec3};
use magnetite_protocol::Packet;

#[path = "goal_lists.rs"]
mod lists;

pub(super) const MOVE: u8 = 1;
pub(super) const LOOK: u8 = 2;
pub(super) const JUMP: u8 = 4;
const TARGET: u8 = 8;
/// The Paper UNKNOWN_BEHAVIOR flag plugin goals may lock.
const UNKNOWN: u8 = 16;
const FLAGS: [u8; 5] = [MOVE, LOOK, JUMP, TARGET, UNKNOWN];

/// Goal behaviours with their running state.
enum Kind {
    Float,
    Panic {
        speed: f64,
        target: Vec3,
    },
    Stroll {
        speed: f64,
        interval: i32,
        wanted: Vec3,
        /// Stays out of the water.
        land: bool,
    },
    LookAtPlayer {
        range: f64,
        probability: f32,
        target: Option<i32>,
        look_time: i32,
    },
    LookAround {
        rel_x: f64,
        rel_z: f64,
        look_time: i32,
    },
    Melee {
        speed: f64,
        follow_unseen: bool,
        interval: i32,
        next_attack: i32,
        recalc: i32,
        pathed: Vec3,
        last_check: u64,
        path: Option<Path>,
    },
    Target {
        interval: i32,
        must_see: bool,
        unseen: i32,
    },
    Swell,
    Bow {
        speed: f64,
        interval: i32,
        radius_sqr: f64,
        attack_time: i32,
        see_time: i32,
        draw: i32,
    },
    Leap {
        up: f64,
    },
    Breed {
        partner: Option<i32>,
        time: i32,
        speed: f64,
    },
    FollowParent {
        parent: Option<i32>,
        delay: i32,
        speed: f64,
    },
    /// Follows a player with food.
    Tempt(super::tempt::Tempt),
    /// Runs from others.
    Avoid(super::avoid::Avoid),
    /// What tamed animals do with their owner.
    Pet(super::pets::PetGoal),
    /// What only dolphins do.
    Dolphin(super::dolphin::DolphinGoal),
    Rear(RandomStand),
    /// Running wild under a rider.
    Wild(Wild),
    /// Keeps out of the sun.
    Sun(super::sun::SunGoal),
    /// What only foxes do.
    Fox(super::fox_hunt::FoxGoal),
    /// Rest of tamed cats.
    Cat(super::cat_rest::CatGoal),
    /// Rest and play of pandas.
    Panda(super::panda::PandaGoal),
    /// Goals of animals that go after others.
    Herd(super::herd::HerdGoal),
    /// How a squid moves.
    Squid(super::squid::SquidGoal),
    /// A strider walks to lava.
    Lava(super::lava_walk::LavaWalk),
    /// Walks of an iron golem.
    Golem(super::golem_walks::GolemWalk),
    Fly {
        style: FlyStyle,
        cd: i32,
        shots: i32,
        retreat: i32,
        hover: i32,
    },
    Wander {
        wait: i32,
    },
    /// Sheep grazing.
    EatBlock {
        timer: i32,
    },
    /// An iron golem holds out a poppy to a villager or copper golem.
    OfferFlower {
        timer: i32,
        gift: Option<i32>,
    },
    Guardian(super::guardian::GuardianGoal),
    Wither(super::boss::WitherGoal),
    /// A hopping goal of a slime or magma cube.
    Cube(super::cube::CubeGoal),
    /// What an enderman does about players who look at it.
    Stare(super::stare::StareGoal),
    Hunt {
        range: f64,
        prey: &'static [&'static str],
    },
    Bite {
        reach_sqr: f64,
        damage: f32,
        cd: i32,
    },
    /// What only goats do.
    Goat(super::goat::GoatGoal),
    Boom {
        cd: i32,
        timer: i32,
    },
    Raider(super::raider::RaiderGoal),
    Crossbow(super::crossbow::CrossbowAttack),
    /// Fights, flights and parties of piglins and hoglins.
    Feud(super::feud_goals::FeudGoal),
    Sense,
    /// Turtle home, egg and travel goals.
    Turtle(super::turtle::TurtleGoal),
    /// A frog looks for a place to lay its spawn.
    FindShore(super::frog::FindShore),
    /// A fox sits and looks around.
    Perch(super::fox::Perch),
    /// A fox sleeps by day.
    Sleep(super::fox::Sleep),
    /// Ranged attacks, shulker shells and evoker spells.
    Spell(super::spells::SpellGoal),
    /// Wandering trader drinks.
    Trader(super::trader::TraderGoal),
    /// Enderman, silverfish, rabbit, fox and zombie goals that change blocks.
    Grief(super::grief::GriefGoal),
    /// Walks to items of raiders, piglins, foxes, dolphins and pandas.
    Loot(super::loot_goals::LootGoal),
    /// Target goals for attackers and prey.
    Seek(super::targets::TargetGoal),
    /// A bee flies at its target and stings it.
    Sting(super::bee::Sting),
    Bee(super::bee_goals::BeeGoal),
    /// Goals of the lasting anger of neutral mobs.
    Anger(super::anger::AngerGoal),
    /// Water, beach, surface and stroll goals of drowned.
    Drowned(super::drowned::DrownedGoal),
    /// Spear charges of zombies.
    Spear(super::spear::SpearUse),
    /// Night walks of zombies through villages.
    Village(super::village_walk::VillageWalk),
    /// Zombies that break wooden doors.
    BreakDoor(super::village_walk::BreakDoor),
    /// A goal a plugin added.
    Plugin(PluginGoal),
}

/// Plugin goal events for Java.
pub mod plugin_event {
    /// The goal started.
    pub const START: u8 = 1;
    /// The goal ticked.
    pub const TICK: u8 = 2;
    /// The goal stopped.
    pub const STOP: u8 = 3;
}

/// The selector read the cached shouldActivate answer of a plugin goal.
pub const ASKED_USE: u8 = 1;
/// The selector read the cached shouldStayActive answer of a plugin goal.
pub const ASKED_STAY: u8 = 2;

// Events kept for Java at most.
const MOST_EVENTS: usize = 64;

/// A goal a plugin added. Java answers its checks in the main window and runs it there.
pub(crate) struct PluginGoal {
    id: i32,
    can_use: bool,
    can_stay: bool,
    asked: u8,
    events: Vec<u8>,
}

impl PluginGoal {
    fn record(&mut self, event: u8) {
        if event != plugin_event::TICK || self.events.len() < MOST_EVENTS {
            self.events.push(event);
        }
    }
}

/// One goal as plugins see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoalInfo {
    /// Stable number of the goal within its mob.
    pub uid: u32,
    /// Vanilla goal key name.
    pub key: &'static str,
    /// Priority.
    pub priority: i32,
    /// Bits of the move, look, jump, target and unknown flags.
    pub flags: u8,
    /// True while the goal runs.
    pub running: bool,
    /// Java id of a plugin goal.
    pub plugin: Option<i32>,
}

/// What a plugin goal did since Java last looked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginGoalState {
    /// Java id of the goal.
    pub id: i32,
    /// True while the goal runs.
    pub running: bool,
    /// Which cached answers the selector read.
    pub asked: u8,
    /// Events in order.
    pub events: Vec<u8>,
}

/// A method of a vanilla goal a plugin runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoalCall {
    /// shouldActivate.
    CanUse,
    /// shouldStayActive.
    CanContinue,
    Start,
    Stop,
    Tick,
}

/// How a flying mob attacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FlyStyle {
    Ghast,
    Blaze,
    Charge,
}

struct Goal {
    priority: i32,
    flags: u8,
    running: bool,
    kind: Kind,
    uid: u32,
    removed: bool,
}

/// Vanilla GoalSelector with flag locking by priority.
#[derive(Default)]
pub(crate) struct GoalSelector {
    goals: Vec<Goal>,
    locked: [Option<usize>; 5],
    // Flags no goal may take while a rider leads the mob.
    off: u8,
    next_uid: u32,
    // Goals were marked removed and wait for the next selector tick to stop and go.
    removals: bool,
    // Vanilla goals plugins removed.
    detached: Vec<Goal>,
    /// The goal that breaks doors is in the list.
    pub breaks_doors: bool,
    // A skeleton shoots or fights by hand.
    shoots: Option<bool>,
}

// Removed vanilla goals kept for adding back at most.
const MOST_DETACHED: usize = 32;

// Goal tick delays are halved because goals update every other tick.
pub(super) fn reduced(ticks: i32) -> i32 {
    (ticks + 1) / 2
}

impl Kind {
    // The Paper VanillaGoal key name of the goal class this kind plays for a mob type.
    fn paper_key(&self, mob: &str) -> &'static str {
        use super::spells::{BLIND, FANGS, MIRROR, SUMMON_VEX, SpellGoal as S, WOLOLO};
        use super::trader::TraderGoal as T;
        use super::turtle::TurtleGoal as U;
        let mob = mob.strip_prefix("minecraft:").unwrap_or(mob);
        let spider = matches!(mob, "spider" | "cave_spider");
        let zombie = matches!(
            mob,
            "zombie" | "husk" | "frostbite" | "zombie_villager" | "zombified_piglin"
        );
        let horse = matches!(
            mob,
            "horse"
                | "donkey"
                | "mule"
                | "skeleton_horse"
                | "zombie_horse"
                | "llama"
                | "trader_llama"
                | "camel"
                | "camel_husk"
        );
        match self {
            Kind::Float => match mob {
                "fox" => "fox_float",
                _ => "float",
            },
            Kind::Panic { .. } => match mob {
                "fox" => "fox_panic",
                "rabbit" => "rabbit_panic",
                "panda" => "panda_panic",
                "turtle" => "turtle_panic",
                "cat" | "parrot" | "wolf" => "tamable_animal_panic",
                _ if horse => "horse_mount_panic",
                _ => "panic",
            },
            Kind::Stroll { .. } if mob == "turtle" => "turtle_random_stroll",
            Kind::Stroll { .. } if mob == "parrot" => "parrot_wander",
            Kind::Stroll { land: false, .. } => "random_stroll",
            Kind::Stroll { .. } => "water_avoiding_random_stroll",
            Kind::LookAtPlayer { .. } => match mob {
                "fox" => "fox_look_at_player",
                "panda" => "panda_look_at_player",
                _ => "look_at_player",
            },
            Kind::LookAround { .. } => "random_look_around",
            Kind::Melee { .. } => match mob {
                _ if spider => "spider_attack",
                "frostbite" => "ranged_zombie_melee_attack",
                _ if zombie => "zombie_attack",
                "drowned" => "drowned_attack",
                "polar_bear" => "polar_bear_melee_attack",
                "fox" => "fox_melee_attack",
                "panda" => "panda_attack",
                "ocelot" => "ocelot_attack",
                _ => "melee_attack",
            },
            Kind::Bite { .. } => "melee_attack",
            Kind::Target { .. } | Kind::Hunt { .. } | Kind::Sense => "nearest_attackable",
            Kind::Swell | Kind::Boom { .. } => "creeper_swell",
            Kind::Bow { .. } if mob == "drowned" => "drowned_trident_attack",
            Kind::Bow { .. } => "ranged_bow_attack",
            Kind::Leap { .. } => "leap_at",
            Kind::Tempt(_) => super::tempt::paper_key(mob),
            Kind::Avoid(_) => super::avoid::Avoid::paper_key(mob),
            Kind::Pet(t) => t.paper_key(),
            Kind::Golem(t) => t.paper_key(),
            Kind::Dolphin(t) => t.paper_key(),
            Kind::Rear(_) => "random_stand",
            Kind::Wild(_) => "run_around_like_crazy",
            Kind::Sun(t) => t.paper_key(),
            Kind::Fox(t) => t.paper_key(),
            Kind::Cat(t) => t.paper_key(),
            Kind::Panda(t) => t.paper_key(),
            Kind::Herd(t) => t.paper_key(),
            Kind::Squid(t) => t.paper_key(),
            Kind::Lava(_) => "strider_go_to_lava",
            Kind::Breed { .. } => match mob {
                "fox" => "fox_breed",
                "panda" => "panda_breed",
                "turtle" => "turtle_breed",
                _ => "breed",
            },
            Kind::FollowParent { .. } if mob == "fox" => "fox_follow_parent",
            Kind::FollowParent { .. } => "follow_parent",
            Kind::Fly { style, .. } => match style {
                FlyStyle::Ghast => "ghast_shoot_fireball",
                FlyStyle::Blaze => "blaze_attack",
                FlyStyle::Charge => "vex_charge_attack",
            },
            Kind::Wander { .. } => "random_stroll",
            Kind::EatBlock { .. } => "eat_block",
            Kind::OfferFlower { .. } => "iron_golem_offer_flower",
            Kind::Guardian(t) => t.paper_key(),
            Kind::Wither(t) => t.paper_key(),
            Kind::Cube(t) => t.name(),
            Kind::Stare(t) => t.name(),
            Kind::Goat(t) => t.paper_key(),
            Kind::Raider(t) => t.paper_key(),
            Kind::Crossbow(_) => "ranged_crossbow_attack",
            Kind::Feud(t) => t.paper_key(),
            Kind::FindShore(_) => "move_to_block",
            Kind::Perch(_) => "fox_perch_and_search",
            Kind::Sleep(_) => "fox_sleep",
            Kind::Turtle(t) => match t {
                U::LayEgg(_) => "turtle_lay_egg",
                U::GoToWater(_) => "turtle_go_to_water",
                U::GoHome { .. } => "turtle_go_home",
                U::Travel { .. } => "turtle_travel",
            },
            Kind::Spell(t) => match t {
                S::Ranged { .. } => "ranged_attack",
                S::RangedZombie { .. } => "ranged_zombie_ranged_attack",
                S::ShulkerAttack { .. } => "shulker_attack",
                S::ShulkerPeek { .. } => "shulker_peek",
                S::UseSpell { spell, .. } => match *spell {
                    SUMMON_VEX => "evoker_summon_spell",
                    FANGS => "evoker_attack_spell",
                    WOLOLO => "evoker_wololo_spell",
                    MIRROR => "illusioner_mirror_spell",
                    BLIND => "illusioner_blindness_spell",
                    _ => "spellcaster_casting_spell",
                },
                S::Casting if mob == "evoker" => "evoker_casting_spell",
                S::Casting => "spellcaster_casting_spell",
                S::HealRaiders { .. } => "raider_nearest_healable_raider",
            },
            Kind::Trader(t) => match t {
                T::Drink { .. } => "use_item",
                T::Trade => "villager_trade_with_player",
                T::Avoid { .. } => "avoid_entity",
                T::Panic { .. } => "panic",
                T::LookAtTrader { .. } => "villager_look_at_trading_player",
                T::Wander => "wandering_trader_wander_to_position",
                T::Restrict { .. } => "move_towards_restriction",
                T::Stroll { .. } => "water_avoiding_random_stroll",
                T::Interact { .. } => "interact",
                T::LookAtMob { .. } => "look_at_player",
            },
            Kind::Grief(t) => t.paper_key(),
            Kind::Loot(t) => t.paper_key(),
            Kind::Seek(t) => t.paper_key(mob),
            Kind::Sting(_) => "bee_attack",
            Kind::Bee(t) => t.paper_key(),
            Kind::Anger(t) => t.paper_key(),
            Kind::Drowned(t) => t.paper_key(),
            Kind::Spear(_) => "spear_use",
            Kind::Village(_) => "move_through_village",
            Kind::BreakDoor(t) => t.paper_key(),
            // Plugin goals carry their own key on the Java side.
            Kind::Plugin(_) => "plugin",
        }
    }

    // The vanilla class name of the goal this kind plays.
    fn debug_name(&self) -> &'static str {
        match self {
            Kind::Float => "FloatGoal",
            Kind::Panic { .. } => "PanicGoal",
            Kind::Stroll { land: false, .. } => "RandomStrollGoal",
            Kind::Stroll { .. } => "WaterAvoidingRandomStrollGoal",
            Kind::LookAtPlayer { .. } => "LookAtPlayerGoal",
            Kind::LookAround { .. } => "RandomLookAroundGoal",
            Kind::Melee { .. } | Kind::Bite { .. } => "MeleeAttackGoal",
            Kind::Target { .. } | Kind::Hunt { .. } | Kind::Sense => "NearestAttackableTargetGoal",
            Kind::Swell | Kind::Boom { .. } => "SwellGoal",
            Kind::Bow { .. } => "RangedBowAttackGoal",
            Kind::Leap { .. } => "LeapAtTargetGoal",
            Kind::Tempt(_) => "TemptGoal",
            Kind::Avoid(_) => "AvoidEntityGoal",
            Kind::Pet(t) => t.debug_name(),
            Kind::Golem(t) => t.debug_name(),
            Kind::Dolphin(t) => t.debug_name(),
            Kind::Rear(_) => "RandomStandGoal",
            Kind::Wild(_) => "RunAroundLikeCrazyGoal",
            Kind::Sun(t) => t.debug_name(),
            Kind::Fox(t) => t.debug_name(),
            Kind::Cat(t) => t.debug_name(),
            Kind::Panda(t) => t.debug_name(),
            Kind::Herd(t) => t.debug_name(),
            Kind::Squid(t) => t.debug_name(),
            Kind::Lava(_) => "StriderGoToLavaGoal",
            Kind::Breed { .. } => "BreedGoal",
            Kind::FollowParent { .. } => "FollowParentGoal",
            Kind::Fly { style, .. } => match style {
                FlyStyle::Ghast => "GhastShootFireballGoal",
                FlyStyle::Blaze => "BlazeAttackGoal",
                FlyStyle::Charge => "VexChargeAttackGoal",
            },
            Kind::Wander { .. } => "RandomStrollGoal",
            Kind::EatBlock { .. } => "EatBlockGoal",
            Kind::OfferFlower { .. } => "OfferFlowerGoal",
            Kind::Guardian(t) => t.debug_name(),
            Kind::Wither(t) => t.debug_name(),
            Kind::Spell(_) => "RangedAttackGoal",
            Kind::Cube(t) => t.debug_name(),
            Kind::Stare(t) => t.debug_name(),
            Kind::Goat(t) => t.debug_name(),
            Kind::Raider(t) => t.debug_name(),
            Kind::Crossbow(_) => "RangedCrossbowAttackGoal",
            Kind::Feud(t) => t.debug_name(),
            Kind::Turtle(_) => "TurtleGoal",
            Kind::FindShore(_) => "MoveToBlockGoal",
            Kind::Perch(_) => "PerchAndSearchGoal",
            Kind::Sleep(_) => "SleepGoal",
            Kind::Trader(_) => "WanderingTraderGoal",
            Kind::Grief(t) => t.debug_name(),
            Kind::Loot(t) => t.debug_name(),
            Kind::Seek(t) => t.debug_name(),
            Kind::Sting(_) => "BeeAttackGoal",
            Kind::Bee(t) => t.debug_name(),
            Kind::Anger(t) => t.debug_name(),
            Kind::Drowned(t) => t.debug_name(),
            Kind::Spear(_) => "SpearUseGoal",
            Kind::Village(_) => "MoveThroughVillageGoal",
            Kind::BreakDoor(t) => t.debug_name(),
            Kind::Plugin(_) => "PaperCustomGoal",
        }
    }
}

impl GoalSelector {
    /// Priority, running flag and class name of each non target goal.
    pub(crate) fn debug_goals(&self) -> Vec<(i32, bool, &'static str)> {
        self.goals
            .iter()
            .filter(|g| g.flags & TARGET == 0)
            .map(|g| (g.priority, g.running, g.kind.debug_name()))
            .collect()
    }

    // The goals that go for the player it is angry at and that answer universal anger.
    fn add_anger(&mut self, hunt: i32, universal: i32, kin: bool) {
        use super::anger::AngerGoal;
        self.add(hunt, TARGET, Kind::Anger(AngerGoal::hunt()));
        self.add(universal, 0, Kind::Anger(AngerGoal::Universal { kin }));
    }

    fn add(&mut self, priority: i32, flags: u8, kind: Kind) -> u32 {
        let uid = self.next_uid;
        self.next_uid += 1;
        self.goals.push(Goal {
            priority,
            flags,
            running: false,
            kind,
            uid,
            removed: false,
        });
        uid
    }

    /// Goals as plugins see them.
    pub(crate) fn infos(&self, mob: &str) -> Vec<GoalInfo> {
        self.goals
            .iter()
            .filter(|g| !g.removed)
            .map(|g| GoalInfo {
                uid: g.uid,
                key: g.kind.paper_key(mob),
                priority: g.priority,
                flags: g.flags,
                running: g.running,
                plugin: match &g.kind {
                    Kind::Plugin(p) => Some(p.id),
                    _ => None,
                },
            })
            .collect()
    }

    /// Adds a plugin goal.
    pub(crate) fn add_plugin(&mut self, id: i32, priority: i32, flags: u8) -> u32 {
        self.add(
            priority,
            flags & (MOVE | LOOK | JUMP | TARGET | UNKNOWN),
            Kind::Plugin(PluginGoal {
                id,
                can_use: false,
                can_stay: true,
                asked: 0,
                events: Vec::new(),
            }),
        )
    }

    /// Marks goals for removal by number. Returns how many were found.
    pub(crate) fn remove(&mut self, uids: &[u32]) -> usize {
        let mut n = 0;
        for g in &mut self.goals {
            if !g.removed && uids.contains(&g.uid) {
                g.removed = true;
                n += 1;
                if let Kind::Plugin(p) = &mut g.kind {
                    p.events.clear();
                }
            }
        }
        self.removals |= n > 0;
        n
    }

    /// Adds a removed vanilla goal back with a priority. A goal still present stays as it is.
    pub(crate) fn restore(&mut self, uid: u32, priority: i32) -> bool {
        if let Some(g) = self.goals.iter_mut().find(|g| g.uid == uid) {
            if !g.removed {
                return false;
            }
            // A goal not yet dropped never stopped.
            g.removed = false;
            g.priority = priority;
            return true;
        }
        let Some(at) = self.detached.iter().position(|g| g.uid == uid) else {
            return false;
        };
        let mut g = self.detached.remove(at);
        g.priority = priority;
        g.running = false;
        self.goals.push(g);
        true
    }

    /// Runs one method of a vanilla goal for a plugin.
    pub(crate) fn call<P>(
        &mut self,
        uid: u32,
        call: GoalCall,
        e: &mut Entity<P>,
        level: &impl Level,
        fx: &mut Vec<Effect>,
    ) -> Option<bool> {
        let g = self
            .goals
            .iter_mut()
            .chain(self.detached.iter_mut())
            .find(|g| g.uid == uid && !matches!(g.kind, Kind::Plugin(_)))?;
        let was = g.running;
        let out = match call {
            GoalCall::CanUse => can_use(g, e, level),
            GoalCall::CanContinue => can_continue(g, e, level),
            GoalCall::Start => {
                start(g, e, level, fx);
                true
            }
            GoalCall::Stop => {
                // The vanilla stop runs whether the selector thinks the goal runs or not.
                g.running = true;
                stop(g, e, level, fx);
                true
            }
            GoalCall::Tick => {
                tick(g, e, level, fx);
                true
            }
        };
        g.running = was;
        Some(out)
    }

    /// Takes what each plugin goal did since the last call.
    pub(crate) fn drain_plugin(&mut self) -> Vec<PluginGoalState> {
        self.goals
            .iter_mut()
            .filter(|g| !g.removed)
            .filter_map(|g| match &mut g.kind {
                Kind::Plugin(p) => Some(PluginGoalState {
                    id: p.id,
                    running: g.running,
                    asked: std::mem::take(&mut p.asked),
                    events: std::mem::take(&mut p.events),
                }),
                _ => None,
            })
            .collect()
    }

    /// Stores the answers Java gave for a plugin goal.
    pub(crate) fn answer_plugin(&mut self, id: i32, can_use: Option<bool>, can_stay: Option<bool>) {
        for g in &mut self.goals {
            if let Kind::Plugin(p) = &mut g.kind
                && p.id == id
            {
                if let Some(v) = can_use {
                    p.can_use = v;
                }
                if let Some(v) = can_stay {
                    p.can_stay = v;
                }
            }
        }
    }

    // Stops removed goals that still run and drops them.
    fn apply_removals<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        if !std::mem::take(&mut self.removals) {
            return;
        }
        for g in &mut self.goals {
            if g.removed && g.running {
                if matches!(g.kind, Kind::Plugin(_)) {
                    g.running = false;
                } else {
                    stop(g, e, level, fx);
                }
            }
        }
        let (gone, kept): (Vec<Goal>, Vec<Goal>) = std::mem::take(&mut self.goals)
            .into_iter()
            .partition(|g| g.removed);
        self.goals = kept;
        for mut g in gone {
            if !matches!(g.kind, Kind::Plugin(_)) {
                g.removed = false;
                self.detached.push(g);
            }
        }
        if self.detached.len() > MOST_DETACHED {
            let extra = self.detached.len() - MOST_DETACHED;
            self.detached.drain(..extra);
        }
        self.locked = [None; 5];
        for (i, g) in self.goals.iter().enumerate() {
            if g.running {
                for (fi, &f) in FLAGS.iter().enumerate() {
                    if g.flags & f != 0 {
                        self.locked[fi] = Some(i);
                    }
                }
            }
        }
    }

    /// Adds or takes the goal that breaks doors.
    pub fn set_break_door(&mut self, on: bool) {
        if self.breaks_doors == on {
            return;
        }
        self.breaks_doors = on;
        if on {
            let goal = super::village_walk::BreakDoor::new();
            self.add(1, 0, Kind::BreakDoor(goal));
            return;
        }
        for g in &mut self.goals {
            if matches!(g.kind, Kind::BreakDoor(_)) {
                g.removed = true;
                self.removals = true;
            }
        }
    }

    /// Starts the work on a door over.
    pub(crate) fn restart_break_door(&mut self) {
        for g in &mut self.goals {
            if let Kind::BreakDoor(t) = &mut g.kind {
                t.restart();
            }
        }
    }

    /// Adds the trident throw of a drowned.
    pub fn add_trident(&mut self) {
        self.add(
            2,
            MOVE | LOOK,
            Kind::Bow {
                speed: 1.0,
                interval: 40,
                radius_sqr: 400.0,
                attack_time: -1,
                see_time: 0,
                draw: 0,
            },
        );
    }

    /// Tells the wake up friends goal of a silverfish that it was hurt.
    pub(crate) fn notify_hurt(&mut self) {
        for g in &mut self.goals {
            if let Kind::Grief(t) = &mut g.kind {
                t.notify_hurt();
            }
        }
    }

    /// The timer of the beam of a guardian.
    pub(crate) fn laser(&mut self) -> Option<&mut i32> {
        self.goals.iter_mut().find_map(|g| match &mut g.kind {
            Kind::Guardian(super::guardian::GuardianGoal::Laser { time }) => Some(time),
            _ => None,
        })
    }

    /// The timer of the beam of a guardian to read.
    pub(crate) fn laser_time(&self) -> Option<i32> {
        self.goals.iter().find_map(|g| match &g.kind {
            Kind::Guardian(super::guardian::GuardianGoal::Laser { time }) => Some(*time),
            _ => None,
        })
    }

    /// The block changing goals.
    pub(crate) fn griefs_mut(&mut self) -> impl Iterator<Item = &mut super::grief::GriefGoal> {
        self.goals
            .iter_mut()
            .chain(&mut self.detached)
            .filter_map(|g| match &mut g.kind {
                Kind::Grief(t) => Some(t),
                _ => None,
            })
    }

    /// The block changing goals to read.
    pub(crate) fn griefs(&self) -> impl Iterator<Item = &super::grief::GriefGoal> {
        self.goals
            .iter()
            .chain(&self.detached)
            .filter_map(|g| match &g.kind {
                Kind::Grief(t) => Some(t),
                _ => None,
            })
    }

    /// Aims the ram goal at a victim. False without a ram goal.
    pub(crate) fn ram(&mut self, target: i32) -> bool {
        let mut found = false;
        for g in &mut self.goals {
            if let Kind::Goat(t) = &mut g.kind {
                found |= t.aim(target);
            }
        }
        found
    }

    /// Lets a goat ram at once.
    #[cfg(test)]
    pub(super) fn ready_goat(&mut self) {
        for g in &mut self.goals {
            if let Kind::Goat(t) = &mut g.kind {
                t.make_ready();
            }
        }
    }

    /// Ticks before a goat rams or leaps again.
    pub(super) fn goat_pause(&self, what: Pause, age: u32) -> Option<i32> {
        self.goals.iter().find_map(|g| match &g.kind {
            Kind::Goat(t) => t.pause(what, age),
            _ => None,
        })
    }

    /// Sets a timer of a goat. False for any other name.
    pub(super) fn set_goat_pause(&mut self, name: &str, age: u32, ticks: i32) -> bool {
        let what = match name {
            "ram_cooldown_ticks" => Pause::Ram,
            "long_jump_cooling_down" => Pause::Leap,
            _ => return false,
        };
        for g in &mut self.goals {
            if let Kind::Goat(t) = &mut g.kind {
                t.set_pause(what, age, ticks);
            }
        }
        true
    }

    /// True while a goat is in the middle of a leap.
    pub(super) fn leaps(&self) -> bool {
        let leaps = |g: &Goal| matches!(&g.kind, Kind::Goat(t) if t.firm());
        self.goals.iter().any(leaps)
    }

    /// Ticks before the mob follows food again.
    pub(super) fn food_pause(&self) -> Option<i32> {
        self.goals.iter().find_map(|g| match &g.kind {
            Kind::Tempt(t) => Some(t.calm.saturating_mul(2)),
            _ => None,
        })
    }

    /// Sets the ticks before the mob follows food again.
    pub(super) fn set_food_pause(&mut self, ticks: i32) -> bool {
        let mut found = false;
        for g in &mut self.goals {
            if let Kind::Tempt(t) = &mut g.kind {
                t.calm = reduced(ticks);
                found = true;
            }
        }
        found
    }

    /// True while the mob walks after food.
    pub fn tempted(&self) -> bool {
        self.goals
            .iter()
            .any(|g| g.running && matches!(g.kind, Kind::Tempt(..)))
    }

    /// True while a panic goal runs.
    pub fn panicking(&self) -> bool {
        self.goals
            .iter()
            .any(|g| g.running && matches!(g.kind, Kind::Panic { .. }))
    }

    fn can_replace(&self, g: usize) -> bool {
        let goal = &self.goals[g];
        if goal.removed || goal.flags & self.off != 0 {
            return false;
        }
        FLAGS.iter().enumerate().all(|(i, &f)| {
            goal.flags & f == 0
                || self.locked[i].is_none_or(|l| {
                    let old = &self.goals[l];
                    let firm = match &old.kind {
                        Kind::Dolphin(d) => d.firm(),
                        Kind::Fox(f) => f.firm(),
                        Kind::Panda(p) => p.firm(),
                        Kind::Goat(g) => g.firm(),
                        _ => false,
                    };
                    !firm && old.priority > goal.priority
                })
        })
    }

    /// Leaves walking, jumping and looking to a rider or takes them back.
    pub(super) fn set_led(&mut self, led: bool) {
        self.off = if led { MOVE | JUMP | LOOK } else { 0 };
    }

    /// Full selection pass.
    pub fn tick<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        self.apply_removals(e, level, fx);
        for i in 0..self.goals.len() {
            let g = &mut self.goals[i];
            if g.running && (g.flags & self.off != 0 || !can_continue(g, e, level)) {
                stop(&mut self.goals[i], e, level, fx);
            }
        }
        for slot in &mut self.locked {
            if slot.is_some_and(|g| !self.goals[g].running) {
                *slot = None;
            }
        }
        for i in 0..self.goals.len() {
            if self.goals[i].running
                || !self.can_replace(i)
                || !can_use(&mut self.goals[i], e, level)
            {
                continue;
            }
            for (fi, &f) in FLAGS.iter().enumerate() {
                if self.goals[i].flags & f == 0 {
                    continue;
                }
                if let Some(old) = self.locked[fi] {
                    stop(&mut self.goals[old], e, level, fx);
                }
                self.locked[fi] = Some(i);
            }
            start(&mut self.goals[i], e, level, fx);
        }
        self.tick_running(e, level, true, fx);
    }

    /// Ticks running goals, all of them or only those that need every tick.
    pub fn tick_running<P>(
        &mut self,
        e: &mut Entity<P>,
        level: &impl Level,
        all: bool,
        fx: &mut Vec<Effect>,
    ) {
        self.apply_removals(e, level, fx);
        for g in &mut self.goals {
            if g.running && (all || every_tick(g)) {
                tick(g, e, level, fx);
            }
        }
    }
}

// The area an iron golem offers its poppy in.
fn gift_area<P>(e: &Entity<P>) -> Aabb {
    e.bbox().inflate(6.0, 2.0, 6.0)
}

// The nearest villager or copper golem within six blocks.
fn gift_candidate<P>(e: &Entity<P>, level: &impl Level) -> Option<i32> {
    let mut near = Vec::new();
    level.entities_near(&gift_area(e), &mut near);
    let pos = e.pos;
    near.into_iter()
        .filter(|n| {
            n.id != e.id
                && n.alive
                && n.pos.distance_sqr(pos) <= 36.0
                && crate::ext::in_entity_tag(n.kind, "minecraft:candidate_for_iron_golem_gift")
        })
        .min_by(|a, b| a.pos.distance_sqr(pos).total_cmp(&b.pos.distance_sqr(pos)))
        .map(|n| n.id)
}

// Eye height position of the entity offered the poppy while it is in the area.
fn gift_pos<P>(e: &Entity<P>, level: &impl Level, id: i32) -> Option<Vec3> {
    let mut near = Vec::new();
    level.entities_near(&gift_area(e), &mut near);
    let n = near.into_iter().find(|n| n.id == id)?;
    Some(n.pos + Vec3::new(0.0, f64::from(n.size.eye), 0.0))
}

// Grass under or around a sheep it may eat.
fn grazeable<P>(e: &Entity<P>, level: &impl Level) -> bool {
    let p = [
        crate::math::mth::floor(e.pos.x),
        crate::math::mth::floor(e.pos.y),
        crate::math::mth::floor(e.pos.z),
    ];
    let here = level.block(p[0], p[1], p[2]);
    super::control::in_block_tag(here, "minecraft:edible_for_sheep")
        || magnetite_data::blocks::block_of_state(level.block(p[0], p[1] - 1, p[2]))
            .is_some_and(|b| b.name == "minecraft:grass_block")
}

// The change block event of a grazing sheep.
fn grazing_cancelled<P>(e: &Entity<P>, level: &impl Level, p: [i32; 3]) -> bool {
    let griefing = level.mob_griefing();
    if !crate::entity_events::listening_change_block() {
        return !griefing;
    }
    let here = level.block(p[0], p[1], p[2]);
    let (at, to) = if super::control::in_block_tag(here, "minecraft:edible_for_sheep") {
        (p, "minecraft:air")
    } else {
        ([p[0], p[1] - 1, p[2]], "minecraft:dirt")
    };
    let state = magnetite_data::blocks::default_state(to).unwrap_or(0);
    let who = crate::entity_events::Who::of(e);
    crate::entity_events::change_block_as(who, at, state, !griefing)
}

// Strikes back at whatever hurt the mob.
fn revenge() -> Kind {
    Kind::Seek(super::targets::TargetGoal::revenge())
}

fn every_tick(g: &Goal) -> bool {
    matches!(
        g.kind,
        Kind::Float
            | Kind::LookAround { .. }
            | Kind::Melee { .. }
            | Kind::Swell
            | Kind::Bow { .. }
            | Kind::Breed { .. }
            | Kind::Fly { .. }
            | Kind::Goat(_)
            | Kind::Boom { .. }
            | Kind::Bite { .. }
            | Kind::Sting(_)
    ) || matches!(&g.kind, Kind::Turtle(t) if t.every_tick())
        || matches!(&g.kind, Kind::Spell(t) if t.every_tick())
        || matches!(&g.kind, Kind::Grief(t) if t.every_tick())
        || matches!(&g.kind, Kind::Drowned(t) if t.every_tick())
        || matches!(&g.kind, Kind::BreakDoor(_) | Kind::Lava(_))
        || matches!(&g.kind, Kind::Cat(t) if t.every_tick())
        || matches!(&g.kind, Kind::Squid(t) if t.every_tick())
        || matches!(&g.kind, Kind::Bee(t) if t.every_tick())
        || matches!(&g.kind, Kind::Raider(t) if t.every_tick())
        || matches!(&g.kind, Kind::Crossbow(_))
        || matches!(&g.kind, Kind::Guardian(t) if t.every_tick())
        || matches!(&g.kind, Kind::Cube(t) if t.every_tick())
}

pub(crate) fn should_panic<P>(e: &mut Entity<P>, now: u64) -> bool {
    let name = e.m().x.name;
    if name == "fox" && e.fox_defends() {
        return false;
    }
    // These flee only from harm from the world.
    let armadillo = name == "armadillo";
    let stoic = armadillo || name == "wolf" || name == "panda";
    let tag = if stoic || name == "polar_bear" && !e.is_young() {
        "minecraft:panic_environmental_causes"
    } else {
        "minecraft:panic_causes"
    };
    armadillo && e.m().x.fire_ticks > 0
        || e.m()
            .last_damage
            .is_some_and(|(src, at)| now.saturating_sub(at) <= 40 && src.is(tag))
}

// A ray between the eyes must not hit a block.
pub(super) fn line_of_sight<P>(e: &Entity<P>, level: &impl Level, p: &NearPlayer) -> bool {
    let from = Vec3::new(e.pos.x, e.pos.y + e.eye_height(), e.pos.z);
    let to = Vec3::new(p.pos.x, p.pos.y + p.eye_height, p.pos.z);
    e.clip(level, from, to).is_none()
}

/// Walks or swims or flies to a place.
pub(super) fn go<P>(e: &mut Entity<P>, level: &impl Level, to: Vec3, speed: f64) {
    if e.m().x.steers() {
        e.m().x.fly_to = Some(to);
        e.m().x.fly_speed = speed;
    } else {
        nav::move_to(e, level, to, speed);
    }
}

/// Stands still.
pub(super) fn halt<P>(e: &mut Entity<P>) {
    let m = e.m();
    m.nav.stop();
    if m.x.fly_mode != 0 {
        m.x.fly_to = None;
        m.x.fly_speed = 1.0;
    }
}

// Whom plugins let a mob go after. Nobody when they refuse.
pub(super) fn chosen<P>(e: &Entity<P>, level: &impl Level, id: i32, why: &str) -> Option<i32> {
    use crate::entity_events::{Who, listening_target, target_who};
    if !listening_target() {
        return Some(id);
    }
    target_who(Who::of(e), Who::at(level, id), why).flatten()
}

// Ticks between two arrows. Skeletons shoot faster on hard.
fn bow_interval<P>(e: &Entity<P>, level: &impl Level, usual: i32) -> i32 {
    let hard = level.difficulty() == 3;
    match e.kind.name {
        "minecraft:skeleton" | "minecraft:stray" | "minecraft:wither_skeleton" => {
            if hard {
                20
            } else {
                40
            }
        }
        "minecraft:bogged" | "minecraft:parched" => {
            if hard {
                50
            } else {
                70
            }
        }
        _ => usual,
    }
}

// True once the mob is where it wanted to go.
fn arrived<P>(e: &mut Entity<P>) -> bool {
    let m = e.m();
    if m.x.steers() {
        m.x.fly_to.is_none()
    } else {
        m.nav.is_done()
    }
}

// Where a scared mob runs. A burning one looks for water first.
fn flee_spot<P>(e: &mut Entity<P>, level: &impl Level) -> Option<Vec3> {
    if let Some(water) = e.water_to_douse(level) {
        return Some(water);
    }
    if !e.m().x.steers() {
        return nav::random_pos(e, level, 5, 4, false);
    }
    let swims = e.m().x.fly_mode == 2;
    (0..10).find_map(|_| {
        let d = super::random_pos::direction(&mut e.rng, 5, 4);
        let at = e.pos + Vec3::new(f64::from(d[0]), f64::from(d[1]), f64::from(d[2]));
        let p = crate::gameevent::containing(at.to_array());
        let s = level.block(p[0], p[1], p[2]);
        let wet = magnetite_data::blocks::fluid(s) == magnetite_data::blocks::Fluid::Water;
        (wet == swims && !nav::blocked(s)).then_some(at)
    })
}

pub(super) fn live_target<P>(e: &mut Entity<P>, level: &impl Level) -> Option<NearPlayer> {
    let id = e.m().x.target?;
    level
        .player(id)
        .or_else(|| level.living(id))
        .filter(|p| p.attackable)
}

// Vanilla default melee reach beyond the hitbox.
const MELEE_REACH: f64 = 0.8284271247461903;

pub(super) fn light_here<P>(e: &Entity<P>, level: &impl Level) -> i32 {
    level.light_at(
        crate::math::mth::floor(e.pos.x),
        crate::math::mth::floor(e.pos.y),
        crate::math::mth::floor(e.pos.z),
    )
}

fn near_kin<P>(e: &Entity<P>, level: &impl Level, range: f64, out: &mut Vec<NearEntity>) {
    let area = Aabb::new(e.pos, e.pos).inflate(range, range / 2.0, range);
    out.clear();
    level.entities_near(&area, out);
    out.retain(|n| n.id != e.id && n.alive && n.kind == e.kind.id);
}

/// The main hand swing with the attack animation of the held item.
pub(crate) fn swing_for_attack<P>(e: &Entity<P>, fx: &mut Vec<Effect>) {
    let swing = crate::item_info::swing_packet(e.id, 0, &e.equipment(0), true);
    fx.push(Effect::Tracking {
        id: e.id,
        packet: std::sync::Arc::new(swing.to_bytes()),
    });
}

// Attack animation event and sound of mobs that slam.
fn attack_animation<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    target: i32,
    dmg: f32,
    fx: &mut Vec<Effect>,
) -> f32 {
    let name = e.m().x.name;
    if !matches!(
        name,
        "iron_golem" | "ravager" | "hoglin" | "zoglin" | "warden" | "creaking"
    ) {
        return dmg;
    }
    e.broadcast_event(4, fx);
    match name {
        "iron_golem" => {
            e.play_sound("minecraft:entity.iron_golem.attack", 1.0, 1.0, fx);
            fx.push(Effect::Push {
                target,
                vel: Vec3::new(0.0, 0.4000000059604645, 0.0),
            });
            let whole = dmg as i32;
            if whole > 0 {
                dmg / 2.0 + e.rng.next_int(whole) as f32
            } else {
                dmg
            }
        }
        "ravager" => {
            e.ravager_attacked();
            e.play_sound("minecraft:entity.ravager.attack", 1.0, 1.0, fx);
            dmg
        }
        "hoglin" | "zoglin" => {
            let pitch = e.voice_pitch();
            let sound = format!("minecraft:entity.{name}.attack");
            e.play_sound(&sound, 1.0, pitch, fx);
            e.hoglin_bites(target, level, fx);
            e.hoglin_damage(dmg, level)
        }
        "warden" => {
            let pitch = e.voice_pitch();
            e.play_sound("minecraft:entity.warden.attack_impact", 10.0, pitch, fx);
            dmg
        }
        _ => dmg,
    }
}

pub(super) fn within_reach<P>(e: &Entity<P>, t: &NearPlayer) -> bool {
    let b = e.bbox().inflate(MELEE_REACH, 0.0, MELEE_REACH);
    let tb = Aabb::of_entity(t.pos, 0.6, (t.eye_height + 0.18) as f32);
    b.intersects(&tb)
}

fn closest<P>(e: &Entity<P>, list: impl Iterator<Item = NearEntity>) -> Option<i32> {
    let pos = e.pos;
    list.min_by(|a, b| a.pos.distance_sqr(pos).total_cmp(&b.pos.distance_sqr(pos)))
        .map(|n| n.id)
}

// The closest mob it can have a baby with.
fn mate_near<P>(e: &Entity<P>, level: &impl Level, range: f64) -> Option<NearEntity> {
    let mut near = Vec::new();
    level.entities_near(&e.bbox().inflate(range, range, range), &mut near);
    let pos = e.pos;
    near.into_iter()
        .filter(|n| {
            n.id != e.id
                && n.alive
                && n.love
                && n.adult
                && super::state::mates(e.kind.name, crate::entity::kind_name(n.kind))
                && n.pos.distance_sqr(pos) <= range * range
                && (!super::state::only_tame(e.kind.name) || level.tamed(n.id))
        })
        .min_by(|a, b| a.pos.distance_sqr(pos).total_cmp(&b.pos.distance_sqr(pos)))
}

/// False once a plugin stopped a cube mob from wandering.
pub(crate) fn cube_wanders<P>(e: &Entity<P>) -> bool {
    e.nbt_rest
        .as_ref()
        .and_then(|r| r.get("Paper.canWander"))
        .and_then(magnetite_nbt::Tag::as_i64)
        != Some(0)
}

fn can_use<P>(g: &mut Goal, e: &mut Entity<P>, level: &impl Level) -> bool {
    match &mut g.kind {
        Kind::Turtle(t) => super::turtle::can_use(t, e, level),
        Kind::FindShore(t) => t.can_use(e, level),
        Kind::Perch(t) => t.can_use(e, level),
        Kind::Sleep(t) => t.can_use(e, level),
        Kind::Spell(t) => super::spells::can_use(t, e, level),
        Kind::Trader(t) => super::trader::can_use(t, e, level),
        Kind::Grief(t) => super::grief::can_use(t, e, level),
        Kind::Loot(t) => t.can_use(e, level),
        Kind::Seek(t) => super::targets::can_use(t, e, level),
        Kind::Tempt(t) => super::tempt::can_use(t, e, level),
        Kind::Avoid(t) => super::avoid::can_use(t, e, level),
        Kind::Pet(t) => super::pets::can_use(t, e, level),
        Kind::Golem(t) => super::golem_walks::can_use(t, e, level),
        Kind::Dolphin(t) => t.can_use(e, level),
        Kind::Bee(t) => t.can_use(e, level),
        Kind::Rear(t) => t.can_use(e),
        Kind::Wild(t) => t.can_use(e, level),
        Kind::Sun(t) => t.can_use(e, level),
        Kind::Fox(t) => t.can_use(e, level),
        Kind::Cat(t) => t.can_use(e, level),
        Kind::Panda(t) => t.can_use(e, level),
        Kind::Herd(t) => t.can_use(e, level),
        Kind::Squid(t) => t.can_use(e, level),
        Kind::Lava(t) => t.can_use(e, level),
        Kind::Sting(_) => e.may_sting(level),
        Kind::Anger(t) => t.can_use(e, level),
        Kind::Drowned(t) => super::drowned::can_use(t, e, level),
        Kind::Spear(_) => super::spear::can_use(e, level),
        Kind::Village(t) => t.can_use(e, level),
        Kind::BreakDoor(t) => t.can_use(e, level),
        Kind::Cube(t) => super::cube::can_use(t, e, level),
        Kind::Stare(t) => super::stare::can_use(t, e, level),
        Kind::Plugin(p) => {
            // Each answer serves one selection.
            p.asked |= ASKED_USE;
            std::mem::take(&mut p.can_use)
        }
        Kind::EatBlock { .. } => {
            let baby = e.m().x.age < 0;
            e.rng.next_int(reduced(if baby { 50 } else { 1000 })) == 0 && grazeable(e, level)
        }
        Kind::OfferFlower { gift, .. } => {
            if !level.is_day() || e.rng.next_int(8000) != 0 {
                return false;
            }
            *gift = gift_candidate(e, level);
            gift.is_some()
        }
        Kind::Float => e.water_height > e.fluid_jump_threshold() || e.in_lava,
        Kind::Panic { target, .. } => {
            if !should_panic(e, level.tick()) {
                return false;
            }
            match flee_spot(e, level) {
                Some(p) => {
                    *target = p;
                    true
                }
                None => false,
            }
        }
        Kind::Stroll {
            interval,
            wanted,
            land,
            ..
        } => {
            if e.m().x.name == "turtle" && !e.turtle_may_stroll() {
                return false;
            }
            if e.m().no_action_time >= 100 || e.rng.next_int(reduced(*interval)) != 0 {
                return false;
            }
            let pos = if e.m().x.name == "parrot" {
                super::flutter::next_spot(e, level)
            } else if e.in_water {
                nav::random_pos(e, level, 15, 7, true)
                    .or_else(|| nav::random_pos(e, level, 10, 7, false))
            } else if *land && e.rng.next_float() >= 0.001 {
                nav::random_pos(e, level, 10, 7, true)
            } else {
                nav::random_pos(e, level, 10, 7, false)
            };
            match pos {
                Some(p) => {
                    *wanted = p;
                    true
                }
                None => false,
            }
        }
        Kind::LookAtPlayer {
            range,
            probability,
            target,
            ..
        } => {
            if e.rng.next_float() >= *probability {
                return false;
            }
            *target = level.nearest_player(e.pos, *range).map(|p| p.id);
            let name = e.m().x.name;
            target.is_some()
                && !(name == "fox" && e.fox_intent())
                && (name != "panda" || e.panda_can_act())
        }
        Kind::LookAround { .. } => e.rng.next_float() < 0.02,
        Kind::Melee {
            last_check, path, ..
        } => {
            let name = e.m().x.name;
            if name == "panda" && !e.panda_can_act() || name == "fox" && e.fox_rests() {
                return false;
            }
            let now = level.tick();
            if now.saturating_sub(*last_check) < 20 {
                return false;
            }
            *last_check = now;
            let Some(t) = live_target(e, level) else {
                return false;
            };
            *path = nav::plan_for(e, level, containing(t.pos.to_array()), Some(t.id), 0);
            (path.is_some() || within_reach(e, &t)) && super::drowned::may_attack(e, level)
        }
        Kind::Target { interval, .. } => {
            // A witch that just chose a raider to heal leaves players be.
            if e.witch_heal_cooldown() > 0 {
                return false;
            }
            if *interval > 0 && e.rng.next_int(reduced(*interval)) != 0 {
                return false;
            }
            let range = e.m().follow_range;
            let Some(p) = super::targets::nearest_player(e, level, range) else {
                return false;
            };
            // Cubes and ghasts only hunt players on about their own height.
            let level_only = e.hops() || e.kind.name == "minecraft:ghast";
            if level_only && (p.pos.y - e.pos.y).abs() > 4.0 {
                return false;
            }
            // A drowned hunts players by day only in the water.
            if e.kind.name == "minecraft:drowned" && !super::drowned::ok_target(e.dim, level, p.id)
            {
                return false;
            }
            e.set_target(level, Some(p.id), reason::CLOSEST_PLAYER);
            true
        }
        Kind::Goat(t) => t.can_use(e, level),
        Kind::Feud(t) => t.can_use(e, level),
        Kind::Sense => {
            if e.rng.next_int(reduced(5)) != 0 {
                return false;
            }
            let range = e.m().follow_range;
            let Some(p) = level.nearest_attackable(e.pos, range) else {
                return false;
            };
            // Walking makes vibrations through walls.
            if level.quiet(p.id) && p.pos.distance_sqr(e.pos) > 36.0 {
                return false;
            }
            e.set_target(level, Some(p.id), reason::CLOSEST_PLAYER);
            true
        }
        Kind::Raider(t) => t.can_use(e, level),
        Kind::Crossbow(t) => t.can_use(e, level),
        Kind::Boom { cd, .. } => {
            *cd -= 1;
            let Some(t) = live_target(e, level) else {
                return false;
            };
            let d = t.pos.distance_sqr(e.pos);
            *cd <= 0 && d > 6.0 && d < 225.0 && line_of_sight(e, level, &t)
        }
        Kind::Bite { .. } => live_target(e, level).is_some(),
        Kind::Hunt { range, prey } => {
            if e.rng.next_int(reduced(5)) != 0 {
                return false;
            }
            let area = Aabb::new(e.pos, e.pos).inflate(*range, *range / 2.0, *range);
            let mut near = Vec::new();
            level.entities_near(&area, &mut near);
            let pos = e.pos;
            let best = closest(
                e,
                near.into_iter().filter(|n| {
                    !n.is_player
                        && n.alive
                        && n.id != e.id
                        && prey.contains(&crate::entity::kind_name(n.kind))
                        && n.pos.distance_sqr(pos) <= *range * *range
                }),
            );
            if let Some(id) = best {
                e.set_target(level, Some(id), reason::CLOSEST_ENTITY);
                true
            } else {
                false
            }
        }
        Kind::Swell => {
            let swell_dir = e.m().x.swell_dir;
            let near = live_target(e, level).is_some_and(|t| t.pos.distance_sqr(e.pos) < 9.0);
            swell_dir > 0 || near
        }
        Kind::Bow { .. } => live_target(e, level).is_some(),
        Kind::Leap { .. } => {
            let Some(t) = live_target(e, level) else {
                return false;
            };
            if !e.on_ground {
                return false;
            }
            let d = t.pos.distance_sqr(e.pos);
            (4.0..=16.0).contains(&d) && e.rng.next_int(reduced(5)) == 0
        }
        Kind::Breed { partner, .. } => {
            let (love, age) = {
                let m = e.m();
                (m.x.love, m.x.age)
            };
            if love <= 0 || age != 0 || e.has_egg() {
                return false;
            }
            if super::state::only_tame(e.kind.name) && !e.has_owner() {
                return false;
            }
            *partner = mate_near(e, level, 8.0).map(|n| n.id);
            partner.is_some() && (e.m().x.name != "panda" || e.panda_finds_bamboo(level))
        }
        Kind::Fly { .. } => live_target(e, level).is_some(),
        Kind::Guardian(t) => t.can_use(e, level),
        Kind::Wither(t) => t.can_use(e, level),
        Kind::Wander { .. } => e.m().x.fly_to.is_none(),
        Kind::FollowParent { parent, delay, .. } => {
            if e.m().x.age >= 0 || e.m().x.name == "fox" && e.fox_defends() {
                return false;
            }
            let mut near = Vec::new();
            near_kin(e, level, 8.0, &mut near);
            near.retain(|n| n.adult);
            let best = closest(e, near.iter().copied());
            let far = |n: &&NearEntity| Some(n.id) == best && n.pos.distance_sqr(e.pos) >= 9.0;
            *parent = near.iter().find(far).map(|n| n.id);
            *delay = 0;
            let Some(id) = *parent else {
                return false;
            };
            // Plugins hear of the walks that a brain decides on.
            if super::state::follows_by_brain(e.m().x.name) {
                *parent = chosen(e, level, id, reason::FOLLOW_LEADER);
            }
            parent.is_some()
        }
    }
}

fn can_continue<P>(g: &mut Goal, e: &mut Entity<P>, level: &impl Level) -> bool {
    match &mut g.kind {
        Kind::Turtle(t) => super::turtle::can_continue(t, e, level),
        Kind::FindShore(t) => t.can_continue(e),
        Kind::Perch(t) => t.can_continue(),
        Kind::Sleep(t) => t.can_continue(e, level),
        Kind::Spell(t) => super::spells::can_continue(t, e, level),
        Kind::Trader(t) => super::trader::can_continue(t, e, level),
        Kind::Grief(t) => super::grief::can_continue(t, e, level),
        Kind::Loot(t) => t.can_continue(e, level),
        Kind::Seek(t) => super::targets::can_continue(t, e, level),
        Kind::Tempt(t) => super::tempt::can_continue(t, e, level),
        Kind::Avoid(_) => super::avoid::can_continue(e),
        Kind::Pet(t) => super::pets::can_continue(t, e, level),
        Kind::Golem(t) => super::golem_walks::can_continue(t, e, level),
        Kind::Dolphin(t) => t.can_continue(e, level),
        Kind::Bee(t) => t.can_continue(e, level),
        Kind::Rear(_) => false,
        Kind::Wild(_) => Wild::can_continue(e),
        Kind::Sun(t) => t.can_continue(e, level),
        Kind::Fox(t) => t.can_continue(e, level),
        Kind::Cat(t) => t.can_continue(e, level),
        Kind::Panda(t) => t.can_continue(e),
        Kind::Herd(t) => t.can_continue(e, level),
        Kind::Squid(t) => t.can_use(e, level),
        Kind::Lava(t) => t.can_continue(e, level),
        Kind::Sting(_) => e.may_sting(level),
        Kind::Anger(t) => t.can_continue(e, level),
        Kind::Drowned(t) => super::drowned::can_continue(t, e, level),
        Kind::Spear(t) => super::spear::can_continue(t, e, level),
        Kind::Village(t) => t.can_continue(e),
        Kind::BreakDoor(t) => t.can_continue(e, level),
        Kind::Cube(t) => super::cube::can_continue(t, e, level),
        Kind::Stare(t) => super::stare::can_continue(t, e, level),
        Kind::Plugin(p) => {
            p.asked |= ASKED_STAY;
            p.can_stay
        }
        Kind::EatBlock { timer } => *timer > 0,
        Kind::OfferFlower { timer, .. } => *timer > 0,
        Kind::Float => e.water_height > e.fluid_jump_threshold() || e.in_lava,
        // A panda that sits forgets its panic.
        Kind::Panic { .. } if e.m().x.name == "panda" && e.panda_sits() => {
            halt(e);
            false
        }
        Kind::Panic { .. } | Kind::Stroll { .. } => !arrived(e),
        Kind::LookAtPlayer {
            range,
            target,
            look_time,
            ..
        } => match target.and_then(|id| level.player(id)) {
            Some(p) => p.pos.distance_sqr(e.pos) <= *range * *range && *look_time > 0,
            None => false,
        },
        Kind::LookAround { look_time, .. } => *look_time >= 0,
        Kind::Melee { follow_unseen, .. } => {
            let follow = *follow_unseen;
            // Spiders lose interest in bright light.
            if e.kind.name.ends_with("spider")
                && light_here(e, level) >= super::targets::SPIDER_BRIGHT
                && e.rng.next_int(100) == 0
            {
                e.set_target(level, None, reason::FORGOT_TARGET);
                return false;
            }
            if live_target(e, level).is_none() || !super::drowned::may_attack(e, level) {
                return false;
            }
            follow || !e.m().nav.is_done()
        }
        Kind::Target {
            must_see, unseen, ..
        } => super::targets::keeps_target(e, level, must_see.then_some(unseen), 60),
        Kind::Goat(t) => t.can_continue(e, level),
        Kind::Boom { timer, .. } => *timer < 40,
        Kind::Feud(t) => t.can_continue(e, level),
        Kind::Sense => {
            let r = e.m().follow_range * 1.5;
            live_target(e, level).is_some_and(|t| t.pos.distance_sqr(e.pos) <= r * r)
        }
        Kind::Raider(t) => t.can_continue(e, level),
        Kind::Crossbow(t) => t.can_use(e, level),
        Kind::Bite { .. } => live_target(e, level).is_some(),
        Kind::Hunt { range, .. } => {
            let r = *range * 1.5;
            live_target(e, level).is_some_and(|t| t.pos.distance_sqr(e.pos) <= r * r)
        }
        Kind::Swell => true,
        Kind::Bow { .. } => live_target(e, level).is_some(),
        Kind::Leap { .. } => !e.on_ground,
        Kind::Breed { partner, time, .. } => {
            let love = e.m().x.love;
            let Some(pid) = *partner else {
                return false;
            };
            love > 0 && *time < 60 && level.entity(pid).is_some_and(|n| n.love && n.alive)
        }
        Kind::FollowParent { parent, .. } => {
            if e.m().x.age >= 0 {
                return false;
            }
            let Some(pid) = *parent else {
                return false;
            };
            level
                .entity(pid)
                .is_some_and(|n| n.alive && (9.0..=256.0).contains(&n.pos.distance_sqr(e.pos)))
        }
        Kind::Fly { .. } => live_target(e, level).is_some(),
        Kind::Guardian(t) => t.can_continue(e, level),
        Kind::Wither(t) => t.can_continue(e),
        Kind::Wander { .. } => e.m().x.fly_to.is_some(),
    }
}

fn start<P>(g: &mut Goal, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
    g.running = true;
    if e.kind.name == "minecraft:fox" {
        match g.kind {
            Kind::Float | Kind::Breed { .. } | Kind::FollowParent { .. } => e.fox_clear(),
            Kind::Melee { .. } => e.fox_mark(super::fox::INTERESTED, false),
            _ => {}
        }
    }
    match &mut g.kind {
        Kind::Turtle(t) => super::turtle::start(t, e, level),
        Kind::FindShore(t) => t.start(e, level),
        Kind::Perch(t) => t.start(e),
        Kind::Sleep(t) => t.start(e),
        Kind::Spell(t) => super::spells::start(t, e, level),
        Kind::Trader(t) => super::trader::start(t, e, level, fx),
        Kind::Grief(t) => super::grief::start(t, e, level, fx),
        Kind::Loot(t) => t.start(e, level, fx),
        Kind::Seek(t) => super::targets::start(t, e, level, fx),
        Kind::Tempt(t) => super::tempt::start(t, level),
        Kind::Avoid(t) => super::avoid::start(t, e, level),
        Kind::Pet(t) => super::pets::start(t, e, level),
        Kind::Golem(t) => super::golem_walks::start(t, e, level),
        Kind::Dolphin(t) => t.start(e, level, fx),
        Kind::Bee(t) => t.start(e, level, fx),
        Kind::Rear(_) => RandomStand::start(e, level, fx),
        Kind::Wild(t) => t.start(e, level),
        Kind::Sun(t) => t.start(e, level),
        Kind::Feud(t) => t.start(e, level),
        Kind::Fox(t) => t.start(e, level),
        Kind::Cat(t) => t.start(e, level),
        Kind::Panda(t) => t.start(e),
        Kind::Herd(t) => t.start(e, level, fx),
        Kind::Squid(_) => {}
        Kind::Lava(t) => t.start(e, level),
        Kind::Sting(t) => *t = Default::default(),
        Kind::Anger(t) => t.start(e, level, fx),
        Kind::Drowned(t) => super::drowned::start(t, e, level),
        Kind::Spear(t) => super::spear::start(t, e),
        Kind::Village(t) => t.start(e, level),
        Kind::BreakDoor(t) => t.start(e),
        Kind::Cube(t) => super::cube::start(t),
        Kind::Stare(t) => super::stare::start(t, e),
        Kind::Plugin(p) => {
            // A fresh run asks shouldActivate again before the next start.
            p.can_use = false;
            p.can_stay = true;
            p.record(plugin_event::START);
        }
        Kind::EatBlock { timer } => {
            // One more than the eating time.
            *timer = reduced(40) + 1;
            e.m().nav.stop();
        }
        Kind::OfferFlower { timer, .. } => {
            *timer = reduced(400);
            // Entity event eleven raises the poppy on the clients.
            e.broadcast_event(11, fx);
        }
        Kind::Goat(t) => t.start(e),
        Kind::Boom { timer, .. } => {
            *timer = 0;
            e.m().nav.stop();
        }
        Kind::Raider(t) => t.start(e, level, fx),
        Kind::Crossbow(_) => {}
        Kind::Guardian(t) => t.start(e, level),
        Kind::Wither(t) => t.start(e, level),
        Kind::Float
        | Kind::Target { .. }
        | Kind::Leap { .. }
        | Kind::Hunt { .. }
        | Kind::Bite { .. }
        | Kind::Sense => {
            if let Kind::Target { unseen, .. } = &mut g.kind {
                *unseen = 0;
            }
        }
        Kind::Panic { speed, target } => go(e, level, *target, *speed),
        Kind::Stroll { speed, wanted, .. } => {
            nav::move_to(e, level, *wanted, *speed);
        }
        Kind::LookAtPlayer { look_time, .. } => *look_time = reduced(40 + e.rng.next_int(40)),
        Kind::LookAround {
            rel_x,
            rel_z,
            look_time,
        } => {
            let a = std::f64::consts::TAU * e.rng.next_double();
            *rel_x = a.cos();
            *rel_z = a.sin();
            *look_time = 20 + e.rng.next_int(20);
        }
        Kind::Melee {
            speed,
            next_attack,
            recalc,
            path,
            ..
        } => {
            if let Some(p) = path.take() {
                nav::follow_path(e, level, p, *speed);
            }
            e.set_aggressive(true);
            *recalc = 0;
            *next_attack = 0;
        }
        Kind::Swell => e.m().nav.stop(),
        Kind::Bow {
            attack_time,
            see_time,
            draw,
            ..
        } => {
            e.set_aggressive(true);
            *attack_time = -1;
            *see_time = 0;
            *draw = 0;
            // A drowned holds its trident up the whole time.
            if e.m().x.name == "drowned" {
                e.start_using(fx);
            }
        }
        Kind::Breed { time, .. } => *time = 0,
        Kind::FollowParent { delay, .. } => *delay = 0,
        Kind::Fly { .. } => {}
        Kind::Wander { wait } => *wait = 0,
    }
}

// True for shooters that use the item in their hand for each shot.
fn draws_bow<P>(e: &mut Entity<P>) -> bool {
    !matches!(e.m().x.name, "snow_golem" | "drowned")
}

fn put_down_bow<P>(e: &mut Entity<P>, fx: &mut Vec<Effect>) {
    if draws_bow(e) {
        e.stop_using(fx);
    }
}

fn stop<P>(g: &mut Goal, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
    if !g.running {
        return;
    }
    g.running = false;
    match &mut g.kind {
        Kind::Perch(t) => t.stop(e),
        Kind::Sleep(t) => t.stop(e),
        Kind::Turtle(t) => super::turtle::stop(t, e),
        Kind::Spell(t) => super::spells::stop(t, e, level),
        Kind::Trader(t) => super::trader::stop(t, e, fx),
        Kind::Grief(t) => super::grief::stop(t, e),
        Kind::Loot(t) => t.stop(e, level, fx),
        Kind::Seek(t) => super::targets::stop(t, e, level),
        Kind::Tempt(t) => super::tempt::stop(t, e),
        Kind::Avoid(t) => super::avoid::stop(t, e),
        Kind::Pet(t) => super::pets::stop(t, e),
        Kind::Golem(t) => super::golem_walks::stop(t, e),
        Kind::Dolphin(t) => t.stop(e),
        Kind::Bee(t) => t.stop(e),
        Kind::Sun(t) => t.stop(e),
        Kind::Feud(t) => t.stop(e, level),
        Kind::Fox(t) => t.stop(e, level),
        Kind::Cat(t) => t.stop(e, level, fx),
        Kind::Panda(t) => t.stop(e),
        Kind::Herd(t) => t.stop(e, fx),
        Kind::Panic { .. } if e.m().x.fly_mode != 0 => halt(e),
        Kind::Sting(_) => e.m().nav.stop(),
        Kind::Anger(t) => t.stop(e, level),
        Kind::Drowned(t) => super::drowned::stop(t, e),
        Kind::Spear(_) => super::spear::stop(e, fx),
        Kind::Village(t) => t.stop(e),
        Kind::BreakDoor(t) => t.stop(e, fx),
        Kind::Cube(_) => {}
        Kind::Stare(t) => super::stare::stop(t, e, level),
        Kind::Plugin(p) => p.record(plugin_event::STOP),
        Kind::EatBlock { timer } => *timer = 0,
        Kind::OfferFlower { timer, gift } => {
            // Entity event thirty four lowers it again.
            e.broadcast_event(34, fx);
            // A copper golem still close when the offer ran out takes the poppy.
            if let Some(target) = gift.take().filter(|_| *timer == 0) {
                fx.push(Effect::Game(crate::entity::GameOp::MobWork(
                    super::copper_golem::MobWork::GiftFlower {
                        golem: e.id,
                        target,
                    },
                )));
            }
            *timer = 0;
        }
        Kind::Stroll { .. } => e.m().nav.stop(),
        Kind::LookAtPlayer { target, .. } => *target = None,
        Kind::Bow { .. } => {
            e.set_aggressive(false);
            e.m().nav.stop();
            e.stop_using(fx);
        }
        Kind::Melee { .. } => {
            e.set_aggressive(false);
            e.m().nav.stop();
            if e.m().x.rises() {
                e.bear_stands(false);
            }
        }
        Kind::Target { .. } | Kind::Hunt { .. } | Kind::Sense => {
            e.set_target(level, None, reason::FORGOT_TARGET);
        }
        Kind::Goat(t) => t.stop(e, fx),
        Kind::Boom { cd, .. } => *cd = 40,
        Kind::Raider(t) => t.stop(e, level, fx),
        Kind::Crossbow(t) => t.stop(e, level, fx),
        Kind::Guardian(t) => t.stop(e, level),
        Kind::Wither(t) => t.stop(e),
        Kind::Swell => e.set_swell_dir(-1),
        Kind::Breed { partner, .. } => *partner = None,
        Kind::FollowParent { parent, .. } => *parent = None,
        Kind::Fly { .. } | Kind::Wander { .. } => e.m().x.fly_to = None,
        _ => {}
    }
}

fn tick<P>(g: &mut Goal, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
    match &mut g.kind {
        Kind::FindShore(_) | Kind::Sleep(_) => {}
        Kind::Perch(t) => t.tick(e),
        Kind::Turtle(t) => super::turtle::tick(t, e, level, fx),
        Kind::Spell(t) => super::spells::tick(t, e, level, fx),
        Kind::Trader(t) => super::trader::tick(t, e, level),
        Kind::Grief(t) => super::grief::tick(t, e, level, fx),
        Kind::Loot(t) => t.tick(e, level, fx),
        Kind::Seek(_) | Kind::Village(_) | Kind::Anger(_) | Kind::Golem(_) => {}
        Kind::Rear(_) | Kind::Sun(_) => {}
        Kind::Wild(_) => Wild::tick(e, fx),
        Kind::Feud(t) => t.tick(e, level),
        Kind::Fox(t) => t.tick(e, level, fx),
        Kind::Cat(t) => t.tick(e, level),
        Kind::Panda(_) => {}
        Kind::Herd(t) => t.tick(e, level, fx),
        Kind::Squid(t) => t.tick(e, level),
        Kind::Lava(t) => t.tick(e, level),
        Kind::Dolphin(t) => t.tick(e, level, fx),
        Kind::Bee(t) => t.tick(e, level, fx),
        Kind::Tempt(t) => super::tempt::tick(t, e, level),
        Kind::Avoid(t) => super::avoid::tick(t, e, level),
        Kind::Pet(t) => super::pets::tick(t, e, level, fx),
        Kind::Sting(t) => t.tick(e, level, fx),
        Kind::Drowned(t) => super::drowned::tick(t, e, level),
        Kind::Spear(t) => super::spear::tick(t, e, level, fx),
        Kind::BreakDoor(t) => t.tick(e, level, fx),
        Kind::Cube(t) => super::cube::tick(t, e, level),
        Kind::Stare(t) => super::stare::tick(t, e, level, fx),
        Kind::Plugin(p) => p.record(plugin_event::TICK),
        Kind::OfferFlower { timer, gift } => {
            if let Some(at) = gift.and_then(|id| gift_pos(e, level, id)) {
                e.m().look.set_look_at(at);
            }
            *timer -= 1;
        }
        Kind::EatBlock { timer } => {
            if *timer == reduced(40) + 1 {
                e.broadcast_event(10, fx);
            }
            *timer = (*timer - 1).max(0);
            if *timer == reduced(4) && grazeable(e, level) {
                let p = [
                    crate::math::mth::floor(e.pos.x),
                    crate::math::mth::floor(e.pos.y),
                    crate::math::mth::floor(e.pos.z),
                ];
                if !grazing_cancelled(e, level, p) {
                    fx.push(Effect::Game(crate::entity::GameOp::Graze { pos: p }));
                }
                e.ate(fx);
            }
        }
        Kind::Hunt { .. } | Kind::Sense => {}
        Kind::Bite {
            reach_sqr,
            damage,
            cd,
        } => {
            let Some(t) = live_target(e, level) else {
                return;
            };
            *cd -= 1;
            let mid = Vec3::new(t.pos.x, t.pos.y + t.eye_height * 0.5, t.pos.z);
            e.m().look.set_look_at(mid);
            if e.m().x.fly_mode != 0 {
                e.m().x.fly_to = Some(mid);
            } else if e.m().nav.is_done() || e.age.is_multiple_of(10) {
                nav::chase(e, level, &t, 1.2);
            }
            if *cd <= 0 && e.pos.distance_sqr(t.pos) < *reach_sqr {
                *cd = 20;
                let mut near = Vec::new();
                level.entities_near(&Aabb::new(t.pos, t.pos).inflate(1.0, 1.0, 1.0), &mut near);
                let kind = near.iter().find(|n| n.id == t.id).map(|n| n.kind);
                let eaten = e.m().x.name == "frog"
                    && kind.is_some_and(|k| crate::entity::kind_name(k) == "minecraft:magma_cube");
                let dmg = if e.m().x.name == "frog" {
                    1000.0
                } else {
                    // Melee behaviour swings the main hand before the hit.
                    swing_for_attack(e, fx);
                    *damage
                };
                if e.m().x.name == "frog" {
                    fx.push(Effect::Hurt {
                        target: t.id,
                        src: DamageSource::mob_attack(e.id, e.pos),
                        amount: dmg,
                    });
                } else {
                    // The game deals the hit with the held weapon.
                    fx.push(Effect::Game(crate::entity::GameOp::Melee {
                        attacker: e.id,
                        target: t.id,
                        damage: dmg,
                    }));
                }
                if eaten {
                    e.drop_froglight(fx);
                }
                if e.m().x.name == "axolotl" {
                    e.help_regeneration(level, fx);
                }
            }
        }
        Kind::Raider(t) => t.tick(e, level, fx),
        Kind::Crossbow(t) => t.tick(e, level, fx),
        Kind::Goat(t) => t.tick(e, level, fx),
        Kind::Boom { timer, .. } => {
            let Some(t) = live_target(e, level) else {
                *timer = 40;
                return;
            };
            *timer += 1;
            e.m()
                .look
                .set_look_at(Vec3::new(t.pos.x, t.pos.y + t.eye_height, t.pos.z));
            if *timer == 1 {
                e.play_sound("minecraft:entity.warden.sonic_charge", 3.0, 1.0, fx);
            }
            if *timer == 34 {
                e.play_sound("minecraft:entity.warden.sonic_boom", 3.0, 1.0, fx);
                fx.push(Effect::Hurt {
                    target: t.id,
                    src: DamageSource::plain("minecraft:sonic_boom"),
                    amount: 10.0,
                });
                let d = Vec3::new(t.pos.x - e.pos.x, 0.0, t.pos.z - e.pos.z);
                if d.length_sqr() > 1.0e-6 {
                    let k = d.normalize() * 2.5;
                    fx.push(Effect::Push {
                        target: t.id,
                        vel: Vec3::new(k.x, 0.5, k.z),
                    });
                }
            }
        }
        Kind::Float => {
            if e.rng.next_float() < 0.8 {
                e.m().jump_requested = true;
            }
        }
        Kind::Panic { speed, .. } if e.kind.name == "minecraft:rabbit" => {
            e.m().nav.set_speed(*speed);
        }
        Kind::Panic { .. } if super::state::only_tame(e.kind.name) => {
            e.catch_up_with_owner(level, fx);
        }
        Kind::Panic { .. } | Kind::Stroll { .. } | Kind::Target { .. } => {}
        Kind::LookAtPlayer {
            target, look_time, ..
        } => {
            if let Some(p) = target.and_then(|id| level.player(id)) {
                let eye = Vec3::new(p.pos.x, p.pos.y + p.eye_height, p.pos.z);
                e.m().look.set_look_at(eye);
                *look_time -= 1;
            }
        }
        Kind::LookAround {
            rel_x,
            rel_z,
            look_time,
        } => {
            *look_time -= 1;
            let eye = e.pos.y + e.eye_height();
            let at = Vec3::new(e.pos.x + *rel_x, eye, e.pos.z + *rel_z);
            e.m().look.set_look_at(at);
        }
        Kind::Melee {
            speed,
            follow_unseen,
            interval,
            next_attack,
            recalc,
            pathed,
            ..
        } => {
            let Some(t) = live_target(e, level) else {
                return;
            };
            let eye = Vec3::new(t.pos.x, t.pos.y + t.eye_height, t.pos.z);
            e.m().look.set_look_at(eye);
            *recalc = (*recalc - 1).max(0);
            let sees = line_of_sight(e, level, &t);
            if (*follow_unseen || sees)
                && *recalc <= 0
                && (*pathed == Vec3::ZERO
                    || t.pos.distance_sqr(*pathed) >= 1.0
                    || e.rng.next_float() < 0.05)
            {
                *pathed = t.pos;
                *recalc = 4 + e.rng.next_int(7);
                let d = e.pos.distance_sqr(t.pos);
                if d > 1024.0 {
                    *recalc += 10;
                } else if d > 256.0 {
                    *recalc += 5;
                }
                if !nav::chase(e, level, &t, *speed) {
                    *recalc += 15;
                }
            }
            *next_attack = (*next_attack - 1).max(0);
            if *next_attack <= 0 && sees && within_reach(e, &t) {
                *next_attack = e.hoglin_pause().unwrap_or(*interval);
                e.sync_gear();
                let dmg = e.m().x.attack;
                swing_for_attack(e, fx);
                let dmg = attack_animation(e, level, t.id, dmg, fx);
                // The game deals the hit with the held weapon and its enchantments.
                fx.push(Effect::Game(crate::entity::GameOp::Melee {
                    attacker: e.id,
                    target: t.id,
                    damage: dmg,
                }));
                if e.kind.name == "minecraft:fox" {
                    e.play_sound("minecraft:entity.fox.bite", 1.0, 1.0, fx);
                }
                // Most pandas calm down after one bite.
                e.m().x.struck_back = e.kind.name == "minecraft:panda" && !e.panda_aggressive();
                if e.m().x.rises() {
                    e.bear_stands(false);
                }
            } else if e.m().x.rises() {
                e.bear_warns(level, &t, next_attack, *interval, fx);
            }
        }
        Kind::Swell => {
            let dir = match live_target(e, level) {
                None => -1,
                Some(t) if t.pos.distance_sqr(e.pos) > 49.0 => -1,
                Some(t) if !line_of_sight(e, level, &t) => -1,
                Some(_) => 1,
            };
            e.set_swell_dir(dir);
        }
        Kind::Bow {
            speed,
            interval,
            radius_sqr,
            attack_time,
            see_time,
            draw,
        } => {
            let Some(t) = live_target(e, level) else {
                return;
            };
            let d = e.pos.distance_sqr(t.pos);
            let sees = line_of_sight(e, level, &t);
            if sees != (*see_time > 0) {
                *see_time = 0;
            }
            *see_time += if sees { 1 } else { -1 };
            if d <= *radius_sqr && *see_time >= 20 {
                e.m().nav.stop();
            } else if e.m().nav.is_done() {
                nav::chase(e, level, &t, *speed);
            }
            let eye = Vec3::new(t.pos.x, t.pos.y + t.eye_height, t.pos.z);
            e.m().look.set_look_at(eye);
            if *draw > 0 {
                if !sees && *see_time < -60 {
                    *draw = 0;
                    put_down_bow(e, fx);
                } else if sees {
                    *draw += 1;
                    if *draw > 20 {
                        *draw = 0;
                        put_down_bow(e, fx);
                        if e.m().x.name == "snow_golem" {
                            e.throw_snowball_at(&t, fx);
                        } else if e.m().x.name == "drowned" {
                            // The trident goal of a drowned throws.
                            e.throw_trident_at(&t, level, fx);
                        } else {
                            e.shoot_arrow_at(&t, level, fx);
                        }
                        *attack_time = bow_interval(e, level, *interval);
                    }
                }
            } else {
                *attack_time -= 1;
                if *attack_time <= 0 && *see_time >= -60 {
                    *draw = 1;
                    if draws_bow(e) {
                        e.start_using(fx);
                    }
                }
            }
        }
        Kind::Leap { up } => {
            let Some(t) = live_target(e, level) else {
                return;
            };
            let dir = Vec3::new(t.pos.x - e.pos.x, 0.0, t.pos.z - e.pos.z);
            let dir = if dir.length_sqr() > 1.0e-7 {
                dir.normalize() * 0.4 + e.vel * 0.2
            } else {
                dir
            };
            if e.on_ground {
                e.vel = Vec3::new(dir.x, *up, dir.z);
                e.needs_sync = true;
            }
        }
        Kind::Breed {
            partner,
            time,
            speed,
        } => {
            let Some(pid) = *partner else {
                return;
            };
            let Some(p) = level.entity(pid) else {
                return;
            };
            e.m()
                .look
                .set_look_at(Vec3::new(p.pos.x, p.pos.y + 0.3, p.pos.z));
            if e.m().x.steers() {
                // Swimmers steer straight at the partner.
                e.m().x.fly_to = Some(p.pos);
            } else if e.m().nav.is_done() || *time % 10 == 0 {
                nav::head_for(e, level, p.pos, Some(p.id), *speed);
            }
            *time += 1;
            if *time >= 60 && e.pos.distance_sqr(p.pos) < 9.0 {
                fx.push(Effect::Breed { a: e.id, b: pid });
                *time = 0;
            }
        }
        Kind::Fly {
            style,
            cd,
            shots,
            retreat,
            hover,
        } => {
            let Some(t) = live_target(e, level) else {
                return;
            };
            let eye = Vec3::new(t.pos.x, t.pos.y + t.eye_height, t.pos.z);
            e.m().look.set_look_at(eye);
            let sees = line_of_sight(e, level, &t);
            match style {
                FlyStyle::Charge => {
                    *cd -= 1;
                    *retreat -= 1;
                    if *retreat > 0 {
                        e.m().x.fly_to = Some(e.pos + Vec3::new(0.0, 4.0, 0.0));
                    } else {
                        e.m().x.fly_to = Some(eye);
                        if *cd <= 0 && within_reach(e, &t) {
                            *cd = 20;
                            *retreat = 20;
                            let dmg = e.m().x.attack;
                            let src = DamageSource::mob_attack(e.id, e.pos);
                            fx.push(Effect::Hurt {
                                target: t.id,
                                src,
                                amount: dmg,
                            });
                        }
                    }
                }
                FlyStyle::Ghast | FlyStyle::Blaze => {
                    let ghast = *style == FlyStyle::Ghast;
                    *hover -= 1;
                    if *hover <= 0 || e.m().x.fly_to.is_none() {
                        *hover = 60;
                        let r = if ghast { 12.0 } else { 6.0 };
                        let up = if ghast { 7.0 } else { 3.0 };
                        let dx = (e.rng.next_double() - 0.5) * 2.0 * r;
                        let dz = (e.rng.next_double() - 0.5) * 2.0 * r;
                        e.m().x.fly_to = Some(Vec3::new(t.pos.x + dx, t.pos.y + up, t.pos.z + dz));
                    }
                    let range = if ghast { 64.0 } else { 24.0 };
                    if sees && e.pos.distance_sqr(t.pos) < range * range {
                        *cd += 1;
                        // A ghast charges for twenty ticks.
                        let fire = if ghast {
                            *cd >= 20
                        } else {
                            *cd >= 0 && (*shots > 0 || *cd >= 40)
                        };
                        if fire {
                            if !ghast && *shots == 0 {
                                *shots = 3;
                            }
                            let from = Vec3::new(e.pos.x, e.pos.y + e.eye_height() * 0.8, e.pos.z);
                            let dir = eye - from;
                            let name = if ghast {
                                "minecraft:fireball"
                            } else {
                                "minecraft:small_fireball"
                            };
                            let ball = crate::thing::new_fireball(
                                0,
                                name,
                                from + dir.normalize(),
                                dir,
                                Some(e.id),
                                false,
                                crate::entity::entity_rng(),
                            );
                            fx.push(Effect::Spawn(Box::new(ball)));
                            if ghast {
                                *cd = -40;
                            } else {
                                *shots -= 1;
                                *cd = if *shots > 0 { -6 } else { -60 };
                            }
                        }
                    } else if *cd > 0 {
                        *cd = (*cd - 2).max(0);
                    }
                }
            }
        }
        Kind::Wander { wait } => {
            *wait -= 1;
            if *wait > 0 && e.m().x.fly_to.is_some() {
                return;
            }
            *wait = 40 + e.rng.next_int(40);
            let water = e.m().x.fly_mode == 2;
            // A nautilus keeps to its home.
            let home = e.nautilus_home().filter(|_| e.nautilus_restricted(8.0));
            for _ in 0..8 {
                let mut p = Vec3::new(
                    e.pos.x + (e.rng.next_double() - 0.5) * 16.0,
                    e.pos.y + (e.rng.next_double() - 0.5) * 6.0,
                    e.pos.z + (e.rng.next_double() - 0.5) * 16.0,
                );
                if let Some((c, _)) = e.nautilus_home() {
                    let pull = |at: f64, to: i32, r: f64| if at > f64::from(to) { -r } else { r };
                    p.x += pull(e.pos.x, c[0], e.rng.next_double() * 4.0);
                    p.z += pull(e.pos.z, c[2], e.rng.next_double() * 4.0);
                }
                let b = [
                    crate::math::mth::floor(p.x),
                    crate::math::mth::floor(p.y),
                    crate::math::mth::floor(p.z),
                ];
                if home.is_some() && !e.nautilus_within_home(b) {
                    continue;
                }
                let s = level.block(b[0], b[1], b[2]);
                let ok = if water {
                    magnetite_data::blocks::fluid(s) == magnetite_data::blocks::Fluid::Water
                } else {
                    magnetite_data::blocks::collision_boxes(s).is_empty()
                };
                if ok {
                    e.m().x.fly_to = Some(p);
                    break;
                }
            }
        }
        Kind::Guardian(t) => t.tick(e, level, fx),
        Kind::Wither(_) => {}
        Kind::FollowParent {
            parent,
            delay,
            speed,
        } => {
            *delay -= 1;
            if *delay > 0 {
                return;
            }
            *delay = reduced(10);
            let Some(pid) = *parent else {
                return;
            };
            let Some(p) = level.entity(pid) else {
                return;
            };
            if e.m().x.steers() {
                go(e, level, p.pos, *speed);
            } else {
                nav::head_for(e, level, p.pos, Some(p.id), *speed);
            }
        }
    }
}

#[cfg(test)]
#[path = "goals_api_tests.rs"]
mod api_tests;
