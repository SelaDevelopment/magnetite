// What mobs go for. They strike back and hunt and defend whom they belong to.

use super::goals::{light_here, reduced};
use crate::entity::{Effect, Entity, Fights, Level, NearEntity, NearPlayer, kind_name};
use crate::entity_events::reason;
use crate::ext::in_entity_tag;
use crate::math::{Aabb, Vec3};
use magnetite_data::entity_data as ed;
use magnetite_data::entity_facts;
use magnetite_protocol::types::MetaValue;

/// Light level from which spiders leave others alone.
pub(super) const SPIDER_BRIGHT: i32 = 12;
/// Ticks a hurt mob remembers who did it.
const REMEMBERS: u64 = 100;
/// Villagers think this badly of a player before a golem goes for them.
const HATED: i32 = -100;
/// How far a golem sees a fight.
const GOLEM_SIGHT: f64 = 64.0;

/// Entities a mob hunts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Prey {
    /// Players.
    Player,
    /// Villagers and wandering traders.
    Villager,
    /// Grown villagers and wandering traders.
    GrownVillager,
    /// Baby turtles out of the water.
    BabyTurtle,
    /// Wolves without an owner.
    WildWolf,
    /// Some types.
    Kinds(&'static [&'static str]),
    /// Hostile mobs but creepers when false.
    Enemy(bool),
    /// Any living entity.
    Anyone,
    /// Players and swimmers out of reach of the spikes of a guardian.
    Swimmer,
    /// Whatever a zoglin tramples.
    Rage,
    /// Everything alive but the friends of a wither.
    WitherFoe,
}

/// Iron golems.
pub(crate) const IRON_GOLEM: Prey = Prey::Kinds(&["minecraft:iron_golem"]);
/// Axolotls.
pub(crate) const AXOLOTL: Prey = Prey::Kinds(&["minecraft:axolotl"]);

impl Prey {
    // True when an entity can be a player.
    fn takes_players(self) -> bool {
        matches!(
            self,
            Prey::Player | Prey::Anyone | Prey::Swimmer | Prey::Rage | Prey::WitherFoe
        )
    }

    fn matches<P>(self, e: &Entity<P>, n: &NearEntity, level: &impl Level) -> bool {
        if n.is_player && !(self.takes_players() && n.attackable) {
            return false;
        }
        let name = kind_name(n.kind);
        match self {
            Prey::Player => n.is_player,
            Prey::Villager => matches!(name, "minecraft:villager" | "minecraft:wandering_trader"),
            Prey::GrownVillager => Prey::Villager.matches(e, n, level) && n.adult,
            Prey::BabyTurtle => name == "minecraft:turtle" && !n.adult && !level.in_water(n.id),
            Prey::WildWolf => name == "minecraft:wolf" && !level.tamed(n.id),
            Prey::Kinds(kinds) => kinds.contains(&name),
            Prey::Enemy(creepers) => {
                entity_facts::of(n.kind).enemy && (creepers || name != "minecraft:creeper")
            }
            Prey::Anyone => attackable_kind(n.kind),
            Prey::WitherFoe => {
                attackable_kind(n.kind) && !in_entity_tag(n.kind, "minecraft:wither_friends")
            }
            Prey::Rage => {
                attackable_kind(n.kind) && !matches!(name, "minecraft:zoglin" | "minecraft:creeper")
            }
            Prey::Swimmer => {
                let swims = matches!(
                    name,
                    "minecraft:squid" | "minecraft:glow_squid" | "minecraft:axolotl"
                );
                (n.is_player || swims) && n.pos.distance_sqr(e.pos) > 9.0
            }
        }
    }
}

// Armor stands are living but nobody goes for them.
fn attackable_kind(kind: u32) -> bool {
    crate::entity::is_living_kind(kind) && kind_name(kind) != "minecraft:armor_stand"
}

/// When a mob hunts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum When {
    Always,
    /// Without an owner.
    Wild,
    /// Fully grown.
    Grown,
    /// With one of its young close by.
    Young,
    /// Out of bright light.
    Dark,
    /// With the name Johnny.
    Johnny,
    /// In a team.
    Teamed,
}

/// A hunt for the nearest entity of a kind.
pub(crate) struct Hunt {
    prey: Prey,
    /// Random interval of the search.
    interval: i32,
    /// Sight is needed to keep the target.
    must_see: bool,
    when: When,
    /// Ticks without sight until it gives up.
    memory: i32,
    /// Part of the follow range it looks in.
    reach: f64,
    /// Checks without sight of the target.
    unseen: i32,
    /// The entity the last search found.
    found: Option<i32>,
}

impl Hunt {
    pub(crate) fn new(prey: Prey, interval: i32, must_see: bool) -> Self {
        Self {
            prey,
            interval,
            must_see,
            when: When::Always,
            memory: 60,
            reach: 1.0,
            unseen: 0,
            found: None,
        }
    }

    /// True when it hunts fish.
    pub(crate) fn wants_fish(&self) -> bool {
        matches!(self.prey, Prey::Kinds(k) if k.contains(&"minecraft:cod"))
    }

    pub(crate) fn when(mut self, when: When) -> Self {
        self.when = when;
        self
    }

    pub(crate) fn memory(mut self, ticks: i32) -> Self {
        self.memory = ticks;
        self
    }

    pub(crate) fn reach(mut self, part: f64) -> Self {
        self.reach = part;
        self
    }

    // True while the mob is in the mood.
    fn in_mood<P>(&self, e: &mut Entity<P>, level: &impl Level) -> bool {
        match self.when {
            When::Always => true,
            When::Wild => !e.has_owner(),
            When::Grown | When::Young => e.m().x.age >= 0,
            When::Dark => light_here(e, level) < SPIDER_BRIGHT,
            When::Johnny => e.is_johnny(),
            When::Teamed => level.teamed(e.id),
        }
    }

    fn can_use<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        if !self.in_mood(e, level) {
            return false;
        }
        if self.interval > 0 && e.rng.next_int(reduced(self.interval)) != 0 {
            return false;
        }
        self.found = nearest(e, level, self.prey, self.reach);
        self.found.is_some() && (self.when != When::Young || young_near(e, level))
    }

    fn can_continue<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        // Wild pets check the whole hunt again.
        if self.when == When::Wild {
            let range = e.m().follow_range * self.reach;
            return self.found.and_then(|id| level.entity(id)).is_some_and(|n| {
                self.prey.matches(e, &n, level)
                    && in_range(e, level, &n, range)
                    && sees(e, level, &as_target(&n))
                    && may_fight(e, level, n.id)
            });
        }
        let unseen = self.must_see.then_some(&mut self.unseen);
        keeps_target_within(e, level, unseen, self.memory, self.reach)
    }
}

/// Target goals of mobs besides the ones for players.
pub(crate) enum TargetGoal {
    /// Strikes back at whatever hurt it and calls its kind.
    Revenge {
        /// Tick of the hurt the goal last answered.
        timestamp: u64,
        /// Checks without sight of the target.
        unseen: i32,
    },
    /// Hunts the nearest entity of a kind.
    Nearest(Hunt),
    /// Goes for whoever its owner fights.
    ForOwner {
        /// Whom it goes for.
        side: Side,
        /// Tick of the fight it last answered.
        timestamp: u64,
        /// The entity it goes for next.
        found: Option<i32>,
    },
    /// An iron golem goes for players the villagers hate.
    Village {
        /// The player it goes for next.
        found: Option<i32>,
    },
    /// A phantom picks the highest player below.
    Dive {
        /// Checks until it looks again.
        wait: i32,
    },
}

/// Which fight of its owner a mob joins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    /// Against the attacker of its owner.
    Defend,
    /// Against whom its owner hits.
    Attack,
    /// Against the attacker of the trader that leads it.
    Trader,
    /// Against the target of its summoner.
    Summoner,
    /// Against the attacker of someone a fox trusts.
    Trusted,
}

impl TargetGoal {
    /// A fresh revenge goal.
    pub(crate) fn revenge() -> Self {
        TargetGoal::Revenge {
            timestamp: u64::MAX,
            unseen: 0,
        }
    }

    /// A fresh goal that joins the fights of an owner.
    pub(crate) fn for_owner(side: Side) -> Self {
        TargetGoal::ForOwner {
            side,
            timestamp: u64::MAX,
            found: None,
        }
    }

    /// The Paper VanillaGoal key name of the goal.
    pub(crate) fn paper_key(&self, mob: &str) -> &'static str {
        match self {
            TargetGoal::Revenge { .. } => match mob {
                "polar_bear" => "polar_bear_hurt_by",
                "panda" => "panda_hurt_by",
                "llama" | "trader_llama" => "llama_hurt_by",
                "bee" => "bee_hurt_by_other",
                _ => "hurt_by",
            },
            TargetGoal::Nearest(h) => match h.when {
                When::Wild => "non_tame_random",
                When::Young => "polar_bear_attack_players",
                When::Dark => "spider",
                When::Johnny => "vindicator_johnny_attack",
                When::Teamed => "shulker_defense_attack",
                _ if h.prey == Prey::WildWolf => "llama_attack_wolf",
                _ => "nearest_attackable",
            },
            TargetGoal::ForOwner { side, .. } => match side {
                Side::Defend => "owner_hurt_by",
                Side::Attack => "owner_hurt",
                Side::Trader => "trader_llama_defend_wandering_trader",
                Side::Summoner => "vex_copy_owner",
                Side::Trusted => "fox_defend_trusted",
            },
            TargetGoal::Village { .. } => "iron_golem_defend_village",
            TargetGoal::Dive { .. } => "phantom_attack_player",
        }
    }

    /// True when plugins get to see it.
    pub(crate) fn shown(&self) -> bool {
        !matches!(
            self,
            TargetGoal::Dive { .. }
                | TargetGoal::ForOwner {
                    side: Side::Summoner,
                    ..
                }
        )
    }

    /// The vanilla class name.
    pub(crate) fn debug_name(&self) -> &'static str {
        match self {
            TargetGoal::Revenge { .. } => "HurtByTargetGoal",
            TargetGoal::Nearest(_) => "NearestAttackableTargetGoal",
            TargetGoal::ForOwner { side, .. } => match side {
                Side::Defend => "OwnerHurtByTargetGoal",
                Side::Attack => "OwnerHurtTargetGoal",
                Side::Trader => "TraderLlamaDefendWanderingTraderGoal",
                Side::Summoner => "VexCopyOwnerTargetGoal",
                Side::Trusted => "DefendTrustedTargetGoal",
            },
            TargetGoal::Village { .. } => "DefendVillageTargetGoal",
            TargetGoal::Dive { .. } => "PhantomAttackPlayerTargetGoal",
        }
    }
}

/// Mob types a hurt mob calls for help.
pub(crate) fn alerted_kinds(name: &str) -> &'static [&'static str] {
    match name {
        "zombie" => &[
            "minecraft:zombie",
            "minecraft:husk",
            "minecraft:drowned",
            "minecraft:zombie_villager",
            "minecraft:frostbite",
        ],
        "husk" => &["minecraft:husk"],
        "drowned" => &["minecraft:drowned"],
        "zombie_villager" => &["minecraft:zombie_villager"],
        "frostbite" => &["minecraft:frostbite"],
        "zombified_piglin" => &["minecraft:zombified_piglin"],
        "bee" => &["minecraft:bee"],
        "wolf" => &["minecraft:wolf"],
        "panda" => &["minecraft:panda"],
        "polar_bear" => &["minecraft:polar_bear"],
        "rabbit" => &["minecraft:rabbit"],
        "dolphin" => &["minecraft:dolphin"],
        "blaze" => &["minecraft:blaze"],
        "endermite" => &["minecraft:endermite"],
        "silverfish" => &["minecraft:silverfish"],
        "evoker" => &["minecraft:evoker"],
        "illusioner" => &["minecraft:illusioner"],
        "pillager" => &["minecraft:pillager"],
        "vindicator" => &["minecraft:vindicator"],
        "ravager" => &["minecraft:ravager"],
        "shulker" => &["minecraft:shulker"],
        "vex" => &["minecraft:vex"],
        _ => &[],
    }
}

// True when a mob of this type lets the hit of such an attacker pass.
fn forgives(name: &str, attacker: &str) -> bool {
    match name {
        "drowned" => attacker == "minecraft:drowned",
        "shulker" => attacker == "minecraft:shulker",
        "dolphin" => matches!(attacker, "minecraft:guardian" | "minecraft:elder_guardian"),
        "evoker" | "illusioner" | "pillager" | "vindicator" | "ravager" | "vex" | "witch" => {
            matches!(
                attacker,
                "minecraft:evoker"
                    | "minecraft:illusioner"
                    | "minecraft:pillager"
                    | "minecraft:vindicator"
                    | "minecraft:ravager"
                    | "minecraft:witch"
            )
        }
        _ => false,
    }
}

// The entity found nearby as a sight and distance target with its eyes.
fn as_target(n: &NearEntity) -> NearPlayer {
    NearPlayer {
        id: n.id,
        pos: n.pos,
        eye_height: f64::from(n.size.eye),
        attackable: true,
    }
}

/// True with a free line of sight to a target within 128 blocks.
pub(super) fn sees<P>(e: &Entity<P>, level: &impl Level, t: &NearPlayer) -> bool {
    let from = Vec3::new(e.pos.x, e.pos.y + e.eye_height(), e.pos.z);
    let to = Vec3::new(t.pos.x, t.pos.y + t.eye_height, t.pos.z);
    from.distance_sqr(to) <= 128.0 * 128.0 && e.clip(level, from, to).is_none()
}

/// A living entity by its id.
pub(super) fn living(level: &impl Level, id: i32) -> Option<NearPlayer> {
    level.player(id).or_else(|| level.living(id))
}

/// True when a mob could go for an entity that stands in front of it.
pub(super) fn may_fight<P>(e: &Entity<P>, level: &impl Level, id: i32) -> bool {
    if id == e.id || level.spectator(id) {
        return false;
    }
    if living(level, id).is_none_or(|t| !t.attackable) {
        return false;
    }
    let kind = level.kind_of(id).map_or("", kind_name);
    let player = level.player(id).is_some();
    if player && level.difficulty() == 0 || kind == "minecraft:ghast" {
        return false;
    }
    let refuses = match e.kind.name {
        "minecraft:iron_golem" => kind == "minecraft:creeper" || player && e.golem_made_by_player(),
        "minecraft:dolphin" => e.is_young(),
        "minecraft:evoker"
        | "minecraft:illusioner"
        | "minecraft:pillager"
        | "minecraft:vindicator" => {
            matches!(kind, "minecraft:villager" | "minecraft:wandering_trader")
                && level.entity(id).is_some_and(|n| !n.adult)
        }
        _ => false,
    };
    // A pet never turns on its owner.
    let owner = e.owner_uuid();
    !refuses && (owner.is_none() || owner != level.uuid_of(id)) && !level.allied(e.id, id)
}

// Worn heads and invisibility shrink the range.
fn in_range<P>(e: &Entity<P>, level: &impl Level, n: &NearEntity, range: f64) -> bool {
    let seen = (range * level.visibility(n.id, e.kind.id)).max(2.0);
    n.pos.distance_sqr(e.pos) <= seen * seen
}

/// The nearest player a mob sees and may go for.
pub(super) fn nearest_player<P>(
    e: &Entity<P>,
    level: &impl Level,
    range: f64,
) -> Option<NearPlayer> {
    level.nearest_player_where(e.pos, range, &|p| {
        let seen = (range * level.visibility(p.id, e.kind.id)).max(2.0);
        p.attackable
            && p.pos.distance_sqr(e.pos) <= seen * seen
            && sees(e, level, p)
            && may_fight(e, level, p.id)
    })
}

// The nearest prey that passes the combat conditions.
fn nearest<P>(e: &mut Entity<P>, level: &impl Level, prey: Prey, reach: f64) -> Option<i32> {
    let range = e.m().follow_range * reach;
    let e = &*e;
    if prey == Prey::Player {
        return nearest_player(e, level, range).map(|p| p.id);
    }
    // A shulker does not look far from its wall.
    let mut sides = [range; 3];
    if e.kind.name == "minecraft:shulker" {
        sides[[1, 2, 0][usize::from(e.attach_face() / 2) % 3]] = 4.0;
    }
    let area = e.bbox().inflate(sides[0], sides[1], sides[2]);
    let mut near = Vec::new();
    level.entities_near(&area, &mut near);
    near.retain(|n| {
        n.id != e.id
            && n.alive
            && prey.matches(e, n, level)
            && n.bbox().intersects(&area)
            && in_range(e, level, n, range)
    });
    let eye = Vec3::new(e.pos.x, e.pos.y + e.eye_height(), e.pos.z);
    let far = |n: &NearEntity| n.pos.distance_sqr(eye);
    near.sort_by(|a, b| far(a).total_cmp(&far(b)));
    near.into_iter()
        .find(|n| sees(e, level, &as_target(n)) && may_fight(e, level, n.id))
        .map(|n| n.id)
}

/// What a side head of a wither may pick.
pub(super) fn head_prey<P>(e: &Entity<P>, level: &impl Level, range: f64) -> Vec<i32> {
    let area = e.bbox().inflate(range, 8.0, range);
    let mut near = Vec::new();
    level.entities_near(&area, &mut near);
    near.into_iter()
        .filter(|n| {
            n.id != e.id
                && n.alive
                && Prey::WitherFoe.matches(e, n, level)
                && n.bbox().intersects(&area)
                && in_range(e, level, n, range)
                && sees(e, level, &as_target(n))
                && may_fight(e, level, n.id)
        })
        .map(|n| n.id)
        .collect()
}

// True when a cub of the same type is around.
fn young_near<P>(e: &Entity<P>, level: &impl Level) -> bool {
    let area = e.bbox().inflate(8.0, 4.0, 8.0);
    let mut near = Vec::new();
    level.entities_near(&area, &mut near);
    near.iter()
        .any(|n| n.kind == e.kind.id && !n.adult && n.bbox().intersects(&area))
}

impl<P> Entity<P> {
    /// Whom this mob fought lately.
    pub fn fights(&self) -> Option<Fights> {
        let m = self.mob()?;
        Some(Fights {
            hurt: m.last_damage,
            hurt_by: m.last_hurt_by,
            victim: m.last_victim,
            target: m.x.target,
        })
    }

    /// What a villager thinks of a player.
    pub fn villager_reputation(&self, player: uuid::Uuid) -> i32 {
        self.mob()
            .and_then(|m| m.x.trading.as_deref())
            .map_or(0, |t| t.gossips.reputation(player))
    }

    /// True for a mob someone tamed.
    pub(crate) fn has_owner(&self) -> bool {
        self.owner_uuid().is_some() || self.mob().is_some_and(|m| m.x.owner.is_some())
    }

    /// Marks an iron golem that a player built.
    pub fn mark_player_made(&mut self) {
        let at = ed::iron_golem::DATA_FLAGS_ID.index;
        let flags = match self.meta.get(at) {
            Some(MetaValue::Byte(b)) => *b,
            _ => 0,
        };
        self.meta.set(at, MetaValue::Byte(flags | 1));
    }

    // True for an iron golem a player built.
    fn golem_made_by_player(&self) -> bool {
        let at = ed::iron_golem::DATA_FLAGS_ID.index;
        matches!(self.meta.get(at), Some(MetaValue::Byte(b)) if b & 1 != 0)
    }

    // True for a vindicator that was called Johnny.
    fn is_johnny(&mut self) -> bool {
        let kept = self.kept("Johnny").and_then(magnetite_nbt::Tag::as_i64);
        if kept.is_some_and(|v| v != 0) {
            return true;
        }
        let at = ed::entity::DATA_CUSTOM_NAME.index;
        let named = matches!(
            self.meta.get(at),
            Some(MetaValue::OptionalComponent(Some(n))) if n.plain_text() == "Johnny"
        );
        if named {
            self.set_kept("Johnny", Some(magnetite_nbt::Tag::from(true)));
        }
        named
    }

    // True when a pet takes part in a fight of its owner.
    fn wants_to_attack(&self, level: &impl Level, id: i32, owner: i32) -> bool {
        if self.kind.name != "minecraft:wolf" {
            return true;
        }
        if level.player(id).is_some() {
            return level.can_harm_player(owner, id);
        }
        match level.kind_of(id).map_or("", kind_name) {
            "minecraft:creeper" | "minecraft:ghast" | "minecraft:armor_stand" => false,
            "minecraft:wolf" => {
                let theirs = level.owner_of(id);
                theirs.is_none() || theirs != self.owner_uuid()
            }
            _ => !level.tamed(id),
        }
    }
}

// The fight a mob joins for its owner with the entity and the tick.
fn owner_fight<P>(side: Side, e: &mut Entity<P>, level: &impl Level) -> Option<(i32, i32, u64)> {
    let lead = if side == Side::Trader {
        let id = e.leash?;
        let trader = level.kind_of(id).map(kind_name) == Some("minecraft:wandering_trader");
        Some(id).filter(|_| trader)?
    } else if side == Side::Trusted {
        let mut friends = e.fox_friends();
        friends.find_map(|u| level.find_uuid(e.pos, u))?
    } else {
        let m = e.m();
        m.x.owner.filter(|_| !m.x.sitting)?
    };
    let f = level.fights(lead)?;
    let now = level.tick();
    let fresh = |at: u64| now.saturating_sub(at) <= REMEMBERS;
    let (id, at) = match side {
        Side::Defend => {
            let (src, at) = f.hurt?;
            if !fresh(at) || src.is("minecraft:no_wolf_retaliation") {
                return None;
            }
            f.hurt_by.filter(|h| fresh(h.1))?
        }
        Side::Trader | Side::Trusted => f.hurt_by.filter(|h| fresh(h.1))?,
        Side::Attack => f.victim?,
        Side::Summoner => (f.target?, 0),
    };
    Some((lead, id, at))
}

// The highest player below a phantom it may dive at.
fn player_below<P>(e: &Entity<P>, level: &impl Level) -> Option<i32> {
    level.nearest_player_where(e.pos, 70.0, &|p| p.attackable)?;
    let area = e.bbox().inflate(16.0, 64.0, 16.0);
    let mut near = Vec::new();
    level.entities_near(&area, &mut near);
    near.retain(|n| {
        n.is_player
            && n.alive
            && n.attackable
            && n.bbox().intersects(&area)
            && in_range(e, level, n, 64.0)
    });
    near.sort_by(|a, b| b.pos.y.total_cmp(&a.pos.y));
    near.into_iter()
        .find(|n| may_fight(e, level, n.id))
        .map(|n| n.id)
}

// The player around that the villagers around hate.
fn hated_player<P>(e: &Entity<P>, level: &impl Level) -> Option<i32> {
    // Most golems have nobody around.
    level.nearest_player_where(e.pos, 24.0, &|p| p.attackable)?;
    let area = e.bbox().inflate(10.0, 8.0, 10.0);
    let mut near = Vec::new();
    level.entities_near(&area, &mut near);
    near.retain(|n| {
        n.alive
            && (n.is_player || kind_name(n.kind) == "minecraft:villager")
            && n.bbox().intersects(&area)
            && in_range(e, level, n, GOLEM_SIGHT)
            && sees(e, level, &as_target(n))
            && may_fight(e, level, n.id)
    });
    let (players, villagers): (Vec<_>, Vec<_>) = near.into_iter().partition(|n| n.is_player);
    let hates = |p: &NearEntity| {
        villagers
            .iter()
            .any(|v| level.reputation(v.id, p.id) <= HATED)
    };
    players.iter().find(|p| hates(p)).map(|p| p.id)
}

/// Vanilla canUse of a target goal.
pub(crate) fn can_use<P>(g: &mut TargetGoal, e: &mut Entity<P>, level: &impl Level) -> bool {
    match g {
        TargetGoal::Revenge { timestamp, .. } => {
            let Some((id, at)) = e.m().last_hurt_by else {
                return false;
            };
            if at == *timestamp || level.tick().saturating_sub(at) > REMEMBERS {
                return false;
            }
            if level.player(id).is_some() && level.universal_anger() {
                return false;
            }
            let kind = level.kind_of(id).map(kind_name);
            !kind.is_some_and(|k| forgives(e.m().x.name, k))
                && may_fight(e, level, id)
                && e.home_holds(level, id)
        }
        TargetGoal::Nearest(h) => h.can_use(e, level),
        TargetGoal::ForOwner {
            side,
            timestamp,
            found,
        } => {
            let trusted = *side == Side::Trusted;
            if trusted && e.rng.next_int(reduced(10)) != 0 {
                return false;
            }
            let Some((lead, id, at)) = owner_fight(*side, e, level) else {
                return false;
            };
            // Foxes leave those alone that never hurt anyone.
            if trusted
                && (level.fights(id).is_none_or(|f| f.victim.is_none())
                    || level.uuid_of(id).is_some_and(|u| e.fox_trusts(u)))
            {
                return false;
            }
            *found = Some(id);
            if *side == Side::Summoner {
                return living(level, id).is_some() && !level.spectator(id);
            }
            at != *timestamp
                && may_fight(e, level, id)
                && e.home_holds(level, id)
                && living(level, id).is_some_and(|t| sees(e, level, &t))
                && (trusted || *side == Side::Trader || e.wants_to_attack(level, id, lead))
        }
        TargetGoal::Village { found } => {
            *found = hated_player(e, level);
            found.is_some()
        }
        TargetGoal::Dive { wait } => {
            if *wait > 0 {
                *wait -= 1;
                return false;
            }
            *wait = reduced(60);
            let Some(id) = player_below(e, level) else {
                return false;
            };
            e.set_target(level, Some(id), reason::CLOSEST_PLAYER);
            true
        }
    }
}

/// Vanilla canContinueToUse of a target goal.
pub(crate) fn can_continue<P>(g: &mut TargetGoal, e: &mut Entity<P>, level: &impl Level) -> bool {
    match g {
        TargetGoal::Revenge { unseen, .. } => {
            // A llama that spat and a panda that bit calm down.
            if std::mem::take(&mut e.m().x.struck_back) {
                return false;
            }
            keeps_target(e, level, Some(unseen), 300)
        }
        TargetGoal::Nearest(h) => h.can_continue(e, level),
        TargetGoal::ForOwner { .. } | TargetGoal::Village { .. } => {
            keeps_target(e, level, None, 60)
        }
        TargetGoal::Dive { .. } => {
            let target = e.m().x.target;
            target.is_some_and(|id| may_fight(e, level, id))
        }
    }
}

/// True while the target lives in range.
pub(super) fn keeps_target<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    unseen: Option<&mut i32>,
    memory: i32,
) -> bool {
    keeps_target_within(e, level, unseen, memory, 1.0)
}

fn keeps_target_within<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    unseen: Option<&mut i32>,
    memory: i32,
    reach: f64,
) -> bool {
    let Some(t) = e.m().x.target.and_then(|id| living(level, id)) else {
        return false;
    };
    let range = e.m().follow_range * reach;
    if t.pos.distance_sqr(e.pos) > range * range || !may_fight(e, level, t.id) {
        return false;
    }
    if let Some(unseen) = unseen {
        if sees(e, level, &t) {
            *unseen = 0;
        } else {
            *unseen += 1;
            if *unseen > reduced(memory) {
                return false;
            }
        }
    }
    true
}

/// Vanilla start of a target goal.
pub(crate) fn start<P>(
    g: &mut TargetGoal,
    e: &mut Entity<P>,
    level: &impl Level,
    fx: &mut Vec<Effect>,
) {
    match g {
        TargetGoal::Revenge { timestamp, unseen } => {
            *unseen = 0;
            let Some((attacker, at)) = e.m().last_hurt_by else {
                return;
            };
            *timestamp = at;
            e.set_target(level, Some(attacker), reason::TARGET_ATTACKED_ENTITY);
            let cub = e.kind.name == "minecraft:polar_bear" && e.is_young();
            let calls = match e.m().x.name {
                // Bees only call for help against an attacker they see.
                "bee" => living(level, attacker).is_some_and(|t| sees(e, level, &t)),
                "polar_bear" => cub,
                _ => true,
            };
            if calls {
                alert_others(e, level, attacker, fx);
            }
            if cub {
                e.set_target(level, None, reason::FORGOT_TARGET);
            }
        }
        TargetGoal::Nearest(h) => {
            h.unseen = 0;
            if let Some(id) = h.found {
                e.set_target(level, Some(id), crate::entity_events::closest(level, id));
            }
        }
        TargetGoal::ForOwner {
            side,
            timestamp,
            found,
        } => {
            let Some(id) = *found else {
                return;
            };
            if let Some((_, _, at)) = owner_fight(*side, e, level) {
                *timestamp = at;
            }
            let why = match side {
                Side::Defend | Side::Trader => reason::TARGET_ATTACKED_OWNER,
                Side::Attack | Side::Summoner => reason::OWNER_ATTACKED_TARGET,
                Side::Trusted => crate::entity_events::closest(level, id),
            };
            e.set_target(level, Some(id), why);
            if *side == Side::Trusted && e.m().x.target == Some(id) {
                e.fox_defend(fx);
            }
        }
        TargetGoal::Village { found } => {
            if found.is_some() {
                e.set_target(level, *found, reason::DEFEND_VILLAGE);
            }
        }
        TargetGoal::Dive { .. } => {}
    }
}

// True when a mob around answers a call for help.
fn answers<P>(e: &Entity<P>, level: &impl Level, n: &NearEntity) -> bool {
    match e.kind.name {
        "minecraft:polar_bear" => n.adult,
        "minecraft:panda" => matches!(
            level.meta_of(n.id, ed::panda::MAIN_GENE_ID.index),
            Some(MetaValue::Byte(super::voice::AGGRESSIVE))
        ),
        _ => true,
    }
}

/// Mobs of the same class around without a target take on the attacker.
pub(super) fn alert_others<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    attacker: i32,
    fx: &mut Vec<Effect>,
) {
    let kinds = alerted_kinds(e.m().x.name);
    if kinds.is_empty() {
        return;
    }
    let within = e.m().follow_range;
    let corner = Vec3::new(e.pos.x, e.pos.y, e.pos.z);
    let area = Aabb::new(corner, corner + Vec3::new(1.0, 1.0, 1.0)).inflate(within, 10.0, within);
    let mut near = Vec::new();
    level.entities_near(&area, &mut near);
    let mobs: Vec<i32> = near
        .into_iter()
        .filter(|n| {
            n.id != e.id
                && n.alive
                && kinds.contains(&kind_name(n.kind))
                && n.bbox().intersects(&area)
                && answers(e, level, n)
        })
        .map(|n| n.id)
        .collect();
    if !mobs.is_empty() {
        fx.push(Effect::AlertOthers {
            from: e.id,
            target: attacker,
            mobs,
        });
    }
}

/// Vanilla stop of a target goal.
pub(crate) fn stop<P>(g: &mut TargetGoal, e: &mut Entity<P>, level: &impl Level) {
    match g {
        TargetGoal::Nearest(h) => h.found = None,
        TargetGoal::ForOwner { found, .. } | TargetGoal::Village { found } => *found = None,
        TargetGoal::Revenge { .. } | TargetGoal::Dive { .. } => {}
    }
    e.set_target(level, None, reason::FORGOT_TARGET);
}
