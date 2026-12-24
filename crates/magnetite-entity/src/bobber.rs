// The fishing bobber, its flight, the bite timers, hooked entities and the catch.

use crate::Gone;
use crate::entity::{Body, Effect, Entity, GameOp, Level, NearEntity, entity_rng};
use crate::fresh;
use crate::gameevent::GameEvent;
use crate::item::new_item;
use crate::loot::{LootContext, LootExtra, roll_loot_with};
use crate::math::{Rng, Vec3, mth};
use crate::orb::{Award, OrbReason};
use crate::player_hooks::{self, fish_state};
use crate::projectile_hooks;
use crate::thing::{BORDER_BOUNCE, Hit, Thing, ThingKind};
use magnetite_data::blocks::{self, Fluid};
use magnetite_data::entity_data::fishing_hook;
use magnetite_data::registries::ITEM;
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::{EntityEvent, LevelParticles};
use magnetite_protocol::types::{ItemStack, MetaValue, Particle, ParticleOptions};
use std::convert::Infallible;
use std::f32::consts::PI;
use std::sync::{Arc, OnceLock};

// Ticks a bobber may lie on the ground.
const LONGEST_LIFE: i32 = 1200;
// Ticks out of the water after which it is open no more.
const MAX_DRY: i32 = 10;
const GRAVITY: f64 = 0.03;
// The client of a hooked player pulls it on this event.
const PULL_EVENT: i8 = 31;

/// Where a bobber is in its life.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BobberState {
    /// Flying through the air.
    Flying,
    /// Floating on water waiting for a bite.
    Bobbing,
    /// Attached to an entity.
    Hooked,
}

/// An entity on a fishing hook.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hooked {
    /// Network id.
    pub id: i32,
    /// A dropped item wears the rod less.
    pub item: bool,
}

/// The player who reels a bobber in.
#[derive(Debug, Clone)]
pub struct Angler {
    /// Network id.
    pub id: i32,
    /// Feet position.
    pub pos: Vec3,
    /// Hand that holds the rod.
    pub hand: u8,
    /// The rod.
    pub rod: ItemStack,
    /// Luck attribute.
    pub luck: f32,
}

/// What reeling a bobber in brought.
#[derive(Debug, Default)]
pub struct Reel {
    /// Damage the rod takes.
    pub wear: i32,
    /// The loot once something was on the hook.
    pub catch: Option<Vec<ItemStack>>,
}

/// State of a fishing bobber.
#[derive(Debug, Clone)]
pub struct BobberData {
    /// Current state.
    pub state: BobberState,
    /// The entity on the hook.
    pub hooked: Option<Hooked>,
    /// Wide and deep enough water around it lets treasure bite.
    pub open_water: bool,
    nibble: i32,
    until_lured: i32,
    until_hooked: i32,
    luck: i32,
    // Ticks the rod takes off the wait.
    lure: i32,
    // Ticks on the ground.
    life: i32,
    fish_angle: f32,
    out_of_water: i32,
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
}

/// A new bobber cast by a player from its eyes.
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
    let turn = f64::from(-yaw.to_radians() - PI);
    let tilt = f64::from(-pitch.to_radians());
    let (y_cos, y_sin) = (f64::from(mth::cos(turn)), f64::from(mth::sin(turn)));
    let (x_cos, x_sin) = (-mth::cos(tilt), mth::sin(tilt));
    let from = Vec3::new(eye.x - y_sin * 0.3, eye.y, eye.z - y_cos * 0.3);
    let mut e = Entity::new(
        kind,
        id,
        from,
        Rng::new(rng.next_long() as u64),
        Body::Thing(Box::new(Thing {
            owner: Some(owner),
            owner_is_player: true,
            owner_uuid: None,
            age: 0,
            kind: ThingKind::Bobber(Box::new(BobberData {
                state: BobberState::Flying,
                hooked: None,
                open_water: true,
                nibble: 0,
                until_lured: 0,
                until_hooked: 0,
                luck: luck.max(0),
                lure: lure.max(0),
                life: 0,
                fish_angle: 0.0,
                out_of_water: 0,
                api: FishingApi::default(),
            })),
            api: Default::default(),
        })),
    );
    let rise = f64::from((-(x_sin / x_cos)).clamp(-5.0, 5.0));
    let way = Vec3::new(-y_sin, rise, -y_cos);
    let pace = 0.6 / way.length();
    let mut push = || pace + rng.triangle(0.5, 0.0103365);
    e.vel = Vec3::new(way.x * push(), way.y * push(), way.z * push());
    let flat = e.vel.horizontal_distance_sqr().sqrt();
    e.yaw = e.vel.x.atan2(e.vel.z).to_degrees() as f32;
    e.pitch = e.vel.y.atan2(flat).to_degrees() as f32;
    e.spawn_data = owner;
    e.sync_velocity = true;
    e
}

// Fluid height of the water in a block.
fn water_height(level: &impl Level, [x, y, z]: [i32; 3]) -> f64 {
    let state = level.block(x, y, z);
    if blocks::fluid(state) != Fluid::Water {
        0.0
    } else if blocks::fluid(level.block(x, y + 1, z)) == Fluid::Water {
        1.0
    } else {
        f64::from(blocks::fluid_own_height(state))
    }
}

// What a layer of blocks around a bobber holds.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Layer {
    Above,
    Inside,
    Other,
}

fn layer_of(level: &impl Level, [x, y, z]: [i32; 3]) -> Layer {
    let state = level.block(x, y, z);
    let lily = || blocks::block_of_state(state).is_some_and(|b| b.name == "minecraft:lily_pad");
    if blocks::is_air_state(state) || lily() {
        return Layer::Above;
    }
    let source = blocks::fluid(state) == Fluid::Water
        && blocks::fluid_property(state, "source") == Some(1)
        && blocks::collision_boxes(state).is_empty();
    if source { Layer::Inside } else { Layer::Other }
}

// True when only water lies below a bobber and only air above it.
fn in_open_water(level: &impl Level, [x, y, z]: [i32; 3]) -> bool {
    let mut before = Layer::Other;
    for dy in -1..=2 {
        let mut cells = (-2..=2).flat_map(|dz| (-2..=2).map(move |dx| (dx, dz)));
        let layer = layer_of(level, [x, y + dy, z]);
        if !cells.all(|(dx, dz)| layer_of(level, [x + dx, y + dy, z + dz]) == layer) {
            return false;
        }
        match layer {
            Layer::Above if before == Layer::Other => return false,
            Layer::Inside if before == Layer::Above => return false,
            Layer::Other => return false,
            _ => {}
        }
        before = layer;
    }
    true
}

// Shows particles on the water.
fn ripple(name: &str, at: Vec3, count: i32, spread: [f32; 3], speed: f32, fx: &mut Vec<Effect>) {
    let packet = LevelParticles {
        particle: Particle::named(name, ParticleOptions::None),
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
        packet: Arc::new(packet.to_bytes()),
    });
}

// Dropped items.
pub(crate) fn is_item(kind: u32) -> bool {
    magnetite_data::entities::by_id(kind).is_some_and(|k| k.name == "minecraft:item")
}

impl<P> Entity<P> {
    fn bobber(&mut self) -> Option<&mut BobberData> {
        match &mut self.thing_mut()?.kind {
            ThingKind::Bobber(b) => Some(b),
            _ => None,
        }
    }

    /// Where a bobber is in its life and what it caught.
    pub fn bobber_data(&self) -> Option<&BobberData> {
        match &self.thing()?.kind {
            ThingKind::Bobber(b) => Some(b),
            _ => None,
        }
    }

    // True while the owner is close and holds a fishing rod.
    fn fished_by(&self, level: &impl Level, owner: i32) -> bool {
        static ROD: OnceLock<Option<u32>> = OnceLock::new();
        let rod = *ROD.get_or_init(|| ITEM.id("fishing_rod"));
        let reach = self
            .bobber_data()
            .map_or(32.0, |b| f64::from(b.api.max_distance));
        level
            .player(owner)
            .is_some_and(|p| p.pos.distance_sqr(self.pos) <= reach * reach)
            && level.holds(owner, &|item| Some(item as u32) == rod)
    }

    /// One tick of a fishing bobber.
    pub(crate) fn tick_bobber(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let owner = self.thing().and_then(|t| t.owner);
        let Some(owner) = owner.filter(|&o| self.fished_by(level, o)) else {
            self.remove(Gone::Despawn, fx);
            return;
        };
        let on_ground = self.on_ground;
        let Some(b) = self.bobber() else {
            return;
        };
        b.life = if on_ground { b.life + 1 } else { 0 };
        let (life, state, hooked) = (b.life, b.state, b.hooked);
        if life >= LONGEST_LIFE {
            self.remove(Gone::Despawn, fx);
            return;
        }
        self.base_fluids(level);
        let cell = [self.pos.x, self.pos.y, self.pos.z].map(mth::floor);
        let height = water_height(level, cell);
        match state {
            BobberState::Flying if hooked.is_some() => {
                self.vel = Vec3::ZERO;
                self.set_bobber_state(BobberState::Hooked);
                return;
            }
            BobberState::Flying if height > 0.0 => {
                self.vel = self.vel.multiply(0.3, 0.2, 0.3);
                self.set_bobber_state(BobberState::Bobbing);
                return;
            }
            BobberState::Flying => self.hit_on_path(level, fx),
            BobberState::Hooked => {
                self.follow_hooked(level);
                return;
            }
            BobberState::Bobbing => self.bob(level, owner, (cell, height), fx),
        }
        let free = self.bobber_data().is_some_and(|b| b.hooked.is_none());
        if height <= 0.0 && !self.on_ground && free {
            self.vel.y -= GRAVITY;
        }
        let (_, landed) = self.move_self(level, self.vel, 0.0, false);
        self.touch_events(level, landed, fx);
        self.point_along_velocity();
        if state == BobberState::Flying && (self.on_ground || self.horizontal_collision) {
            self.vel = Vec3::ZERO;
        }
        self.vel = self.vel * 0.92;
        self.needs_sync = true;
    }

    fn set_bobber_state(&mut self, s: BobberState) {
        if self.bobber().is_some_and(|b| b.state != s) {
            let name = match s {
                BobberState::Flying => "UNHOOKED",
                BobberState::Hooked => "HOOKED_ENTITY",
                BobberState::Bobbing => "BOBBING",
            };
            crate::work_hooks::bobber(self, name);
        }
        if let Some(b) = self.bobber() {
            b.state = s;
        }
    }

    // Stays on the entity it caught until that is gone.
    fn follow_hooked(&mut self, level: &impl Level) {
        let Some(h) = self.bobber().and_then(|b| b.hooked) else {
            return;
        };
        if let Some(n) = level.entity(h.id).filter(|n| n.alive) {
            let up = f64::from(n.size.height) * 0.8;
            self.pos = Vec3::new(n.pos.x, n.pos.y + up, n.pos.z);
            self.needs_sync = true;
        } else {
            self.hook_entity(None);
            self.set_bobber_state(BobberState::Flying);
        }
    }

    // Hooks an entity or stops at a block in the way.
    fn hit_on_path(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let (from, to) = (self.pos, self.pos + self.vel);
        self.check_left_owner(level);
        let grace = self.thing().is_some_and(|t| !t.left_owner());
        match self.find_hit(level, to, grace) {
            Some(Hit::Entity(at, n)) if !projectile_hooks::hit(self, Some(n.id), || None) => {
                self.bobber_meets(n, at, fx);
            }
            Some(Hit::Block(stop)) => {
                let cancelled = projectile_hooks::hit(self, None, || stop.block(level, from, to));
                let (way, at) = (self.vel, stop.at);
                if stop.border.is_some() {
                    if !cancelled {
                        self.reverse(BORDER_BOUNCE);
                    }
                    return;
                }
                if cancelled {
                    self.land_event(level, at, way, fx);
                } else {
                    self.strike_block(level, &stop, way, fx);
                }
                self.vel = way.normalize() * at.distance_sqr(from);
            }
            // A cancelled hit leaves the bobber flying.
            Some(Hit::Entity(..)) | None => {}
        }
    }

    // Hooks an entity the bobber hit.
    pub(crate) fn bobber_meets(&mut self, n: NearEntity, at: Vec3, fx: &mut Vec<Effect>) {
        if self.deflected_by(&n, fx) {
            return;
        }
        self.redirect_hit(&n, fx);
        let item = is_item(n.kind);
        self.hook_entity(Some(Hooked { id: n.id, item }));
        self.game_event_at(GameEvent::ProjectileLand, at.to_array(), None, fx);
    }

    // Floats on the water and waits for a fish.
    fn bob(
        &mut self,
        level: &impl Level,
        owner: i32,
        (cell, height): ([i32; 3], f64),
        fx: &mut Vec<Effect>,
    ) {
        let v = self.vel;
        let mut force = self.pos.y + v.y - f64::from(cell[1]) - height;
        if force.abs() < 0.01 && force != 0.0 {
            force += force.signum() * 0.1;
        }
        let pull = force * f64::from(self.rng.next_float()) * 0.2;
        self.vel = Vec3::new(v.x * 0.9, v.y - pull, v.z * 0.9);
        let wet = height > 0.0;
        let Some(b) = self.bobber() else {
            return;
        };
        b.open_water = b.nibble <= 0 && b.until_hooked <= 0
            || b.open_water && b.out_of_water < MAX_DRY && in_open_water(level, cell);
        let step = if wet { -1 } else { 1 };
        b.out_of_water = (b.out_of_water + step).clamp(0, MAX_DRY);
        let biting = b.nibble > 0;
        if wet {
            if biting {
                let dip = self.rng.next_float() * self.rng.next_float();
                self.vel.y -= 0.1 * f64::from(dip);
            }
            self.catch_fish(level, owner, [cell[0], cell[1] + 1, cell[2]], fx);
        }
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
            if left > 0 {
                self.show_fish(level, left, fx);
            } else if !self.fish_step(owner, player_hooks::fish_state::BITE) {
                // A cancelled bite leaves both timers out.
                let swing = self.rng.next_float() - self.rng.next_float();
                let pitch = 1.0 + swing * 0.4;
                self.sound_at("minecraft:entity.fishing_bobber.splash", 0.25, pitch, fx);
                let at = Vec3::new(self.pos.x, self.pos.y + 0.5, self.pos.z);
                let wide = self.kind.width;
                let count = (1.0 + wide * 20.0) as i32;
                for name in ["minecraft:bubble", "minecraft:fishing"] {
                    ripple(name, at, count, [wide, 0.0, wide], 0.2, fx);
                }
                self.vel.y = f64::from(-0.4 * (self.rng.next_float() * 0.4 + 0.6));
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
            self.tease(level, left, fx);
            if left <= 0 {
                // A cancelled lure waits again like a fresh cast.
                if self.fish_step(owner, player_hooks::fish_state::LURED) {
                    let t = self.lured_wait(&api, lure);
                    if let Some(b) = self.bobber() {
                        b.until_lured = t;
                    }
                    return;
                }
                let (low, high) = api.lure_angle;
                let angle = low + self.rng.next_float() * (high - low).max(0.0);
                let wait = self.rng.int_between(api.lure_time.0, api.lure_time.1);
                if let Some(b) = self.bobber() {
                    b.fish_angle = angle;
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

    // The trail of the fish that swims up.
    fn show_fish(&mut self, level: &impl Level, left: i32, fx: &mut Vec<Effect>) {
        let drift = self.rng.triangle(0.0, 9.188) as f32;
        let Some(b) = self.bobber() else {
            return;
        };
        b.fish_angle += drift;
        let angle = f64::from(b.fish_angle.to_radians());
        let (sin, cos) = (mth::sin(angle), mth::cos(angle));
        let far = left as f32 * 0.1;
        let Some(at) = self.on_water(level, sin * far, cos * far) else {
            return;
        };
        if self.rng.next_float() < 0.15 {
            let low = Vec3::new(at.x, at.y - 0.1, at.z);
            ripple("minecraft:bubble", low, 1, [sin, 0.1, cos], 0.0, fx);
        }
        let (x, z) = (sin * 0.04, cos * 0.04);
        ripple("minecraft:fishing", at, 0, [z, 0.01, -x], 1.0, fx);
        ripple("minecraft:fishing", at, 0, [-z, 0.01, x], 1.0, fx);
    }

    // Splashes of fish around the bobber that grow before one comes.
    fn tease(&mut self, level: &impl Level, left: i32, fx: &mut Vec<Effect>) {
        let more = match left {
            ..20 => (20 - left) as f32 * 0.05,
            20..40 => (40 - left) as f32 * 0.02,
            40..60 => (60 - left) as f32 * 0.01,
            _ => 0.0,
        };
        if self.rng.next_float() >= 0.15 + more {
            return;
        }
        let angle = f64::from((self.rng.next_float() * 360.0).to_radians());
        let far = (25.0 + self.rng.next_float() * 35.0) * 0.1;
        if let Some(at) = self.on_water(level, mth::sin(angle) * far, mth::cos(angle) * far) {
            let count = 2 + self.rng.next_int(2);
            ripple("minecraft:splash", at, count, [0.1, 0.0, 0.1], 0.0, fx);
        }
    }

    // A point on the surface beside the bobber with water below it.
    fn on_water(&self, level: &impl Level, x: f32, z: f32) -> Option<Vec3> {
        let top = self.pos.y.floor() + 1.0;
        let at = Vec3::new(self.pos.x + f64::from(x), top, self.pos.z + f64::from(z));
        let cell = [at.x, at.y - 1.0, at.z].map(mth::floor);
        let state = level.block(cell[0], cell[1], cell[2]);
        let source = blocks::fluid_property(state, "source") == Some(1);
        (blocks::fluid(state) == Fluid::Water && source).then_some(at)
    }

    // A fresh wait less the lure time.
    fn lured_wait(&mut self, api: &FishingApi, lure: i32) -> i32 {
        let t = self.rng.int_between(api.wait.0, api.wait.1);
        let cut = match (api.apply_lure, lure >= api.wait.1) {
            (false, _) => 0,
            (true, true) => t - 1,
            (true, false) => lure,
        };
        t - cut
    }

    /// Lets a bobber wait for a new fish.
    pub fn reset_fishing(&mut self) {
        let Some((api, lure)) = self.bobber_data().map(|b| (b.api, b.lure)) else {
            return;
        };
        let wait = self.lured_wait(&api, lure);
        if let Some(b) = self.bobber() {
            b.until_lured = wait;
            b.until_hooked = 0;
        }
    }

    /// Hooks an entity or lets it go.
    pub fn hook_entity(&mut self, target: Option<Hooked>) {
        if let Some(b) = self.bobber() {
            b.hooked = target;
        }
        let shown = MetaValue::Int(target.map_or(0, |h| h.id + 1));
        self.meta.set(fishing_hook::DATA_HOOKED_ENTITY.index, shown);
    }

    /// Mutable bobber data.
    pub fn bobber_data_mut(&mut self) -> Option<&mut BobberData> {
        self.bobber()
    }

    /// Pulls what is on the hook towards a point.
    pub fn pull_hooked(&self, to: Vec3, fx: &mut Vec<Effect>) -> bool {
        let Some(h) = self.bobber_data().and_then(|b| b.hooked) else {
            return false;
        };
        fx.push(Effect::Push {
            target: h.id,
            vel: (to - self.pos) * 0.1,
        });
        true
    }

    /// Reels the bobber in and tells plugins each step.
    pub fn reel_in(&mut self, by: &Angler, fx: &mut Vec<Effect>) -> Reel {
        let mut reel = Reel::default();
        if self.removed {
            return reel;
        }
        let Some((hooked, nibble, luck)) = self.bobber_data().map(|b| (b.hooked, b.nibble, b.luck))
        else {
            return reel;
        };
        let listening = player_hooks::fish_listening();
        let step = |me: &Self, state: i32, caught: i32, catch: &ItemStack, exp: i32| {
            let s = player_hooks::FishStep {
                hook: me.id,
                state,
                hand: Some(by.hand),
                caught,
                catch,
                exp,
                at: me.pos.to_array(),
            };
            player_hooks::fish(by.id, &s)
        };
        let none = ItemStack::empty();
        let mut wear = 0;
        if let Some(h) = hooked {
            if listening && step(self, fish_state::CAUGHT_ENTITY, h.id, &none, 0).cancelled {
                return reel;
            }
            self.pull_hooked(by.pos, fx);
            reel.catch = Some(Vec::new());
            let pulled = EntityEvent {
                entity_id: self.id,
                event: PULL_EVENT,
            };
            fx.push(Effect::Tracking {
                id: self.id,
                packet: Arc::new(pulled.to_bytes()),
            });
            wear = if h.item { 3 } else { 5 };
        } else if nibble > 0 {
            let me = self.loot_entity();
            let ctx = LootContext {
                this: Some(&me),
                origin: Some(self.pos.to_array()),
                tool: Some(&by.rod),
                ..Default::default()
            };
            let extra = LootExtra {
                luck: luck as f32 + by.luck,
                ..Default::default()
            };
            let loot = roll_loot_with("gameplay/fishing", &ctx, &extra, &mut self.rng);
            reel.catch = Some(loot.clone());
            let d = by.pos - self.pos;
            for stack in loot {
                let mut exp = self.rng.next_int(6) + 1;
                let mut it = new_item(0, self.pos, stack.clone(), None, 0, entity_rng());
                let up = d.length().sqrt() * 0.08;
                it.vel = Vec3::new(d.x * 0.1, d.y * 0.1 + up, d.z * 0.1);
                let mut items = vec![it];
                if listening {
                    let (left, v) = fresh::show_all(None, items, |names| {
                        let id = names.first().map_or(-1, |n| n.id);
                        step(self, fish_state::CAUGHT_FISH, id, &stack, exp)
                    });
                    items = left;
                    if let Some(v) = v {
                        if v.cancelled {
                            return reel;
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
                    let at = Vec3::new(by.pos.x, by.pos.y + 0.5, by.pos.z + 0.5);
                    let award = Award::new(at, exp, OrbReason::Fishing)
                        .by(Some(by.id), Some(self.uuid))
                        .whole();
                    fx.push(Effect::Game(GameOp::Award(award)));
                }
            }
            wear = 1;
        }
        if self.on_ground {
            if listening && step(self, fish_state::IN_GROUND, -1, &none, 0).cancelled {
                return reel;
            }
            wear = 2;
        }
        if wear == 0 && listening && step(self, fish_state::REEL_IN, -1, &none, 0).cancelled {
            return reel;
        }
        self.remove(Gone::Despawn, fx);
        reel.wear = wear;
        reel
    }
}

#[cfg(test)]
#[path = "bobber_tests.rs"]
mod tests;
