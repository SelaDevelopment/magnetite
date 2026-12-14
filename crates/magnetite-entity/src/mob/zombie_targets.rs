// Target goals of mobs that strike back and of zombies that hunt more than players.

use crate::entity::{Effect, Entity, Level, NearEntity, NearPlayer};
use crate::entity_events::reason;
use crate::math::{Aabb, Vec3};

// Goal ticks are halved because goals update every other tick.
fn reduced(ticks: i32) -> i32 {
    (ticks + 1) / 2
}

/// Entity classes a zombie hunts besides players.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Prey {
    /// Villagers and wandering traders.
    Villager,
    /// Iron golems.
    IronGolem,
    /// Baby turtles out of the water.
    BabyTurtle,
    /// Axolotls, hunted by drowned.
    Axolotl,
}

impl Prey {
    fn matches(self, n: &NearEntity, level: &impl Level) -> bool {
        let name = crate::entity::kind_name(n.kind);
        match self {
            Prey::Villager => matches!(name, "minecraft:villager" | "minecraft:wandering_trader"),
            Prey::IronGolem => name == "minecraft:iron_golem",
            Prey::BabyTurtle => name == "minecraft:turtle" && !n.adult && !level.in_water(n.id),
            Prey::Axolotl => name == "minecraft:axolotl",
        }
    }
}

/// Target goals zombies run besides the player one.
pub(crate) enum ZombieTarget {
    /// Strikes back at whatever hurt it and calls its kind.
    Revenge {
        /// Tick of the hurt the goal last answered.
        timestamp: u64,
        /// Checks without sight of the target.
        unseen: i32,
    },
    /// Hunts the nearest entity of a class.
    Nearest {
        /// Class of the hunted entities.
        prey: Prey,
        /// Random interval of the search.
        interval: i32,
        /// Sight is needed to keep the target.
        must_see: bool,
        /// Checks without sight of the target.
        unseen: i32,
        /// The entity the last search found.
        found: Option<i32>,
    },
}

impl ZombieTarget {
    /// A fresh revenge goal.
    pub(crate) fn revenge() -> Self {
        ZombieTarget::Revenge {
            timestamp: u64::MAX,
            unseen: 0,
        }
    }

    /// A fresh nearest target goal.
    pub(crate) fn nearest(prey: Prey, interval: i32, must_see: bool) -> Self {
        ZombieTarget::Nearest {
            prey,
            interval,
            must_see,
            unseen: 0,
            found: None,
        }
    }

    /// The Paper VanillaGoal key name of the goal.
    pub(crate) fn paper_key(&self, mob: &str) -> &'static str {
        match self {
            ZombieTarget::Revenge { .. } => match mob {
                "polar_bear" => "polar_bear_hurt_by",
                "panda" => "panda_hurt_by",
                "llama" | "trader_llama" => "llama_hurt_by",
                "bee" => "bee_hurt_by_other",
                _ => "hurt_by",
            },
            ZombieTarget::Nearest { .. } => "nearest_attackable",
        }
    }

    /// The vanilla class name, for the goal selector debug value.
    pub(crate) fn debug_name(&self) -> &'static str {
        match self {
            ZombieTarget::Revenge { .. } => "HurtByTargetGoal",
            ZombieTarget::Nearest { .. } => "NearestAttackableTargetGoal",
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
    let k = magnetite_data::entities::by_id(n.kind);
    let eye = k.map_or(0.0, |k| f64::from(k.eye_height));
    let eye = if n.adult { eye } else { eye / 2.0 };
    NearPlayer {
        id: n.id,
        pos: n.pos,
        eye_height: eye,
        attackable: true,
    }
}

// A ray between the eyes must not hit a block.
/// True with a free line of sight to a target within 128 blocks.
pub(super) fn sees<P>(e: &Entity<P>, level: &impl Level, t: &NearPlayer) -> bool {
    let from = Vec3::new(e.pos.x, e.pos.y + e.eye_height(), e.pos.z);
    let to = Vec3::new(t.pos.x, t.pos.y + t.eye_height, t.pos.z);
    from.distance_sqr(to) <= 128.0 * 128.0 && e.clip(level, from, to).is_none()
}

fn live_target<P>(e: &mut Entity<P>, level: &impl Level) -> Option<NearPlayer> {
    let id = e.m().x.target?;
    level
        .player(id)
        .or_else(|| level.living(id))
        .filter(|p| p.attackable)
}

/// Vanilla canUse of a zombie target goal.
pub(crate) fn can_use<P>(g: &mut ZombieTarget, e: &mut Entity<P>, level: &impl Level) -> bool {
    match g {
        ZombieTarget::Revenge { timestamp, .. } => {
            let Some((src, at)) = e.m().last_damage else {
                return false;
            };
            // The last attacker is forgotten after a hundred ticks.
            if at == *timestamp || level.tick().saturating_sub(at) > 100 {
                return false;
            }
            let Some(id) = src.attacker.filter(|&id| id != e.id) else {
                return false;
            };
            if level.player(id).is_some() && level.universal_anger() {
                return false;
            }
            let kind = level.kind_of(id).map(crate::entity::kind_name);
            if kind.is_some_and(|k| forgives(e.m().x.name, k)) {
                return false;
            }
            // A pet never turns on its owner.
            let owner = e.owner_uuid();
            if owner.is_some() && owner == level.uuid_of(id) {
                return false;
            }
            level
                .player(id)
                .or_else(|| level.living(id))
                .is_some_and(|t| t.attackable && !level.spectator(id))
        }
        ZombieTarget::Nearest {
            prey,
            interval,
            found,
            ..
        } => {
            if *interval > 0 && e.rng.next_int(reduced(*interval)) != 0 {
                return false;
            }
            *found = nearest(e, level, *prey);
            found.is_some()
        }
    }
}

// The nearest entity of a class that passes the combat conditions.
fn nearest<P>(e: &mut Entity<P>, level: &impl Level, prey: Prey) -> Option<i32> {
    let range = e.m().follow_range;
    let area = e.bbox().inflate(range, range, range);
    let mut near = Vec::new();
    level.entities_near(&area, &mut near);
    let eye = Vec3::new(e.pos.x, e.pos.y + e.eye_height(), e.pos.z);
    let mut best: Option<(i32, f64)> = None;
    for n in near {
        if n.id == e.id
            || !n.alive
            || n.is_player
            || !in_area(&n, &area)
            || !prey.matches(&n, level)
        {
            continue;
        }
        // Worn heads and invisibility shrink the range, never below two blocks.
        let seen = (range * level.visibility(n.id, e.kind.id)).max(2.0);
        if n.pos.distance_sqr(e.pos) > seen * seen {
            continue;
        }
        let t = as_target(&n);
        if !sees(e, level, &t) {
            continue;
        }
        let d = n.pos.distance_sqr(eye);
        if best.is_none_or(|(_, bd)| d < bd) {
            best = Some((n.id, d));
        }
    }
    best.map(|(id, _)| id)
}

// True when the body of an entity found nearby reaches into the search area.
fn in_area(n: &NearEntity, area: &Aabb) -> bool {
    let Some(k) = magnetite_data::entities::by_id(n.kind) else {
        return false;
    };
    Aabb::of_entity(n.pos, k.width, k.height).intersects(area)
}

/// Vanilla canContinueToUse of a zombie target goal, the TargetGoal checks.
pub(crate) fn can_continue<P>(g: &mut ZombieTarget, e: &mut Entity<P>, level: &impl Level) -> bool {
    match g {
        ZombieTarget::Revenge { unseen, .. } => {
            // A llama that spat calms down.
            if std::mem::take(&mut e.m().x.did_spit) {
                return false;
            }
            keeps_target(e, level, Some(unseen), 300)
        }
        ZombieTarget::Nearest {
            must_see, unseen, ..
        } => keeps_target(e, level, must_see.then_some(unseen), 60),
    }
}

/// True while the target lives in range, and was seen lately when sight is needed.
pub(super) fn keeps_target<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    unseen: Option<&mut i32>,
    memory: i32,
) -> bool {
    let Some(t) = live_target(e, level) else {
        return false;
    };
    let range = e.m().follow_range;
    if t.pos.distance_sqr(e.pos) > range * range {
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

/// Vanilla start of a zombie target goal.
pub(crate) fn start<P>(
    g: &mut ZombieTarget,
    e: &mut Entity<P>,
    level: &impl Level,
    fx: &mut Vec<Effect>,
) {
    match g {
        ZombieTarget::Revenge {
            timestamp, unseen, ..
        } => {
            *unseen = 0;
            let Some((src, at)) = e.m().last_damage else {
                return;
            };
            *timestamp = at;
            let Some(attacker) = src.attacker else {
                return;
            };
            e.set_target(level, Some(attacker), reason::TARGET_ATTACKED_ENTITY);
            // Bees only call for help against an attacker they see.
            let seen = level.player(attacker).or_else(|| level.living(attacker));
            if e.m().x.name != "bee" || seen.is_some_and(|t| sees(e, level, &t)) {
                alert_others(e, level, attacker, fx);
            }
        }
        ZombieTarget::Nearest { unseen, found, .. } => {
            *unseen = 0;
            if let Some(id) = *found {
                e.set_target(level, Some(id), crate::entity_events::closest(level, id));
            }
        }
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
                && !level.spectator(n.id)
                && in_area(n, &area)
                && kinds.contains(&crate::entity::kind_name(n.kind))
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

/// Vanilla stop of a zombie target goal.
pub(crate) fn stop<P>(g: &mut ZombieTarget, e: &mut Entity<P>, level: &impl Level) {
    if let ZombieTarget::Nearest { found, .. } = g {
        *found = None;
    }
    e.set_target(level, None, reason::FORGOT_TARGET);
}
