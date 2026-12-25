// Minecarts on rails with the old movement rules.

use crate::Gone;
use crate::body_hooks;
use crate::entity::{DamageSource, Effect, Entity, Explosion, Level, kind_name};
use crate::entity_events::Who;
use crate::ext::{Ext, make, prop};
use crate::fall::{BLAST_FALL, blast_speed};
use crate::math::{Rng, Vec3, mth};
use crate::physics::BlockView;
use crate::push::MAX_PUSHES;
use crate::ride::VehicleOp;
use crate::sound::BLOCKS;
use crate::vehicle_events::{Ref, collision};
use magnetite_data::blocks;
use magnetite_data::entity_data::entity;
use magnetite_data::entity_data::minecart_command_block::{
    DATA_ID_COMMAND_NAME, DATA_ID_LAST_OUTPUT,
};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ItemStack, MetaValue};
use magnetite_text::Component;
use std::convert::Infallible;

const HURT: u8 = 8;
const HURT_DIR: u8 = 9;
const DAMAGE: u8 = 10;
const DISPLAY_BLOCK: u8 = 11;
const DISPLAY_OFFSET: u8 = 12;
const FUEL: u8 = 13;

// Ticks until lit tnt blows up.
const FUSE: i32 = 80;

/// The kind of a minecart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CartKind {
    /// Plain minecart a player can ride.
    Rideable,
    /// Carries a chest.
    Chest,
    /// Pushes itself with fuel.
    Furnace,
    /// Collects items.
    Hopper,
    /// Explodes.
    Tnt,
    /// Spawns mobs.
    Spawner,
    /// Holds a command.
    CommandBlock,
}

/// State of a minecart.
#[derive(Debug, Clone)]
pub struct CartData {
    /// Which minecart.
    pub kind: CartKind,
    /// On a rail at the last tick.
    pub on_rails: bool,
    /// Faces backwards along the rail.
    pub flipped: bool,
    /// Ticks of hurt shake.
    pub hurt_time: i32,
    /// Direction of the shake.
    pub hurt_dir: i32,
    /// Accumulated damage.
    pub damage: f32,
    /// Chest or hopper contents.
    pub items: Vec<ItemStack>,
    /// Furnace fuel ticks.
    pub fuel: i32,
    /// Furnace push direction.
    pub push: Vec3,
    /// Tnt fuse.
    pub fuse: i32,
    /// Who lit the tnt.
    pub igniter: Option<i32>,
    /// Tnt explosion power.
    pub power: f32,
    /// Hopper cart collects items.
    pub enabled: bool,
    /// Command of a command block cart under the vanilla keys.
    pub command_block: Compound,
    /// Spawner of a spawner cart under the vanilla keys.
    pub spawner: Compound,
    /// Tick of the last activator rail use.
    pub last_activated: i32,
    /// Movement limits of the Bukkit API.
    pub api: CartApi,
}

/// Minecart movement fields of the Bukkit API.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CartApi {
    /// Top speed on rails out of water.
    pub max_speed: f64,
    /// An empty cart slows down more than a ridden one.
    pub slow_when_empty: bool,
    /// Velocity factors on the ground off rails.
    pub derailed: Vec3,
    /// Velocity factors in the air off rails.
    pub flying: Vec3,
    /// Tnt cart push speed factor of the explosion power.
    pub speed_factor: f32,
}

impl Default for CartApi {
    fn default() -> Self {
        Self {
            max_speed: 0.4,
            slow_when_empty: true,
            derailed: Vec3::new(0.5, 0.5, 0.5),
            flying: Vec3::new(0.95, 0.95, 0.95),
            speed_factor: 1.0,
        }
    }
}

/// Saved keys of the command of a command block.
pub const COMMAND_KEYS: [&str; 6] = [
    "Command",
    "SuccessCount",
    "TrackOutput",
    "LastOutput",
    "UpdateLastExecution",
    "LastExecution",
];

/// Saved keys of a mob spawner.
pub const SPAWNER_KEYS: [&str; 9] = [
    "Delay",
    "MinSpawnDelay",
    "MaxSpawnDelay",
    "SpawnCount",
    "MaxNearbyEntities",
    "RequiredPlayerRange",
    "SpawnRange",
    "SpawnData",
    "SpawnPotentials",
];

// Text from its saved form.
fn text_of(t: &Tag) -> Component {
    fn json(t: &Tag) -> serde_json::Value {
        match t {
            Tag::String(s) => serde_json::Value::String(s.clone()),
            Tag::Compound(c) => c.iter().map(|(k, v)| (k.clone(), json(v))).collect(),
            Tag::List(l) => l.iter().map(json).collect(),
            Tag::Byte(b) => serde_json::Value::Bool(*b != 0),
            Tag::Float(f) => serde_json::json!(f),
            Tag::Double(d) => serde_json::json!(d),
            t => serde_json::json!(t.as_i64().unwrap_or(0)),
        }
    }
    match t {
        Tag::String(s) => Component::text(s.clone()),
        t => Component::from_json(&json(t)),
    }
}

impl<P> Entity<P> {
    /// Shows the command and last output of a command block cart.
    pub fn sync_command_cart(&mut self) {
        let Some(Ext::Cart(c)) = self.ext() else {
            return;
        };
        if c.kind != CartKind::CommandBlock {
            return;
        }
        let cmd = c.command_block.get("Command").and_then(Tag::as_str);
        let cmd = cmd.unwrap_or("").to_owned();
        let track = c
            .command_block
            .get("TrackOutput")
            .and_then(Tag::as_i64)
            .is_none_or(|v| v != 0);
        let out = match c.command_block.get("LastOutput") {
            Some(t) if track => text_of(t),
            _ => Component::text(""),
        };
        self.meta
            .set(DATA_ID_COMMAND_NAME.index, MetaValue::String(cmd));
        self.meta
            .set(DATA_ID_LAST_OUTPUT.index, MetaValue::Component(out));
    }
}

// Height of the drawn block of a cart type.
fn display_offset(kind: CartKind) -> i32 {
    match kind {
        CartKind::Hopper => 1,
        CartKind::Chest => 8,
        _ => 6,
    }
}

impl CartData {
    /// True for carts with an inventory.
    pub fn has_inventory(&self) -> bool {
        matches!(self.kind, CartKind::Chest | CartKind::Hopper)
    }
}

fn cart_kind(name: &str) -> Option<CartKind> {
    Some(match name.strip_prefix("minecraft:").unwrap_or(name) {
        "minecart" => CartKind::Rideable,
        "chest_minecart" => CartKind::Chest,
        "furnace_minecart" => CartKind::Furnace,
        "hopper_minecart" => CartKind::Hopper,
        "tnt_minecart" => CartKind::Tnt,
        "spawner_minecart" => CartKind::Spawner,
        "command_block_minecart" => CartKind::CommandBlock,
        _ => return None,
    })
}

/// A minecart of a type name.
pub fn new_minecart(
    id: i32,
    name: &str,
    pos: Vec3,
    yaw: f32,
    rng: Rng,
) -> Option<Entity<Infallible>> {
    let kind = cart_kind(name)?;
    let slots = match kind {
        CartKind::Chest => 27,
        CartKind::Hopper => 5,
        _ => 0,
    };
    let data = CartData {
        kind,
        on_rails: false,
        flipped: false,
        hurt_time: 0,
        hurt_dir: 1,
        damage: 0.0,
        items: vec![ItemStack::empty(); slots],
        fuel: 0,
        push: Vec3::ZERO,
        fuse: -1,
        igniter: None,
        power: 4.0,
        enabled: true,
        command_block: Compound::new(),
        spawner: Compound::new(),
        last_activated: 0,
        api: CartApi::default(),
    };
    let mut data = data;
    if kind == CartKind::CommandBlock {
        let c = &mut data.command_block;
        c.insert("Command".into(), Tag::String(String::new()));
        c.insert("SuccessCount".into(), Tag::Int(0));
        c.insert("TrackOutput".into(), Tag::Byte(1));
        c.insert("UpdateLastExecution".into(), Tag::Byte(1));
    }
    let mut e = make(name, id, pos, rng, Ext::Cart(Box::new(data)));
    e.yaw = yaw;
    e.head_yaw = yaw;
    e.meta.init(HURT, MetaValue::Int(0));
    e.meta.init(HURT_DIR, MetaValue::Int(1));
    e.meta.init(DAMAGE, MetaValue::Float(0.0));
    e.meta.init(DISPLAY_BLOCK, MetaValue::OptionalBlockState(0));
    let offset = display_offset(kind);
    e.meta.init(DISPLAY_OFFSET, MetaValue::Int(offset));
    if kind == CartKind::Furnace {
        e.meta.init(FUEL, MetaValue::Boolean(false));
    }
    if kind == CartKind::CommandBlock {
        let empty = MetaValue::String(String::new());
        e.meta.init(DATA_ID_COMMAND_NAME.index, empty);
        let text = MetaValue::Component(Component::text(""));
        e.meta.init(DATA_ID_LAST_OUTPUT.index, text);
    }
    Some(e)
}

type V3 = [i32; 3];

fn is_rail(state: u32) -> bool {
    blocks::block_of_state(state).is_some_and(|b| {
        matches!(
            b.name,
            "minecraft:rail"
                | "minecraft:powered_rail"
                | "minecraft:detector_rail"
                | "minecraft:activator_rail"
        )
    })
}

fn block_name(state: u32) -> &'static str {
    blocks::block_of_state(state).map_or("", |b| b.name)
}

// Entry and exit offsets of a rail shape.
fn exits(shape: &str) -> (V3, V3) {
    const W: V3 = [-1, 0, 0];
    const E: V3 = [1, 0, 0];
    const N: V3 = [0, 0, -1];
    const S: V3 = [0, 0, 1];
    match shape {
        "east_west" => (W, E),
        "ascending_east" => ([-1, -1, 0], E),
        "ascending_west" => (W, [1, -1, 0]),
        "ascending_north" => (N, [0, -1, 1]),
        "ascending_south" => ([0, -1, -1], S),
        "south_east" => (S, E),
        "south_west" => (S, W),
        "north_west" => (N, W),
        "north_east" => (N, E),
        _ => (N, S),
    }
}

fn conductor(view: &impl BlockView, p: V3) -> bool {
    blocks::is_solid_render(view.block(p[0], p[1], p[2]))
}

impl<P> Entity<P> {
    fn cart_block_pos(&self, view: &impl BlockView) -> V3 {
        let (x, mut y, z) = (
            mth::floor(self.pos.x),
            mth::floor(self.pos.y),
            mth::floor(self.pos.z),
        );
        if is_rail(view.block(x, y - 1, z)) {
            y -= 1;
        }
        [x, y, z]
    }

    // Point on the rail under a position.
    fn rail_point(&self, view: &impl BlockView, x: f64, y: f64, z: f64) -> Option<Vec3> {
        let (xt, mut yt, zt) = (mth::floor(x), mth::floor(y), mth::floor(z));
        if is_rail(view.block(xt, yt - 1, zt)) {
            yt -= 1;
        }
        let state = view.block(xt, yt, zt);
        if !is_rail(state) {
            return None;
        }
        let (e0, e1) = exits(prop(state, "shape").unwrap_or("north_south"));
        let x0 = xt as f64 + 0.5 + e0[0] as f64 * 0.5;
        let y0 = yt as f64 + 0.0625 + e0[1] as f64 * 0.5;
        let z0 = zt as f64 + 0.5 + e0[2] as f64 * 0.5;
        let x1 = xt as f64 + 0.5 + e1[0] as f64 * 0.5;
        let y1 = yt as f64 + 0.0625 + e1[1] as f64 * 0.5;
        let z1 = zt as f64 + 0.5 + e1[2] as f64 * 0.5;
        let (xd, yd, zd) = (x1 - x0, (y1 - y0) * 2.0, z1 - z0);
        let progress = if xd == 0.0 {
            z - zt as f64
        } else if zd == 0.0 {
            x - xt as f64
        } else {
            ((x - x0) * xd + (z - z0) * zd) * 2.0
        };
        let mut ny = y0 + yd * progress;
        if yd < 0.0 {
            ny += 1.0;
        } else if yd > 0.0 {
            ny += 0.5;
        }
        Some(Vec3::new(x0 + xd * progress, ny, z0 + zd * progress))
    }

    fn cart_max_speed(&self, data: &CartData) -> f64 {
        let max = data.api.max_speed;
        let base = if self.in_water { max / 2.0 } else { max };
        match data.kind {
            CartKind::Furnace if self.in_water => base * 0.75,
            CartKind::Furnace => base * 0.5,
            _ => base,
        }
    }

    fn natural_slowdown(&mut self, data: &mut CartData, movement: Vec3) -> Vec3 {
        let mut m = match data.kind {
            CartKind::Furnace if data.push.length_sqr() > 1.0e-7 => {
                data.push = Self::new_push(data.push, movement);
                let mut v = movement.multiply(0.8, 0.0, 0.8) + data.push;
                if self.in_water {
                    v = v * 0.1;
                }
                v
            }
            CartKind::Furnace => movement.multiply(0.98, 0.0, 0.98),
            CartKind::Chest | CartKind::Hopper => {
                let mut keep = 0.98f32;
                // What loot a cart will hold says nothing about its weight yet.
                let rest = self.nbt_rest.as_ref();
                if !rest.is_some_and(|r| r.contains_key("LootTable")) {
                    keep += (15 - container_signal(&data.items)) as f32 * 0.001;
                }
                if self.in_water {
                    keep *= 0.95;
                }
                return movement.multiply(keep as f64, 0.0, keep as f64);
            }
            _ => movement,
        };
        let f = if self.is_vehicle() || !data.api.slow_when_empty {
            0.997
        } else {
            0.96
        };
        m = m.multiply(f, 0.0, f);
        if self.in_water {
            m = m * 0.949_999_988_079_071;
        }
        m
    }

    fn new_push(push: Vec3, movement: Vec3) -> Vec3 {
        if push.horizontal_distance_sqr() > 1.0e-4 && movement.horizontal_distance_sqr() > 0.001 {
            let d = movement.x * movement.x + movement.z * movement.z;
            let k = (push.x * movement.x + push.z * movement.z) / d;
            let proj = Vec3::new(movement.x * k, 0.0, movement.z * k);
            if proj.length_sqr() > 0.0 {
                return proj.normalize() * push.length();
            }
        }
        push
    }

    fn move_along_track(&mut self, view: &impl Level, data: &mut CartData, out: &mut Vec<Effect>) {
        let pos = self.cart_block_pos(view);
        let state = view.block(pos[0], pos[1], pos[2]);
        self.fall_distance = 0.0;
        let (mut x, mut y, mut z) = (self.pos.x, self.pos.y, self.pos.z);
        let old_pos = self.rail_point(view, x, y, z);
        y = pos[1] as f64;
        let (mut power_track, mut halt_track) = (false, false);
        if block_name(state) == "minecraft:powered_rail" {
            power_track = prop(state, "powered") == Some("true");
            halt_track = !power_track;
        }
        let mut slide = 0.007_812_5;
        if self.in_water {
            slide *= 0.2;
        }
        let shape = prop(state, "shape").unwrap_or("north_south");
        match shape {
            "ascending_east" => {
                self.vel = self.vel + Vec3::new(-slide, 0.0, 0.0);
                y += 1.0;
            }
            "ascending_west" => {
                self.vel = self.vel + Vec3::new(slide, 0.0, 0.0);
                y += 1.0;
            }
            "ascending_north" => {
                self.vel = self.vel + Vec3::new(0.0, 0.0, slide);
                y += 1.0;
            }
            "ascending_south" => {
                self.vel = self.vel + Vec3::new(0.0, 0.0, -slide);
                y += 1.0;
            }
            _ => {}
        }
        let mut movement = self.vel;
        let (e0, e1) = exits(shape);
        let mut xd = (e1[0] - e0[0]) as f64;
        let mut zd = (e1[2] - e0[2]) as f64;
        let length = (xd * xd + zd * zd).sqrt();
        if movement.x * xd + movement.z * zd < 0.0 {
            xd = -xd;
            zd = -zd;
        }
        let pow = movement.horizontal_distance_sqr().sqrt().min(2.0);
        movement = Vec3::new(pow * xd / length, movement.y, pow * zd / length);
        self.vel = movement;
        // The rider gets a slow cart going.
        let wish = self
            .passengers
            .first()
            .map_or(Vec3::ZERO, |&r| view.move_intent(r));
        if wish.length_sqr() > 0.0 && self.vel.horizontal_distance_sqr() < 0.01 {
            self.vel = self.vel + Vec3::new(wish.x * 0.001, 0.0, wish.z * 0.001);
            halt_track = false;
        }
        if halt_track {
            let speed = self.vel.horizontal_distance_sqr().sqrt();
            self.vel = if speed < 0.03 {
                Vec3::ZERO
            } else {
                self.vel.multiply(0.5, 0.0, 0.5)
            };
        }
        let x0 = pos[0] as f64 + 0.5 + e0[0] as f64 * 0.5;
        let z0 = pos[2] as f64 + 0.5 + e0[2] as f64 * 0.5;
        let x1 = pos[0] as f64 + 0.5 + e1[0] as f64 * 0.5;
        let z1 = pos[2] as f64 + 0.5 + e1[2] as f64 * 0.5;
        xd = x1 - x0;
        zd = z1 - z0;
        let progress = if xd == 0.0 {
            z - pos[2] as f64
        } else if zd == 0.0 {
            x - pos[0] as f64
        } else {
            ((x - x0) * xd + (z - z0) * zd) * 2.0
        };
        x = x0 + xd * progress;
        z = z0 + zd * progress;
        self.pos = Vec3::new(x, y, z);
        let scale = if self.is_vehicle() { 0.75 } else { 1.0 };
        let max = self.cart_max_speed(data);
        let m = self.vel;
        let step = Vec3::new(
            mth::clamp(scale * m.x, -max, max),
            0.0,
            mth::clamp(scale * m.z, -max, max),
        );
        self.move_cart(view, data, step, out);
        let (fx, fz) = (
            mth::floor(self.pos.x) - pos[0],
            mth::floor(self.pos.z) - pos[2],
        );
        if e0[1] != 0 && fx == e0[0] && fz == e0[2] {
            self.pos.y += e0[1] as f64;
        } else if e1[1] != 0 && fx == e1[0] && fz == e1[2] {
            self.pos.y += e1[1] as f64;
        }
        let slowed = self.natural_slowdown(data, self.vel);
        self.vel = slowed;
        if let (Some(np), Some(op)) = (
            self.rail_point(view, self.pos.x, self.pos.y, self.pos.z),
            old_pos,
        ) {
            let speed = (op.y - np.y) * 0.05;
            let v = self.vel;
            let other = v.horizontal_distance_sqr().sqrt();
            if other > 0.0 {
                let k = (other + speed) / other;
                self.vel = v.multiply(k, 1.0, k);
            }
            self.pos.y = np.y;
        }
        let (xn, zn) = (mth::floor(self.pos.x), mth::floor(self.pos.z));
        if xn != pos[0] || zn != pos[2] {
            let v = self.vel;
            let other = v.horizontal_distance_sqr().sqrt();
            self.vel = Vec3::new(
                other * (xn - pos[0]) as f64,
                v.y,
                other * (zn - pos[2]) as f64,
            );
        }
        if power_track {
            let v = self.vel;
            let speed = v.horizontal_distance_sqr().sqrt();
            if speed > 0.01 {
                self.vel = v + Vec3::new(v.x / speed * 0.06, 0.0, v.z / speed * 0.06);
            } else {
                let (mut dx, mut dz) = (v.x, v.z);
                if shape == "east_west" {
                    if conductor(view, [pos[0] - 1, pos[1], pos[2]]) {
                        dx = 0.02;
                    } else if conductor(view, [pos[0] + 1, pos[1], pos[2]]) {
                        dx = -0.02;
                    }
                } else if shape == "north_south" {
                    if conductor(view, [pos[0], pos[1], pos[2] - 1]) {
                        dz = 0.02;
                    } else if conductor(view, [pos[0], pos[1], pos[2] + 1]) {
                        dz = -0.02;
                    }
                } else {
                    return;
                }
                self.vel = Vec3::new(dx, v.y, dz);
            }
        }
    }

    // A cart ends the fall before a move and then the fall of the move.
    fn move_cart(
        &mut self,
        view: &impl Level,
        data: &mut CartData,
        step: Vec3,
        fx: &mut Vec<Effect>,
    ) {
        let (before, from) = (self.fall_distance, self.pos.y);
        self.move_self(view, step, 0.0, false);
        let slows = match (self.in_water, self.in_lava) {
            (true, _) => 0.0,
            (_, true) => 0.5,
            _ => 1.0,
        };
        self.fall_distance = before * slows;
        self.land_cart(view, data, fx);
        self.fall_distance += (from - self.pos.y).max(0.0);
        self.fall_distance *= slows;
        self.land_cart(view, data, fx);
    }

    fn land_cart(&mut self, view: &impl Level, data: &mut CartData, fx: &mut Vec<Effect>) {
        if !self.on_ground || self.removed {
            return;
        }
        let fall = std::mem::take(&mut self.fall_distance);
        let fall = self.count_landing(fall, view.tick());
        if fall > 0.0
            && let Some(f) = self.fall_on(view, fall, fx)
        {
            let far = f.landing.distance;
            if data.kind == CartKind::Tnt && far >= BLAST_FALL {
                self.explode_cart(data, blast_speed(far), None, fx);
            }
            self.pass_fall(f, fx);
        }
        self.touch_events(view, fall, fx);
    }

    fn come_off_track(&mut self, view: &impl Level, data: &mut CartData, out: &mut Vec<Effect>) {
        let max = self.cart_max_speed(data);
        let v = self.vel;
        self.vel = Vec3::new(mth::clamp(v.x, -max, max), v.y, mth::clamp(v.z, -max, max));
        if self.on_ground {
            let d = data.api.derailed;
            self.vel = self.vel.multiply(d.x, d.y, d.z);
        }
        self.move_cart(view, data, self.vel, out);
        if !self.on_ground {
            let f = data.api.flying;
            self.vel = self.vel.multiply(f.x, f.y, f.z);
        }
    }

    fn cart_hurt_meta(&mut self, data: &CartData) {
        self.meta.set(HURT, MetaValue::Int(data.hurt_time));
        self.meta.set(HURT_DIR, MetaValue::Int(data.hurt_dir));
        self.meta.set(DAMAGE, MetaValue::Float(data.damage));
    }

    /// One tick of a minecart on the server.
    pub(crate) fn tick_cart(
        &mut self,
        view: &impl Level,
        data: &mut CartData,
        fx: &mut Vec<Effect>,
    ) {
        self.start_way();
        let yaw_o = self.yaw;
        if data.hurt_time > 0 {
            data.hurt_time -= 1;
        }
        if data.damage > 0.0 {
            data.damage -= 1.0;
        }
        self.cart_hurt_meta(data);
        if crate::void_damage::below_world(self.dim, self.pos.y) {
            self.remove(Gone::OutOfWorld, fx);
            return;
        }
        self.update_fluids(view);
        if !self.no_gravity {
            self.vel.y -= if self.in_water { 0.005 } else { 0.04 };
        }
        let at = self.cart_block_pos(view);
        let state = view.block(at[0], at[1], at[2]);
        data.on_rails = is_rail(state);
        if data.on_rails {
            self.move_along_track(view, data, fx);
            if block_name(state) == "minecraft:activator_rail" {
                let on = prop(state, "powered") == Some("true");
                self.activate_cart(data, on, fx);
            }
        } else {
            self.come_off_track(view, data, fx);
        }
        self.splash_events(fx);
        // Rolling on rails makes step events.
        let moved = self.pos - self.old_pos;
        self.movement_events(view, moved, fx);
        self.pitch = 0.0;
        let (xd, zd) = (self.old_pos.x - self.pos.x, self.old_pos.z - self.pos.z);
        if xd * xd + zd * zd > 0.001 {
            self.yaw = (zd.atan2(xd) * 180.0 / std::f64::consts::PI) as f32;
            if data.flipped {
                self.yaw += 180.0;
            }
        }
        let diff = mth::wrap_degrees(self.yaw - yaw_o);
        if !(-170.0..170.0).contains(&diff) {
            self.yaw += 180.0;
            data.flipped = !data.flipped;
        }
        self.yaw %= 360.0;
        self.head_yaw = self.yaw;
        self.cart_crowd(view, data, fx);
        self.shoved_by_living(view, true);
        self.base_fluids(view);
        self.needs_sync = self.needs_sync || self.vel.length_sqr() > 1.0e-4;
        self.burn_cart(data, view.tick(), fx);
        self.tick_cart_kind(view, data, fx);
    }

    // Lava hurts a cart that sits in it once more than the lava block does.
    fn burn_cart(&mut self, data: &mut CartData, tick: u64, fx: &mut Vec<Effect>) {
        if !self.in_lava || self.removed || self.fireproof() {
            return;
        }
        self.set_burn(self.burn.max(300));
        let src = DamageSource::plain("minecraft:lava");
        if !self.marked_invulnerable() && self.hurt_cart(data, &src, 4.0, tick, fx) {
            let pitch = 2.0 + self.rng.next_float() * 0.4;
            self.play_sound("minecraft:entity.generic.burn", 0.4, pitch, fx);
        }
    }

    // Picks up or pushes what a moving minecart touches.
    fn cart_crowd(&mut self, view: &impl Level, data: &CartData, fx: &mut Vec<Effect>) {
        let mut near = Vec::new();
        view.touching(&self.bbox().inflate(0.2, 0.0, 0.2), self.id, &mut near);
        let fast = data.kind == CartKind::Rideable && self.vel.horizontal_distance_sqr() >= 0.01;
        let mut full = self.is_vehicle();
        let mut pushed = 0;
        for n in near.iter().filter(|n| n.contact.pushable) {
            let kind = kind_name(n.kind);
            let cart = kind.ends_with("minecart");
            let meets = if fast {
                view.may_push(self.id, n.id)
            } else {
                cart
            };
            if !meets || self.rides_with(n) {
                continue;
            }
            let boards = fast
                && !full
                && n.contact.vehicle.is_none()
                && !cart
                && !matches!(kind, "minecraft:player" | "minecraft:iron_golem");
            if !boards && pushed == MAX_PUSHES {
                continue;
            }
            let touch = collision(Ref::of(self), n.met());
            if boards {
                if !touch.no_pickup {
                    full = true;
                    fx.push(Effect::Vehicle(VehicleOp::Mount {
                        passenger: n.id,
                        vehicle: self.id,
                        force: false,
                    }));
                }
                continue;
            }
            pushed += 1;
            if touch.no_push || body_hooks::bump(n.who(), Who::of(self)) {
                continue;
            }
            // The other cart is a vehicle as well.
            if cart && collision(n.met(), Ref::of(self)).no_push {
                continue;
            }
            if cart {
                fx.push(Effect::Vehicle(VehicleOp::CartPush {
                    this: n.id,
                    other: self.id,
                }));
            } else {
                self.part_from(n, full, fx);
            }
        }
    }

    // Activator rail effect.
    fn activate_cart(&mut self, data: &mut CartData, on: bool, fx: &mut Vec<Effect>) {
        match data.kind {
            CartKind::Rideable if on => {
                if self.is_vehicle() {
                    fx.push(Effect::Vehicle(VehicleOp::Eject { vehicle: self.id }));
                }
                if data.hurt_time == 0 {
                    data.hurt_dir = -data.hurt_dir;
                    data.hurt_time = 10;
                    data.damage = 50.0;
                    self.cart_hurt_meta(data);
                }
            }
            CartKind::Tnt if on && data.fuse < 0 => self.prime_cart(data, FUSE, None, fx),
            CartKind::Hopper => data.enabled = !on,
            CartKind::CommandBlock if on && self.age as i32 - data.last_activated >= 4 => {
                data.last_activated = self.age as i32;
                fx.push(Effect::Vehicle(VehicleOp::Command { cart: self.id }));
            }
            _ => {}
        }
    }

    fn prime_cart(
        &mut self,
        data: &mut CartData,
        fuse: i32,
        by: Option<i32>,
        fx: &mut Vec<Effect>,
    ) {
        if !crate::drop_rules::tnt_explodes() {
            return;
        }
        let Some(fuse) = crate::mob_hooks::ignite(self, fuse) else {
            return;
        };
        data.fuse = fuse;
        data.igniter = data.igniter.or(by);
        self.broadcast_event(70, fx);
        if self.meta_flag(entity::DATA_SILENT.index) {
            return;
        }
        let (name, seed) = ("minecraft:entity.tnt.primed", self.rng.next_long());
        let packet = crate::sound::sound_packet(name, BLOCKS, self.pos, 1.0, 1.0, seed);
        fx.extend(packet.map(|packet| {
            let pos = self.pos;
            Effect::Sound { pos, packet }
        }));
    }

    /// The offset of the drawn block when no custom block is set.
    pub fn default_display_offset(&self) -> i32 {
        match self.ext() {
            Some(Ext::Cart(c)) => display_offset(c.kind),
            _ => 6,
        }
    }

    /// Writes the custom drawn block and its offset.
    pub(crate) fn save_cart_display(&self, tag: &mut Compound) {
        if !matches!(self.ext(), Some(Ext::Cart(_))) {
            return;
        }
        if let Some(MetaValue::OptionalBlockState(s)) = self.meta.get(DISPLAY_BLOCK)
            && *s != 0
        {
            tag.insert("DisplayState".into(), crate::falling::state_tag(*s as u32));
        }
        if let Some(MetaValue::Int(o)) = self.meta.get(DISPLAY_OFFSET)
            && *o != self.default_display_offset()
        {
            tag.insert("DisplayOffset".into(), Tag::Int(*o));
        }
    }

    /// Reads the custom drawn block and its offset.
    pub(crate) fn load_cart_display(&mut self, tag: &Compound) {
        if !matches!(self.ext(), Some(Ext::Cart(_))) {
            return;
        }
        if let Some(s) = tag
            .get("DisplayState")
            .and_then(crate::falling::state_from_tag)
        {
            self.meta
                .init(DISPLAY_BLOCK, MetaValue::OptionalBlockState(s as i32));
        }
        if let Some(o) = tag.get("DisplayOffset").and_then(Tag::as_i64) {
            self.meta.init(DISPLAY_OFFSET, MetaValue::Int(o as i32));
        }
    }

    /// Lights a tnt minecart. False for other entities.
    pub fn prime_minecart(&mut self, fx: &mut Vec<Effect>) -> bool {
        self.with_ext(|e, x| match x {
            Ext::Cart(c) if c.kind == CartKind::Tnt => {
                e.prime_cart(c, FUSE, None, fx);
                true
            }
            _ => false,
        })
        .unwrap_or(false)
    }

    /// Blows a tnt minecart up at a squared speed. False for others.
    pub fn explode_minecart(&mut self, speed_sqr: f64, fx: &mut Vec<Effect>) -> bool {
        self.with_ext(|e, x| match x {
            Ext::Cart(c) if c.kind == CartKind::Tnt => {
                e.explode_cart(c, speed_sqr, None, fx);
                true
            }
            _ => false,
        })
        .unwrap_or(false)
    }

    fn tick_cart_kind(&mut self, view: &impl Level, data: &mut CartData, fx: &mut Vec<Effect>) {
        match data.kind {
            CartKind::Furnace => {
                if data.fuel > 0 {
                    data.fuel -= 1;
                }
                if data.fuel <= 0 {
                    data.push = Vec3::ZERO;
                }
                self.meta.set(FUEL, MetaValue::Boolean(data.fuel > 0));
            }
            CartKind::Tnt => {
                if data.fuse > 0 {
                    data.fuse -= 1;
                } else if data.fuse == 0 {
                    let speed = self.vel.horizontal_distance_sqr();
                    self.explode_cart(data, speed, None, fx);
                }
                if self.horizontal_collision && !self.removed {
                    let speed = self.vel.horizontal_distance_sqr();
                    if speed >= 0.01 {
                        self.explode_cart(data, speed, None, fx);
                    }
                }
            }
            CartKind::Hopper if data.enabled => {
                fx.push(Effect::Vehicle(VehicleOp::Suck { cart: self.id }));
            }
            CartKind::Spawner => self.tick_spawner_cart(view, data, fx),
            _ => {}
        }
    }

    fn explode_cart(
        &mut self,
        data: &mut CartData,
        speed_sqr: f64,
        by: Option<i32>,
        fx: &mut Vec<Effect>,
    ) {
        if self.removed {
            return;
        }
        if !crate::drop_rules::tnt_explodes() {
            if data.fuse >= 0 {
                self.discard(Gone::Explode, fx);
            }
            return;
        }
        let speed = speed_sqr.sqrt().min(5.0);
        let factor = f64::from(data.api.speed_factor);
        let power = data.power + (factor * self.rng.next_double() * 1.5 * speed) as f32;
        // A cancelled prime event puts the fuse out and keeps the cart.
        let Some((power, fire)) = crate::life_events::prime_entity(self, power, false) else {
            data.fuse = -1;
            return;
        };
        fx.push(Effect::Explode(Explosion {
            pos: self.pos,
            power,
            fire,
            breaks_blocks: true,
            source: by.or(data.igniter).or(Some(self.id)),
            direct: Some(self.id),
            by_player: false,
            damage_kind: DamageSource::kind_of("minecraft:explosion"),
            interaction: crate::entity::ExplosionInteraction::Tnt,
            block: None,
        }));
        fx.push(Effect::Vehicle(VehicleOp::Eject { vehicle: self.id }));
        self.discard(Gone::Explode, fx);
    }

    // The game runs the spawner shared with spawner blocks once a player may be near.
    fn tick_spawner_cart(&mut self, view: &impl Level, data: &CartData, fx: &mut Vec<Effect>) {
        let range = data
            .spawner
            .get("RequiredPlayerRange")
            .and_then(Tag::as_i64)
            .map_or(16.0, |r| r as i32 as f64);
        let at = Vec3::new(
            mth::floor(self.pos.x) as f64 + 0.5,
            mth::floor(self.pos.y) as f64 + 0.5,
            mth::floor(self.pos.z) as f64 + 0.5,
        );
        // Far ranges reach past the lease.
        let far = !(0.0..=32.0).contains(&range);
        if far || view.nearest_player(at, range).is_some() {
            fx.push(Effect::Vehicle(VehicleOp::Spawner { cart: self.id }));
        }
    }

    /// Damage to a minecart.
    pub(crate) fn hurt_cart(
        &mut self,
        data: &mut CartData,
        src: &DamageSource,
        amount: f32,
        _tick: u64,
        fx: &mut Vec<Effect>,
    ) -> bool {
        if self.removed {
            return true;
        }
        // A burning arrow sets tnt off at once.
        if data.kind == CartKind::Tnt && src.note.burning {
            let speed = src
                .note
                .flight
                .map_or(0.0, |v| v.map(|a| a * a).iter().sum());
            self.explode_cart(data, speed, src.attacker, fx);
            if self.removed {
                return true;
            }
        }
        let me = crate::vehicle_events::Ref::of(self);
        let Some(amount) = crate::vehicle_events::damage(me, src, amount) else {
            return false;
        };
        let ignites =
            src.note.burning || src.is("minecraft:is_fire") || src.is("minecraft:is_explosion");
        data.hurt_dir = -data.hurt_dir;
        data.hurt_time = 10;
        data.damage += amount * 10.0;
        self.tell_hurt(src, fx);
        let explodes = data.kind == CartKind::Tnt && ignites;
        let destroy = data.damage > 40.0 || explodes || src.creative;
        if destroy {
            // A kept vehicle stays at full damage so the next tick does not ask again.
            if crate::vehicle_events::destroy(me, src) {
                data.damage = 40.0;
            } else {
                let with_item = explodes || !src.creative;
                if with_item {
                    self.break_cart(data, ignites, src.attacker, fx);
                    if matches!(data.kind, CartKind::Chest | CartKind::Hopper) {
                        crate::mob::feud::chest_broke(src, fx);
                    }
                } else {
                    self.scrap_cart(data, false, fx);
                }
            }
        }
        self.cart_hurt_meta(data);
        true
    }

    // Breaks a minecart for somebody. Tnt starts to burn instead when lit or fast.
    fn break_cart(
        &mut self,
        data: &mut CartData,
        ignites: bool,
        by: Option<i32>,
        fx: &mut Vec<Effect>,
    ) {
        let speed = self.vel.horizontal_distance_sqr();
        if data.kind == CartKind::Tnt && (ignites || speed >= 0.01) {
            if data.fuse < 0 {
                let fuse = self.rng.next_int(20) + self.rng.next_int(20);
                self.prime_cart(data, fuse, by, fx);
            }
            return;
        }
        self.scrap_cart(data, true, fx);
    }

    // Removes a minecart and drops what it holds.
    fn scrap_cart(&mut self, data: &mut CartData, with_item: bool, fx: &mut Vec<Effect>) {
        let name = match data.kind {
            CartKind::CommandBlock | CartKind::Spawner => "minecart",
            _ => self
                .kind
                .name
                .strip_prefix("minecraft:")
                .unwrap_or(self.kind.name),
        };
        let drops = crate::drop_rules::entity_drops();
        if let Some(stack) = self.own_item(name).filter(|_| drops && with_item) {
            let drop =
                crate::item::new_item(0, self.pos, stack, None, 10, Rng::new(self.age as u64 + 3));
            self.drop_by(drop, fx);
        }
        let mut items = std::mem::take(&mut data.items);
        if drops {
            self.unpack_items(&mut items);
            self.drop_items(&items, fx);
        }
        data.items = vec![ItemStack::empty(); items.len()];
        fx.push(Effect::Vehicle(VehicleOp::Eject { vehicle: self.id }));
        if with_item {
            self.end_by(Gone::Death, fx);
        } else {
            self.discard(Gone::Death, fx);
        }
    }

    /// Adds fuel to a furnace minecart.
    pub fn add_cart_fuel(&mut self, from: Vec3) -> bool {
        let pos = self.pos;
        let Some(Ext::Cart(c)) = self.ext_mut() else {
            return false;
        };
        if c.kind != CartKind::Furnace || c.fuel + 3600 > 32000 {
            return false;
        }
        c.fuel += 3600;
        let d = pos - from;
        c.push = Vec3::new(d.x, 0.0, d.z);
        true
    }
}

#[cfg(test)]
#[path = "cart_tests.rs"]
mod cart_tests;

// Comparator style signal of a container.
fn container_signal(items: &[ItemStack]) -> i32 {
    if items.is_empty() {
        return 0;
    }
    let mut total = 0.0f32;
    for s in items.iter().filter(|s| !s.is_empty()) {
        let max = crate::item_info::max_stack(s) as f32;
        total += s.count as f32 / max;
    }
    let f = total / items.len() as f32;
    (f * 14.0).floor() as i32 + i32::from(total > 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::spawned;
    use crate::physics::tests::TestWorld;

    #[test]
    fn minecart_rolls_along_powered_rails() {
        let mut w = TestWorld::default();
        let stone = blocks::default_state("stone").unwrap();
        let rail = blocks::by_name("powered_rail")
            .unwrap()
            .state_with(&[("powered", "true"), ("shape", "east_west")])
            .unwrap();
        w.blocks.insert([-1, 0, 0], stone);
        for x in 0..12 {
            w.blocks.insert([x, 0, 0], rail);
        }
        let mut c: Entity<()> = spawned(
            new_minecart(
                1,
                "minecraft:minecart",
                Vec3::new(0.5, 0.0625, 0.5),
                0.0,
                Rng::new(2),
            )
            .unwrap(),
        );
        let mut fx = Vec::new();
        for _ in 0..60 {
            c.tick_thing(&w, &mut fx);
        }
        assert!(c.pos.x > 4.0, "cart at {:?}", c.pos);
    }

    // A chest minecart that still holds its loot table.
    fn sealed() -> Entity<()> {
        let at = Vec3::new(0.5, 1.0, 0.5);
        let cart = new_minecart(1, "minecraft:chest_minecart", at, 0.0, Rng::new(2));
        let mut c: Entity<()> = spawned(cart.unwrap());
        let mut rest = magnetite_nbt::Compound::new();
        let table = "minecraft:chests/abandoned_mineshaft";
        rest.insert("LootTable".into(), magnetite_nbt::Tag::from(table));
        rest.insert("LootTableSeed".into(), magnetite_nbt::Tag::Long(11));
        c.nbt_rest = Some(Box::new(rest));
        c
    }

    fn count<'a>(items: impl Iterator<Item = &'a ItemStack>) -> i32 {
        items.map(|s| s.count).sum()
    }

    #[test]
    fn a_sealed_chest_minecart_rolls_its_loot_once() {
        use crate::plugin_hooks::{fake, ids};
        let mut c = sealed();
        assert!(c.unpack_chest(None, None).is_some());
        let loot = count(c.chest_items().unwrap().iter());
        assert!(loot > 0);
        assert_eq!(c.unpack_chest(None, None), None);

        // Breaking one drops the same loot and shows it to plugins with the cart as holder.
        fake::listen();
        let mut c = sealed();
        let mut fx = Vec::new();
        c.with_ext(|e, x| {
            if let Ext::Cart(data) = x {
                e.break_cart(data, false, None, &mut fx);
            }
        });
        let dropped = fx.iter().filter_map(|f| match f {
            Effect::Spawn(e) => e.item().map(|i| &i.stack),
            _ => None,
        });
        assert_eq!(count(dropped), loot + 1, "the loot and the cart itself");
        let fired = fake::fired();
        let seen = fired.iter().find(|(k, _)| *k == ids::LOOT_GENERATE);
        let mut r = fake::read(&seen.unwrap().1);
        assert_eq!(
            r.str().as_deref(),
            Some("minecraft:chests/abandoned_mineshaft")
        );
        r.int();
        assert_eq!([r.int(), r.int(), r.int()], [Some(-1), Some(1), Some(1)]);
        assert_eq!(r.str().as_deref(), Some("minecraft:chest_minecart"));
    }
}
