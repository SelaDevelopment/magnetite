// Grudges, hunts and parties of piglins and hoglins.

use super::control::in_block_tag;
use super::feud_home::Doors;
use super::feud_ride::Pony;
use super::targets::{living, may_fight, sees};
use crate::entity::{Effect, Entity, GameOp, Level, kind_name};
use crate::entity_events::reason;
use crate::math::{Rng, Vec3};
use magnetite_data::entity_data::piglin;
use magnetite_nbt::Tag;
use magnetite_protocol::types::MetaValue;
use uuid::Uuid;

/// Ticks a piglin stays angry at somebody.
const ANGER: i32 = 600;
/// Ticks a hoglin goes for the one that hurt it or its herd.
const CHARGE: i32 = 200;
/// Ticks piglins celebrate.
const PARTY: i32 = 300;
/// Chance to dance after a hunt.
const DANCE: f32 = 0.1;
/// Ticks a hoglin near warped fungus attacks nobody.
const PEACE: i32 = 200;
/// Ticks a young piglin runs from the one that hit it.
const YOUNG_FEAR: i32 = 100;
/// How far they notice others.
const SIGHT: f64 = 16.0;
/// Ticks between two looks around.
const LOOK_EVERY: u64 = 20;
/// Blocks to the side where they notice what they hate.
pub(super) const SMELL: i32 = 8;
/// Blocks up and down where they notice what they hate.
const SMELL_HEIGHT: i32 = 4;
/// Distance to zombified kin piglins fear.
const DREAD: f64 = 6.0;
/// How much further another enemy may be than the current one.
const DETOUR: f64 = 16.0;

pub(super) const PIGLIN: &str = "minecraft:piglin";
pub(super) const BRUTE: &str = "minecraft:piglin_brute";
pub(super) const HOGLIN: &str = "minecraft:hoglin";
const PLAYER: &str = "minecraft:player";

/// News a piglin or hoglin hears from the others.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Call {
    /// Everyone goes for an entity.
    Attack(i32),
    /// Everyone goes for the player they see.
    AttackPlayers,
    /// Everyone runs from an entity.
    Retreat(i32),
    /// A hunt for a hoglin begins.
    Hunt(i32),
    /// Nobody hunts for a while.
    Rest,
    /// A player took something piglins guard.
    Robbed {
        /// The player.
        player: i32,
        /// Only piglins that see the player mind.
        seen: bool,
    },
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Grudge {
    /// The enemy.
    pub(super) id: i32,
    /// Its unique id.
    pub(super) uuid: Option<Uuid>,
    /// Ticks left.
    pub(super) left: i32,
}

/// Somebody the mob runs from.
#[derive(Debug, Clone, Copy)]
pub(super) struct Scare {
    id: i32,
    /// Where it was last.
    pub(super) at: Vec3,
    left: i32,
}

/// What one look around showed.
#[derive(Debug, Clone, Default)]
pub(super) struct Seen {
    /// The nearest block it hates.
    pub(super) repellent: Option<Vec3>,
    zombified: Option<i32>,
    nemesis: Option<i32>,
    // The nearest grown hoglin.
    prey: Option<i32>,
    /// The nearest young hoglin.
    pub(super) pony: Option<i32>,
    // The nearest player it may attack.
    player: Option<i32>,
    // The nearest player without gold it may attack.
    bare: Option<i32>,
    /// The nearest player that holds something piglins love.
    pub(super) tempter: Option<i32>,
    /// Grown piglins in sight.
    pub(super) piglins: Vec<i32>,
    brutes: Vec<i32>,
    /// Grown hoglins in sight.
    pub(super) hoglins: Vec<i32>,
    // Grown piglins and brutes around even out of sight.
    kin: Vec<i32>,
}

/// What a piglin or hoglin holds against others.
#[derive(Debug, Clone, Default)]
pub struct Feud {
    /// The enemy it resents.
    pub(super) angry: Option<Grudge>,
    /// Ticks it is angry at every player.
    pub(super) every_player: i32,
    /// Ticks without hunting.
    pub(super) rests: i32,
    /// The world and block where a brute lives.
    pub(super) home: Option<(u8, [i32; 3])>,
    /// Doors it opened.
    pub(super) doors: Doors,
    /// What a young piglin rides.
    pub(super) pony: Pony,
    /// Whom it runs from.
    pub(super) scare: Option<Scare>,
    /// Where it celebrates and for how long.
    pub(super) party: Option<(Vec3, i32)>,
    /// It dances at the party.
    pub(super) dances: bool,
    /// Ticks a hoglin keeps the peace.
    pub(super) peace: i32,
    // Attacker of a hit it has not answered yet.
    struck: Option<i32>,
    calls: Vec<Call>,
    /// What it saw last.
    pub(super) seen: Seen,
}

impl Feud {
    fn count_down(&mut self) {
        for t in [&mut self.every_player, &mut self.rests, &mut self.peace] {
            *t = (*t - 1).max(0);
        }
        if let Some(g) = &mut self.angry {
            g.left -= 1;
        }
        if let Some(s) = &mut self.scare {
            s.left -= 1;
        }
        if let Some(p) = &mut self.party {
            p.1 -= 1;
        }
        self.angry = self.angry.filter(|g| g.left > 0);
        self.scare = self.scare.filter(|s| s.left > 0);
        self.party = self.party.filter(|p| p.1 > 0);
        self.dances &= self.party.is_some();
    }
}

/// The state of the types that have feuds.
pub(super) fn state_for(name: &str) -> Option<Box<Feud>> {
    matches!(name, "piglin" | "piglin_brute" | "hoglin").then(Box::default)
}

/// A random number between two others.
pub(super) fn between(rng: &mut Rng, lo: i32, hi: i32) -> i32 {
    lo + rng.next_int(hi - lo + 1)
}

// The type name of an entity.
fn type_of(level: &impl Level, id: i32) -> &'static str {
    level.kind_of(id).map_or("", kind_name)
}

impl<P> Entity<P> {
    /// The feuds of a piglin or hoglin.
    pub(super) fn feud(&self) -> Option<&Feud> {
        self.mob()?.x.feud.as_deref()
    }

    pub(super) fn feud_mut(&mut self) -> Option<&mut Feud> {
        self.mob_mut()?.x.feud.as_deref_mut()
    }

    /// Takes a break of half a minute to two minutes before the next hunt.
    pub fn rest_from_hunting(&mut self) {
        let rest = between(&mut self.rng, 600, 2400);
        if let Some(f) = self.feud_mut() {
            f.rests = rest;
        }
    }

    /// True while a piglin takes a break from hunting.
    pub fn rests_from_hunting(&self) -> bool {
        self.feud().is_some_and(|f| f.rests > 0)
    }

    // Plugins and map makers may forbid the hunt.
    fn forbidden(&self, key: &str) -> bool {
        matches!(self.kept(key), Some(Tag::Byte(b)) if *b != 0)
    }

    fn hunts(&self) -> bool {
        self.kind.name == PIGLIN && !self.forbidden("CannotHunt")
    }

    /// True for a hoglin piglins may hunt.
    pub fn huntable(&self) -> bool {
        self.kind.name == HOGLIN && !self.is_young() && !self.forbidden("CannotBeHunted")
    }

    /// The grown piglins a hunter sees.
    pub fn hunting_party(&self) -> Vec<i32> {
        self.feud().map_or_else(Vec::new, |f| {
            let seen = f.seen.piglins.iter().chain(&f.seen.brutes);
            seen.copied().collect()
        })
    }

    /// The mob hears a call at its next tick.
    pub fn hear(&mut self, call: Call) {
        if let Some(f) = self.feud_mut() {
            f.calls.push(call);
        }
    }

    /// Remembers who hit the mob until its next tick.
    pub(super) fn feud_struck(&mut self, by: Option<i32>) {
        if let Some(f) = self.feud_mut()
            && by.is_some()
        {
            f.struck = by;
        }
    }

    /// Forgets the grudge against a player that died.
    pub(super) fn bury_feud(&mut self, player: Uuid) {
        if let Some(f) = self.feud_mut()
            && f.angry.is_some_and(|g| g.uuid == Some(player))
        {
            f.angry = None;
        }
    }

    /// True while something scares the mob.
    pub(super) fn scared(&self) -> bool {
        self.feud().is_some_and(|f| f.scare.is_some())
    }

    /// True while a piglin celebrates.
    pub(super) fn parties(&self) -> bool {
        self.feud().is_some_and(|f| f.party.is_some())
    }

    /// True while the mob holds a grudge.
    pub(super) fn resents(&self) -> bool {
        self.feud().is_some_and(|f| f.angry.is_some())
    }

    /// The sound of what a piglin or hoglin is busy with.
    pub(super) fn feud_voice(&self) -> Option<&'static str> {
        let f = self.feud()?;
        let hoglin = self.kind.name == HOGLIN;
        if let Some(s) = f.scare
            && (hoglin || s.at.distance_sqr(self.pos) < 144.0)
        {
            return Some("retreat");
        }
        if f.party.is_some() {
            Some("celebrate")
        } else if f.seen.tempter.is_some() && !hoglin {
            Some("jealous")
        } else {
            f.seen.repellent.map(|_| "retreat")
        }
    }

    /// True while nothing keeps the mob busy.
    pub(super) fn at_ease(&self) -> bool {
        let calm = self
            .feud()
            .is_some_and(|f| f.scare.is_none() && f.party.is_none());
        calm && self.mob().is_some_and(|m| m.x.target.is_none()) && !self.admiring()
    }

    /// One tick of the feuds before the goals run.
    pub(super) fn feud_tick(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let Some(f) = self.feud_mut() else {
            return;
        };
        f.count_down();
        self.settle_down();
        let Some(f) = self.feud_mut() else {
            return;
        };
        let struck = f.struck.take();
        let calls = std::mem::take(&mut f.calls);
        let looks = (level.tick() + self.id as u64).is_multiple_of(LOOK_EVERY);
        if looks {
            self.recall_enemy(level);
            let seen = self.size_up_all(level);
            if let Some(f) = self.feud_mut() {
                f.seen = seen;
            }
        }
        self.note_death(level);
        if let Some(by) = struck {
            self.answer_blow(by, level, fx);
        }
        for call in calls {
            self.answer_call(call, level);
        }
        match self.kind.name {
            HOGLIN => self.hoglin_fears(level),
            PIGLIN => self.piglin_fears(level),
            _ => {}
        }
        if looks {
            self.start_hunt(fx);
        }
        self.show_dance();
        self.feud_doors(level, fx);
        self.feud_ride(struck.is_some(), level, fx);
    }

    fn size_up_all(&self, level: &impl Level) -> Seen {
        let area = self.bbox().inflate(SIGHT, SIGHT, SIGHT);
        let mut near = Vec::new();
        level.entities_near(&area, &mut near);
        near.retain(|n| n.id != self.id && n.alive && n.bbox().intersects(&area));
        near.sort_by(|a, b| {
            let far = |p: Vec3| p.distance_sqr(self.pos);
            far(a.pos).total_cmp(&far(b.pos))
        });
        let mut seen = Seen {
            repellent: self.repellent(level),
            ..Seen::default()
        };
        for n in near {
            let kind = kind_name(n.kind);
            if matches!(kind, PIGLIN | BRUTE) && n.adult {
                seen.kin.push(n.id);
            }
            let matters = matches!(
                kind,
                PIGLIN
                    | BRUTE
                    | HOGLIN
                    | "minecraft:zombified_piglin"
                    | "minecraft:zoglin"
                    | "minecraft:wither_skeleton"
                    | "minecraft:wither"
            );
            if !n.is_player && !matters || !self.notices(level, n.id) {
                continue;
            }
            match kind {
                PIGLIN if n.adult => seen.piglins.push(n.id),
                BRUTE => seen.brutes.push(n.id),
                HOGLIN if n.adult => {
                    seen.hoglins.push(n.id);
                    seen.prey = seen.prey.or(Some(n.id));
                }
                HOGLIN => seen.pony = seen.pony.or(Some(n.id)),
                "minecraft:zombified_piglin" | "minecraft:zoglin" => {
                    seen.zombified = seen.zombified.or(Some(n.id));
                }
                "minecraft:wither_skeleton" | "minecraft:wither" => {
                    seen.nemesis = seen.nemesis.or(Some(n.id));
                }
                _ if n.is_player => self.size_up(level, n.id, &mut seen),
                _ => {}
            }
        }
        seen
    }

    // What a player in sight means to the mob.
    fn size_up(&self, level: &impl Level, player: i32, seen: &mut Seen) {
        if may_fight(self, level, player) {
            seen.player = seen.player.or(Some(player));
            if !level.wears_gold(player) {
                seen.bare = seen.bare.or(Some(player));
            }
        }
        let loved = |item: i32| super::sulfur::item_in_tag("piglin_loved", item);
        if seen.tempter.is_none() && !level.spectator(player) && level.holds(player, &loved) {
            seen.tempter = Some(player);
        }
    }

    // True for a living entity in sight that does not hide too well.
    fn notices(&self, level: &impl Level, id: i32) -> bool {
        let Some(t) = living(level, id) else {
            return false;
        };
        let range = (SIGHT * level.visibility(id, self.kind.id)).max(2.0);
        t.pos.distance_sqr(self.pos) <= range * range && sees(self, level, &t)
    }

    // The nearest block the mob keeps away from.
    fn repellent(&self, level: &impl Level) -> Option<Vec3> {
        let tag = match self.kind.name {
            PIGLIN => "minecraft:piglin_repellents",
            HOGLIN => "minecraft:hoglin_repellents",
            _ => return None,
        };
        let here = crate::gameevent::containing(self.pos.to_array());
        let mut best: Option<(i32, [i32; 3])> = None;
        // Equal blocks next to each other need one check.
        let mut last = (0, false);
        for x in -SMELL..=SMELL {
            for z in -SMELL..=SMELL {
                for y in -SMELL_HEIGHT..=SMELL_HEIGHT {
                    let far = x.abs() + y.abs() + z.abs();
                    if best.is_some_and(|(b, _)| b <= far) {
                        continue;
                    }
                    let at = [here[0] + x, here[1] + y, here[2] + z];
                    let state = level.block(at[0], at[1], at[2]);
                    if state != last.0 {
                        last = (state, repels(state, tag));
                    }
                    if last.1 {
                        best = Some((far, at));
                    }
                }
            }
        }
        best.map(|(_, at)| super::random_pos::bottom_center(at))
    }

    // Piglins celebrate where their target fell.
    fn note_death(&mut self, level: &impl Level) {
        let dead = |id: i32| level.health_of(id).is_some_and(|h| h <= 0.0);
        let target = self.m().x.target.filter(|t| dead(*t));
        let grudge = self.feud().and_then(|f| f.angry).filter(|g| dead(g.id));
        // A grudge against a dead player ends with the game rule.
        if let Some(g) = grudge
            && type_of(level, g.id) != PLAYER
            && let Some(f) = self.feud_mut()
        {
            f.angry = None;
        }
        let Some(target) = target.filter(|_| self.kind.name == PIGLIN) else {
            return;
        };
        let Some((at, kind)) = level.place_of(target) else {
            return;
        };
        // A whole group decides alike.
        let luck = Rng::new(level.game_time() as u64).next_float();
        let dances = kind_name(kind) == HOGLIN && luck < DANCE;
        if let Some(f) = self.feud_mut()
            && f.party.is_none()
        {
            let spot = Vec3::new(at.x.floor(), at.y.floor(), at.z.floor());
            f.party = Some((spot, PARTY));
            f.dances = dances;
        }
    }

    // True when the other side is stronger.
    fn outnumbered(&self) -> bool {
        self.feud().is_some_and(|f| {
            let (piglins, hoglins) = (f.seen.piglins.len(), f.seen.hoglins.len());
            if self.kind.name == HOGLIN {
                piglins > hoglins + 1
            } else {
                hoglins > piglins + f.seen.brutes.len() + 1
            }
        })
    }

    // What the mob does about a hit.
    fn answer_blow(&mut self, by: i32, level: &impl Level, fx: &mut Vec<Effect>) {
        if living(level, by).is_none() {
            return;
        }
        let kind = type_of(level, by);
        match self.kind.name {
            PIGLIN if kind != PIGLIN => self.piglin_hit(by, kind, level, fx),
            BRUTE if !matches!(kind, PIGLIN | BRUTE) => self.strike_back(by, level, fx),
            HOGLIN => self.hoglin_hit(by, kind, level, fx),
            _ => {}
        }
    }

    fn piglin_hit(&mut self, by: i32, kind: &str, level: &impl Level, fx: &mut Vec<Effect>) {
        let young = self.is_young();
        let Some(f) = self.feud_mut() else {
            return;
        };
        f.party = None;
        f.dances = false;
        f.scare = f.scare.filter(|s| type_of(level, s.id) == kind);
        if young {
            self.fear(level, by, YOUNG_FEAR);
            if may_fight(self, level, by) {
                self.call_kin(Call::Attack(by), fx);
            }
        } else if kind == HOGLIN && self.outnumbered() {
            self.run_from(by, level);
            self.call_sight(Call::Retreat(by), fx);
        } else {
            self.strike_back(by, level, fx);
        }
    }

    // Piglins turn on an attacker together.
    fn strike_back(&mut self, by: i32, level: &impl Level, fx: &mut Vec<Effect>) {
        let flees = self.scared() && self.m().x.target.is_none();
        if flees || !may_fight(self, level, by) || self.much_further(by, level) {
            return;
        }
        if level.player(by).is_some() && level.universal_anger() {
            self.resent_players(by, level);
            self.call_kin(Call::AttackPlayers, fx);
        } else {
            self.resent(by, level);
            self.call_kin(Call::Attack(by), fx);
        }
    }

    fn hoglin_hit(&mut self, by: i32, kind: &str, level: &impl Level, fx: &mut Vec<Effect>) {
        if let Some(f) = self.feud_mut() {
            f.peace = 0;
        }
        if self.is_young() {
            self.run_from_nearest(by, level);
            return;
        }
        let flees = self.scared() && self.m().x.target.is_none();
        let spared = flees && kind == PIGLIN || kind == HOGLIN;
        if spared
            || self.much_further(by, level)
            || !may_fight(self, level, by)
            || !self.notices(level, by)
        {
            return;
        }
        self.resent(by, level);
        self.call_sight(Call::Attack(by), fx);
    }

    /// A grown hoglin hits somebody.
    pub(super) fn hoglin_bites(&mut self, target: i32, level: &impl Level, fx: &mut Vec<Effect>) {
        if self.kind.name != HOGLIN || self.is_young() {
            return;
        }
        if type_of(level, target) == PIGLIN && self.outnumbered() {
            self.run_from(target, level);
            self.call_sight(Call::Retreat(target), fx);
        } else {
            self.call_sight(Call::Attack(target), fx);
        }
    }

    // True when the current enemy is much closer than another one.
    fn much_further(&self, other: i32, level: &impl Level) -> bool {
        let far = |id: i32| living(level, id).map(|t| t.pos.distance_sqr(self.pos));
        let current = self.mob().and_then(|m| m.x.target).and_then(far);
        match (current, far(other)) {
            (Some(current), Some(other)) => other > current + DETOUR,
            _ => false,
        }
    }

    fn answer_call(&mut self, call: Call, level: &impl Level) {
        match call {
            Call::Attack(target) => self.join_attack(target, level),
            Call::AttackPlayers => {
                if let Some(p) = self.feud().and_then(|f| f.seen.player) {
                    self.resent(p, level);
                }
            }
            Call::Retreat(from) => self.run_from_nearest(from, level),
            Call::Hunt(prey) => {
                self.resent(prey, level);
                self.rest_from_hunting();
            }
            Call::Rest => self.rest_from_hunting(),
            Call::Robbed { player, seen } => {
                let known = living(level, player).is_some_and(|p| sees(self, level, &p));
                if !self.at_ease() || seen && !known {
                    return;
                }
                if level.universal_anger() {
                    self.resent_players(player, level);
                } else {
                    self.resent(player, level);
                }
            }
        }
    }

    // Goes for the target of another one when it is the nearer one.
    fn join_attack(&mut self, target: i32, level: &impl Level) {
        let hoglin = self.kind.name == HOGLIN;
        let peaceful = self.feud().is_some_and(|f| f.peace > 0);
        if type_of(level, target) == HOGLIN && !self.hunts() || peaceful {
            return;
        }
        let current = if hoglin {
            self.m().x.target
        } else {
            self.feud().and_then(|f| f.angry).map(|g| g.id)
        };
        let nearest = self.nearer(current, target, level);
        if hoglin || current != Some(nearest) {
            self.resent(nearest, level);
        }
    }

    // The nearer one of two entities.
    fn nearer(&self, current: Option<i32>, other: i32, level: &impl Level) -> i32 {
        let far = |id: i32| living(level, id).map(|t| t.pos.distance_sqr(self.pos));
        match current {
            Some(c) if far(c).is_some_and(|c| far(other).is_none_or(|o| c < o)) => c,
            _ => other,
        }
    }

    // Holds a grudge against somebody it could fight.
    fn resent(&mut self, target: i32, level: &impl Level) {
        if !may_fight(self, level, target) {
            return;
        }
        let hoglin = self.kind.name == HOGLIN;
        let every = level.player(target).is_some() && level.universal_anger() && !hoglin;
        if let Some(f) = self.feud_mut() {
            f.angry = Some(Grudge {
                id: target,
                uuid: level.uuid_of(target),
                left: if hoglin { CHARGE } else { ANGER },
            });
            if every {
                f.every_player = ANGER;
            }
        }
        if type_of(level, target) == HOGLIN && self.hunts() {
            self.rest_from_hunting();
        }
    }

    // Turns on the nearest player in sight or on the given one.
    fn resent_players(&mut self, otherwise: i32, level: &impl Level) {
        let seen = self.feud().and_then(|f| f.seen.player);
        self.resent(seen.unwrap_or(otherwise), level);
    }

    fn run_from_nearest(&mut self, from: i32, level: &impl Level) {
        let scare = self.feud().and_then(|f| f.scare).map(|s| s.id);
        let target = self.m().x.target;
        let nearest = self.nearer(scare, from, level);
        let nearest = self.nearer(target, nearest, level);
        self.run_from(nearest, level);
    }

    // Gives the fight up and flees for five to twenty seconds.
    fn run_from(&mut self, from: i32, level: &impl Level) {
        self.let_enemy_go(level);
        self.m().nav.stop();
        let ticks = between(&mut self.rng, 100, 400);
        self.fear(level, from, ticks);
        if self.kind.name == PIGLIN {
            self.rest_from_hunting();
        }
    }

    fn fear(&mut self, level: &impl Level, id: i32, left: i32) {
        let at = living(level, id).map_or(self.pos, |t| t.pos);
        if let Some(f) = self.feud_mut() {
            f.scare = Some(Scare { id, at, left });
        }
    }

    fn let_enemy_go(&mut self, level: &impl Level) {
        if let Some(f) = self.feud_mut() {
            f.angry = None;
        }
        if self.m().x.target.is_some() {
            self.set_target(level, None, reason::FORGOT_TARGET);
        }
    }

    // Keeps track of where the threat is.
    fn watch_scare(&mut self, level: &impl Level) -> Option<i32> {
        let s = self.feud()?.scare?;
        let at = living(level, s.id).map_or(s.at, |t| t.pos);
        self.feud_mut()?.scare = Some(Scare { at, ..s });
        Some(s.id)
    }

    // A zombified mob that is too close.
    fn dreads(&self, level: &impl Level) -> Option<i32> {
        let id = self.feud()?.seen.zombified?;
        let at = living(level, id)?.pos;
        (at.distance_sqr(self.pos) < DREAD * DREAD).then_some(id)
    }

    fn piglin_fears(&mut self, level: &impl Level) {
        if let Some(id) = self.watch_scare(level) {
            let over = match type_of(level, id) {
                HOGLIN => !self.outnumbered(),
                "minecraft:zombified_piglin" | "minecraft:zoglin" => {
                    self.feud().and_then(|f| f.seen.zombified) != Some(id)
                }
                _ => false,
            };
            if !over {
                return;
            }
            if let Some(f) = self.feud_mut() {
                f.scare = None;
            }
        }
        let nemesis = self.feud().and_then(|f| f.seen.nemesis);
        let feared = nemesis.filter(|_| self.is_young());
        if let Some(id) = feared.or_else(|| self.dreads(level)) {
            let ticks = between(&mut self.rng, 100, 140);
            self.fear(level, id, ticks);
        }
    }

    fn hoglin_fears(&mut self, level: &impl Level) {
        let upset = self
            .feud()
            .is_some_and(|f| f.seen.repellent.is_some() && f.peace == 0 && f.scare.is_none());
        if upset {
            if let Some(f) = self.feud_mut() {
                f.peace = PEACE;
            }
            self.let_enemy_go(level);
        }
        if self.watch_scare(level).is_some()
            && !self.is_young()
            && !self.outnumbered()
            && let Some(f) = self.feud_mut()
        {
            f.scare = None;
        }
    }

    // A rested piglin that sees a hoglin asks the others along.
    fn start_hunt(&self, fx: &mut Vec<Effect>) {
        if self.is_young() || !self.hunts() || !self.at_ease() {
            return;
        }
        let rested = self.feud().filter(|f| f.rests == 0 && f.angry.is_none());
        if let Some(hoglin) = rested.and_then(|f| f.seen.prey) {
            fx.push(Effect::Game(GameOp::HuntHoglin {
                piglin: self.id,
                hoglin,
            }));
        }
    }

    // Calls every grown piglin around.
    fn call_kin(&self, call: Call, fx: &mut Vec<Effect>) {
        if let Some(f) = self.feud() {
            send(&f.seen.kin, call, fx);
        }
    }

    // Calls its own type in sight.
    fn call_sight(&self, call: Call, fx: &mut Vec<Effect>) {
        if let Some(f) = self.feud() {
            let hoglin = self.kind.name == HOGLIN;
            let who = if hoglin {
                &f.seen.hoglins
            } else {
                &f.seen.piglins
            };
            send(who, call, fx);
        }
    }

    fn show_dance(&mut self) {
        if self.kind.name != PIGLIN {
            return;
        }
        let dances = self.feud().is_some_and(|f| f.dances);
        let slot = piglin::DATA_IS_DANCING.index;
        let shown = matches!(self.meta.get(slot), Some(MetaValue::Boolean(true)));
        if shown != dances {
            self.meta.set(slot, MetaValue::Boolean(dances));
        }
    }

    /// Whom the mob fights right now.
    pub(super) fn enemy(&self, level: &impl Level) -> Option<i32> {
        let f = self.feud()?;
        let fights = |id: &i32| may_fight(self, level, *id);
        let grudge = f.angry.map(|g| g.id).filter(fights);
        let player = f.seen.player.filter(fights);
        let nemesis = f.seen.nemesis.filter(fights);
        match self.kind.name {
            HOGLIN => {
                let x = &self.mob()?.x;
                if f.peace > 0 || x.love > 0 {
                    return None;
                }
                // It stays with the one it goes for.
                grudge.or(x.target.filter(fights)).or(player)
            }
            BRUTE => grudge.or(player).or(nemesis),
            _ => {
                if self.dreads(level).is_some() {
                    return None;
                }
                let every = player.filter(|_| f.every_player > 0);
                let bare = f.seen.bare.filter(|p| !level.wears_gold(*p));
                grudge.or(every).or(nemesis).or(bare.filter(fights))
            }
        }
    }
}

/// A player broke a vehicle with a chest.
pub(crate) fn chest_broke(src: &crate::entity::DamageSource, fx: &mut Vec<Effect>) {
    if let Some(player) = src.direct_entity().filter(|_| !src.creative) {
        fx.push(Effect::Game(GameOp::Robbery { player, seen: true }));
    }
}

// Passes a call on to others.
fn send(to: &[i32], call: Call, fx: &mut Vec<Effect>) {
    let calls = to.iter().map(|&mob| GameOp::Feud { mob, call });
    fx.extend(calls.map(Effect::Game));
}

// A soul campfire only repels while it burns.
fn repels(state: u32, tag: &str) -> bool {
    let name = magnetite_data::blocks::block_of_state(state).map_or("", |b| b.name);
    let lit = || crate::ext::prop(state, "lit") == Some("true");
    in_block_tag(state, tag) && (name != "minecraft:soul_campfire" || lit())
}

#[cfg(test)]
#[path = "feud_tests.rs"]
mod tests;
