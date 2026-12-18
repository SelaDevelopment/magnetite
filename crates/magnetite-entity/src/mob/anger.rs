// The lasting anger of neutral mobs.

use crate::attributes::{ADD_VALUE, Modifier};
use crate::entity::{Effect, Entity, GameOp, Level, NearPlayer};
use crate::entity_events::reason;
use crate::item_nbt::{uuid_from_tag, uuid_tag};
use crate::math::{Aabb, Vec3};
use magnetite_data::entity_data::{bee, wolf};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::MetaValue;
use uuid::Uuid;

/// Extra speed of an angry adult.
const BOOST: f64 = 0.05;
const BOOST_ID: &str = "minecraft:attacking";
/// Blocks up and down a call for help reaches.
const ALERT_HEIGHT: f64 = 10.0;

/// Who a neutral mob is angry at and for how long.
#[derive(Debug, Clone)]
pub struct Anger {
    /// Game time the anger ends.
    pub end: i64,
    /// The one it is angry at.
    at: Option<Grudge>,
    // Ticks until the first angry sound.
    first_sound: i32,
    // Ticks until it calls its kind again.
    next_alert: i32,
    // It had a target at the last tick.
    had_target: bool,
    // Tick of the last hit by a player that universal anger answered.
    answered: u64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Grudge {
    uuid: Uuid,
    // Network id while it is known.
    id: Option<i32>,
    player: bool,
}

impl Default for Anger {
    fn default() -> Self {
        Self {
            end: -1,
            at: None,
            first_sound: 0,
            next_alert: 0,
            had_target: false,
            answered: 0,
        }
    }
}

impl Anger {
    /// True until the anger runs out.
    pub fn lasts(&self, now: i64) -> bool {
        self.end > 0 && self.end > now
    }
}

/// A fresh anger for the types that keep one.
pub(super) fn state_for(name: &str) -> Option<Box<Anger>> {
    matches!(
        name,
        "zombified_piglin" | "wolf" | "polar_bear" | "iron_golem" | "enderman" | "bee"
    )
    .then(Box::default)
}

impl<P> Entity<P> {
    /// The anger of a neutral mob.
    pub fn anger(&self) -> Option<&Anger> {
        self.mob()?.x.anger.as_deref()
    }

    fn anger_mut(&mut self) -> Option<&mut Anger> {
        self.mob_mut()?.x.anger.as_deref_mut()
    }

    /// Sets the game time the anger ends.
    pub fn set_anger_end(&mut self, end: i64) {
        let slot = match self.kind.name {
            "minecraft:wolf" => Some(wolf::DATA_ANGER_END_TIME.index),
            "minecraft:bee" => Some(bee::DATA_ANGER_END_TIME.index),
            _ => None,
        };
        if let Some(slot) = slot {
            self.meta.set(slot, MetaValue::Long(end));
        }
        if let Some(a) = self.anger_mut() {
            a.end = end;
        }
    }

    /// True while a neutral mob is angry.
    pub(crate) fn raging(&self, level: &impl Level) -> bool {
        self.anger().is_some_and(|a| a.lasts(level.game_time()))
    }

    /// True while a neutral mob shows its anger.
    pub(crate) fn angry_now(&self) -> bool {
        self.anger().is_some_and(|a| a.at.is_some())
    }

    /// True when a neutral mob goes for a player.
    pub fn rages_at(&self, player: i32, uuid: Uuid, universal: bool, now: i64) -> bool {
        self.anger().is_some_and(|a| match a.at {
            Some(g) => g.uuid == uuid || g.id == Some(player),
            None => universal && a.lasts(now),
        })
    }

    /// Ends the anger at everyone.
    pub fn stop_being_angry(&mut self) {
        let Some(m) = self.mob_mut() else {
            return;
        };
        m.x.target = None;
        m.last_hurt_by = None;
        m.last_damage = None;
        if let Some(a) = &mut m.x.anger {
            a.at = None;
        }
        self.set_anger_end(-1);
    }

    // Calms down during its own tick.
    fn calm_down(&mut self, level: &impl Level) {
        self.set_target(level, None, reason::FORGOT_TARGET);
        self.stop_being_angry();
    }

    /// Forgets the one it is angry at and starts over angry at every player.
    pub fn refresh_universal_anger(&mut self, now: i64) {
        self.stop_being_angry();
        self.renew_anger(now);
    }

    /// Forgets a player that died when the one it is angry at is that player.
    pub fn forgive(&mut self, player: Uuid) {
        self.bury_feud(player);
        if self
            .anger()
            .is_some_and(|a| a.at.is_some_and(|g| g.uuid == player))
        {
            self.stop_being_angry();
        }
    }

    // Twenty to thirty nine more seconds of anger.
    fn renew_anger(&mut self, now: i64) {
        let mut ticks = 400 + self.rng.next_int(381);
        if self.kind.name == "minecraft:zombified_piglin" {
            let at = self.anger().and_then(|a| a.at).and_then(|g| g.id);
            let Some(left) = crate::mob_hooks::piglin_anger(self, at, ticks) else {
                if let Some(a) = self.anger_mut() {
                    a.at = None;
                }
                return;
            };
            ticks = left;
        }
        self.set_anger_end(now + i64::from(ticks));
    }

    /// One tick of the anger after the goals ran.
    pub(super) fn anger_tick(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        if self.anger().is_none() {
            return;
        }
        if self.m().x.name != "zombified_piglin" {
            self.keep_anger(level);
            return;
        }
        self.note_new_target();
        let raging = self.raging(level);
        self.anger_speed(raging);
        if raging {
            self.first_anger_sound(fx);
        }
        self.keep_anger(level);
        self.call_kind(level, fx);
    }

    // A target after none sets the first sound and the first call.
    fn note_new_target(&mut self) {
        let has = self.m().x.target.is_some();
        let had = self.anger_mut().is_some_and(|a| {
            let had = a.had_target;
            a.had_target = has;
            had
        });
        if has && !had {
            let (sound, alert) = (self.rng.next_int(21), 80 + self.rng.next_int(41));
            if let Some(a) = self.anger_mut() {
                a.first_sound = sound;
                a.next_alert = alert;
            }
        }
    }

    fn anger_speed(&mut self, on: bool) {
        let boosted = self
            .mob_attribute("movement_speed")
            .is_some_and(|(a, _)| a.modifiers.iter().any(|m| m.id == BOOST_ID));
        if on && !boosted && !self.is_young() {
            let boost = Modifier {
                id: BOOST_ID.into(),
                amount: BOOST,
                op: ADD_VALUE,
            };
            self.add_mob_modifier("movement_speed", boost);
        } else if !on && boosted {
            self.remove_mob_modifier("movement_speed", BOOST_ID);
        }
    }

    fn first_anger_sound(&mut self, fx: &mut Vec<Effect>) {
        let due = self.anger_mut().is_some_and(|a| {
            let due = a.first_sound == 1;
            a.first_sound = (a.first_sound - 1).max(0);
            due
        });
        if due {
            let pitch = self.voice_pitch() * 1.8;
            self.play_sound("minecraft:entity.zombified_piglin.angry", 2.0, pitch, fx);
        }
    }

    // Takes up a new target.
    fn keep_anger(&mut self, level: &impl Level) {
        let now = level.game_time();
        let stays = self.m().x.name != "bee";
        let before = self.anger().and_then(|a| a.at);
        let target = self.m().x.target;
        let live = target
            .and_then(|t| level.player(t).or_else(|| level.living(t)))
            .filter(|t| t.attackable);
        if let (Some(t), None, Some(g)) = (target, live, before)
            && g.id == Some(t)
            && !g.player
        {
            self.calm_down(level);
            return;
        }
        if let Some(t) = live {
            let fresh = before.is_none_or(|g| g.id != Some(t.id));
            if fresh
                && let Some(uuid) = level.uuid_of(t.id)
                && let Some(a) = self.anger_mut()
            {
                a.at = Some(Grudge {
                    uuid,
                    id: Some(t.id),
                    player: level.player(t.id).is_some(),
                });
            }
            // Bees stay angry only for the first stretch.
            if fresh || stays {
                self.renew_anger(now);
            }
        }
        let Some(g) = before else {
            return;
        };
        let peaceful = level.difficulty() == 0;
        let on_player = live.is_some_and(|t| level.player(t.id).is_some());
        if !self.raging(level) && (!on_player || peaceful || !stays) {
            self.calm_down(level);
        }
        let at = g.id.filter(|_| g.player).and_then(|id| level.player(id));
        if at.is_some_and(|p| !p.attackable || peaceful) {
            self.calm_down(level);
        }
    }

    // Every few seconds the kind around takes on a target in sight.
    fn call_kind(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let Some(id) = self.m().x.target else {
            return;
        };
        if let Some(a) = self.anger_mut()
            && a.next_alert > 0
        {
            a.next_alert -= 1;
            return;
        }
        let next = 80 + self.rng.next_int(41);
        if let Some(a) = self.anger_mut() {
            a.next_alert = next;
        }
        let target = level.player(id).or_else(|| level.living(id));
        if target.is_some_and(|t| super::targets::sees(self, level, &t)) {
            super::targets::alert_others(self, level, id, fx);
        }
    }

    /// The player in sight the anger goal goes for.
    pub(super) fn anger_prey(&mut self, level: &impl Level) -> Option<i32> {
        if level.difficulty() == 0 || self.has_stung() {
            return None;
        }
        let a = self.anger()?;
        let range = self.mob()?.follow_range;
        let found: Option<NearPlayer> = match a.at {
            Some(g) if g.player => {
                // A player that came back has a new id.
                let id =
                    g.id.filter(|&id| level.player(id).is_some())
                        .or_else(|| level.find_uuid(self.pos, g.uuid))?;
                if let Some(a) = self.anger_mut()
                    && let Some(g) = &mut a.at
                {
                    g.id = Some(id);
                }
                let seen = (range * level.visibility(id, self.kind.id)).max(2.0);
                level
                    .player(id)
                    .filter(|p| p.attackable && p.pos.distance_sqr(self.pos) <= seen * seen)
            }
            None if a.lasts(level.game_time()) && level.universal_anger() => {
                level.nearest_attackable(self.pos, range)
            }
            _ => None,
        };
        let p = found?;
        super::targets::sees(self, level, &p).then_some(p.id)
    }

    /// True when a player hit it since universal anger last answered.
    pub(super) fn owes_universal_anger(&mut self, level: &impl Level) -> bool {
        if !level.universal_anger() {
            return false;
        }
        let Some((by, at)) = self.m().last_hurt_by else {
            return false;
        };
        self.anger().is_some_and(|a| at > a.answered) && level.player(by).is_some()
    }

    /// Turns the anger of it and maybe its kind on every player.
    fn spread_universal_anger(&mut self, level: &impl Level, kin: bool, fx: &mut Vec<Effect>) {
        let at = self.m().last_hurt_by.map_or(0, |h| h.1);
        if let Some(a) = self.anger_mut() {
            a.answered = at;
        }
        self.refresh_universal_anger(level.game_time());
        if !kin {
            return;
        }
        for mob in self.kind_around(level) {
            fx.push(Effect::Game(GameOp::UniversalAnger { mob }));
        }
    }

    /// Mobs of the same type a call for help reaches.
    fn kind_around(&self, level: &impl Level) -> Vec<i32> {
        let within = self.mob().map_or(0.0, |m| m.follow_range);
        let cube = Aabb::new(self.pos, self.pos + Vec3::new(1.0, 1.0, 1.0));
        let mut near = Vec::new();
        level.entities_near(&cube.inflate(within, ALERT_HEIGHT, within), &mut near);
        near.iter()
            .filter(|n| n.id != self.id && n.alive && n.kind == self.kind.id)
            .map(|n| n.id)
            .collect()
    }

    /// Writes the anger end and who it is at.
    pub(super) fn save_anger(&self, tag: &mut Compound) {
        let Some(a) = self.anger() else {
            return;
        };
        tag.insert("anger_end_time".into(), Tag::Long(a.end));
        if let Some(g) = a.at {
            tag.insert("angry_at".into(), uuid_tag(&g.uuid));
        }
    }

    /// Reads the saved anger.
    pub(super) fn load_anger(&mut self, tag: &Compound) {
        let at = tag.get("angry_at").and_then(uuid_from_tag);
        let end = tag.get("anger_end_time").and_then(Tag::as_i64);
        if self.anger().is_none() {
            return;
        }
        self.set_anger_end(end.unwrap_or(-1));
        if let Some(a) = self.anger_mut() {
            a.at = at.map(|uuid| Grudge {
                uuid,
                id: None,
                player: true,
            });
        }
    }
}

/// Goals of the anger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AngerGoal {
    /// Goes for the player it is angry at.
    Hunt {
        /// Checks without sight of the target.
        unseen: i32,
        /// The player the last search found.
        found: Option<i32>,
    },
    /// Turns on every player under the universal anger rule.
    Universal {
        /// Its kind around turns with it.
        kin: bool,
    },
}

impl AngerGoal {
    /// The goal that goes for the player it is angry at.
    pub(crate) fn hunt() -> Self {
        AngerGoal::Hunt {
            unseen: 0,
            found: None,
        }
    }

    /// The Paper VanillaGoal key name of the goal.
    pub(crate) fn paper_key(self, mob: &str) -> &'static str {
        match self {
            AngerGoal::Hunt { .. } if mob == "bee" => "bee_become_angry",
            AngerGoal::Hunt { .. } => "nearest_attackable",
            AngerGoal::Universal { .. } => "reset_universal_anger",
        }
    }

    /// True when plugins get to see it. Endermen look for players with another goal.
    pub(crate) fn shown(self, mob: &str) -> bool {
        matches!(self, AngerGoal::Hunt { .. }) && mob != "enderman"
    }

    /// The class name for the goal selector debug value.
    pub(crate) fn debug_name(self) -> &'static str {
        match self {
            AngerGoal::Hunt { .. } => "NearestAttackableTargetGoal",
            AngerGoal::Universal { .. } => "ResetUniversalAngerTargetGoal",
        }
    }

    /// True when the goal may start.
    pub(crate) fn can_use<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        match self {
            AngerGoal::Hunt { found, .. } => {
                if e.rng.next_int(5) != 0 {
                    return false;
                }
                *found = e.anger_prey(level);
                found.is_some()
            }
            AngerGoal::Universal { .. } => e.owes_universal_anger(level),
        }
    }

    /// True when the goal keeps running.
    pub(crate) fn can_continue<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        match self {
            AngerGoal::Hunt { unseen, .. } => {
                super::targets::keeps_target(e, level, Some(unseen), 60)
            }
            AngerGoal::Universal { .. } => e.owes_universal_anger(level),
        }
    }

    /// Starts the goal.
    pub(crate) fn start<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        match self {
            AngerGoal::Hunt { unseen, found } => {
                *unseen = 0;
                e.set_target(level, *found, reason::CLOSEST_PLAYER);
            }
            AngerGoal::Universal { kin } => e.spread_universal_anger(level, *kin, fx),
        }
    }

    /// Stops the goal.
    pub(crate) fn stop<P>(&mut self, e: &mut Entity<P>, level: &impl Level) {
        if let AngerGoal::Hunt { found, .. } = self {
            *found = None;
            e.set_target(level, None, reason::FORGOT_TARGET);
        }
    }
}

#[cfg(test)]
#[path = "anger_tests.rs"]
mod tests;
