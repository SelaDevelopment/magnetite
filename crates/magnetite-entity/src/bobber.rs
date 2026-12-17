// The fishing bobber, its flight, the bite timers, hooked entities and the catch.

use crate::Gone;
use crate::entity::{Body, Effect, Entity, GameOp, Level, entity_rng};
use crate::fresh;
use crate::item::new_item;
use crate::loot::{LootContext, roll_loot};
use crate::math::{Rng, Vec3, mth};
use crate::orb::{Award, OrbReason};
use crate::player_hooks::{self, fish_state};
use crate::sound::{NEUTRAL, sound_packet};
use crate::thing::{Thing, ThingKind};
use magnetite_data::blocks::{self, Fluid};
use magnetite_data::entity_data::fishing_hook;
use magnetite_protocol::types::{ItemStack, MetaValue};
use std::convert::Infallible;

/// Where a bobber is in its life.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BobberState {
    /// Flying through the air.
    Flying,
    /// Floating on water waiting for a bite.
    Bobbing,
    /// Attached to an entity.
    Hooked(i32),
}

/// State of a fishing bobber.
#[derive(Debug, Clone)]
pub struct BobberData {
    /// Current state.
    pub state: BobberState,
    nibble: i32,
    until_lured: i32,
    until_hooked: i32,
    luck: i32,
    lure: i32,
    stuck: bool,
    /// Fishing timers and limits plugins tune.
    pub api: FishingApi,
}

/// Fishing limits of the Paper API.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FishingApi {
    /// Shortest and longest wait before a fish swims up.
    pub wait: (i32, i32),
    /// Shortest and longest time the fish takes to bite once it swims up.
    pub lure_time: (i32, i32),
    /// Smallest and largest angle a fish approaches from.
    pub lure_angle: (f32, f32),
    /// Lure shortens the wait.
    pub apply_lure: bool,
    /// Rain may speed the wait up.
    pub rain_influenced: bool,
    /// No sky may slow the wait down.
    pub sky_influenced: bool,
    /// Legacy bite chance.
    pub bite_chance: f64,
    /// Farthest the owner may stand before the line breaks.
    pub max_distance: f32,
}

impl Default for FishingApi {
    fn default() -> Self {
        Self {
            wait: (100, 600),
            lure_time: (20, 80),
            lure_angle: (0.0, 360.0),
            apply_lure: true,
            rain_influenced: true,
            sky_influenced: true,
            bite_chance: -1.0,
            max_distance: 32.0,
        }
    }
}

impl BobberData {
    /// Ticks before a fish swims up.
    pub fn wait_time(&self) -> i32 {
        self.until_lured
    }

    /// Sets the ticks before a fish swims up.
    pub fn set_wait_time(&mut self, ticks: i32) {
        self.until_lured = ticks;
    }

    /// Ticks before the fish bites.
    pub fn bite_time(&self) -> i32 {
        self.until_hooked
    }

    /// Sets the ticks before the fish bites.
    pub fn set_bite_time(&mut self, ticks: i32) {
        self.until_hooked = ticks;
    }

    /// Lure level of the rod.
    pub fn lure(&self) -> i32 {
        self.lure
    }
}

/// A new bobber cast by a player.
pub fn new_bobber(
    id: i32,
    owner: i32,
    eye: Vec3,
    yaw: f32,
    pitch: f32,
    luck: i32,
    lure: i32,
) -> Entity<Infallible> {
    let kind = magnetite_data::entities::by_name("minecraft:fishing_bobber").expect("bobber type");
    let mut rng = entity_rng();
    let mut e = Entity::new(
        kind,
        id,
        eye,
        Rng::new(rng.next_long() as u64),
        Body::Thing(Box::new(Thing {
            owner: Some(owner),
            owner_is_player: true,
            owner_uuid: None,
            age: 0,
            kind: ThingKind::Bobber(Box::new(BobberData {
                state: BobberState::Flying,
                nibble: 0,
                until_lured: 0,
                until_hooked: 0,
                luck,
                lure,
                stuck: false,
                api: FishingApi::default(),
            })),
            api: Default::default(),
        })),
    );
    let dir = mth::view_vector(yaw, pitch);
    let jitter = |r: &mut Rng| r.next_gaussian() * 0.0045;
    e.vel = Vec3::new(
        dir.x * 1.1 + jitter(&mut rng),
        dir.y * 1.1 + jitter(&mut rng),
        dir.z * 1.1 + jitter(&mut rng),
    );
    e.yaw = yaw;
    e.pitch = pitch;
    e.spawn_data = owner;
    e.sync_velocity = true;
    e
}

// Dropped items.
fn is_item(kind: u32) -> bool {
    magnetite_data::entities::by_id(kind).is_some_and(|k| k.name == "minecraft:item")
}

impl<P> Entity<P> {
    fn bobber(&mut self) -> Option<&mut BobberData> {
        match &mut self.thing_mut()?.kind {
            ThingKind::Bobber(b) => Some(b),
            _ => None,
        }
    }

    fn bobber_sound(&mut self, name: &str, fx: &mut Vec<Effect>) {
        let seed = self.rng.next_long();
        let pitch = 0.6 + self.rng.next_float() * 0.4;
        if let Some(packet) = sound_packet(name, NEUTRAL, self.pos, 0.25, pitch, seed) {
            fx.push(Effect::Sound {
                pos: self.pos,
                packet,
            });
        }
    }

    /// One tick of a fishing bobber.
    pub(crate) fn tick_bobber(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let owner = self.thing().and_then(|t| t.owner);
        let me = owner.and_then(|o| level.player(o));
        let reach = self
            .bobber()
            .map_or(32.0, |b| f64::from(b.api.max_distance));
        if me.is_none_or(|p| p.pos.distance_sqr(self.pos) > reach * reach) {
            self.remove(Gone::Despawn, fx);
            return;
        }
        let state = self.bobber().map_or(BobberState::Flying, |b| b.state);
        self.base_fluids(level);
        match state {
            BobberState::Hooked(id) => {
                let Some(t) = level.living(id) else {
                    self.set_bobber_state(BobberState::Flying);
                    return;
                };
                let h = t.eye_height * 0.7;
                self.pos = Vec3::new(t.pos.x, t.pos.y + h, t.pos.z);
                self.vel = Vec3::ZERO;
                self.needs_sync = true;
            }
            BobberState::Flying => self.tick_flying(level, owner.unwrap_or(0)),
            BobberState::Bobbing => self.tick_bobbing(level, owner.unwrap_or(-1), fx),
        }
    }

    fn set_bobber_state(&mut self, s: BobberState) {
        if self.bobber().is_some_and(|b| b.state != s) {
            let name = match s {
                BobberState::Flying => "UNHOOKED",
                BobberState::Hooked(_) => "HOOKED_ENTITY",
                BobberState::Bobbing => "BOBBING",
            };
            crate::work_hooks::bobber(self, name);
        }
        if let Some(b) = self.bobber() {
            b.state = s;
        }
        let v = match s {
            BobberState::Hooked(id) => id + 1,
            _ => 0,
        };
        self.meta
            .set(fishing_hook::DATA_HOOKED_ENTITY.index, MetaValue::Int(v));
    }

    fn tick_flying(&mut self, level: &impl Level, owner: i32) {
        if self.bobber().is_some_and(|b| b.stuck) {
            return;
        }
        let mut near = Vec::new();
        level.entities_near(&self.bbox().inflate(0.3, 0.3, 0.3), &mut near);
        let age = self.thing().map_or(0, |t| t.age);
        let hit = near.iter().find(|n| {
            n.alive
                && n.id != owner
                && n.id != self.id
                && age > 3
                && (crate::fireball::hittable(n.kind) || is_item(n.kind))
                && !level.untouchable(n.id)
        });
        // A cancelled hit leaves the bobber flying.
        if let Some(n) = hit
            && !crate::projectile_hooks::hit(self, Some(n.id), || None)
        {
            self.set_bobber_state(BobberState::Hooked(n.id));
            return;
        }
        // A block in the way is a hit too. A cancel skips the hit only.
        if hit.is_none() && crate::projectile_hooks::hit_listening() {
            let from = self.pos;
            if let Some(b) = crate::projectile_hooks::block_hit(level, from, from + self.vel) {
                crate::projectile_hooks::hit(self, None, || Some(b));
            }
        }
        self.vel.y -= 0.03;
        let (_, _) = self.move_self(level, self.vel, 0.0, false);
        self.vel = self.vel * 0.92;
        if self.in_water {
            self.vel = self.vel.multiply(0.3, 0.2, 0.3);
            self.set_bobber_state(BobberState::Bobbing);
        } else if self.on_ground || self.horizontal_collision {
            self.vel = Vec3::ZERO;
            if let Some(b) = self.bobber() {
                b.stuck = true;
            }
        }
        self.needs_sync = true;
    }

    fn tick_bobbing(&mut self, level: &impl Level, owner: i32, fx: &mut Vec<Effect>) {
        let b = [
            mth::floor(self.pos.x),
            mth::floor(self.pos.y),
            mth::floor(self.pos.z),
        ];
        let st = level.block(b[0], b[1], b[2]);
        let height = if blocks::fluid(st) == Fluid::Water {
            blocks::fluid_own_height(st) as f64
        } else {
            0.0
        };
        if height <= 0.0 {
            // Left the water.
            self.set_bobber_state(BobberState::Flying);
            return;
        }
        let mut d = self.pos.y + self.vel.y - b[1] as f64 - height;
        if d.abs() < 0.01 {
            d += d.signum() * 0.1;
        }
        let r = self.rng.next_float() as f64;
        self.vel = Vec3::new(self.vel.x * 0.9, self.vel.y - d * r * 0.2, self.vel.z * 0.9);
        self.catch_fish(level, owner, [b[0], b[1] + 1, b[2]], fx);
        self.vel = self.vel * 0.92;
        self.move_self(level, self.vel, 0.0, false);
        self.needs_sync = true;
    }

    // A fishing step the hook takes by itself. True when a listener cancelled it.
    fn fish_step(&self, owner: i32, state: i32) -> bool {
        if owner < 0 || !player_hooks::fish_listening() {
            return false;
        }
        let step = player_hooks::FishStep {
            hook: self.id,
            state,
            hand: None,
            caught: -1,
            catch: &ItemStack::empty(),
            exp: 0,
            at: self.pos.to_array(),
        };
        player_hooks::fish(owner, &step).cancelled
    }

    // Bite timers.
    fn catch_fish(
        &mut self,
        level: &impl Level,
        owner: i32,
        above: [i32; 3],
        fx: &mut Vec<Effect>,
    ) {
        let Some(api) = self.bobber().map(|b| b.api) else {
            return;
        };
        let mut speed = 1;
        if self.rng.next_float() < 0.25
            && api.rain_influenced
            && level.rain_at(above[0], above[1], above[2])
        {
            speed += 1;
        }
        if self.rng.next_float() < 0.5
            && api.sky_influenced
            && !level.sees_sky(above[0], above[1], above[2])
        {
            speed -= 1;
        }
        let (lure, nibble, hooked, lured) = {
            let Some(b) = self.bobber() else {
                return;
            };
            (b.lure, b.nibble, b.until_hooked, b.until_lured)
        };
        if nibble > 0 {
            let n = nibble - 1;
            if let Some(b) = self.bobber() {
                b.nibble = n;
            }
            if n <= 0 {
                if let Some(b) = self.bobber() {
                    b.until_lured = 0;
                    b.until_hooked = 0;
                }
                self.meta
                    .set(fishing_hook::DATA_BITING.index, MetaValue::Boolean(false));
                self.fish_step(owner, player_hooks::fish_state::FAILED_ATTEMPT);
            }
        } else if hooked > 0 {
            let left = hooked - speed;
            if let Some(b) = self.bobber() {
                b.until_hooked = left;
            }
            // A cancelled bite leaves both timers out.
            if left <= 0 && !self.fish_step(owner, player_hooks::fish_state::BITE) {
                self.bobber_sound("minecraft:entity.fishing_bobber.splash", fx);
                self.vel.y = -0.4 * (self.rng.next_float() * 0.4 + 0.6) as f64 * 0.5;
                let nib = self.rng.int_between(20, 40);
                if let Some(b) = self.bobber() {
                    b.nibble = nib;
                }
                self.meta
                    .set(fishing_hook::DATA_BITING.index, MetaValue::Boolean(true));
            }
        } else if lured > 0 {
            let left = lured - speed;
            if let Some(b) = self.bobber() {
                b.until_lured = left;
            }
            if left <= 0 {
                // A cancelled lure waits again like a fresh cast.
                if self.fish_step(owner, player_hooks::fish_state::LURED) {
                    let t = self.lured_wait(&api, lure);
                    if let Some(b) = self.bobber() {
                        b.until_lured = t;
                    }
                    return;
                }
                let wait = self.rng.int_between(api.lure_time.0, api.lure_time.1);
                if let Some(b) = self.bobber() {
                    b.until_hooked = wait;
                }
            }
        } else {
            let t = self.lured_wait(&api, lure);
            if let Some(b) = self.bobber() {
                b.until_lured = t;
            }
        }
    }

    // A fresh wait less the lure time.
    fn lured_wait(&mut self, api: &FishingApi, lure: i32) -> i32 {
        let t = self.rng.int_between(api.wait.0, api.wait.1);
        let speed = lure * 100;
        let cut = match (api.apply_lure, speed >= api.wait.1) {
            (false, _) => 0,
            (true, true) => t - 1,
            (true, false) => speed,
        };
        t - cut
    }

    /// Clears the bite timers.
    pub fn reset_fishing(&mut self) {
        if let Some(b) = self.bobber() {
            b.nibble = 0;
            b.until_lured = 0;
            b.until_hooked = 0;
        }
        self.meta
            .set(fishing_hook::DATA_BITING.index, MetaValue::Boolean(false));
    }

    /// Hooks an entity or lets it go.
    pub fn hook_entity(&mut self, target: Option<i32>) {
        self.set_bobber_state(match target {
            Some(id) => BobberState::Hooked(id),
            None => BobberState::Flying,
        });
    }

    /// Mutable bobber data.
    pub fn bobber_data_mut(&mut self) -> Option<&mut BobberData> {
        self.bobber()
    }

    /// Reels the bobber in like retrieve with Paper fish steps. Returns rod wear.
    pub fn reel_in(&mut self, owner: i32, hand: u8, player: Vec3, fx: &mut Vec<Effect>) -> i32 {
        let Some(b) = self.bobber().cloned() else {
            return 0;
        };
        self.bobber_sound("minecraft:entity.fishing_bobber.retrieve", fx);
        let listening = player_hooks::fish_listening();
        let step = |me: &Self, state: i32, caught: i32, catch: &ItemStack, exp: i32| {
            let s = player_hooks::FishStep {
                hook: me.id,
                state,
                hand: Some(hand),
                caught,
                catch,
                exp,
                at: me.pos.to_array(),
            };
            player_hooks::fish(owner, &s)
        };
        let none = ItemStack::empty();
        let mut wear = 0;
        if let BobberState::Hooked(id) = b.state {
            if listening && step(self, fish_state::CAUGHT_ENTITY, id, &none, 0).cancelled {
                return 0;
            }
            fx.push(Effect::Push {
                target: id,
                vel: (player - self.pos) * 0.1,
            });
            wear = 5;
        } else if b.nibble > 0 {
            let luck = b.luck;
            let ctx = LootContext {
                origin: Some(self.pos.to_array()),
                ..Default::default()
            };
            let table = self.fishing_table(luck);
            let d = player - self.pos;
            for stack in roll_loot(table, &ctx, &mut self.rng) {
                let exp = self.rng.next_int(6) + 1;
                let mut it = new_item(0, self.pos, stack.clone(), None, 0, entity_rng());
                let up = d.length().sqrt() * 0.08;
                it.vel = Vec3::new(d.x * 0.1, d.y * 0.1 + up, d.z * 0.1);
                let mut items = vec![it];
                let mut exp = exp;
                if listening {
                    let (left, v) = fresh::show_all(None, items, |names| {
                        let id = names.first().map_or(-1, |n| n.id);
                        step(self, fish_state::CAUGHT_FISH, id, &stack, exp)
                    });
                    items = left;
                    if let Some(v) = v {
                        if v.cancelled {
                            return 0;
                        }
                        exp = v.exp;
                        match v.caught {
                            Some(s) => items.iter_mut().for_each(|i| i.set_item_stack(s.clone())),
                            None => items.clear(),
                        }
                    }
                }
                fx.extend(items.into_iter().map(|i| Effect::Spawn(Box::new(i))));
                if exp > 0 {
                    let at = Vec3::new(player.x, player.y + 0.5, player.z + 0.5);
                    let award = Award::new(at, exp, OrbReason::Fishing)
                        .by(Some(owner), Some(self.uuid))
                        .whole();
                    fx.push(Effect::Game(GameOp::Award(award)));
                }
            }
            wear = 1;
        }
        if b.stuck {
            if listening && step(self, fish_state::IN_GROUND, -1, &none, 0).cancelled {
                return 0;
            }
            wear = 2;
        }
        if wear == 0 && listening && step(self, fish_state::REEL_IN, -1, &none, 0).cancelled {
            return 0;
        }
        self.remove(Gone::Despawn, fx);
        wear
    }

    // Picks junk, fish or treasure by weight and luck.
    fn fishing_table(&mut self, luck: i32) -> &'static str {
        let w = |base: f32, q: f32| (base + q * luck as f32).max(0.0);
        let (junk, fish, treasure) = (w(10.0, -2.0), w(85.0, -1.0), w(5.0, 2.0));
        let mut r = self.rng.next_float() * (junk + fish + treasure);
        if r < junk {
            return "gameplay/fishing/junk";
        }
        r -= junk;
        if r < fish {
            return "gameplay/fishing/fish";
        }
        "gameplay/fishing/treasure"
    }
}
