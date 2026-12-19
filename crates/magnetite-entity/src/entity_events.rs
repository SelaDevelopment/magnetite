// Entity events of mob and player code through plugin hooks.

use crate::entity::{Entity, Level};
use crate::plugin_hooks::{self as hooks, Payload, ids};
use crate::potion::EffectSpec;

/// Target reasons by their Bukkit names.
pub mod reason {
    /// The old target died.
    pub const TARGET_DIED: &str = "TARGET_DIED";
    /// The nearest player.
    pub const CLOSEST_PLAYER: &str = "CLOSEST_PLAYER";
    /// The entity that hurt the mob.
    pub const TARGET_ATTACKED_ENTITY: &str = "TARGET_ATTACKED_ENTITY";
    /// Angered piglins join in.
    pub const PIG_ZOMBIE_TARGET: &str = "PIG_ZOMBIE_TARGET";
    /// The target was forgotten.
    pub const FORGOT_TARGET: &str = "FORGOT_TARGET";
    /// The entity that hurt the owner.
    pub const TARGET_ATTACKED_OWNER: &str = "TARGET_ATTACKED_OWNER";
    /// The entity the owner attacked.
    pub const OWNER_ATTACKED_TARGET: &str = "OWNER_ATTACKED_TARGET";
    pub const RANDOM_TARGET: &str = "RANDOM_TARGET";
    /// A golem defends its village.
    pub const DEFEND_VILLAGE: &str = "DEFEND_VILLAGE";
    /// The entity that hurt a nearby mob of the same kind.
    pub const TARGET_ATTACKED_NEARBY_ENTITY: &str = "TARGET_ATTACKED_NEARBY_ENTITY";
    /// A summoned helper takes the target of its summoner.
    pub const REINFORCEMENT_TARGET: &str = "REINFORCEMENT_TARGET";
    /// The nearest entity that is not a player.
    pub const CLOSEST_ENTITY: &str = "CLOSEST_ENTITY";
    /// A player holds food for the mob.
    pub const TEMPT: &str = "TEMPT";
    /// A young mob walks after a grown one.
    pub const FOLLOW_LEADER: &str = "FOLLOW_LEADER";
    /// A golem bumped into it.
    pub const COLLISION: &str = "COLLISION";
    /// The target became invalid.
    pub const TARGET_INVALID: &str = "TARGET_INVALID";
    /// The target went to another world.
    pub const TARGET_OTHER_LEVEL: &str = "TARGET_OTHER_LEVEL";
    /// No better reason.
    pub const UNKNOWN: &str = "UNKNOWN";
}

/// Regain reasons by their Bukkit names.
pub mod regain {
    /// Natural regeneration in peaceful and by the wither.
    pub const REGEN: &str = "REGEN";
    /// Regeneration from a full hunger bar.
    pub const SATIATED: &str = "SATIATED";
    /// A mob eats food.
    pub const EATING: &str = "EATING";
    /// An end crystal heals the dragon.
    pub const ENDER_CRYSTAL: &str = "ENDER_CRYSTAL";
    /// Instant health.
    pub const MAGIC: &str = "MAGIC";
    /// The regeneration effect.
    pub const MAGIC_REGEN: &str = "MAGIC_REGEN";
    /// A wither grows while it spawns.
    pub const WITHER_SPAWN: &str = "WITHER_SPAWN";
    /// A wither skull killed something.
    pub const WITHER: &str = "WITHER";
    /// Any other reason.
    pub const CUSTOM: &str = "CUSTOM";
}

/// Mob effect actions by their Bukkit names.
pub mod action {
    /// The entity had no effect of the type.
    pub const ADDED: &str = "ADDED";
    /// A running effect of the type changes.
    pub const CHANGED: &str = "CHANGED";
    /// Every effect goes at once.
    pub const CLEARED: &str = "CLEARED";
    /// One effect goes.
    pub const REMOVED: &str = "REMOVED";
}

/// Mob effect causes by their Bukkit names.
pub mod cause {
    pub const AREA_EFFECT_CLOUD: &str = "AREA_EFFECT_CLOUD";
    /// A tipped arrow.
    pub const ARROW: &str = "ARROW";
    /// An attack or enchantment.
    pub const ATTACK: &str = "ATTACK";
    /// An axolotl helps a player.
    pub const AXOLOTL: &str = "AXOLOTL";
    pub const BEACON: &str = "BEACON";
    /// The effect command.
    pub const COMMAND: &str = "COMMAND";
    pub const CONDUIT: &str = "CONDUIT";
    /// A mob turned into another one.
    pub const CONVERSION: &str = "CONVERSION";
    /// The entity died.
    pub const DEATH: &str = "DEATH";
    pub const DOLPHIN: &str = "DOLPHIN";
    /// The effect ran out.
    pub const EXPIRATION: &str = "EXPIRATION";
    /// Food or another consumable.
    pub const FOOD: &str = "FOOD";
    /// An illusioner.
    pub const ILLUSION: &str = "ILLUSION";
    pub const MILK: &str = "MILK";
    /// A nautilus breathes for its rider.
    pub const NAUTILUS: &str = "NAUTILUS";
    pub const PLUGIN: &str = "PLUGIN";
    /// A drunk potion.
    pub const POTION_DRINK: &str = "POTION_DRINK";
    /// A splash potion.
    pub const POTION_SPLASH: &str = "POTION_SPLASH";
    /// A spider spawned with an effect.
    pub const SPIDER_SPAWN: &str = "SPIDER_SPAWN";
    /// A totem of undying.
    pub const TOTEM: &str = "TOTEM";
    pub const TURTLE_HELMET: &str = "TURTLE_HELMET";
    /// No known cause.
    pub const UNKNOWN: &str = "UNKNOWN";
    pub const VILLAGER_TRADE: &str = "VILLAGER_TRADE";
    /// A warden or a sculk shrieker.
    pub const WARDEN: &str = "WARDEN";
    pub const WITHER_ROSE: &str = "WITHER_ROSE";
}

/// An entity an event names.
#[derive(Debug, Clone, Copy)]
pub struct Who<'a> {
    /// Network id.
    pub id: i32,
    /// Entity type name.
    pub kind: &'a str,
    /// Feet position.
    pub pos: [f64; 3],
}

impl Who<'static> {
    /// An entity an area query found.
    pub fn near(n: &crate::entity::NearEntity) -> Self {
        Self {
            id: n.id,
            kind: crate::entity::kind_name(n.kind),
            pos: n.pos.to_array(),
        }
    }

    /// An entity plugins are asked about before it spawns.
    pub fn named(n: crate::projectile_hooks::Named<'static>) -> Self {
        Self {
            id: n.id,
            kind: n.kind,
            pos: n.pos.to_array(),
        }
    }

    /// The entity itself.
    pub fn of<P>(e: &Entity<P>) -> Self {
        Self {
            id: e.id,
            kind: e.kind.name,
            pos: e.pos.to_array(),
        }
    }

    /// A living entity the level can read.
    pub fn at(level: &impl Level, id: i32) -> Option<Self> {
        if let Some(n) = level.living(id) {
            let kind = level.kind_of(id).map_or("", crate::entity::kind_name);
            if !kind.is_empty() {
                return Some(Self {
                    id,
                    kind,
                    pos: n.pos.to_array(),
                });
            }
        }
        let p = level.player(id)?;
        Some(Self {
            id,
            kind: crate::entity::player_type().name,
            pos: p.pos.to_array(),
        })
    }
}

fn put(p: &mut Payload, w: Who<'_>) {
    p.entity(w.id, w.kind, w.pos);
}

fn nobody(p: &mut Payload) {
    p.entity(-1, "", [0.0; 3]);
}

/// True when a plugin listens to target changes here.
pub fn listening_target() -> bool {
    hooks::listening(ids::ENTITY_TARGET)
}

// Mobs that keep their target in a brain.
const MINDED: [&str; 9] = [
    "minecraft:axolotl",
    "minecraft:breeze",
    "minecraft:creaking",
    "minecraft:frog",
    "minecraft:hoglin",
    "minecraft:piglin",
    "minecraft:piglin_brute",
    "minecraft:warden",
    "minecraft:zoglin",
];

// Why a mob lets go of its target.
fn lost<P>(e: &Entity<P>, level: &impl Level, old: i32) -> &'static str {
    let minded = MINDED.contains(&e.kind.name);
    match level.player(old).or_else(|| level.living(old)) {
        Some(n) if minded || !n.attackable => reason::TARGET_INVALID,
        Some(_) => reason::FORGOT_TARGET,
        None => match level.away(old) {
            Some(true) if minded => reason::TARGET_OTHER_LEVEL,
            _ if minded => reason::TARGET_INVALID,
            Some(_) => reason::FORGOT_TARGET,
            None => reason::TARGET_DIED,
        },
    }
}

// A creative player or a ghast is no target.
fn fit(level: &impl Level, id: i32) -> bool {
    let ghast = || level.kind_of(id).map(crate::entity::kind_name) == Some("minecraft:ghast");
    match level.player(id) {
        Some(p) => p.attackable,
        None => level.living(id).is_none_or(|n| n.attackable) && !ghast(),
    }
}

/// Asks plugins about a new mob target. None when cancelled.
pub fn target<P>(
    e: &Entity<P>,
    level: &impl Level,
    old: Option<i32>,
    to: Option<i32>,
    reason: &str,
) -> Option<Option<i32>> {
    if old == to || !hooks::listening(ids::ENTITY_TARGET) {
        return Some(to);
    }
    let (to, reason) = match (old, to) {
        (_, Some(id)) if !fit(level, id) => match old.map(|o| lost(e, level, o)) {
            Some(reason::TARGET_DIED) => (None, reason::TARGET_DIED),
            _ => (None, reason::TARGET_INVALID),
        },
        (Some(o), None) if matches!(reason, reason::UNKNOWN | reason::FORGOT_TARGET) => {
            (None, lost(e, level, o))
        }
        _ => (to, reason),
    };
    let next = match to {
        Some(id) => match Who::at(level, id) {
            Some(w) => Some(w),
            // A target the level cannot read is taken without asking.
            None => return Some(to),
        },
        None => None,
    };
    match target_who(Who::of(e), next, reason)? {
        Some(id) if Some(id) != to && Who::at(level, id).is_none() => None,
        now => Some(now),
    }
}

/// The target event with both entities known. None when cancelled.
pub fn target_who(me: Who<'_>, next: Option<Who<'_>>, reason: &str) -> Option<Option<i32>> {
    let to = next.map(|w| w.id);
    let Some(mut a) = hooks::fire(ids::ENTITY_TARGET, |p| {
        put(p, me);
        match next {
            Some(w) => put(p, w),
            None => nobody(p),
        }
        p.str(reason);
    }) else {
        return Some(to);
    };
    if a.cancelled() {
        return None;
    }
    match a.int() {
        None => Some(to),
        Some(id) if id < 0 => Some(None),
        Some(id) => Some(Some(id)),
    }
}

/// Whom plugins let a mob follow for its food. None when no plugin listens.
pub fn tempted<P>(e: &Entity<P>, level: &impl Level, player: i32) -> Option<Option<i32>> {
    if !listening_target() {
        return None;
    }
    let to = target_who(Who::of(e), Who::at(level, player), reason::TEMPT);
    Some(to.flatten())
}

/// The reason for the nearest target.
pub fn closest(level: &impl Level, id: i32) -> &'static str {
    if level.player(id).is_some() {
        reason::CLOSEST_PLAYER
    } else {
        reason::CLOSEST_ENTITY
    }
}

impl<P> Entity<P> {
    /// The mob lets its target go unless a plugin objects.
    pub fn forget_target(&mut self) {
        let Some(old) = self.mob().and_then(|m| m.x.target) else {
            return;
        };
        let stays = hooks::listening(ids::ENTITY_TARGET)
            && target_who(Who::of(self), None, reason::FORGOT_TARGET).is_none();
        self.m().x.target = Some(old).filter(|_| stays);
    }

    /// Sets the goal target of a mob through the target event. True when the target changed.
    pub fn set_target(&mut self, level: &impl Level, to: Option<i32>, reason: &str) -> bool {
        let Some(old) = self.mob().map(|m| m.x.target) else {
            return false;
        };
        match target(self, level, old, to, reason) {
            Some(now) if now != old => {
                self.m().x.target = now;
                true
            }
            _ => false,
        }
    }
}

/// Asks plugins whether an entity may change a block into a state. True when cancelled.
pub fn change_block(by: Who<'_>, pos: [i32; 3], state: u32) -> bool {
    hooks::cancelled(ids::ENTITY_CHANGE_BLOCK, |p| {
        put(p, by);
        p.pos(pos).int(state as i32);
    })
}

/// Asks plugins whether a mob may break a door down. True when cancelled.
pub fn break_door(by: Who<'_>, pos: [i32; 3]) -> bool {
    hooks::cancelled(ids::ENTITY_CHANGE_BLOCK, |p| {
        put(p, by);
        // The door turns to air and nothing cancelled it yet.
        p.pos(pos).int(0).int(0).int(1);
    })
}

/// The change block event as Paper calls it with a cancel preset. True when it ends cancelled.
pub fn change_block_as(by: Who<'_>, pos: [i32; 3], state: u32, cancelled: bool) -> bool {
    let Some(a) = hooks::fire(ids::ENTITY_CHANGE_BLOCK, |p| {
        put(p, by);
        p.pos(pos).int(state as i32).int(i32::from(cancelled));
    }) else {
        return cancelled;
    };
    // An empty answer leaves the cancel as it was.
    if a.is_empty() {
        return cancelled;
    }
    a.cancelled()
}

/// True when a plugin listens to entities changing blocks here.
pub fn listening_change_block() -> bool {
    hooks::listening(ids::ENTITY_CHANGE_BLOCK)
}

/// Asks plugins about health an entity regains. None when cancelled.
pub fn regain_health(who: Who<'_>, amount: f32, reason: &str, fast: bool) -> Option<f32> {
    let Some(mut a) = hooks::fire(ids::REGAIN_HEALTH, |p| {
        put(p, who);
        p.double(f64::from(amount)).str(reason).int(i32::from(fast));
    }) else {
        return Some(amount);
    };
    if a.cancelled() {
        return None;
    }
    Some(a.double().map_or(amount, |v| v as f32))
}

/// True when a plugin listens to teleports of entities that are not players here.
pub fn listening_teleport() -> bool {
    hooks::listening(ids::ENTITY_TELEPORT)
}

/// Asks plugins about a non player teleport. None when cancelled.
pub fn teleport(who: Who<'_>, from: [f64; 5], to: [f64; 5]) -> Option<[f64; 5]> {
    let Some(mut a) = hooks::fire(ids::ENTITY_TELEPORT, |p| {
        put(p, who);
        for v in from.into_iter().chain(to) {
            p.double(v);
        }
    }) else {
        return Some(to);
    };
    if a.cancelled() {
        return None;
    }
    if !a.has(2) {
        return Some(to);
    }
    let mut out = to;
    for v in &mut out {
        *v = a.double()?;
    }
    Some(out)
}

/// The teleport event of an entity moving to another world. None when cancelled.
pub fn teleport_across(
    who: Who<'_>,
    from: [f64; 5],
    to: [f64; 5],
    worlds: [u8; 2],
) -> Option<(u8, [f64; 5])> {
    let Some(mut a) = hooks::fire(ids::ENTITY_TELEPORT, |p| {
        put(p, who);
        for v in from.into_iter().chain(to) {
            p.double(v);
        }
        p.int(i32::from(worlds[0])).int(i32::from(worlds[1]));
    }) else {
        return Some((worlds[1], to));
    };
    if a.cancelled() {
        return None;
    }
    if !a.has(2) {
        return Some((worlds[1], to));
    }
    let mut out = to;
    for v in &mut out {
        *v = a.double()?;
    }
    let world = a
        .int()
        .and_then(|w| u8::try_from(w).ok())
        .unwrap_or(worlds[1]);
    Some((world, out))
}

/// What sets an entity on fire.
#[derive(Debug, Clone, Copy)]
pub enum Burner<'a> {
    /// Nothing in particular.
    Nothing,
    /// A block like fire or lava.
    Block([i32; 3]),
    /// An entity like a burning arrow or a lightning bolt.
    Entity(Who<'a>),
}

/// True when a plugin listens to entities catching fire here.
pub fn listening_combust() -> bool {
    hooks::listening(ids::COMBUST)
}

/// Asks plugins about an entity catching fire. None when cancelled.
pub fn combust(who: Who<'_>, seconds: f32, by: Burner<'_>) -> Option<f32> {
    let Some(mut a) = hooks::fire(ids::COMBUST, |p| {
        put(p, who);
        p.double(f64::from(seconds));
        match by {
            Burner::Nothing => p.int(0),
            Burner::Block(b) => p.int(1).pos(b),
            Burner::Entity(w) => {
                p.int(2);
                put(p, w);
                p
            }
        };
    }) else {
        return Some(seconds);
    };
    if a.cancelled() {
        return None;
    }
    Some(a.double().map_or(seconds, |v| v as f32))
}

impl<P> Entity<P> {
    /// Sets a mob on fire through the combust event. Fire immune mobs ask nobody.
    pub fn combust_mob(&mut self, ticks: i32, by: Burner<'_>) {
        if self.fireproof() {
            return;
        }
        let ticks = if hooks::listening(ids::COMBUST) {
            match combust(Who::of(self), ticks as f32 / 20.0, by) {
                Some(s) => (s * 20.0).floor() as i32,
                None => return,
            }
        } else {
            ticks
        };
        self.ignite(ticks);
    }

    /// Sets an armor stand on fire through the combust event. False for others.
    pub fn combust_stand(&mut self, ticks: i32, by: Burner<'_>) -> bool {
        if self.stand_fire().is_none() {
            return false;
        }
        let ticks = if listening_combust() {
            match combust(Who::of(self), ticks as f32 / 20.0, by) {
                Some(s) => (s * 20.0).floor() as i32,
                None => return true,
            }
        } else {
            ticks
        };
        self.stand_ignite(ticks)
    }
}

/// Seconds of fire an entity sets another on after the combust event. None when cancelled.
pub fn combust_by<P>(
    burner: &Entity<P>,
    victim: &crate::entity::NearEntity,
    seconds: f32,
) -> Option<f32> {
    if !hooks::listening(ids::COMBUST) {
        return Some(seconds);
    }
    combust(Who::near(victim), seconds, Burner::Entity(Who::of(burner)))
}

/// A mob effect as the potion event sends it.
#[derive(Debug, Clone, Copy)]
pub struct EffectFacts {
    /// Mob effect registry id.
    pub effect: i32,
    /// Ticks left.
    pub duration: i32,
    /// Level minus one.
    pub amplifier: i32,
    /// From a beacon or conduit.
    pub ambient: bool,
    /// Shows particles.
    pub particles: bool,
    /// Shows the icon.
    pub icon: bool,
}

/// Why and through whom a mob effect changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffectCause {
    /// Bukkit cause name.
    pub name: &'static str,
    /// Entity behind the change.
    pub source: Option<i32>,
}

impl EffectCause {
    /// A cause without a source entity.
    pub const fn of(name: &'static str) -> Self {
        Self { name, source: None }
    }

    /// A cause with a source entity.
    pub const fn by(name: &'static str, source: Option<i32>) -> Self {
        Self { name, source }
    }
}

fn effect_facts(p: &mut Payload, f: Option<&EffectFacts>) {
    let Some(f) = f else {
        p.int(0);
        return;
    };
    let key = magnetite_data::registries::MOB_EFFECT
        .name(f.effect as u32)
        .unwrap_or("minecraft:speed");
    p.int(1).str(key).int(f.duration).int(f.amplifier);
    p.int(i32::from(f.ambient))
        .int(i32::from(f.particles))
        .int(i32::from(f.icon));
}

/// True when a plugin listens to mob effect changes here.
pub fn listening_effect() -> bool {
    hooks::listening(ids::POTION_EFFECT)
}

/// Asks plugins about a mob effect change. None when cancelled.
pub fn potion_effect(
    who: Who<'_>,
    action: &str,
    cause: EffectCause,
    old: Option<&EffectFacts>,
    new: Option<&EffectFacts>,
    overrides: bool,
) -> Option<bool> {
    let Some(mut a) = hooks::fire(ids::POTION_EFFECT, |p| {
        put(p, who);
        p.str(action)
            .str(cause.name)
            .int(cause.source.unwrap_or(-1));
        effect_facts(p, old);
        effect_facts(p, new);
        p.int(i32::from(overrides));
    }) else {
        return Some(overrides);
    };
    if a.cancelled() {
        return None;
    }
    Some(a.int().map_or(overrides, |v| v != 0))
}

impl EffectFacts {
    /// The facts of a mob effect of a mob.
    pub fn of(f: &EffectSpec) -> Self {
        Self {
            effect: f.effect,
            duration: f.duration,
            amplifier: f.amplifier,
            ambient: f.ambient,
            particles: f.visible,
            icon: f.icon,
        }
    }
}

// The potion event of a running effect that goes. True when it may go.
fn may_remove<P>(e: &Entity<P>, f: &EffectSpec, how: &str, why: EffectCause) -> bool {
    potion_effect(Who::of(e), how, why, Some(&EffectFacts::of(f)), None, true).is_some()
}

/// Tells plugins that an effect goes together with all others. True when it may go.
pub fn may_clear(who: Who<'_>, f: &EffectSpec, why: EffectCause) -> bool {
    let facts = EffectFacts::of(f);
    potion_effect(who, action::CLEARED, why, Some(&facts), None, true).is_some()
}

impl<P> Entity<P> {
    /// Adds a mob effect through the potion event. False if cancelled or the old one stays.
    pub fn add_mob_effect_by(&mut self, new: EffectSpec, why: EffectCause) -> bool {
        // Immune types never get as far as the event.
        if !self.can_be_affected(new.effect) {
            return false;
        }
        if hooks::listening(ids::POTION_EFFECT) {
            let old = self
                .mob_effects
                .iter()
                .find(|f| f.effect == new.effect)
                .cloned();
            let overrides = old.as_ref().is_some_and(|o| o.clone().update(&new));
            let how = if old.is_some() {
                action::CHANGED
            } else {
                action::ADDED
            };
            let facts = old.as_ref().map(EffectFacts::of);
            let next = EffectFacts::of(&new);
            let me = Who::named(crate::projectile_hooks::Named::of(self));
            let verdict = crate::lend(self, || {
                potion_effect(me, how, why, facts.as_ref(), Some(&next), overrides)
            });
            match verdict {
                None => return false,
                Some(false) if old.is_some() => return false,
                Some(_) => {}
            }
        }
        self.add_mob_effect(new)
    }

    /// Removes a running mob effect by name through the potion event.
    pub fn remove_mob_effect_by(&mut self, name: &str, why: EffectCause) -> bool {
        if hooks::listening(ids::POTION_EFFECT) {
            let Some(id) = magnetite_data::registries::MOB_EFFECT.id(name) else {
                return false;
            };
            let Some(f) = self
                .mob_effects
                .iter()
                .find(|f| f.effect == id as i32)
                .cloned()
            else {
                return false;
            };
            if !may_remove(self, &f, action::REMOVED, why) {
                return false;
            }
        }
        self.remove_mob_effect(name)
    }

    /// Removes every mob effect a listener lets go. Returns how many went.
    pub fn clear_mob_effects_by(&mut self, why: EffectCause) -> usize {
        let before = self.effect_ids();
        if before.is_empty() {
            return 0;
        }
        if hooks::listening(ids::POTION_EFFECT) {
            let list = std::mem::take(&mut self.mob_effects);
            let kept: Vec<_> = list
                .into_iter()
                .filter(|f| !may_remove(self, f, action::CLEARED, why))
                .collect();
            self.mob_effects = kept;
        } else {
            self.mob_effects.clear();
        }
        let gone = self.settle_lost_effects(&before);
        if gone > 0 {
            self.sync_mob_effects();
        }
        gone
    }

    fn effect_ids(&self) -> Vec<i32> {
        self.mob_effects.iter().map(|f| f.effect).collect()
    }

    // Takes back what the effects that went had changed. Returns how many went.
    fn settle_lost_effects(&mut self, before: &[i32]) -> usize {
        let now = self.effect_ids();
        let gone = before.iter().filter(|f| !now.contains(f));
        gone.map(|&f| self.drop_effect_modifiers(f)).count()
    }

    /// Drops the mob effects that ran out. A listener may keep one.
    pub(crate) fn expire_mob_effects(&mut self) -> bool {
        if self.mob_effects.iter().all(|f| f.duration != 0) {
            return false;
        }
        let before = self.effect_ids();
        if hooks::listening(ids::POTION_EFFECT) {
            let why = EffectCause::of(cause::EXPIRATION);
            let list = std::mem::take(&mut self.mob_effects);
            let kept: Vec<_> = list
                .into_iter()
                .filter(|f| f.duration != 0 || !may_remove(self, f, action::REMOVED, why))
                .collect();
            self.mob_effects = kept;
        } else {
            self.mob_effects.retain(|f| f.duration != 0);
        }
        self.settle_lost_effects(&before) > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{Rng, Vec3};
    use crate::physics::tests::TestWorld;
    use crate::plugin_hooks::{CANCELLED, fake};

    fn zombie() -> Entity<()> {
        let kind = magnetite_data::entities::by_name("minecraft:zombie").unwrap();
        crate::entity::spawned(
            crate::mob::new_mob(3, kind, Vec3::new(0.5, 0.0, 0.5), Rng::new(1)).unwrap(),
        )
    }

    #[test]
    fn target_cancel_keeps_and_a_new_pick_needs_a_readable_entity() {
        fake::listen();
        let world = TestWorld::default();
        let mut e = zombie();
        e.m().x.target = Some(5);
        fake::answer(ids::ENTITY_TARGET, vec![CANCELLED]);
        assert!(!e.set_target(&world, None, reason::FORGOT_TARGET));
        assert_eq!(e.m().x.target, Some(5), "a cancel keeps the old target");
        let fired = fake::fired();
        assert_eq!(fired.len(), 1);
        let mut r = fake::read(&fired[0].1);
        assert_eq!(r.int(), Some(3));
        assert_eq!(r.str().as_deref(), Some("minecraft:zombie"));
        r.double();
        r.double();
        r.double();
        assert_eq!(r.int(), Some(-1), "the payload names no new target");
        assert_eq!(r.str().as_deref(), Some(""));
        r.double();
        r.double();
        r.double();
        assert_eq!(r.str().as_deref(), Some("TARGET_DIED"));

        // A listener that forgets the target clears it.
        fake::answer_with(ids::ENTITY_TARGET, 0, |p| {
            p.int(-1);
        });
        assert!(e.set_target(&world, None, reason::UNKNOWN));
        assert_eq!(e.m().x.target, None);
        let mut r = fake::read(&fake::fired()[0].1);
        for _ in 0..2 {
            r.int();
            r.str();
            r.double();
            r.double();
            r.double();
        }
        assert_eq!(
            r.str().as_deref(),
            Some("TARGET_DIED"),
            "an unknown reason for a target the level cannot read means it died"
        );
        fake::clear_answers();
    }

    // A world with two players. The first may be in creative mode.
    struct Players(TestWorld, bool);

    impl crate::physics::BlockView for Players {
        fn block(&self, x: i32, y: i32, z: i32) -> u32 {
            self.0.block(x, y, z)
        }
    }

    impl Level for Players {
        fn tick(&self) -> u64 {
            0
        }
        fn nearest_player(&self, _: Vec3, _: f64) -> Option<crate::entity::NearPlayer> {
            None
        }
        fn player(&self, id: i32) -> Option<crate::entity::NearPlayer> {
            (id == 7 || id == 8).then_some(crate::entity::NearPlayer {
                id,
                pos: Vec3::new(f64::from(id), 0.0, 0.0),
                eye_height: 1.62,
                attackable: id == 8 || !self.1,
            })
        }
        fn away(&self, id: i32) -> Option<bool> {
            (id > 8).then_some(id == 9)
        }
    }

    // The reason after both entities of a target event.
    fn why(fired: &[(u16, Vec<u8>)]) -> (i32, String) {
        let mut r = fake::read(&fired.last().expect("an event").1);
        let mut to = -1;
        for _ in 0..2 {
            to = r.int().expect("an id");
            r.str();
            r.double();
            r.double();
            r.double();
        }
        (to, r.str().expect("a reason"))
    }

    #[test]
    fn a_dropped_target_says_why() {
        fake::listen();
        fake::clear_answers();
        let (forgot, died) = (reason::FORGOT_TARGET, reason::TARGET_DIED);
        let (invalid, other) = (reason::TARGET_INVALID, reason::TARGET_OTHER_LEVEL);
        let kind = magnetite_data::entities::by_name("minecraft:piglin").unwrap();
        for (old, creative, plain, minded) in [
            (7, false, forgot, invalid),
            (7, true, invalid, invalid),
            (9, false, forgot, other),
            (10, false, forgot, invalid),
            (5, false, died, invalid),
        ] {
            let world = Players(TestWorld::default(), creative);
            let mut piglin = zombie();
            piglin.kind = kind;
            for (mut e, want) in [(zombie(), plain), (piglin, minded)] {
                e.m().x.target = Some(old);
                assert!(e.set_target(&world, None, forgot));
                assert_eq!(why(&fake::fired()), (-1, want.to_owned()), "{old}");
            }
        }
        // A creative player is no target.
        let world = Players(TestWorld::default(), true);
        let mut e = zombie();
        e.m().x.target = Some(8);
        assert!(e.set_target(&world, Some(7), reason::CLOSEST_PLAYER));
        assert_eq!(why(&fake::fired()), (-1, invalid.to_owned()));
        assert_eq!(e.m().x.target, None);
    }

    #[test]
    fn a_listener_may_pick_a_readable_target() {
        fake::listen();
        let world = Players(TestWorld::default(), false);
        let mut e = zombie();
        fake::answer_with(ids::ENTITY_TARGET, 0, |p| {
            p.int(8);
        });
        assert!(e.set_target(&world, Some(7), closest(&world, 7)));
        assert_eq!(e.m().x.target, Some(8), "the pick of the listener applies");
        let mut r = fake::read(&fake::fired()[0].1);
        r.int();
        r.str();
        r.double();
        r.double();
        r.double();
        assert_eq!(r.int(), Some(7));
        assert_eq!(r.str().as_deref(), Some("minecraft:player"));
        assert_eq!(r.double(), Some(7.0));
        r.double();
        r.double();
        assert_eq!(r.str().as_deref(), Some("CLOSEST_PLAYER"));

        // An entity this tile cannot read keeps the old target.
        fake::answer_with(ids::ENTITY_TARGET, 0, |p| {
            p.int(99);
        });
        assert!(!e.set_target(&world, Some(7), reason::CLOSEST_PLAYER));
        assert_eq!(e.m().x.target, Some(8));
        // The same target again asks nobody.
        assert!(!e.set_target(&world, Some(8), reason::CLOSEST_PLAYER));
        assert_eq!(fake::fired().len(), 1);
        fake::clear_answers();
    }

    #[test]
    fn an_enderman_goes_where_a_listener_sends_it() {
        fake::listen();
        let world = TestWorld::default();
        let kind = magnetite_data::entities::by_name("minecraft:enderman").unwrap();
        let mut e: Entity<()> = crate::entity::spawned(
            crate::mob::new_mob(6, kind, Vec3::new(0.5, 0.0, 0.5), Rng::new(9)).unwrap(),
        );
        e.on_ground = true;
        let mut fx = Vec::new();
        fake::answer(ids::ENTITY_TELEPORT, vec![CANCELLED]);
        e.m().x.teleports = 64;
        e.owed_teleports(&world, &mut fx);
        assert_eq!(e.pos, Vec3::new(0.5, 0.0, 0.5), "every try was cancelled");
        assert!(!fake::fired().is_empty());
        fake::answer_with(ids::ENTITY_TELEPORT, 2, |p| {
            p.double(3.5)
                .double(0.0)
                .double(4.5)
                .double(0.0)
                .double(0.0);
        });
        e.m().x.teleports = 64;
        e.owed_teleports(&world, &mut fx);
        assert_eq!(
            e.pos,
            Vec3::new(3.5, 0.0, 4.5),
            "the listener picked the spot"
        );
        let mut r = fake::read(&fake::fired()[0].1);
        assert_eq!(r.int(), Some(6));
        assert_eq!(r.str().as_deref(), Some("minecraft:enderman"));
        fake::clear_answers();
    }

    #[test]
    fn mob_effects_ask_before_they_change() {
        fake::listen();
        let mut e = zombie();
        let speed = magnetite_data::registries::MOB_EFFECT
            .id("minecraft:speed")
            .unwrap() as i32;
        let spec = |amplifier, duration| EffectSpec {
            effect: speed,
            amplifier,
            duration,
            ambient: false,
            visible: true,
            icon: true,
            hidden: None,
        };
        let why = EffectCause::by(cause::POTION_SPLASH, Some(12));
        fake::answer(ids::POTION_EFFECT, vec![CANCELLED]);
        assert!(!e.add_mob_effect_by(spec(0, 100), why));
        assert!(e.mob_effects.is_empty(), "a cancelled add leaves no effect");
        fake::answer(ids::POTION_EFFECT, vec![]);
        assert!(e.add_mob_effect_by(spec(0, 100), why));
        // A listener that turns the override off keeps the weaker running effect.
        fake::answer_with(ids::POTION_EFFECT, 0, |p| {
            p.int(0);
        });
        assert!(!e.add_mob_effect_by(spec(1, 200), why));
        assert_eq!(e.mob_effects[0].amplifier, 0);
        let fired = fake::fired();
        assert_eq!(fired.len(), 3);
        let mut r = fake::read(&fired[2].1);
        r.int();
        r.str();
        r.double();
        r.double();
        r.double();
        assert_eq!(r.str().as_deref(), Some("CHANGED"));
        assert_eq!(r.str().as_deref(), Some("POTION_SPLASH"));
        assert_eq!(r.int(), Some(12));
        // An expiry a listener cancels keeps the effect.
        fake::answer(ids::POTION_EFFECT, vec![CANCELLED]);
        e.mob_effects[0].duration = 0;
        assert!(!e.expire_mob_effects());
        assert_eq!(e.mob_effects.len(), 1);
        fake::answer(ids::POTION_EFFECT, vec![]);
        assert!(e.expire_mob_effects());
        assert!(e.mob_effects.is_empty());
        fake::fired();
        fake::clear_answers();
    }

    #[test]
    fn regain_amount_changes_and_combust_cancels() {
        fake::listen();
        let me = Who {
            id: 4,
            kind: "minecraft:zombie",
            pos: [0.0; 3],
        };
        fake::answer_with(ids::REGAIN_HEALTH, 0, |p| {
            p.double(3.5);
        });
        assert_eq!(
            regain_health(me, 1.0, regain::MAGIC_REGEN, false),
            Some(3.5)
        );
        fake::answer(ids::REGAIN_HEALTH, vec![CANCELLED]);
        assert_eq!(regain_health(me, 1.0, regain::MAGIC_REGEN, false), None);
        fake::answer(ids::COMBUST, vec![CANCELLED]);
        assert_eq!(combust(me, 8.0, Burner::Block([1, 2, 3])), None);
        fake::answer_with(ids::COMBUST, 0, |p| {
            p.double(2.0);
        });
        assert_eq!(combust(me, 8.0, Burner::Nothing), Some(2.0));
        let fired = fake::fired();
        let (_, burn) = fired.iter().find(|(k, _)| *k == ids::COMBUST).unwrap();
        let mut r = fake::read(burn);
        r.int();
        r.str();
        r.double();
        r.double();
        r.double();
        assert_eq!(r.double(), Some(8.0));
        assert_eq!(r.int(), Some(1), "a block set it on fire");
        assert_eq!((r.int(), r.int(), r.int()), (Some(1), Some(2), Some(3)));
        fake::clear_answers();
    }

    #[test]
    fn teleport_redirects_and_effects_cancel() {
        fake::listen();
        let me = Who {
            id: 4,
            kind: "minecraft:enderman",
            pos: [0.0; 3],
        };
        fake::answer_with(ids::ENTITY_TELEPORT, 2, |p| {
            p.double(9.0)
                .double(64.0)
                .double(9.0)
                .double(90.0)
                .double(0.0);
        });
        let to = teleport(me, [0.0; 5], [1.0, 2.0, 3.0, 0.0, 0.0]);
        assert_eq!(to, Some([9.0, 64.0, 9.0, 90.0, 0.0]));
        fake::answer(ids::ENTITY_TELEPORT, vec![]);
        assert_eq!(
            teleport(me, [0.0; 5], [1.0, 2.0, 3.0, 0.0, 0.0]),
            Some([1.0, 2.0, 3.0, 0.0, 0.0])
        );
        fake::answer(ids::POTION_EFFECT, vec![CANCELLED]);
        let speed = EffectFacts {
            effect: magnetite_data::registries::MOB_EFFECT
                .id("minecraft:speed")
                .unwrap() as i32,
            duration: 200,
            amplifier: 1,
            ambient: false,
            particles: true,
            icon: true,
        };
        let cause = EffectCause::of(cause::COMMAND);
        assert_eq!(
            potion_effect(me, action::ADDED, cause, None, Some(&speed), false),
            None
        );
        let fired = fake::fired();
        let (_, fx) = fired
            .iter()
            .find(|(k, _)| *k == ids::POTION_EFFECT)
            .unwrap();
        let mut r = fake::read(fx);
        r.int();
        r.str();
        r.double();
        r.double();
        r.double();
        assert_eq!(r.str().as_deref(), Some("ADDED"));
        assert_eq!(r.str().as_deref(), Some("COMMAND"));
        assert_eq!(r.int(), Some(-1));
        assert_eq!(r.int(), Some(0), "no old effect");
        assert_eq!(r.int(), Some(1));
        assert_eq!(r.str().as_deref(), Some("minecraft:speed"));
        assert_eq!((r.int(), r.int()), (Some(200), Some(1)));
        fake::clear_answers();
    }
}
