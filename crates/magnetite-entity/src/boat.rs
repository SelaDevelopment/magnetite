// Boats, chest boats and rafts.

use crate::Gone;
use crate::entity::{DamageSource, Effect, Entity, Level, kind_name};
use crate::ext::{Ext, in_entity_tag, make, prop};
use crate::math::{Aabb, Rng, Vec3, mth};
use crate::physics::BlockView;
use crate::push::MAX_PUSHES;
use crate::ride::VehicleOp;
use crate::vehicle_events::Ref;
use magnetite_data::blocks::{self, Fluid};
use magnetite_data::entities;
use magnetite_protocol::types::{ItemStack, MetaValue};
use std::convert::Infallible;

const HURT: u8 = 8;
const HURT_DIR: u8 = 9;
const DAMAGE: u8 = 10;
const PADDLE_LEFT: u8 = 11;
const PADDLE_RIGHT: u8 = 12;
const BUBBLE_TIME: u8 = 13;

/// How a boat sits in the world.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoatStatus {
    /// Floating on water.
    InWater,
    /// Below the surface of still water.
    UnderWater,
    /// Below the surface of flowing water.
    UnderFlowingWater,
    /// Resting on the ground.
    OnLand,
    /// Falling.
    InAir,
}

/// State of a boat.
#[derive(Debug, Clone)]
pub struct BoatData {
    /// Has a chest.
    pub chest: bool,
    /// Bamboo raft.
    pub raft: bool,
    /// Current status.
    pub status: BoatStatus,
    /// Status of the previous tick.
    pub old_status: BoatStatus,
    /// Water surface height the boat floats at.
    pub water_level: f64,
    /// Friction of the ground below.
    pub land_friction: f32,
    /// Vertical speed before the last move.
    pub last_yd: f64,
    /// Ticks spent under water.
    pub out_of_control: f32,
    /// Ticks of hurt shake.
    pub hurt_time: i32,
    /// Direction of the shake.
    pub hurt_dir: i32,
    /// Accumulated damage.
    pub damage: f32,
    /// Ticks above a bubble column.
    pub bubble_time: i32,
    /// Above a bubble column this tick.
    pub above_bubble: bool,
    /// The column pulls down.
    pub bubble_down: bool,
    /// How far each paddle has turned.
    pub paddles: [f32; 2],
    /// Chest contents.
    pub items: Vec<ItemStack>,
    /// Bukkit boat fields.
    pub api: BoatApi,
}

impl BoatData {
    /// True below the surface.
    pub fn sunk(&self) -> bool {
        matches!(
            self.status,
            BoatStatus::UnderWater | BoatStatus::UnderFlowingWater
        )
    }
}

/// The legacy Bukkit boat fields with their CraftBukkit defaults.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoatApi {
    /// Top speed.
    pub max_speed: f64,
    /// Slowdown with a rider.
    pub occupied_deceleration: f64,
    /// Slowdown without a rider.
    pub unoccupied_deceleration: f64,
    /// Moves on land like on water.
    pub work_on_land: bool,
}

impl Default for BoatApi {
    fn default() -> Self {
        Self {
            max_speed: 0.4,
            occupied_deceleration: 0.2,
            unoccupied_deceleration: -1.0,
            work_on_land: false,
        }
    }
}

/// A boat, chest boat or raft of a type name.
pub fn new_boat(id: i32, name: &str, pos: Vec3, yaw: f32, rng: Rng) -> Entity<Infallible> {
    let chest = name.contains("chest");
    let data = BoatData {
        chest,
        raft: name
            .strip_prefix("minecraft:")
            .unwrap_or(name)
            .contains("raft"),
        status: BoatStatus::InAir,
        old_status: BoatStatus::InAir,
        water_level: 0.0,
        land_friction: 0.0,
        last_yd: 0.0,
        out_of_control: 0.0,
        hurt_time: 0,
        hurt_dir: 1,
        damage: 0.0,
        bubble_time: 0,
        above_bubble: false,
        bubble_down: false,
        paddles: [0.0; 2],
        items: if chest {
            vec![ItemStack::empty(); 27]
        } else {
            Vec::new()
        },
        api: BoatApi::default(),
    };
    let mut e = make(name, id, pos, rng, Ext::Boat(Box::new(data)));
    e.yaw = yaw;
    e.head_yaw = yaw;
    e.meta.init(HURT, MetaValue::Int(0));
    e.meta.init(HURT_DIR, MetaValue::Int(1));
    e.meta.init(DAMAGE, MetaValue::Float(0.0));
    e.meta.init(PADDLE_LEFT, MetaValue::Boolean(false));
    e.meta.init(PADDLE_RIGHT, MetaValue::Boolean(false));
    e.meta.init(BUBBLE_TIME, MetaValue::Int(0));
    e
}

/// How water covers the top of a boat.
pub(crate) fn submerged(view: &impl BlockView, b: &Aabb) -> Option<BoatStatus> {
    let max_y = b.max.y + 0.001;
    let (x0, x1) = (mth::floor(b.min.x), b.max.x.ceil() as i32);
    let (y0, y1) = (mth::floor(b.max.y), max_y.ceil() as i32);
    let (z0, z1) = (mth::floor(b.min.z), b.max.z.ceil() as i32);
    let mut under = false;
    for x in x0..x1 {
        for y in y0..y1 {
            for z in z0..z1 {
                if let Some((h, source)) = water_at(view, x, y, z)
                    && max_y < y as f64 + h
                {
                    if !source {
                        return Some(BoatStatus::UnderFlowingWater);
                    }
                    under = true;
                }
            }
        }
    }
    under.then_some(BoatStatus::UnderWater)
}

// Water in a cell as its surface height.
fn water_at(view: &impl BlockView, x: i32, y: i32, z: i32) -> Option<(f64, bool)> {
    let s = view.block(x, y, z);
    if blocks::fluid(s) != Fluid::Water {
        return None;
    }
    let under_water = blocks::fluid(view.block(x, y + 1, z)) == Fluid::Water;
    let h = if under_water {
        1.0
    } else {
        blocks::fluid_own_height(s) as f64
    };
    let source = prop(s, "level").is_none_or(|l| l == "0");
    Some((h, source))
}

impl<P> Entity<P> {
    /// Sets the paddle state shown to clients.
    pub fn set_paddles(&mut self, left: bool, right: bool) {
        self.meta.set(PADDLE_LEFT, MetaValue::Boolean(left));
        self.meta.set(PADDLE_RIGHT, MetaValue::Boolean(right));
    }

    /// True if a player drives this boat.
    pub fn boat_driven(&self) -> bool {
        self.player_rider && matches!(self.ext(), Some(Ext::Boat(_)))
    }

    fn check_in_water(&self, view: &impl BlockView, data: &mut BoatData) -> bool {
        let b = self.bbox();
        let (x0, x1) = (mth::floor(b.min.x), b.max.x.ceil() as i32);
        let (y0, y1) = (mth::floor(b.min.y), (b.min.y + 0.001).ceil() as i32);
        let (z0, z1) = (mth::floor(b.min.z), b.max.z.ceil() as i32);
        let mut in_water = false;
        data.water_level = f64::MIN;
        for x in x0..x1 {
            for y in y0..y1 {
                for z in z0..z1 {
                    if let Some((h, _)) = water_at(view, x, y, z) {
                        let top = y as f64 + h;
                        data.water_level = data.water_level.max(top);
                        in_water |= b.min.y < top;
                    }
                }
            }
        }
        in_water
    }

    // Average friction of the blocks under the boat.
    fn ground_friction(&self, view: &impl BlockView) -> f32 {
        let bb = self.bbox();
        let below = Aabb::new(
            Vec3::new(bb.min.x, bb.min.y - 0.001, bb.min.z),
            Vec3::new(bb.max.x, bb.min.y, bb.max.z),
        );
        let (x0, x1) = (mth::floor(below.min.x) - 1, below.max.x.ceil() as i32 + 1);
        let (y0, y1) = (mth::floor(below.min.y) - 1, below.max.y.ceil() as i32 + 1);
        let (z0, z1) = (mth::floor(below.min.z) - 1, below.max.z.ceil() as i32 + 1);
        let mut friction = 0.0f32;
        let mut count = 0;
        for x in x0..x1 {
            for z in z0..z1 {
                let edges = i32::from(x == x0 || x == x1 - 1) + i32::from(z == z0 || z == z1 - 1);
                if edges == 2 {
                    continue;
                }
                for y in y0..y1 {
                    if edges > 0 && (y == y0 || y == y1 - 1) {
                        continue;
                    }
                    let s = view.block(x, y, z);
                    if blocks::block_of_state(s).is_some_and(|b| b.name == "minecraft:lily_pad") {
                        continue;
                    }
                    let base = Vec3::new(x as f64, y as f64, z as f64);
                    let hit = blocks::collision_boxes(s).iter().any(|c| {
                        Aabb::new(
                            base + Vec3::new(c[0], c[1], c[2]),
                            base + Vec3::new(c[3], c[4], c[5]),
                        )
                        .intersects(&below)
                    });
                    if hit {
                        friction += blocks::movement(s).friction;
                        count += 1;
                    }
                }
            }
        }
        friction / count as f32
    }

    fn boat_status(&self, view: &impl BlockView, data: &mut BoatData) -> BoatStatus {
        if let Some(s) = submerged(view, &self.bbox()) {
            data.water_level = self.bbox().max.y;
            return s;
        }
        if self.check_in_water(view, data) {
            return BoatStatus::InWater;
        }
        let f = self.ground_friction(view);
        if f > 0.0 {
            data.land_friction = f;
            BoatStatus::OnLand
        } else {
            BoatStatus::InAir
        }
    }

    fn water_level_above(&self, view: &impl BlockView, data: &BoatData) -> f64 {
        let b = self.bbox();
        let (x0, x1) = (mth::floor(b.min.x), b.max.x.ceil() as i32);
        let (y0, y1) = (mth::floor(b.max.y), (b.max.y - data.last_yd).ceil() as i32);
        let (z0, z1) = (mth::floor(b.min.z), b.max.z.ceil() as i32);
        for y in y0..y1 {
            let mut h = 0.0f64;
            'cell: for x in x0..x1 {
                for z in z0..z1 {
                    if let Some((wh, _)) = water_at(view, x, y, z) {
                        h = h.max(wh);
                    }
                    if h >= 1.0 {
                        continue 'cell;
                    }
                }
            }
            if h < 1.0 {
                return y as f64 + h;
            }
        }
        (y1 + 1) as f64
    }

    fn float_boat(&mut self, view: &impl BlockView, data: &mut BoatData) {
        let gravity = if self.no_gravity { 0.0 } else { 0.04 };
        let mut vspeed = -gravity;
        let mut buoyancy = 0.0;
        let inv_friction: f32;
        let height = self.kind.height as f64;
        if data.old_status == BoatStatus::InAir
            && data.status != BoatStatus::InAir
            && data.status != BoatStatus::OnLand
        {
            data.water_level = self.pos.y + height;
            let target_y = self.water_level_above(view, data) - height + 0.101;
            let moved = self
                .bbox()
                .move_by(Vec3::new(0.0, target_y - self.pos.y, 0.0));
            if self.no_collision(view, &moved) {
                self.pos.y = target_y;
                self.vel = self.vel.multiply(1.0, 0.0, 1.0);
                data.last_yd = 0.0;
            }
            data.status = BoatStatus::InWater;
            return;
        }
        match data.status {
            BoatStatus::InWater => {
                buoyancy = (data.water_level - self.pos.y) / height;
                inv_friction = 0.9;
            }
            BoatStatus::UnderFlowingWater => {
                vspeed = -7.0e-4;
                inv_friction = 0.9;
            }
            BoatStatus::UnderWater => {
                buoyancy = 0.009_999_999_776_482_582;
                inv_friction = 0.45;
            }
            BoatStatus::InAir => inv_friction = 0.9,
            BoatStatus::OnLand => {
                inv_friction = data.land_friction;
                if self.player_rider {
                    data.land_friction /= 2.0;
                }
            }
        }
        let f = inv_friction as f64;
        self.vel = Vec3::new(self.vel.x * f, self.vel.y + vspeed, self.vel.z * f);
        if buoyancy > 0.0 {
            self.vel.y = (self.vel.y + buoyancy * (0.04 / 0.65)) * 0.75;
        }
    }

    // A bubble column under the surface pulls or lifts the boat after a delay.
    fn bubble_column(&mut self, data: &mut BoatData, fx: &mut Vec<Effect>) {
        if !data.above_bubble {
            data.bubble_time = 0;
        }
        if data.bubble_time > 0 {
            data.bubble_time -= 1;
            if data.bubble_time == 0 {
                let down = data.bubble_down;
                if down {
                    fx.push(Effect::Vehicle(VehicleOp::Eject { vehicle: self.id }));
                }
                self.broadcast_event(if down { 71 } else { 72 }, fx);
                // The client of a driver lifts the boat itself.
                if down {
                    self.vel.y -= 0.7;
                } else if !self.player_rider {
                    self.vel.y = 0.6;
                }
            }
            data.above_bubble = false;
        }
        self.meta.set(BUBBLE_TIME, MetaValue::Int(data.bubble_time));
    }

    /// Finds out what a fresh boat floats or stands on.
    pub fn place_boat(&mut self, view: &impl BlockView) {
        self.with_ext(|e, x| {
            if let Ext::Boat(b) = x {
                b.status = e.boat_status(view, b);
                b.old_status = b.status;
            }
        });
    }

    /// One tick of a boat on the server.
    pub(crate) fn tick_boat(
        &mut self,
        view: &impl Level,
        data: &mut BoatData,
        fx: &mut Vec<Effect>,
    ) {
        self.start_way();
        data.old_status = data.status;
        data.status = self.boat_status(view, data);
        if data.sunk() {
            data.out_of_control += 1.0;
        } else {
            data.out_of_control = 0.0;
        }
        if data.out_of_control >= 60.0 && self.is_vehicle() {
            fx.push(Effect::Vehicle(VehicleOp::Eject { vehicle: self.id }));
        }
        if data.hurt_time > 0 {
            data.hurt_time -= 1;
            self.meta.set(HURT, MetaValue::Int(data.hurt_time));
        }
        if data.damage > 0.0 {
            data.damage -= 1.0;
            self.meta.set(DAMAGE, MetaValue::Float(data.damage));
        }
        if self.player_rider {
            self.update_fluids(view);
        } else {
            self.base_fluids(view);
        }
        if self.player_rider {
            // The riding player's client simulates the boat and reports its position.
            self.vel = Vec3::ZERO;
        } else {
            self.set_paddles(false, false);
            self.float_boat(view, data);
            data.last_yd = self.vel.y;
            let v = self.vel;
            let (moved, _) = self.move_self(view, v, 0.0, false);
            self.touch_events(view, 0.0, fx);
            self.movement_events(view, moved.movement, fx);
            self.needs_sync = self.needs_sync || self.vel.length_sqr() > 1.0e-4;
        }
        self.bubble_column(data, fx);
        self.paddle(data, fx);
        self.boat_crowd(view, data, fx);
        self.shoved_by_living(view, false);
    }

    // Turns the paddles in use and lets them sound once per round.
    fn paddle(&mut self, data: &mut BoatData, fx: &mut Vec<Effect>) {
        use std::f32::consts::{FRAC_PI_4, FRAC_PI_8, TAU};
        let shown = |index| self.meta.get(index) == Some(&MetaValue::Boolean(true));
        let used = [shown(PADDLE_LEFT), shown(PADDLE_RIGHT)].map(|on| on && self.player_rider);
        for (side, used) in used.into_iter().enumerate() {
            if !used {
                data.paddles[side] = 0.0;
                continue;
            }
            let at = data.paddles[side];
            let sound = match data.status {
                BoatStatus::OnLand => Some("minecraft:entity.boat.paddle_land"),
                BoatStatus::InAir => None,
                _ => Some("minecraft:entity.boat.paddle_water"),
            };
            let turned = at % TAU <= FRAC_PI_4 && (at + FRAC_PI_8) % TAU >= FRAC_PI_4;
            if let Some(sound) = sound.filter(|_| turned && !self.is_silent()) {
                let view = mth::view_vector(self.yaw, self.pitch);
                let out = if side == 1 { 1.0 } else { -1.0 };
                let pos = self.pos + Vec3::new(-view.z * out, 0.0, view.x * out);
                let pitch = 0.8 + 0.4 * self.rng.next_float();
                let seed = self.rng.next_long();
                if let Some(packet) =
                    crate::sound::sound_packet(sound, crate::sound::NEUTRAL, pos, 1.0, pitch, seed)
                {
                    fx.push(Effect::Sound { pos, packet });
                }
            }
            data.paddles[side] += FRAC_PI_8;
        }
    }

    // Takes mobs aboard and pushes everything else away.
    fn boat_crowd(&mut self, view: &impl Level, data: &BoatData, fx: &mut Vec<Effect>) {
        let own = self.bbox();
        let mut near = Vec::new();
        view.touching(&own.inflate(0.2, -0.01, 0.2), self.id, &mut near);
        let most = if data.chest { 1 } else { 2 };
        let mut aboard = self.passengers.len();
        let mut pushed = 0;
        for n in near.iter().filter(|n| n.contact.pushable) {
            if self.rides_with(n) || !view.may_push(self.id, n.id) {
                continue;
            }
            let boards = !self.player_rider
                && aboard < most
                && n.contact.vehicle.is_none()
                && n.size.width < self.kind.width
                && entities::by_id(n.kind).is_some_and(|i| i.is_living())
                && !in_entity_tag(n.kind, "minecraft:cannot_be_pushed_onto_boats");
            if boards {
                fx.push(Effect::Vehicle(VehicleOp::Mount {
                    passenger: n.id,
                    vehicle: self.id,
                    force: false,
                }));
                aboard += 1;
                continue;
            }
            let low = n.bbox().min.y;
            let kind = kind_name(n.kind);
            let reaches = if kind.ends_with("boat") || kind.ends_with("raft") {
                low < own.max.y
            } else {
                low <= own.min.y
            };
            if !reaches || pushed == MAX_PUSHES {
                continue;
            }
            pushed += 1;
            if !crate::vehicle_events::collision(Ref::of(self), n.met()).no_push
                && !crate::body_hooks::collide(self, n.who())
            {
                self.part_from(n, aboard > 0, fx);
            }
        }
    }

    /// Damage to a boat.
    pub(crate) fn hurt_boat(
        &mut self,
        data: &mut BoatData,
        src: &DamageSource,
        amount: f32,
        fx: &mut Vec<Effect>,
    ) -> bool {
        if self.removed {
            return true;
        }
        let me = crate::vehicle_events::Ref::of(self);
        let Some(amount) = crate::vehicle_events::damage(me, src, amount) else {
            return false;
        };
        data.hurt_dir = -data.hurt_dir;
        data.hurt_time = 10;
        data.damage += amount * 10.0;
        self.tell_hurt(src, fx);
        self.meta.set(HURT, MetaValue::Int(data.hurt_time));
        self.meta.set(HURT_DIR, MetaValue::Int(data.hurt_dir));
        if data.damage > 40.0 || src.creative {
            // A kept vehicle stays at full damage so the next tick does not ask again.
            if crate::vehicle_events::destroy(me, src) {
                data.damage = 40.0;
            } else {
                self.destroy_boat(data, !src.creative, fx);
                if !data.items.is_empty() {
                    crate::mob::feud::chest_broke(src, fx);
                }
            }
        }
        self.meta.set(DAMAGE, MetaValue::Float(data.damage));
        true
    }

    /// Breaks a boat into its item and the chest contents.
    pub fn destroy_boat(&mut self, data: &mut BoatData, with_item: bool, fx: &mut Vec<Effect>) {
        let name = self
            .kind
            .name
            .strip_prefix("minecraft:")
            .unwrap_or(self.kind.name);
        if self.leash.is_some() {
            let drop = crate::entity_hooks::unleash(self, "LEASHED_GONE", None, true);
            self.unleash(drop.unwrap_or(true), fx);
        }
        let drops = crate::drop_rules::entity_drops();
        if let Some(stack) = self.own_item(name).filter(|_| drops && with_item) {
            let drop =
                crate::item::new_item(0, self.pos, stack, None, 10, Rng::new(self.age as u64 + 3));
            self.drop_by(drop, fx);
        }
        if drops {
            let mut items = std::mem::take(&mut data.items);
            self.unpack_items(&mut items);
            self.drop_items(&items, fx);
            data.items = vec![ItemStack::empty(); items.len()];
        }
        fx.push(Effect::Vehicle(VehicleOp::Eject { vehicle: self.id }));
        if with_item {
            self.end_by(Gone::Death, fx);
        } else {
            self.discard(Gone::Death, fx);
        }
    }

    /// Spawns item entities for a list of stacks at this entity.
    pub fn drop_items(&mut self, items: &[ItemStack], fx: &mut Vec<Effect>) {
        for s in items.iter().filter(|s| !s.is_empty()) {
            let drop = crate::item::new_item(
                0,
                self.pos,
                s.clone(),
                None,
                10,
                Rng::new(self.age as u64 + 5),
            );
            fx.push(Effect::Spawn(Box::new(drop)));
        }
    }

    /// The chest contents of a chest boat or chest minecart.
    pub fn chest_items(&self) -> Option<&Vec<ItemStack>> {
        match self.ext()? {
            Ext::Boat(b) if b.chest => Some(&b.items),
            Ext::Cart(c) if c.has_inventory() => Some(&c.items),
            _ => None,
        }
    }

    /// Mutable chest contents.
    pub fn chest_items_mut(&mut self) -> Option<&mut Vec<ItemStack>> {
        match self.ext_mut()? {
            Ext::Boat(b) if b.chest => Some(&mut b.items),
            Ext::Cart(c) if c.has_inventory() => Some(&mut c.items),
            _ => None,
        }
    }
}
