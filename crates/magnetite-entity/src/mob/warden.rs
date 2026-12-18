// The warden brain, its vibration listener, anger management, sniffing, digging and emerging.

use super::nav;
use crate::Gone;
use crate::entity::{DamageSource, Effect, Entity, Level, NearEntity, NearPlayer};
use crate::gameevent::{
    Emission, EventTag, VibrationInfo, Vibrations, containing, hears, occluded, valid_vibration,
};
use crate::math::{Aabb, Vec3, mth};
use crate::physics::BlockView;
use magnetite_data::entity_data::warden;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::MetaValue;
use uuid::Uuid;

#[path = "warden_api.rs"]
mod api;

const EMERGE_TICKS: i32 = 134;
const DIG_TICKS: i32 = 100;
const ROAR_TICKS: i32 = 84;
const SNIFF_TICKS: i32 = 84;
const BOOM_TICKS: i32 = 60;
const BOOM_SOUND_DELAY: i32 = 34;
const DIG_COOLDOWN: i32 = 1200;
const ANGRY: i32 = 80;
const AGITATED: i32 = 40;
const MAX_ANGER: i32 = 150;
const MELEE_REACH: f64 = 0.8284271247461903;

// Poses the warden uses.
const STANDING: i32 = 0;
const ROARING: i32 = 11;
const SNIFFING: i32 = 12;
const EMERGING: i32 = 13;
const DIGGING: i32 = 14;

/// One entity the warden is angry at.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Suspect {
    id: i32,
    uuid: Uuid,
    anger: i32,
    player: bool,
}

/// Anger per suspect.
#[derive(Debug, Clone, Default, PartialEq)]
struct Anger {
    suspects: Vec<Suspect>,
    saved: Vec<(Uuid, i32)>,
    highest: i32,
    conversion: i32,
}

impl Anger {
    fn sort(&mut self) {
        self.highest = self.suspects.iter().map(|s| s.anger).max().unwrap_or(0);
        self.suspects.sort_by(|a, b| {
            let (aa, ba) = (a.anger >= ANGRY, b.anger >= ANGRY);
            ba.cmp(&aa)
                .then(b.player.cmp(&a.player))
                .then(b.anger.cmp(&a.anger))
        });
    }

    fn increase(&mut self, id: i32, uuid: Uuid, player: bool, amount: i32) -> i32 {
        let anger = match self.suspects.iter_mut().find(|s| s.id == id) {
            Some(s) => {
                s.anger = (s.anger + amount).min(MAX_ANGER);
                s.anger
            }
            None => {
                let mut a = amount.min(MAX_ANGER);
                if let Some(i) = self.saved.iter().position(|(u, _)| *u == uuid) {
                    a += self.saved.remove(i).1;
                }
                self.suspects.push(Suspect {
                    id,
                    uuid,
                    anger: a,
                    player,
                });
                a
            }
        };
        self.sort();
        anger
    }

    // The anger at an entity right now.
    fn at(&self, id: i32) -> i32 {
        self.suspects
            .iter()
            .find(|s| s.id == id)
            .map_or(0, |s| s.anger)
    }

    fn clear(&mut self, id: i32) {
        self.suspects.retain(|s| s.id != id);
        self.sort();
    }

    fn of(&self, id: i32) -> i32 {
        self.suspects
            .iter()
            .find(|s| s.id == id)
            .map_or(0, |s| s.anger)
    }
}

/// State of a warden brain.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WardenBrain {
    anger: Anger,
    vibration_cooldown: i32,
    dig_cooldown: i32,
    sniff_cooldown: i32,
    touch_cooldown: i32,
    recent_projectile: i32,
    roar_sound_delay: i32,
    roar_sound_cooldown: i32,
    boom_cooldown: i32,
    boom_sound_delay: i32,
    boom_sound_cooldown: i32,
    attack_cooling: i32,
    emerging: i32,
    sniffing: bool,
    disturbance: Option<([i32; 3], i32)>,
    look: Option<([i32; 3], i32)>,
    roar_target: Option<i32>,
    attack_target: Option<i32>,
    nearest: Option<NearEntity>,
    walk: Option<(Vec3, f64, f64)>,
    hurt_by: Option<(i32, bool)>,
    idle_wait: i32,
    emerge_left: i32,
    dig_left: i32,
    roar_left: i32,
    sniff_left: i32,
    boom_left: i32,
    pose: i32,
}

impl WardenBrain {
    fn tick_memories(&mut self) {
        for m in [
            &mut self.vibration_cooldown,
            &mut self.dig_cooldown,
            &mut self.sniff_cooldown,
            &mut self.touch_cooldown,
            &mut self.recent_projectile,
            &mut self.roar_sound_delay,
            &mut self.roar_sound_cooldown,
            &mut self.boom_cooldown,
            &mut self.boom_sound_delay,
            &mut self.boom_sound_cooldown,
            &mut self.attack_cooling,
            &mut self.emerging,
        ] {
            if *m > 0 {
                *m -= 1;
            }
        }
        for m in [&mut self.disturbance, &mut self.look] {
            if let Some((_, t)) = m {
                *t -= 1;
                if *t <= 0 {
                    *m = None;
                }
            }
        }
    }

    fn set_dig_cooldown(&mut self) {
        if self.dig_cooldown > 0 {
            self.dig_cooldown = DIG_COOLDOWN + 1;
        }
    }
}

fn expiry(ticks: i32) -> i32 {
    ticks + 1
}

/// Anger level name of a value.
fn listening_sound(anger: i32) -> &'static str {
    if anger >= AGITATED {
        "minecraft:entity.warden.listening_angry"
    } else {
        "minecraft:entity.warden.listening"
    }
}

fn ambient_sound(anger: i32) -> &'static str {
    if anger >= ANGRY {
        "minecraft:entity.warden.angry"
    } else if anger >= AGITATED {
        "minecraft:entity.warden.agitated"
    } else {
        "minecraft:entity.warden.ambient"
    }
}

fn targetable_kind(kind: u32) -> bool {
    let name = crate::entity::kind_name(kind);
    crate::entity::is_living_kind(kind)
        && name != "minecraft:warden"
        && name != "minecraft:armor_stand"
}

impl<P> Entity<P> {
    fn warden_brain(&mut self) -> &mut WardenBrain {
        self.m().x.warden.get_or_insert_with(Box::default)
    }

    fn brain_ref(&self) -> Option<&WardenBrain> {
        self.mob().and_then(|m| m.x.warden.as_deref())
    }

    fn set_pose(&mut self, pose: i32) {
        self.warden_brain().pose = pose;
        self.take_pose(pose);
    }

    /// Knockback resistance of a mob.
    pub fn knockback_resistance(&self) -> f64 {
        self.mob().map_or(0.0, |m| m.knockback_resistance)
    }

    // Vanilla doPush from pushEntities.
    fn warden_touch(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        if self.m().x.no_ai || self.brain_ref().is_some_and(|b| b.touch_cooldown > 0) {
            return;
        }
        let me = self.bbox();
        let mut near = Vec::new();
        level.entities_near(&me, &mut near);
        let touched = near.into_iter().find(|n| {
            let Some(k) = magnetite_data::entities::by_id(n.kind) else {
                return false;
            };
            n.id != self.id
                && n.alive
                && k.is_living()
                && (!n.is_player || n.attackable)
                && Aabb::of_entity(n.pos, k.width, k.height).intersects(&me)
        });
        let Some(n) = touched else {
            return;
        };
        self.warden_brain().touch_cooldown = expiry(20);
        self.increase_anger(level, Some(n.id), 35, true, fx);
        self.set_disturbance(level, containing(n.pos.to_array()));
    }

    /// True while the warden digs or emerges and ignores most harm.
    pub fn warden_hidden(&self) -> bool {
        self.brain_ref()
            .is_some_and(|b| matches!(b.pose, DIGGING | EMERGING))
    }

    /// A summoned warden climbs out of the ground.
    pub fn warden_emerge(&mut self, fx: &mut Vec<Effect>) {
        if self.kind.name != "minecraft:warden" {
            return;
        }
        let b = self.warden_brain();
        b.dig_cooldown = expiry(DIG_COOLDOWN);
        b.emerging = expiry(EMERGE_TICKS);
        self.set_pose(EMERGING);
        self.spawn_data = 1;
        self.play_sound("minecraft:entity.warden.agitated", 5.0, 1.0, fx);
    }

    fn warden_init(&mut self) {
        if self.mob().is_some_and(|m| m.x.warden.is_none()) {
            self.warden_brain().dig_cooldown = expiry(DIG_COOLDOWN);
        }
    }

    // Anger at the target or the highest anger.
    fn active_anger(&self) -> i32 {
        let Some(b) = self.brain_ref() else {
            return 0;
        };
        match b.attack_target {
            Some(t) => b.anger.of(t),
            None => b.anger.highest,
        }
    }

    // Asks plugins about more anger. Returns the amount and none when cancelled.
    fn ask_anger(&mut self, who: crate::entity_events::Who<'_>, amount: i32) -> Option<i32> {
        let old = self.warden_brain().anger.at(who.id);
        let new = (old + amount).min(MAX_ANGER);
        match crate::work_hooks::warden_anger(self, who, old, new)? {
            n if n == new => Some(amount),
            n => Some(n - old),
        }
    }

    // The living suspect the warden is angry at.
    fn angry_at(&self, level: &impl Level) -> Option<NearPlayer> {
        if self.active_anger() < ANGRY {
            return None;
        }
        let b = self.brain_ref()?;
        b.anger
            .suspects
            .iter()
            .find_map(|s| can_target(level, s.id))
    }

    fn increase_anger(
        &mut self,
        level: &impl Level,
        target: Option<i32>,
        amount: i32,
        sound: bool,
        fx: &mut Vec<Effect>,
    ) {
        if self.m().x.no_ai {
            return;
        }
        let Some(id) = target else {
            return;
        };
        let Some(t) = can_target(level, id) else {
            return;
        };
        let player = level.player(t.id).is_some();
        let target_is_player = self
            .brain_ref()
            .and_then(|b| b.attack_target)
            .is_some_and(|a| level.player(a).is_some());
        let uuid = level.uuid_of(id).unwrap_or_else(Uuid::nil);
        self.warden_brain().set_dig_cooldown();
        let amount = match crate::entity_events::Who::at(level, id) {
            Some(who) => match self.ask_anger(who, amount) {
                Some(amount) => amount,
                None => return,
            },
            None => amount,
        };
        let b = self.warden_brain();
        let anger = b.anger.increase(id, uuid, player, amount);
        if player && !target_is_player && anger >= ANGRY {
            b.attack_target = None;
        }
        if sound && b.pose != ROARING {
            let pitch = self.voice_pitch_w();
            let s = listening_sound(self.active_anger());
            self.play_sound(s, 10.0, pitch, fx);
        }
    }

    /// The sound of its anger unless it roars or digs.
    pub(super) fn warden_ambient(&self) -> Option<&'static str> {
        let pose = self.brain_ref()?.pose;
        let quiet = matches!(pose, ROARING | DIGGING | EMERGING);
        (!quiet).then(|| ambient_sound(self.active_anger()))
    }

    fn voice_pitch_w(&mut self) -> f32 {
        (self.rng.next_float() - self.rng.next_float()) * 0.2 + 1.0
    }

    fn set_disturbance(&mut self, level: &impl Level, pos: [i32; 3]) {
        if !level.within_border(pos[0], pos[2]) {
            return;
        }
        let angry = self.angry_at(level).is_some();
        self.warden_disturb(pos, angry);
    }

    // Roar memory and cooldown follow plugins.
    fn set_attack_target(&mut self, level: &impl Level, target: i32) {
        let old = self.brain_ref().and_then(|b| b.attack_target);
        let reason = crate::entity_events::closest(level, target);
        let now = crate::entity_events::target(self, level, old, Some(target), reason);
        let b = self.warden_brain();
        b.roar_target = None;
        if let Some(now) = now {
            b.attack_target = now;
        }
        b.boom_cooldown = expiry(200);
    }

    /// Notes damage for the next brain tick.
    pub(crate) fn warden_hurt_note(&mut self, src: &DamageSource) -> bool {
        if self.warden_hidden() && !src.is("minecraft:bypasses_invulnerability") {
            return true;
        }
        if !self.m().x.no_ai {
            let direct = !src.is("minecraft:is_projectile");
            self.warden_brain().hurt_by = src.attacker.map(|a| (a, direct));
        }
        false
    }

    // Vanilla hurtServer anger.
    fn warden_hurt(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let Some((attacker, direct)) = self.warden_brain().hurt_by.take() else {
            return;
        };
        self.increase_anger(level, Some(attacker), ANGRY + 20, false, fx);
        let Some(a) = level.living(attacker).or_else(|| level.player(attacker)) else {
            return;
        };
        let close = a.pos.distance_sqr(self.pos) < 25.0;
        if self.brain_ref().is_some_and(|b| b.attack_target.is_none()) && (direct || close) {
            self.set_attack_target(level, a.id);
        }
    }

    /// Hears a game event.
    pub(crate) fn warden_hear(&mut self, e: &Emission, time: i64, view: &impl BlockView) -> bool {
        self.warden_init();
        let dest = self.listener_pos();
        let [x, _, z] = containing(e.pos);
        let inside = view.border().is_none_or(|b| b.holds_block(x, z));
        let no_ai = self.m().x.no_ai;
        let dying = self.m().is_dead_or_dying();
        let hidden = self.warden_hidden();
        let b = self.warden_brain();
        let able = inside
            && b.vibration_cooldown <= 0
            && !(no_ai || dying || hidden)
            && !e.source.is_some_and(|s| s.living && !s.targetable);
        let mut v = std::mem::take(&mut self.m().x.vibrations).unwrap_or_default();
        let ok = v.current.is_none()
            && valid_vibration(EventTag::WardenCanListen, e)
            && hears(dest, e, able)
            && !occluded(|p| view.block(p[0], p[1], p[2]), e.pos, dest);
        if ok {
            v.schedule(e, dest, time);
        }
        self.m().x.vibrations = Some(v);
        ok
    }

    // Vanilla onReceiveVibration of the warden user.
    fn warden_received(&mut self, level: &impl Level, v: VibrationInfo, fx: &mut Vec<Effect>) {
        if self.m().is_dead_or_dying() {
            return;
        }
        self.warden_brain().vibration_cooldown = expiry(40);
        self.broadcast_event(61, fx);
        let pitch = self.voice_pitch_w();
        self.play_sound("minecraft:entity.warden.tendril_clicks", 5.0, pitch, fx);
        let mut suspicious = containing(v.pos);
        let owner = v.owner.map(|o| o.0);
        let source = v.source.map(|s| s.0);
        if let Some(o) = owner {
            if let Some(op) = level.living(o)
                && op.pos.distance_sqr(self.pos) < 900.0
            {
                if self.brain_ref().is_some_and(|b| b.recent_projectile > 0) {
                    if can_target(level, o).is_some() {
                        suspicious = containing(op.pos.to_array());
                    }
                    self.increase_anger(level, Some(o), 35, true, fx);
                } else {
                    self.increase_anger(level, Some(o), 10, true, fx);
                }
            }
            self.warden_brain().recent_projectile = expiry(100);
        } else {
            self.increase_anger(level, source, 35, true, fx);
        }
        if self.active_anger() < ANGRY {
            let active = self
                .brain_ref()
                .and_then(|b| {
                    b.anger
                        .suspects
                        .iter()
                        .find_map(|s| can_target(level, s.id))
                })
                .map(|p| p.id);
            if owner.is_some() || active.is_none() || active == source {
                self.set_disturbance(level, suspicious);
            }
        }
    }

    // Sensor pass every twenty ticks.
    fn warden_sense(&mut self, level: &impl Level) {
        if (self.age as i64 + self.id as i64) % 20 != 0 {
            return;
        }
        let range = self.m().follow_range.max(24.0);
        let mut near = Vec::new();
        level.entities_near(&self.bbox().inflate(range, range, range), &mut near);
        let me = self.id;
        let pos = self.pos;
        near.retain(|n| n.id != me && n.alive && n.attackable && targetable_kind(n.kind));
        near.sort_by(|a, b| a.pos.distance_sqr(pos).total_cmp(&b.pos.distance_sqr(pos)));
        let pick = near
            .iter()
            .find(|n| n.is_player)
            .or_else(|| near.iter().find(|n| !n.is_player))
            .copied();
        self.warden_brain().nearest = pick;
    }

    fn walk_to(&mut self, at: Vec3, speed: f64, close: f64) {
        self.warden_brain().walk = Some((at, speed, close));
    }

    // Vanilla MoveToTargetSink and LookAtTargetSink of the core activity.
    fn warden_move(&mut self, level: &impl Level) {
        if let Some((at, _)) = self.brain_ref().and_then(|b| b.look) {
            let t = Vec3::new(at[0] as f64 + 0.5, at[1] as f64 + 0.5, at[2] as f64 + 0.5);
            self.m().look.set_look_at(t);
        }
        let Some((at, speed, close)) = self.brain_ref().and_then(|b| b.walk) else {
            return;
        };
        if at.distance_sqr(self.pos) <= close * close {
            self.warden_brain().walk = None;
            self.m().nav.stop();
            return;
        }
        if self.m().nav.is_done() && !nav::move_to(self, level, at, speed) {
            self.warden_brain().walk = None;
        }
    }

    // Vanilla SetRoarTarget.
    fn try_roar_target(&mut self, level: &impl Level) {
        let b = self.brain_ref();
        if b.is_some_and(|b| b.roar_target.is_some() || b.attack_target.is_some()) {
            return;
        }
        if let Some(t) = self.angry_at(level) {
            self.warden_brain().roar_target = Some(t.id);
        }
    }

    /// One tick of the warden brain.
    pub(crate) fn warden_ai(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        self.warden_init();
        if self.m().x.persistent {
            self.warden_brain().set_dig_cooldown();
        }
        let mut v = std::mem::take(&mut self.m().x.vibrations).unwrap_or_default();
        let dest = self.listener_pos();
        let out = v.tick(level.tick() as i64, dest, || true);
        self.m().x.vibrations = Some(v);
        if let Some((from, ticks)) = out.particle {
            self.vibration_particle(from, ticks, fx);
        }
        if let Some(r) = out.received {
            self.warden_received(level, r, fx);
        }
        self.warden_brain().tick_memories();
        self.warden_hurt(level, fx);
        self.warden_touch(level, fx);
        self.warden_sense(level);
        self.warden_behaviours(level, fx);
        self.warden_move(level);
        if self.age.is_multiple_of(20) {
            self.tick_anger(level);
            let a = self.active_anger();
            self.meta
                .set(warden::CLIENT_ANGER_LEVEL.index, MetaValue::Int(a));
        }
    }

    fn tick_anger(&mut self, level: &impl Level) {
        // Saved anger finds its entities again.
        let pos = self.pos;
        let b = self.warden_brain();
        b.anger.conversion -= 1;
        if b.anger.conversion <= 0 {
            b.anger.conversion = 2;
            let saved = std::mem::take(&mut b.anger.saved);
            let mut keep = Vec::new();
            let mut found = Vec::new();
            for (uuid, anger) in saved {
                match level.find_uuid(pos, uuid) {
                    Some(id) => found.push(Suspect {
                        id,
                        uuid,
                        anger,
                        player: level.player(id).is_some(),
                    }),
                    None => keep.push((uuid, anger)),
                }
            }
            let b = self.warden_brain();
            b.anger.saved = keep;
            b.anger.suspects.extend(found);
        }
        let b = self.warden_brain();
        b.anger.saved.retain_mut(|(_, a)| {
            *a -= 1;
            *a > 0
        });
        let ids: Vec<i32> = b.anger.suspects.iter().map(|s| s.id).collect();
        let mut gone = Vec::new();
        for id in ids {
            let known = level.living(id).or_else(|| level.player(id));
            if known.is_some_and(|n| !n.attackable) {
                gone.push(id);
            }
        }
        let b = self.warden_brain();
        b.anger.suspects.retain_mut(|s| {
            if s.anger > 1 && !gone.contains(&s.id) {
                s.anger -= 1;
                true
            } else {
                false
            }
        });
        b.anger.sort();
    }

    fn warden_behaviours(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        self.tick_running(level, fx);
        if self.removed {
            return;
        }
        let b = self.brain_ref().cloned().unwrap_or_default();
        if b.emerging > 0 {
            if b.emerge_left == 0 && b.walk.is_none() {
                self.warden_brain().emerge_left = EMERGE_TICKS + 1;
                self.set_pose(EMERGING);
                self.play_sound("minecraft:entity.warden.emerge", 5.0, 1.0, fx);
            }
        } else if b.roar_target.is_none() && b.dig_cooldown == 0 {
            if b.dig_left == 0 && b.attack_target.is_none() && b.walk.is_none() {
                if self.on_ground {
                    self.warden_brain().dig_left = DIG_TICKS + 1;
                    self.set_pose(DIGGING);
                    self.m().nav.stop();
                    self.play_sound("minecraft:entity.warden.dig", 5.0, 1.0, fx);
                } else if self.in_water || self.in_lava {
                    self.play_sound("minecraft:entity.warden.agitated", 5.0, 1.0, fx);
                    self.remove(Gone::Despawn, fx);
                }
            }
        } else if let Some(t) = b.roar_target {
            if b.roar_left == 0 && b.attack_target.is_none() {
                let w = self.warden_brain();
                w.roar_left = ROAR_TICKS + 1;
                w.roar_sound_delay = expiry(25);
                w.walk = None;
                self.m().nav.stop();
                if let Some(p) = level.living(t).or_else(|| level.player(t)) {
                    self.m().look.set_look_at(p.pos);
                }
                self.set_pose(ROARING);
                self.increase_anger(level, Some(t), 20, false, fx);
            }
        } else if let Some(t) = b.attack_target {
            self.warden_fight(level, t, fx);
        } else if let Some((at, _)) = b.disturbance {
            self.try_roar_target(level);
            let close = (0..3)
                .map(|i| (at[i] - containing(self.pos.to_array())[i]).pow(2))
                .sum::<i32>()
                < 4;
            if !close && b.walk.is_none() {
                let dx = self.rng.next_int(3) - 1;
                let dz = self.rng.next_int(3) - 1;
                let goal = Vec3::new(
                    (at[0] + dx) as f64 + 0.5,
                    at[1] as f64,
                    (at[2] + dz) as f64 + 0.5,
                );
                self.walk_to(goal, 0.7, 2.0);
                self.warden_brain().look = Some((at, 100));
            }
        } else if b.sniffing {
            self.try_roar_target(level);
            if b.sniff_left == 0 && b.walk.is_none() {
                self.warden_brain().sniff_left = SNIFF_TICKS + 1;
                self.play_sound("minecraft:entity.warden.sniff", 5.0, 1.0, fx);
            }
        } else {
            self.try_roar_target(level);
            let b = self.brain_ref().cloned().unwrap_or_default();
            if b.sniff_cooldown == 0 && b.nearest.is_some() && b.disturbance.is_none() {
                let cd = 100 + self.rng.next_int(101);
                let w = self.warden_brain();
                w.sniffing = true;
                w.sniff_cooldown = expiry(cd);
                w.walk = None;
                self.m().nav.stop();
                self.set_pose(SNIFFING);
            } else if !b.sniffing && b.walk.is_none() {
                let w = self.warden_brain();
                if w.idle_wait > 0 {
                    w.idle_wait -= 1;
                } else if self.rng.next_int(3) < 2 {
                    if let Some(p) = nav::random_pos(self, level, 10, 7, true) {
                        self.walk_to(p, 0.5, 1.0);
                    }
                } else {
                    let ticks = 30 + self.rng.next_int(31);
                    self.warden_brain().idle_wait = ticks;
                }
            }
        }
    }

    // Timed behaviours that run to their end.
    fn tick_running(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let b = self.warden_brain();
        if b.emerge_left > 0 {
            b.emerge_left -= 1;
            if b.emerge_left == 0 && b.pose == EMERGING {
                self.set_pose(STANDING);
                self.spawn_data = 0;
            }
        }
        let b = self.warden_brain();
        if b.dig_left > 0 {
            b.dig_left -= 1;
            if b.dig_left == 0 {
                self.remove(Gone::Despawn, fx);
                return;
            }
        }
        let b = self.warden_brain();
        if b.roar_left > 0 {
            b.roar_left -= 1;
            if b.roar_sound_delay == 0 && b.roar_sound_cooldown == 0 {
                b.roar_sound_cooldown = expiry(ROAR_TICKS - 25);
                self.play_sound("minecraft:entity.warden.roar", 3.0, 1.0, fx);
            }
            let b = self.warden_brain();
            if b.roar_left == 0 {
                let t = b.roar_target.take();
                if b.pose == ROARING {
                    self.set_pose(STANDING);
                }
                if let Some(t) = t {
                    self.set_attack_target(level, t);
                }
            }
        }
        let b = self.warden_brain();
        if b.sniff_left > 0 {
            b.sniff_left -= 1;
            if b.sniff_left == 0 {
                b.sniffing = false;
                let nearest = b.nearest;
                if b.pose == SNIFFING {
                    self.set_pose(STANDING);
                }
                if let Some(n) = nearest.and_then(|n| can_target(level, n.id)) {
                    let d = n.pos - self.pos;
                    if d.x * d.x + d.z * d.z < 36.0 && d.y.abs() < 20.0 {
                        self.increase_anger(level, Some(n.id), 35, true, fx);
                    }
                    if self.brain_ref().is_some_and(|b| b.disturbance.is_none()) {
                        self.set_disturbance(level, containing(n.pos.to_array()));
                    }
                }
            }
        }
        self.tick_boom(level, fx);
    }

    fn tick_boom(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let b = self.warden_brain();
        if b.boom_left == 0 {
            return;
        }
        b.boom_left -= 1;
        let target = b.attack_target;
        let fire = b.boom_sound_delay == 0 && b.boom_sound_cooldown == 0;
        if fire {
            b.boom_sound_cooldown = expiry(BOOM_TICKS - BOOM_SOUND_DELAY);
        }
        if b.boom_left == 0 {
            b.boom_cooldown = expiry(40);
        }
        let Some(t) = target.and_then(|id| can_target(level, id)) else {
            return;
        };
        self.m().look.set_look_at(t.pos);
        if !fire || !boom_range(self.pos, t.pos) {
            return;
        }
        let chest = self.pos + Vec3::new(0.0, 1.6, 0.0);
        let eye = Vec3::new(t.pos.x, t.pos.y + t.eye_height, t.pos.z);
        let d = eye - chest;
        let n = d.normalize();
        let steps = mth::floor(d.length()) + 7;
        for i in 1..steps {
            let at = chest + n * i as f64;
            self.particle_at("minecraft:sonic_boom", at, fx);
        }
        self.play_sound("minecraft:entity.warden.sonic_boom", 3.0, 1.0, fx);
        fx.push(Effect::Hurt {
            target: t.id,
            src: DamageSource {
                attacker: Some(self.id),
                source_pos: Some(self.pos),
                ..DamageSource::plain("minecraft:sonic_boom")
            },
            amount: 10.0,
        });
        let keep = 1.0 - level.knockback_resistance(t.id).clamp(0.0, 1.0);
        fx.push(Effect::Push {
            target: t.id,
            vel: Vec3::new(n.x * 2.5 * keep, n.y * 0.5 * keep, n.z * 2.5 * keep),
        });
    }

    // Vanilla FIGHT activity, stop on invalid targets, chase, sonic boom and melee.
    fn warden_fight(&mut self, level: &impl Level, t: i32, fx: &mut Vec<Effect>) {
        self.warden_brain().set_dig_cooldown();
        let valid = can_target(level, t);
        let angry = self.active_anger() >= ANGRY;
        let Some(tp) = valid.filter(|_| angry) else {
            if valid.is_none() {
                self.warden_brain().anger.clear(t);
            }
            // A cancelled event keeps the target.
            let unknown = crate::entity_events::reason::UNKNOWN;
            if crate::entity_events::target(self, level, Some(t), None, unknown).is_some() {
                self.warden_brain().attack_target = None;
            }
            self.warden_brain().set_dig_cooldown();
            return;
        };
        self.m()
            .look
            .set_look_at(Vec3::new(tp.pos.x, tp.pos.y + tp.eye_height, tp.pos.z));
        let reach = in_melee_reach(self, &tp);
        if reach {
            self.warden_brain().walk = None;
            self.m().nav.stop();
        } else {
            self.warden_brain().walk = Some((tp.pos, 1.2, 0.0));
            if self.age.is_multiple_of(10) {
                self.m().nav.stop();
            }
        }
        let b = self.brain_ref().cloned().unwrap_or_default();
        if b.boom_left == 0 && b.boom_cooldown == 0 && boom_range(self.pos, tp.pos) {
            let w = self.warden_brain();
            w.boom_left = BOOM_TICKS + 1;
            w.attack_cooling = expiry(BOOM_TICKS);
            w.boom_sound_delay = expiry(BOOM_SOUND_DELAY);
            self.broadcast_event(62, fx);
            self.play_sound("minecraft:entity.warden.sonic_charge", 3.0, 1.0, fx);
        }
        let b = self.brain_ref().cloned().unwrap_or_default();
        if reach && b.attack_cooling == 0 {
            self.warden_brain().attack_cooling = expiry(18);
            self.broadcast_event(4, fx);
            let pitch = self.voice_pitch_w();
            self.play_sound("minecraft:entity.warden.attack_impact", 10.0, pitch, fx);
            self.warden_brain().boom_cooldown = expiry(40);
            let dmg = self.m().x.attack;
            fx.push(Effect::Hurt {
                target: tp.id,
                src: DamageSource::mob_attack(self.id, self.pos),
                amount: dmg,
            });
            let away = Vec3::new(tp.pos.x - self.pos.x, 0.0, tp.pos.z - self.pos.z);
            if away.length_sqr() > 1.0e-6 {
                let k = away.normalize() * 0.75;
                fx.push(Effect::Push {
                    target: tp.id,
                    vel: Vec3::new(k.x, 0.1, k.z),
                });
            }
        }
    }

    // A vibration particle flying to this entity.
    fn vibration_particle(&self, from: [f64; 3], ticks: i32, fx: &mut Vec<Effect>) {
        use magnetite_protocol::types::{Particle, ParticleOptions, PositionSource};
        let p = Particle::named(
            "minecraft:vibration",
            ParticleOptions::Vibration {
                source: PositionSource::Entity {
                    id: self.id,
                    y_offset: self.eye_height() as f32,
                },
                arrival_ticks: ticks,
            },
        );
        particle_effect(p, Vec3::from_array(from), fx);
    }

    fn particle_at(&self, name: &str, at: Vec3, fx: &mut Vec<Effect>) {
        use magnetite_protocol::types::{Particle, ParticleOptions};
        particle_effect(Particle::named(name, ParticleOptions::None), at, fx);
    }

    /// Saved warden fields.
    pub fn save_warden(&self, tag: &mut Compound) {
        if self.kind.name == "minecraft:allay" {
            if let Some(v) = self.mob().and_then(|m| m.x.vibrations.as_deref()) {
                v.write(tag);
            }
            return;
        }
        if self.kind.name != "minecraft:warden" {
            return;
        }
        if let Some(b) = self.brain_ref() {
            let list: Vec<Tag> = b
                .anger
                .suspects
                .iter()
                .map(|s| (s.uuid, s.anger))
                .chain(b.anger.saved.iter().copied())
                .filter(|(u, _)| !u.is_nil())
                .map(|(u, a)| {
                    let mut c = Compound::new();
                    let v = u.as_u128();
                    c.insert(
                        "uuid".into(),
                        Tag::IntArray(vec![
                            (v >> 96) as i32,
                            (v >> 64) as i32,
                            (v >> 32) as i32,
                            v as i32,
                        ]),
                    );
                    c.insert("anger".into(), Tag::Int(a));
                    Tag::Compound(c)
                })
                .collect();
            let mut anger = Compound::new();
            anger.insert("suspects".into(), Tag::List(list));
            tag.insert("anger".into(), Tag::Compound(anger));
        }
        if let Some(v) = self.mob().and_then(|m| m.x.vibrations.as_deref()) {
            v.write(tag);
        }
    }

    /// Reads saved warden fields and the listener of an allay.
    pub fn load_warden(&mut self, tag: &Compound) {
        if self.kind.name == "minecraft:allay" && tag.contains_key("listener") {
            self.m().x.vibrations = Some(Box::new(Vibrations::read(tag)));
            return;
        }
        if self.kind.name != "minecraft:warden" {
            return;
        }
        let saved: Vec<(Uuid, i32)> = tag
            .get("anger")
            .and_then(Tag::as_compound)
            .and_then(|a| match a.get("suspects") {
                Some(Tag::List(l)) => Some(l.clone()),
                _ => None,
            })
            .unwrap_or_default()
            .iter()
            .filter_map(|t| {
                let c = t.as_compound()?;
                let Some(Tag::IntArray(u)) = c.get("uuid") else {
                    return None;
                };
                if u.len() != 4 {
                    return None;
                }
                let v = u
                    .iter()
                    .fold(0u128, |acc, &x| (acc << 32) | x as u32 as u128);
                Some((Uuid::from_u128(v), c.get("anger")?.as_i64()? as i32))
            })
            .collect();
        self.warden_brain().anger.saved = saved;
        if tag.contains_key("listener") {
            self.m().x.vibrations = Some(Box::new(Vibrations::read(tag)));
        }
    }
}

fn particle_effect(p: magnetite_protocol::types::Particle, at: Vec3, fx: &mut Vec<Effect>) {
    use magnetite_protocol::Packet;
    let packet = magnetite_protocol::packets::play::LevelParticles {
        particle: p,
        override_limiter: false,
        always_show: false,
        x: at.x,
        y: at.y,
        z: at.z,
        x_dist: 0.0,
        y_dist: 0.0,
        z_dist: 0.0,
        x_max_speed: 0.0,
        y_max_speed: 0.0,
        z_max_speed: 0.0,
        count: 1,
        randomization: 0,
    };
    fx.push(Effect::Sound {
        pos: at,
        packet: std::sync::Arc::new(packet.to_bytes()),
    });
}

fn boom_range(a: Vec3, b: Vec3) -> bool {
    let d = b - a;
    d.x * d.x + d.z * d.z < 225.0 && d.y.abs() < 20.0
}

fn in_melee_reach<P>(e: &Entity<P>, t: &NearPlayer) -> bool {
    let b = e.bbox().inflate(MELEE_REACH, 0.0, MELEE_REACH);
    b.intersects(&Aabb::of_entity(t.pos, 0.6, (t.eye_height + 0.18) as f32))
}

// A living entity that is not creative.
fn can_target(level: &impl Level, id: i32) -> Option<NearPlayer> {
    if level.kind_of(id).is_some_and(|k| !targetable_kind(k)) {
        return None;
    }
    if level
        .entity(id)
        .is_some_and(|n| !level.border_holds(&n.bbox()))
    {
        return None;
    }
    level
        .player(id)
        .or_else(|| level.living(id))
        .filter(|p| p.attackable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::spawned;
    use crate::gameevent::{GameEvent, Source};
    use crate::math::Rng;
    use crate::physics::tests::TestWorld;
    use std::cell::Cell;

    struct Cave {
        world: TestWorld,
        now: Cell<u64>,
        player: NearPlayer,
    }

    impl BlockView for Cave {
        fn block(&self, x: i32, y: i32, z: i32) -> u32 {
            BlockView::block(&self.world, x, y, z)
        }
    }

    impl Level for Cave {
        fn tick(&self) -> u64 {
            self.now.get()
        }
        fn nearest_player(&self, pos: Vec3, range: f64) -> Option<NearPlayer> {
            (self.player.pos.distance_sqr(pos) <= range * range).then_some(self.player)
        }
        fn player(&self, id: i32) -> Option<NearPlayer> {
            (id == self.player.id).then_some(self.player)
        }
        fn kind_of(&self, id: i32) -> Option<u32> {
            (id == self.player.id).then(|| crate::entity::player_type().id)
        }
        fn entities_near(&self, _area: &Aabb, out: &mut Vec<NearEntity>) {
            out.push(NearEntity {
                id: self.player.id,
                kind: crate::entity::player_type().id,
                size: crate::Size::of_id(crate::entity::player_type().id),
                pos: self.player.pos,
                alive: true,
                attackable: true,
                is_player: true,
                love: false,
                adult: true,
            });
        }
    }

    fn player_source() -> Source {
        Source {
            kind: crate::entity::player_type().id,
            living: true,
            targetable: true,
            player: Some(99),
            unresolved: false,
            ..Source::by_id(99)
        }
    }

    #[test]
    fn vibrations_anger_a_warden_until_it_roars_and_attacks() {
        let cave = Cave {
            world: TestWorld::default(),
            now: Cell::new(0),
            player: NearPlayer {
                id: 99,
                pos: Vec3::new(6.5, 0.0, 0.5),
                eye_height: 1.62,
                attackable: true,
            },
        };
        let kind = magnetite_data::entities::by_name("warden").unwrap();
        let mut w: Entity<()> =
            spawned(super::super::new_mob(1, kind, Vec3::new(0.5, 0.0, 0.5), Rng::new(3)).unwrap());
        w.on_ground = true;
        let mut fx = Vec::new();
        let mut roared = false;
        let mut hit = false;
        for t in 1..=900u64 {
            cave.now.set(t);
            if t % 45 == 0 {
                let e = Emission::new(GameEvent::Step, cave.player.pos.to_array())
                    .by(Some(player_source()));
                w.warden_hear(&e, t as i64, &cave);
            }
            w.tick_mob(&cave, &mut fx);
            roared |= w.brain_ref().is_some_and(|b| b.pose == ROARING);
            hit |= fx
                .iter()
                .any(|f| matches!(f, Effect::Hurt { target: 99, .. }));
            if roared && hit {
                break;
            }
        }
        assert!(roared, "the warden roared once it was angry");
        assert!(hit, "the warden attacked the player it was angry at");
        assert!(w.active_anger() >= ANGRY);
    }

    #[test]
    fn plugins_change_and_stop_the_anger_of_a_warden() {
        use crate::plugin_hooks::{CANCELLED, fake, ids};
        let player = NearPlayer {
            id: 99,
            pos: Vec3::new(6.5, 0.0, 0.5),
            eye_height: 1.62,
            attackable: true,
        };
        let cave = Cave {
            world: TestWorld::default(),
            now: Cell::new(5),
            player,
        };
        let kind = magnetite_data::entities::by_name("warden").unwrap();
        let at = Vec3::new(0.5, 0.0, 0.5);
        let mut w: Entity<()> = spawned(super::super::new_mob(1, kind, at, Rng::new(3)).unwrap());
        fake::listen();
        fake::fired();
        let mut anger = || {
            w.increase_anger(&cave, Some(99), 35, false, &mut Vec::new());
            w.warden_brain().anger.at(99)
        };
        fake::answer(ids::WARDEN_ANGER, vec![CANCELLED]);
        assert_eq!(anger(), 0);
        fake::answer_with(ids::WARDEN_ANGER, 0, |p| {
            p.int(12);
        });
        assert_eq!(anger(), 12);
        fake::clear_answers();
        assert_eq!(anger(), 47);
        let asked = fake::fired();
        assert_eq!(asked.iter().filter(|f| f.0 == ids::WARDEN_ANGER).count(), 3);
    }

    #[test]
    fn a_touch_angers_the_warden_and_marks_the_spot() {
        let cave = Cave {
            world: TestWorld::default(),
            now: Cell::new(0),
            player: NearPlayer {
                id: 99,
                pos: Vec3::new(0.9, 0.0, 0.5),
                eye_height: 1.62,
                attackable: true,
            },
        };
        let kind = magnetite_data::entities::by_name("warden").unwrap();
        let mut w: Entity<()> =
            spawned(super::super::new_mob(1, kind, Vec3::new(0.5, 0.0, 0.5), Rng::new(3)).unwrap());
        let mut fx = Vec::new();
        cave.now.set(1);
        w.tick_mob(&cave, &mut fx);
        let b = w.brain_ref().cloned().unwrap();
        assert_eq!(b.anger.of(99), 35);
        assert!(b.touch_cooldown > 0);
        assert!(b.disturbance.is_some());
    }

    #[test]
    fn saved_anger_finds_its_suspect_again() {
        let kind = magnetite_data::entities::by_name("warden").unwrap();
        let mut w: Entity<()> =
            spawned(super::super::new_mob(1, kind, Vec3::new(0.5, 0.0, 0.5), Rng::new(3)).unwrap());
        let uuid = Uuid::from_u128(77);
        w.warden_brain().anger.saved = vec![(uuid, 90)];
        struct Found(TestWorld);
        impl BlockView for Found {
            fn block(&self, x: i32, y: i32, z: i32) -> u32 {
                BlockView::block(&self.0, x, y, z)
            }
        }
        impl Level for Found {
            fn tick(&self) -> u64 {
                0
            }
            fn nearest_player(&self, _: Vec3, _: f64) -> Option<NearPlayer> {
                None
            }
            fn player(&self, _: i32) -> Option<NearPlayer> {
                None
            }
            fn find_uuid(&self, _near: Vec3, u: Uuid) -> Option<i32> {
                (u == Uuid::from_u128(77)).then_some(42)
            }
        }
        w.tick_anger(&Found(TestWorld::default()));
        let b = w.brain_ref().unwrap();
        assert!(b.anger.saved.is_empty());
        assert_eq!(b.anger.of(42), 89);
    }

    #[test]
    fn sneaking_and_wool_keep_a_warden_calm() {
        let cave = Cave {
            world: TestWorld::default(),
            now: Cell::new(0),
            player: NearPlayer {
                id: 99,
                pos: Vec3::new(6.5, 0.0, 0.5),
                eye_height: 1.62,
                attackable: true,
            },
        };
        let kind = magnetite_data::entities::by_name("warden").unwrap();
        let mut w: Entity<()> =
            spawned(super::super::new_mob(1, kind, Vec3::new(0.5, 0.0, 0.5), Rng::new(3)).unwrap());
        let mut quiet = player_source();
        quiet.careful = true;
        let e = Emission::new(GameEvent::Step, cave.player.pos.to_array()).by(Some(quiet));
        assert!(!w.warden_hear(&e, 1, &cave));
        let mut creative = player_source();
        creative.targetable = false;
        let e = Emission::new(GameEvent::BlockPlace, cave.player.pos.to_array()).by(Some(creative));
        assert!(!w.warden_hear(&e, 1, &cave));
        let e = Emission::new(GameEvent::Shriek, cave.player.pos.to_array());
        assert!(w.warden_hear(&e, 1, &cave));
    }
}
