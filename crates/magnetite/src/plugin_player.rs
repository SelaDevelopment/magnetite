// Player entity state and actions for the Java bridge. Reads are live in the main window.

use crate::game::{Game, GameEntity};
use crate::herds::SHOULDER;
use crate::host::GameHost;
use crate::packets::PlayerCtx;
use crate::shown_rides::Ride;
use crate::survival::{SpawnPoint, set_flag_bit, set_meta, state};
use magnetite_data::entity_data::{entity, living_entity, player};
use magnetite_entity::Vec3;
use magnetite_entity::birth::{Birth, SpawnReason};
use magnetite_entity::entity_hooks::Push;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::MetaValue;
use magnetite_text::Component;
use std::collections::{HashMap, HashSet};

/// Fields of the player entity record.
pub(crate) mod rec {
    pub const FIRE: i32 = 0;
    pub const FREEZE: i32 = 1;
    pub const AIR: i32 = 2;
    pub const MAX_AIR: i32 = 3;
    pub const NO_DAMAGE: i32 = 4;
    pub const MAX_NO_DAMAGE: i32 = 5;
    pub const LAST_DAMAGE: i32 = 6;
    pub const ABSORPTION: i32 = 7;
    pub const FLAGS: i32 = 8;
    pub const VISUAL_FIRE: i32 = 9;
    pub const TICKS_LIVED: i32 = 10;
    pub const PORTAL_COOLDOWN: i32 = 11;
    pub const ARROWS: i32 = 12;
    pub const STINGERS: i32 = 13;
    pub const ARROW_TIMER: i32 = 14;
    pub const STINGER_TIMER: i32 = 15;
    pub const KILLER: i32 = 16;
    pub const BODY_YAW: i32 = 17;
    pub const SLEEP_TICKS: i32 = 18;
    pub const ATTACK_TICKER: i32 = 19;
    pub const ATTACK_DELAY: i32 = 20;
    pub const USE_HAND: i32 = 21;
    pub const USE_TICKS: i32 = 22;
    pub const USE_LEFT: i32 = 23;
    pub const ENCHANT_SEED: i32 = 24;
    pub const SCORE: i32 = 25;
    pub const XP_COOLDOWN: i32 = 26;
    pub const WARDEN_LEVEL: i32 = 27;
    pub const WARDEN_COOLDOWN: i32 = 28;
    pub const WARDEN_SINCE: i32 = 29;
    pub const REGEN_SATURATED: i32 = 30;
    pub const REGEN_UNSATURATED: i32 = 31;
    pub const STARVATION: i32 = 32;
    pub const FLYING_FALL: i32 = 33;
    pub const CAMERA: i32 = 34;
    pub const IDLE: i32 = 35;
    pub const POSE: i32 = 36;
    pub const LIST_ORDER: i32 = 37;
    pub const HEALTH_SCALE: i32 = 38;
    pub const FALL_DISTANCE: i32 = 39;
    pub const VIEW_DISTANCE: i32 = 40;
    pub const SIM_DISTANCE: i32 = 41;
    pub const VEHICLE: i32 = 42;
    pub const INPUT: i32 = 43;
    pub const WIDTH: i32 = 44;
    pub const HEIGHT: i32 = 45;
    pub const EYE: i32 = 46;
    pub const LEN: usize = 47;
}

/// Flag bits of the record flags field.
pub(crate) mod bit {
    pub const INVULNERABLE: i64 = 1;
    pub const GLOWING: i64 = 1 << 1;
    pub const INVISIBLE: i64 = 1 << 2;
    pub const SILENT: i64 = 1 << 3;
    pub const NO_GRAVITY: i64 = 1 << 4;
    pub const GLIDING: i64 = 1 << 5;
    pub const SWIMMING: i64 = 1 << 6;
    pub const RIPTIDE: i64 = 1 << 7;
    pub const IN_LAVA: i64 = 1 << 8;
    pub const IN_POWDER_SNOW: i64 = 1 << 9;
    pub const ON_FIRE: i64 = 1 << 10;
    pub const CAN_PICKUP: i64 = 1 << 11;
    pub const COLLIDABLE: i64 = 1 << 12;
    pub const DEAD: i64 = 1 << 13;
    pub const NAME_VISIBLE: i64 = 1 << 14;
    pub const SEEN_CREDITS: i64 = 1 << 15;
    pub const AFFECTS_SPAWNING: i64 = 1 << 16;
    pub const UNDER_WATER: i64 = 1 << 17;
    pub const FREEZE_LOCKED: i64 = 1 << 18;
    pub const IN_WATER: i64 = 1 << 19;
    pub const SHOWS_GLOWING: i64 = 1 << 20;
    pub const SHOWS_INVISIBLE: i64 = 1 << 21;
    pub const IN_RAIN: i64 = 1 << 22;
    pub const CLIMBING: i64 = 1 << 23;
    pub const SNEAKING: i64 = 1 << 24;
    pub const SPRINTING: i64 = 1 << 25;
    pub const WON_GAME: i64 = 1 << 26;
    pub const FIXED_POSE: i64 = 1 << 27;
    pub const SLEEP_IGNORED: i64 = 1 << 28;
}

/// Sub operations of the player entity host call.
pub(crate) mod sub {
    pub const READ: i32 = 0;
    pub const WRITE: i32 = 1;
    pub const NAME_GET: i32 = 2;
    pub const NAME_SET: i32 = 3;
    pub const COOLDOWN_GET: i32 = 4;
    pub const COOLDOWN_SET: i32 = 5;
    pub const RESPAWN_GET: i32 = 6;
    pub const RESPAWN_SET: i32 = 7;
    pub const DEATH_GET: i32 = 8;
    pub const DEATH_SET: i32 = 9;
    pub const ACTION: i32 = 10;
    pub const FIREWORK: i32 = 11;
    pub const PASSENGERS: i32 = 12;
    pub const TRACKERS: i32 = 13;
    pub const SENT_CHUNKS: i32 = 14;
    pub const WAYPOINT_GET: i32 = 15;
    pub const WAYPOINT_SET: i32 = 16;
    pub const SHOULDER_GET: i32 = 17;
    pub const SHOULDER_SET: i32 = 18;
    pub const SHOULDER_RELEASE: i32 = 19;
}

/// Player actions a plugin asks for.
pub(crate) mod act {
    pub const SWING: i32 = 0;
    pub const HEAL: i32 = 1;
    pub const DROP: i32 = 2;
    pub const BREAK: i32 = 3;
    pub const ATTACK: i32 = 4;
    pub const SLEEP: i32 = 5;
    pub const WAKE: i32 = 6;
    pub const KNOCKBACK: i32 = 7;
    pub const HURT_ANIMATION: i32 = 8;
    pub const ENTITY_EVENT: i32 = 9;
    pub const PICKUP_ANIMATION: i32 = 10;
    pub const USE_START: i32 = 11;
    pub const USE_STOP: i32 = 12;
    pub const USE_COMPLETE: i32 = 13;
    pub const RIPTIDE: i32 = 14;
    pub const DAMAGE_ITEM: i32 = 15;
    pub const SLOT_BREAK: i32 = 16;
    pub const OPEN_SIGN: i32 = 17;
    pub const MOUNT: i32 = 18;
    pub const DISMOUNT: i32 = 19;
    pub const SAVE: i32 = 20;
    pub const LOAD: i32 = 21;
    pub const RESET_FLY: i32 = 22;
    pub const RESPAWN: i32 = 23;
    pub const REFRESH_MENU: i32 = 24;
    pub const RESEND: i32 = 25;
}

/// What a resend sends besides the health.
mod resend {
    pub const ITEMS: i64 = 1;
    pub const WORLD: i64 = 2;
    pub const ABILITIES: i64 = 3;
}

/// Plugin facing player state that vanilla keeps outside the save or that Paper adds.
#[derive(Debug, Clone)]
pub(crate) struct PluginPlayer {
    pub invulnerable: bool,
    pub glowing: bool,
    pub invisible: bool,
    pub max_air: i32,
    pub max_no_damage: i32,
    pub freeze_locked: bool,
    /// Minus one unset, zero off and one on.
    pub visual_fire: i8,
    /// Saturated and unsaturated regeneration ticks.
    pub regen: [i32; 3],
    /// Minus one unset, zero off and one on.
    pub flying_fall_damage: i8,
    pub affects_spawning: bool,
    /// Counts as asleep while somebody else sleeps.
    pub sleep_ignored: bool,
    /// Where the last hit came from in degrees.
    pub hurt_direction: f32,
    pub can_pickup: bool,
    pub arrow_timer: i32,
    pub stinger_timer: i32,
    /// A plugin chosen killer and the tick it was set.
    pub killer: Option<(i32, u64)>,
    pub health_scale: Option<f64>,
    /// Simulation distance a plugin sent the client.
    pub sim_distance: Option<i32>,
    /// Movement keys of the last input packet.
    pub input: u8,
    /// Saved data of the entities on the left and right shoulder.
    pub shoulders: [Option<Compound>; 2],
    /// Tick a parrot landed on a shoulder last.
    pub perched: u64,
    /// Actions that run in the next player tick.
    pub actions: Vec<Action>,
    /// Trades of a plugin merchant menu.
    pub merchant_trades: Vec<(i32, bool, i32)>,
}

impl Default for PluginPlayer {
    fn default() -> Self {
        Self {
            invulnerable: false,
            glowing: false,
            invisible: false,
            max_air: 300,
            max_no_damage: 20,
            freeze_locked: false,
            visual_fire: -1,
            regen: [10, 80, 80],
            flying_fall_damage: -1,
            affects_spawning: true,
            sleep_ignored: false,
            hurt_direction: 0.0,
            can_pickup: true,
            arrow_timer: 0,
            stinger_timer: 0,
            killer: None,
            health_scale: None,
            sim_distance: None,
            input: 0,
            shoulders: [None, None],
            perched: 0,
            actions: Vec::new(),
            merchant_trades: Vec::new(),
        }
    }
}

/// An action that runs in the player tick.
#[derive(Debug, Clone)]
pub(crate) enum Action {
    Drop(bool),
    Break([i32; 3]),
    Sleep([i32; 3], bool),
    UseStart(u8),
    UseStop,
    UseComplete,
    OpenSign([i32; 3], bool),
}

/// One queued write.
#[derive(Debug, Clone)]
enum Write {
    Field(i32, i64),
    Name(Option<String>),
    Cooldown(String, i32),
    Respawn(Option<SpawnPoint>),
    Death(Option<([i32; 3], u8)>),
    Waypoint(Option<i32>, Option<String>),
    Shoulder(usize, Option<Compound>),
    Act(i32, Vec<i64>, Vec<u8>),
    /// The profile properties changed.
    Profile,
    /// The plugin time changed.
    Time,
    /// The plugin weather changed.
    Weather,
}

impl PlayerOps {
    /// The riding changes that wait.
    pub(crate) fn rides(&self) -> Vec<Ride> {
        let arg = |args: &[i64], i: usize| args.get(i).map_or(-1, |v| *v as i32);
        self.writes
            .iter()
            .filter_map(|(_, w)| match w {
                Write::Act(act::MOUNT, args, _) => Some(Ride::Mount {
                    rider: arg(args, 0),
                    vehicle: arg(args, 1),
                }),
                Write::Act(act::DISMOUNT, args, _) => Some(Ride::Leave {
                    rider: arg(args, 0),
                }),
                _ => None,
            })
            .collect()
    }
}

/// Mirrors and queued writes of the player host call.
#[derive(Default)]
pub(crate) struct PlayerOps {
    mirrors: HashMap<i32, [i64; rec::LEN]>,
    writes: Vec<(i32, Write)>,
    /// Plugin time of a player.
    pub time: HashMap<i32, (i64, bool)>,
    /// Plugin weather of a player.
    pub weather: HashMap<i32, bool>,
    /// Tab list order of players that a plugin moved.
    pub orders: HashMap<i32, i32>,
    /// Players that got every order.
    told: HashSet<i32>,
    /// Statistic writes of online players.
    pub stats: Vec<crate::plugin_stats::StatWrite>,
    /// Plugin chosen custom names.
    names: HashMap<i32, Option<String>>,
    /// Profile properties a plugin set.
    pub profiles: HashMap<i32, Vec<magnetite_protocol::types::Property>>,
}

impl PlayerOps {
    /// True when changes wait for the main window.
    pub(crate) fn waits(&self) -> bool {
        !self.writes.is_empty() || !self.stats.is_empty()
    }

    /// Sets or forgets the plugin time of a player.
    pub(crate) fn set_time(&mut self, id: i32, own: Option<(i64, bool)>) {
        match own {
            Some(t) => self.time.insert(id, t),
            None => self.time.remove(&id),
        };
        self.writes.push((id, Write::Time));
    }

    /// Sets or forgets the plugin weather of a player.
    pub(crate) fn set_weather(&mut self, id: i32, rain: Option<bool>) {
        match rain {
            Some(on) => self.weather.insert(id, on),
            None => self.weather.remove(&id),
        };
        self.writes.push((id, Write::Weather));
    }

    /// Sets the profile properties of a player and queues showing them again.
    pub(crate) fn set_profile(
        &mut self,
        id: i32,
        properties: Vec<magnetite_protocol::types::Property>,
    ) {
        self.profiles.insert(id, properties);
        self.writes.push((id, Write::Profile));
    }
}

fn text(r: &mut WireReader<'_>) -> Result<String, i32> {
    r.str().map(str::to_owned).ok_or(-1)
}

fn dbits(v: f64) -> i64 {
    v.to_bits() as i64
}

fn dval(v: i64) -> f64 {
    f64::from_bits(v as u64)
}

fn plugin(e: &GameEntity) -> Option<&PluginPlayer> {
    e.player().map(|p| &p.plugin)
}

fn plugin_mut(e: &mut GameEntity) -> Option<&mut PluginPlayer> {
    e.player_mut().map(|p| &mut p.plugin)
}

fn shared_flag(e: &GameEntity, bit: u8) -> bool {
    matches!(e.meta.get(entity::DATA_SHARED_FLAGS_ID.index), Some(MetaValue::Byte(b)) if *b & (1 << bit) != 0)
}

fn meta_bool(e: &GameEntity, index: u8) -> bool {
    matches!(e.meta.get(index), Some(MetaValue::Boolean(true)))
}

fn meta_int(e: &GameEntity, index: u8) -> i32 {
    match e.meta.get(index) {
        Some(MetaValue::Int(v)) => *v,
        _ => 0,
    }
}

/// True when a player cannot be hurt by a source without the bypass tag.
pub(crate) fn invulnerable(e: &GameEntity) -> bool {
    plugin(e).is_some_and(|p| p.invulnerable)
}

/// Ticks of immunity after a full hit.
pub(crate) fn max_no_damage(e: &GameEntity) -> i32 {
    plugin(e).map_or(20, |p| p.max_no_damage)
}

/// Air supply the player refills to.
pub(crate) fn max_air(e: &GameEntity) -> i32 {
    plugin(e).map_or(300, |p| p.max_air)
}

/// True when plugins froze the freeze ticks.
pub(crate) fn freeze_locked(e: &GameEntity) -> bool {
    plugin(e).is_some_and(|p| p.freeze_locked)
}

/// The fire overlay with the plugin visual fire applied.
pub(crate) fn shows_fire(e: &GameEntity, burning: bool) -> bool {
    match plugin(e).map_or(-1, |p| p.visual_fire) {
        1 => true,
        0 => false,
        _ => burning,
    }
}

/// Regeneration ticks with saturation.
pub(crate) fn regen_rates(e: &GameEntity) -> [i32; 3] {
    plugin(e).map_or([10, 80, 80], |p| p.regen)
}

/// True when a player that may fly still takes fall damage.
pub(crate) fn flying_fall_damage(e: &GameEntity) -> bool {
    plugin(e).is_some_and(|p| p.flying_fall_damage == 1)
}

/// True when a player counts for mob spawning and despawning.
pub(crate) fn affects_spawning(e: &GameEntity) -> bool {
    plugin(e).is_none_or(|p| p.affects_spawning)
}

/// True when a player may pick up items.
pub(crate) fn can_pickup(e: &GameEntity) -> bool {
    plugin(e).is_none_or(|p| p.can_pickup)
}

/// Plugin glowing and invisibility that hold without effects.
pub(crate) fn persistent_flags(e: &GameEntity) -> (bool, bool) {
    plugin(e).map_or((false, false), |p| (p.invisible, p.glowing))
}

/// The health scale a plugin set.
pub(crate) fn health_scale(e: &GameEntity) -> Option<f64> {
    plugin(e).and_then(|p| p.health_scale)
}

/// The player that counts as the killer or minus one.
pub(crate) fn killer(e: &GameEntity, tick: u64) -> i32 {
    // Vanilla remembers the last player that hurt for a hundred ticks.
    const MEMORY: u64 = 100;
    let set = plugin(e)
        .and_then(|p| p.killer)
        .filter(|(_, t)| tick.saturating_sub(*t) <= MEMORY);
    let hit = e.player().and_then(|p| {
        p.survival
            .combat
            .iter()
            .rev()
            .filter(|c| tick.saturating_sub(c.tick) <= MEMORY)
            .find(|c| c.src.by_player || c.src.note.tamer.is_some())
            .and_then(|c| {
                let player = c.src.note.tamer.or(c.src.attacker);
                player.map(|a| (a, c.tick))
            })
    });
    match (set, hit) {
        (Some(a), Some(b)) => {
            if a.1 >= b.1 {
                a.0
            } else {
                b.0
            }
        }
        (Some(a), None) => a.0,
        (None, Some(b)) => b.0,
        (None, None) => -1,
    }
}

// Blocks plugin code may read in the main window.
struct MainView(u8);

impl magnetite_entity::BlockView for MainView {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        let mut out = 0;
        crate::world_access::read_blocks_dim(self.0, &[[x, y, z]], |_, r| {
            if let crate::world_access::Read::State(s) = r {
                out = s;
            }
        });
        out
    }
}

// Where the player stands.
pub(crate) fn environment(g: &Game, e: &GameEntity) -> i64 {
    use magnetite_block::state as bs;
    use magnetite_data::blocks::{self, Fluid};
    use magnetite_entity::{BlockView, mth};
    let view = MainView(e.dim);
    let (x, z) = (mth::floor(e.pos.x), mth::floor(e.pos.z));
    let feet_y = mth::floor(e.pos.y);
    let eye = e.pos.y + e.eye_height();
    let eye_y = mth::floor(eye);
    let feet = view.block(x, feet_y, z);
    let head = view.block(x, eye_y, z);
    let mut out = 0;
    if e.eyes_in_water(&view) {
        out |= bit::UNDER_WATER;
    }
    if bs::is(feet, "minecraft:powder_snow") || bs::is(head, "minecraft:powder_snow") {
        out |= bit::IN_POWDER_SNOW;
    }
    if crate::survival::steps::climbs(e, &view) {
        out |= bit::CLIMBING;
    }
    // Rain counts once the rain level passes a fifth.
    if g.storms_in(e.dim)[0] {
        let open = |y0: i32| {
            (y0..y0 + 64).all(|y| {
                let s = view.block(x, y, z);
                !blocks::is_solid(s) && blocks::fluid(s) == Fluid::None
            })
        };
        if open(feet_y + 1) || open(mth::floor(e.pos.y + f64::from(e.size().height)) + 1) {
            out |= bit::IN_RAIN;
        }
    }
    out
}

// Builds the record from the live player.
fn record_of(g: &Game, e: &GameEntity) -> Option<[i64; rec::LEN]> {
    let p = e.player()?;
    let st = &p.survival;
    let pl = &p.plugin;
    let tick = g.tick;
    let mut r = [0i64; rec::LEN];
    let set = |r: &mut [i64; rec::LEN], f: i32, v: i64| r[f as usize] = v;
    set(&mut r, rec::FIRE, i64::from(st.fire_ticks));
    set(&mut r, rec::FREEZE, i64::from(st.frozen_ticks));
    set(&mut r, rec::AIR, i64::from(st.air));
    set(&mut r, rec::MAX_AIR, i64::from(pl.max_air));
    set(&mut r, rec::NO_DAMAGE, i64::from(st.invul));
    set(&mut r, rec::MAX_NO_DAMAGE, i64::from(pl.max_no_damage));
    set(&mut r, rec::LAST_DAMAGE, dbits(f64::from(st.last_hurt)));
    set(&mut r, rec::ABSORPTION, dbits(f64::from(st.absorption)));
    let host = p.host.flags.load(std::sync::atomic::Ordering::Relaxed);
    let living = match e.meta.get(living_entity::DATA_LIVING_ENTITY_FLAGS.index) {
        Some(MetaValue::Byte(b)) => *b,
        _ => 0,
    };
    let mut flags = 0;
    for (on, b) in [
        (pl.invulnerable, bit::INVULNERABLE),
        (pl.glowing, bit::GLOWING),
        (pl.invisible, bit::INVISIBLE),
        (meta_bool(e, entity::DATA_SILENT.index), bit::SILENT),
        (e.no_gravity, bit::NO_GRAVITY),
        (shared_flag(e, 7), bit::GLIDING),
        (shared_flag(e, 4), bit::SWIMMING),
        (living & 4 != 0, bit::RIPTIDE),
        (e.in_lava, bit::IN_LAVA),
        (st.fire_ticks > 0, bit::ON_FIRE),
        (pl.can_pickup, bit::CAN_PICKUP),
        (
            e.plugin_state().is_none_or(|p| p.collidable),
            bit::COLLIDABLE,
        ),
        (st.dead, bit::DEAD),
        (
            meta_bool(e, entity::DATA_CUSTOM_NAME_VISIBLE.index),
            bit::NAME_VISIBLE,
        ),
        (p.travel.seen_credits, bit::SEEN_CREDITS),
        (pl.affects_spawning, bit::AFFECTS_SPAWNING),
        (pl.sleep_ignored, bit::SLEEP_IGNORED),
        (pl.freeze_locked, bit::FREEZE_LOCKED),
        (e.in_water, bit::IN_WATER),
        (shared_flag(e, 6), bit::SHOWS_GLOWING),
        (shared_flag(e, 5), bit::SHOWS_INVISIBLE),
        (host & crate::host::flag::SNEAKING != 0, bit::SNEAKING),
        (p.sprinting, bit::SPRINTING),
        (p.travel.won_game, bit::WON_GAME),
        (
            e.plugin_state().is_some_and(|p| p.fixed_pose),
            bit::FIXED_POSE,
        ),
    ] {
        if on {
            flags |= b;
        }
    }
    flags |= environment(g, e);
    set(&mut r, rec::FLAGS, flags);
    set(&mut r, rec::VISUAL_FIRE, i64::from(pl.visual_fire));
    set(&mut r, rec::TICKS_LIVED, i64::from(e.lived()));
    set(
        &mut r,
        rec::PORTAL_COOLDOWN,
        i64::from(g.portal_cooldown(e.id)),
    );
    set(
        &mut r,
        rec::ARROWS,
        i64::from(meta_int(e, living_entity::DATA_ARROW_COUNT_ID.index)),
    );
    set(
        &mut r,
        rec::STINGERS,
        i64::from(meta_int(e, living_entity::DATA_STINGER_COUNT_ID.index)),
    );
    set(&mut r, rec::ARROW_TIMER, i64::from(pl.arrow_timer));
    set(&mut r, rec::STINGER_TIMER, i64::from(pl.stinger_timer));
    set(&mut r, rec::KILLER, i64::from(killer(e, tick)));
    set(&mut r, rec::BODY_YAW, dbits(f64::from(e.body_yaw)));
    set(&mut r, rec::SLEEP_TICKS, i64::from(st.sleep_ticks));
    set(&mut r, rec::ATTACK_TICKER, i64::from(st.melee.ticker));
    let speed = st.attrs.value("attack_speed");
    set(&mut r, rec::ATTACK_DELAY, dbits(1.0 / speed * 20.0));
    match p.actions.using_state() {
        Some((hand, start, duration)) => {
            let used = tick.saturating_sub(start) as i64;
            set(&mut r, rec::USE_HAND, i64::from(hand));
            set(&mut r, rec::USE_TICKS, used);
            set(&mut r, rec::USE_LEFT, (i64::from(duration) - used).max(0));
        }
        None => set(&mut r, rec::USE_HAND, -1),
    }
    set(&mut r, rec::ENCHANT_SEED, i64::from(p.menus.enchant_seed()));
    set(&mut r, rec::SCORE, i64::from(st.score));
    set(&mut r, rec::XP_COOLDOWN, i64::from(st.xp_delay));
    let warden = crate::gameevents::warden_state(e);
    set(&mut r, rec::WARDEN_LEVEL, i64::from(warden[0]));
    set(&mut r, rec::WARDEN_COOLDOWN, i64::from(warden[1]));
    set(&mut r, rec::WARDEN_SINCE, i64::from(warden[2]));
    set(&mut r, rec::REGEN_SATURATED, i64::from(pl.regen[0]));
    set(&mut r, rec::REGEN_UNSATURATED, i64::from(pl.regen[1]));
    set(&mut r, rec::STARVATION, i64::from(pl.regen[2]));
    set(&mut r, rec::FLYING_FALL, i64::from(pl.flying_fall_damage));
    set(&mut r, rec::CAMERA, i64::from(p.camera.unwrap_or(-1)));
    set(&mut r, rec::IDLE, p.link.idle().as_millis() as i64);
    let pose = match e.meta.get(entity::DATA_POSE.index) {
        Some(MetaValue::Pose(v)) => *v,
        _ => 0,
    };
    set(&mut r, rec::POSE, i64::from(pose));
    let order = g.host.player_ops.lock().orders.get(&e.id).copied();
    set(&mut r, rec::LIST_ORDER, i64::from(order.unwrap_or(0)));
    set(
        &mut r,
        rec::HEALTH_SCALE,
        dbits(pl.health_scale.unwrap_or(f64::NAN)),
    );
    set(&mut r, rec::FALL_DISTANCE, dbits(e.fall_distance));
    let view = g
        .views
        .get(&e.id)
        .map_or(g.config.view_distance, |v| v.view_distance());
    set(&mut r, rec::VIEW_DISTANCE, i64::from(view));
    let sim = pl.sim_distance.unwrap_or(g.config.simulation_distance);
    set(&mut r, rec::SIM_DISTANCE, i64::from(sim));
    set(&mut r, rec::VEHICLE, i64::from(e.vehicle.unwrap_or(-1)));
    set(&mut r, rec::INPUT, i64::from(pl.input));
    let size = e.size();
    set(&mut r, rec::WIDTH, dbits(f64::from(size.width)));
    set(&mut r, rec::HEIGHT, dbits(f64::from(size.height)));
    set(&mut r, rec::EYE, dbits(f64::from(size.eye)));
    Some(r)
}

// Shows a queued field write on a record.
fn overlay_field(r: &mut [i64; rec::LEN], f: i32, v: i64) {
    if f == rec::FLAGS {
        let (b, on) = (v >> 1, v & 1 != 0);
        let flags = &mut r[rec::FLAGS as usize];
        *flags = if on { *flags | b } else { *flags & !b };
        // Glowing and invisibility written by plugins show at once.
        if b == bit::GLOWING && on {
            *flags |= bit::SHOWS_GLOWING;
        }
        if b == bit::INVISIBLE && on {
            *flags |= bit::SHOWS_INVISIBLE;
        }
        return;
    }
    if let Some(slot) = usize::try_from(f).ok().filter(|&i| i < rec::LEN) {
        r[slot] = v;
    }
}

fn write_spawn(w: &mut WireWriter, sp: Option<&SpawnPoint>) {
    match sp {
        Some(s) => {
            w.int(1)
                .str(crate::dimension::name(s.dim))
                .int(s.pos[0])
                .int(s.pos[1])
                .int(s.pos[2])
                .long(dbits(f64::from(s.angle)))
                .long(dbits(f64::from(s.pitch)))
                .int(i32::from(s.forced));
        }
        None => {
            w.int(0);
        }
    }
}

fn read_pos(r: &mut WireReader<'_>) -> Result<[i32; 3], i32> {
    Ok([r.int().ok_or(-1)?, r.int().ok_or(-1)?, r.int().ok_or(-1)?])
}

impl GameHost {
    /// Handles the player entity host call.
    pub(crate) fn plugin_player(
        &self,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        let id = r.int().ok_or(-1)?;
        let op = r.int().ok_or(-1)?;
        if self.player(id).is_none() {
            return Err(-1);
        }
        match op {
            sub::READ => {
                let live = crate::world_access::entity(id, record_of).flatten();
                let mut ops = self.player_ops.lock();
                let mut rec = match live.flatten() {
                    Some(r) => {
                        ops.mirrors.insert(id, r);
                        r
                    }
                    None => *ops.mirrors.get(&id).ok_or(-2)?,
                };
                for (_, wr) in ops.writes.iter().filter(|(p, _)| *p == id) {
                    if let Write::Field(f, v) = wr {
                        overlay_field(&mut rec, *f, *v);
                    }
                }
                if let Some(o) = ops.orders.get(&id) {
                    rec[rec::LIST_ORDER as usize] = i64::from(*o);
                }
                drop(ops);
                let on = &mut rec[rec::VEHICLE as usize];
                *on = i64::from(self.vehicle_shown(id, *on as i32));
                for v in rec {
                    w.long(v);
                }
            }
            sub::WRITE => {
                let f = r.int().ok_or(-1)?;
                let v = r.long().ok_or(-1)?;
                if !(0..rec::WIDTH).contains(&f) {
                    return Err(-1);
                }
                let mut ops = self.player_ops.lock();
                if f == rec::LIST_ORDER {
                    ops.orders.insert(id, v as i32);
                    ops.told.clear();
                }
                if let Some(m) = ops.mirrors.get_mut(&id) {
                    overlay_field(m, f, v);
                }
                ops.writes.push((id, Write::Field(f, v)));
            }
            sub::NAME_GET => {
                if let Some(n) = self.player_ops.lock().names.get(&id) {
                    w.str(n.as_deref().unwrap_or(""));
                    return Ok(());
                }
                let name = crate::world_access::entity(id, |_, e| {
                    match e.meta.get(entity::DATA_CUSTOM_NAME.index) {
                        Some(MetaValue::OptionalComponent(Some(c))) => {
                            Some(c.to_json().to_string())
                        }
                        _ => Some(String::new()),
                    }
                })
                .flatten()
                .flatten()
                .unwrap_or_default();
                w.str(&name);
            }
            sub::NAME_SET => {
                let json = text(r)?;
                let name = (!json.is_empty()).then_some(json);
                let mut ops = self.player_ops.lock();
                ops.names.insert(id, name.clone());
                ops.writes.push((id, Write::Name(name)));
            }
            sub::COOLDOWN_GET => {
                let group = text(r)?;
                let queued =
                    self.player_ops
                        .lock()
                        .writes
                        .iter()
                        .rev()
                        .find_map(|(p, wr)| match wr {
                            Write::Cooldown(g, t) if *p == id && *g == group => Some(*t),
                            _ => None,
                        });
                let left = match queued {
                    Some(t) => t,
                    None => crate::world_access::entity(id, |g, e| {
                        Some(e.player()?.actions.cooldown_left(&group, g.tick))
                    })
                    .flatten()
                    .flatten()
                    .unwrap_or(0),
                };
                w.int(left);
            }
            sub::COOLDOWN_SET => {
                let group = text(r)?;
                let ticks = r.int().ok_or(-1)?.max(0);
                self.player_ops
                    .lock()
                    .writes
                    .push((id, Write::Cooldown(group, ticks)));
            }
            sub::RESPAWN_GET | sub::DEATH_GET => {
                let queued =
                    self.player_ops
                        .lock()
                        .writes
                        .iter()
                        .rev()
                        .find_map(|(p, wr)| match wr {
                            Write::Respawn(s) if *p == id && op == sub::RESPAWN_GET => {
                                Some((s.clone(), None))
                            }
                            Write::Death(d) if *p == id && op == sub::DEATH_GET => Some((None, *d)),
                            _ => None,
                        });
                let (spawn, death) = match queued {
                    Some(v) => v,
                    None => crate::world_access::entity(id, |_, e| {
                        let st = &e.player()?.survival;
                        Some((st.spawn.clone(), st.last_death))
                    })
                    .flatten()
                    .flatten()
                    .ok_or(-2)?,
                };
                if op == sub::RESPAWN_GET {
                    write_spawn(w, spawn.as_ref());
                } else {
                    match death {
                        Some((pos, dim)) => {
                            w.int(1)
                                .str(crate::dimension::name(dim))
                                .int(pos[0])
                                .int(pos[1])
                                .int(pos[2]);
                        }
                        None => {
                            w.int(0);
                        }
                    }
                }
            }
            sub::RESPAWN_SET => {
                let write = if r.int().ok_or(-1)? == 0 {
                    Write::Respawn(None)
                } else {
                    let dim = crate::dimension::from_name(&text(r)?).ok_or(-1)?;
                    let pos = read_pos(r)?;
                    let angle = dval(r.long().ok_or(-1)?) as f32;
                    let pitch = dval(r.long().ok_or(-1)?) as f32;
                    let forced = r.int().ok_or(-1)? != 0;
                    Write::Respawn(Some(SpawnPoint {
                        pos,
                        angle,
                        pitch,
                        forced,
                        dim,
                    }))
                };
                self.player_ops.lock().writes.push((id, write));
            }
            sub::DEATH_SET => {
                let write = if r.int().ok_or(-1)? == 0 {
                    Write::Death(None)
                } else {
                    let dim = crate::dimension::from_name(&text(r)?).ok_or(-1)?;
                    Write::Death(Some((read_pos(r)?, dim)))
                };
                self.player_ops.lock().writes.push((id, write));
            }
            sub::ACTION => {
                // A count of longs.
                let kind = r.int().ok_or(-1)?;
                let n = r.int().ok_or(-1)?.clamp(0, 64);
                let mut args = Vec::with_capacity(n as usize);
                for _ in 0..n {
                    args.push(r.long().ok_or(-1)?);
                }
                let item = r.bytes().unwrap_or_default().to_vec();
                self.player_ops
                    .lock()
                    .writes
                    .push((id, Write::Act(kind, args, item)));
            }
            sub::SHOULDER_GET | sub::SHOULDER_RELEASE => {
                let side = usize::from(r.int().ok_or(-1)? != 0);
                let queued =
                    self.player_ops
                        .lock()
                        .writes
                        .iter()
                        .rev()
                        .find_map(|(p, wr)| match wr {
                            Write::Shoulder(s, t) if *p == id && *s == side => Some(t.clone()),
                            _ => None,
                        });
                let tag = match queued {
                    Some(t) => t,
                    None => crate::world_access::entity(id, |_, e| {
                        Some(e.player()?.plugin.shoulders[side].clone())
                    })
                    .flatten()
                    .flatten()
                    .ok_or(-2)?,
                };
                let Some(tag) = tag else {
                    w.str("");
                    return Ok(());
                };
                let kind = tag.get("id").and_then(Tag::as_str).unwrap_or("").to_owned();
                if op == sub::SHOULDER_GET {
                    let mut bytes = Vec::new();
                    magnetite_nbt::write_network(&mut bytes, Some(&Tag::Compound(tag)));
                    w.str(&kind).bytes(&bytes);
                    return Ok(());
                }
                // The entity comes back at the shoulder of the player.
                let dim = self.player_dims.read().get(&id).copied().unwrap_or(0);
                let (at, uuid) = crate::world_access::entity(id, |_, e| (e.pos, e.uuid))
                    .flatten()
                    .ok_or(-1)?;
                let rider = self
                    .entity_ids
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let mut e: GameEntity = magnetite_entity::spawned(
                    magnetite_entity::nbt::entity_from_nbt(
                        &kind,
                        at + Vec3::new(0.0, SHOULDER, 0.0),
                        &tag,
                        rider,
                    )
                    .ok_or(-1)?,
                );
                e.dim = dim;
                if let Some(m) = e.mob_mut() {
                    m.x.owner = Some(id);
                    e.set_owner_uuid(uuid);
                }
                e.birth = Birth {
                    reason: SpawnReason::ShoulderEntity,
                    ..Birth::default()
                };
                // A parrot that a listener keeps out stays where it is.
                let Some(e) = crate::spawn_hooks::admit(e, dim) else {
                    w.str("");
                    return Ok(());
                };
                let rec = crate::host_mobs::MobRec::of(&e);
                w.str(&kind);
                self.show_record(&rec, w);
                {
                    let mut ops = self.ops.lock();
                    ops.mobs.insert(rider, rec);
                    ops.pending
                        .push(crate::host_ops::Pending::Spawn(dim, Box::new(e)));
                }
                self.player_ops
                    .lock()
                    .writes
                    .push((id, Write::Shoulder(side, None)));
            }
            sub::SHOULDER_SET => {
                let side = usize::from(r.int().ok_or(-1)? != 0);
                let bytes = r.bytes().ok_or(-1)?;
                let tag = if bytes.is_empty() {
                    None
                } else {
                    let mut b = bytes;
                    match magnetite_nbt::read_network(&mut b) {
                        Ok(Some(Tag::Compound(c))) => Some(c),
                        _ => return Err(-1),
                    }
                };
                self.player_ops
                    .lock()
                    .writes
                    .push((id, Write::Shoulder(side, tag)));
            }
            sub::WAYPOINT_GET => {
                let queued =
                    self.player_ops
                        .lock()
                        .writes
                        .iter()
                        .rev()
                        .find_map(|(p, wr)| match wr {
                            Write::Waypoint(c, s) if *p == id => Some((*c, s.clone())),
                            _ => None,
                        });
                let (color, style) = match queued {
                    Some(v) => v,
                    None => crate::world_access::entity(id, |g, e| {
                        Some(
                            g.world
                                .cmd
                                .waypoint_icons
                                .get(&e.uuid)
                                .cloned()
                                .unwrap_or((None, None)),
                        )
                    })
                    .flatten()
                    .flatten()
                    .ok_or(-2)?,
                };
                w.int(color.unwrap_or(-1))
                    .str(style.as_deref().unwrap_or(""));
            }
            sub::WAYPOINT_SET => {
                let color = r.int().ok_or(-1)?;
                let style = text(r)?;
                let write = Write::Waypoint(
                    (color >= 0).then_some(color & 0xff_ffff),
                    (!style.is_empty()).then_some(style),
                );
                self.player_ops.lock().writes.push((id, write));
            }
            sub::PASSENGERS | sub::TRACKERS | sub::SENT_CHUNKS => {
                let ids: Vec<i64> = crate::world_access::game(|g| match op {
                    sub::PASSENGERS => {
                        let now = g.ent(id).map_or_else(Vec::new, |e| e.passengers.clone());
                        let shown = self.riders_shown(id, now);
                        shown.into_iter().map(i64::from).collect()
                    }
                    sub::TRACKERS => g
                        .views
                        .iter()
                        .filter(|(v, view)| **v != id && view.tracks(id))
                        .map(|(v, _)| i64::from(*v))
                        .collect(),
                    _ => g.views.get(&id).map_or_else(Vec::new, |v| {
                        v.sent_chunks()
                            .map(|c| (c.x as u32 as i64) | ((c.z as i64) << 32))
                            .collect()
                    }),
                })
                .ok_or(-2)?;
                w.int(ids.len() as i32);
                for v in ids {
                    w.long(v);
                }
            }
            sub::FIREWORK => {
                // The rocket gets its id now.
                let item = crate::plugin_events::parse_item(r.bytes().ok_or(-1)?);
                let dim = self.player_dims.read().get(&id).copied().unwrap_or(0);
                let at = self.positions.read().get(&id).copied().ok_or(-1)?;
                let rocket = self
                    .entity_ids
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let mut e: GameEntity = magnetite_entity::spawned(magnetite_entity::new_firework(
                    rocket,
                    item,
                    magnetite_entity::Vec3::new(at[0], at[1], at[2]),
                    Some(id),
                    true,
                    Some(id),
                    None,
                    magnetite_entity::entity_rng(),
                ));
                e.dim = dim;
                let rec = crate::host_mobs::MobRec::of(&e);
                self.show_record(&rec, w);
                let mut ops = self.ops.lock();
                ops.mobs.insert(rocket, rec);
                ops.pending
                    .push(crate::host_ops::Pending::Spawn(dim, Box::new(e)));
            }
            _ => return Err(-1),
        }
        Ok(())
    }

    /// Forgets the plugin state of a player that left.
    pub(crate) fn forget_player_ops(&self, id: i32) {
        let mut ops = self.player_ops.lock();
        ops.mirrors.remove(&id);
        ops.time.remove(&id);
        ops.weather.remove(&id);
        ops.names.remove(&id);
        ops.told.remove(&id);
        ops.profiles.remove(&id);
        if ops.orders.remove(&id).is_some() {
            ops.told.clear();
        }
    }
}

impl Game {
    /// Applies the player writes plugins queued.
    pub(crate) fn apply_player_ops(&mut self) {
        self.apply_stat_writes();
        let writes = {
            let mut ops = self.host.player_ops.lock();
            if ops.writes.is_empty()
                && (ops.orders.is_empty() || ops.told.len() >= self.views.len())
            {
                return;
            }
            std::mem::take(&mut ops.writes)
        };
        for (id, w) in writes {
            self.apply_player_write(id, w);
        }
        self.host.player_ops.lock().names.clear();
        self.send_list_orders();
    }

    fn apply_player_write(&mut self, id: i32, w: Write) {
        let tick = self.tick;
        match w {
            Write::Field(f, v) => self.apply_player_field(id, f, v),
            Write::Name(json) => {
                let name = json.map(|j| Component::from_json_str(&j));
                if let Some(e) = self.entities.get_mut(id) {
                    set_meta(
                        e,
                        entity::DATA_CUSTOM_NAME.index,
                        MetaValue::OptionalComponent(name),
                    );
                }
            }
            Write::Time => {
                if let Some(v) = self.views.get(&id) {
                    v.link.send(&self.clock_packet(v.dim, Some(id)));
                }
            }
            Write::Weather => self.show_weather(id),
            Write::Cooldown(group, ticks) => {
                if let Some(p) = self.entities.get_mut(id).and_then(|e| e.player_mut()) {
                    p.actions.set_cooldown(&group, tick, ticks);
                    p.link.send(&magnetite_protocol::packets::play::Cooldown {
                        group,
                        duration: ticks,
                    });
                }
            }
            Write::Respawn(sp) => {
                if let Some(change) = crate::life_events::set_spawn(id, "PLUGIN", sp, false)
                    && let Some(e) = self.entities.get_mut(id)
                {
                    crate::life_events::apply_spawn(e, change);
                }
            }
            Write::Death(d) => {
                if let Some(st) = self.entities.get_mut(id).and_then(state) {
                    st.last_death = d;
                }
            }
            Write::Act(kind, args, item) => self.apply_player_action(id, kind, &args, &item),
            Write::Shoulder(side, tag) => {
                if let Some(e) = self.entities.get_mut(id) {
                    set_shoulder(e, side, tag);
                }
            }
            Write::Waypoint(color, style) => {
                let Some(uuid) = self.entities.get(id).map(|e| e.uuid) else {
                    return;
                };
                self.world.cmd.set_icon(uuid, (color, style));
            }
            Write::Profile => self.refresh_profile(id),
        }
    }

    fn apply_player_field(&mut self, id: i32, f: i32, v: i64) {
        let tick = self.tick;
        match f {
            rec::PORTAL_COOLDOWN => {
                self.set_portal_cooldown(id, v.clamp(0, i32::MAX as i64) as i32);
                return;
            }
            rec::CAMERA => {
                let target = (v >= 0 && v != i64::from(id)).then_some(v as i32);
                self.set_camera(id, target);
                return;
            }
            rec::VIEW_DISTANCE => {
                // This player sees and loads this far.
                let d = v.clamp(2, 32) as i32;
                if let Some(view) = self.views.get_mut(&id) {
                    view.set_server_view(d);
                    view.link
                        .send(&magnetite_protocol::packets::play::SetChunkCacheRadius {
                            radius: d,
                        });
                }
                return;
            }
            rec::SIM_DISTANCE => {
                let d = v.clamp(2, 32) as i32;
                if let Some(p) = self.entities.get_mut(id).and_then(plugin_mut) {
                    p.sim_distance = Some(d);
                }
                if let Some(view) = self.views.get(&id) {
                    view.link
                        .send(&magnetite_protocol::packets::play::SetSimulationDistance {
                            distance: d,
                        });
                }
                return;
            }
            rec::LIST_ORDER => {
                let Some(uuid) = self.entities.get(id).map(|e| e.uuid) else {
                    return;
                };
                let packet = magnetite_protocol::packets::play::PlayerInfoUpdate {
                    actions: magnetite_protocol::packets::play::info_action::UPDATE_LIST_ORDER,
                    entries: vec![magnetite_protocol::packets::play::PlayerInfoEntry {
                        uuid,
                        list_order: v as i32,
                        ..Default::default()
                    }],
                };
                let bytes = std::sync::Arc::new(magnetite_protocol::Packet::to_bytes(&packet));
                self.tell_tab(id, &bytes);
                let mut ops = self.host.player_ops.lock();
                if v == 0 {
                    ops.orders.remove(&id);
                }
                return;
            }
            _ => {}
        }
        let Some(e) = self.entities.get_mut(id) else {
            return;
        };
        let int = v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        match f {
            rec::FIRE => {
                if let Some(st) = state(e) {
                    st.fire_ticks = int;
                }
                let burning = int > 0;
                let shown = shows_fire(e, burning);
                set_flag_bit(e, 0, shown);
            }
            rec::FREEZE => {
                if let Some(st) = state(e) {
                    st.frozen_ticks = int.max(0);
                }
                set_meta(
                    e,
                    entity::DATA_TICKS_FROZEN.index,
                    MetaValue::Int(int.max(0)),
                );
            }
            rec::AIR => {
                if let Some(st) = state(e) {
                    st.air = int;
                }
                set_meta(e, entity::DATA_AIR_SUPPLY_ID.index, MetaValue::Int(int));
            }
            rec::MAX_AIR => {
                if let Some(p) = plugin_mut(e) {
                    p.max_air = int;
                }
            }
            rec::NO_DAMAGE => {
                if let Some(st) = state(e) {
                    st.invul = int.max(0);
                }
            }
            rec::MAX_NO_DAMAGE => {
                if let Some(p) = plugin_mut(e) {
                    p.max_no_damage = int.max(0);
                }
            }
            rec::LAST_DAMAGE => {
                if let Some(st) = state(e) {
                    st.last_hurt = dval(v) as f32;
                }
            }
            rec::ABSORPTION => {
                if let Some(st) = state(e) {
                    st.absorption = (dval(v) as f32).clamp(0.0, st.max_absorption());
                }
            }
            rec::FLAGS => apply_flag(e, v >> 1, v & 1 != 0),
            rec::VISUAL_FIRE => {
                if let Some(p) = plugin_mut(e) {
                    p.visual_fire = v.clamp(-1, 1) as i8;
                }
                let burning = state(e).is_some_and(|s| s.fire_ticks > 0);
                let shown = shows_fire(e, burning);
                set_flag_bit(e, 0, shown);
            }
            rec::TICKS_LIVED => e.set_lived(int),
            rec::ARROWS => set_meta(
                e,
                living_entity::DATA_ARROW_COUNT_ID.index,
                MetaValue::Int(int.max(0)),
            ),
            rec::STINGERS => set_meta(
                e,
                living_entity::DATA_STINGER_COUNT_ID.index,
                MetaValue::Int(int.max(0)),
            ),
            rec::ARROW_TIMER => {
                if let Some(p) = plugin_mut(e) {
                    p.arrow_timer = int;
                }
            }
            rec::STINGER_TIMER => {
                if let Some(p) = plugin_mut(e) {
                    p.stinger_timer = int;
                }
            }
            rec::KILLER => {
                if let Some(p) = plugin_mut(e) {
                    p.killer = (v >= 0).then_some((int, tick));
                }
                // A cleared killer also forgets the players that hurt.
                if v < 0
                    && let Some(st) = state(e)
                {
                    for c in &mut st.combat {
                        c.src.by_player = false;
                        c.src.note.tamer = None;
                    }
                }
            }
            rec::BODY_YAW => {
                e.body_yaw = dval(v) as f32;
                e.needs_sync = true;
            }
            rec::SLEEP_TICKS => {
                if let Some(st) = state(e) {
                    st.sleep_ticks = int;
                }
            }
            rec::ATTACK_TICKER => {
                if let Some(st) = state(e) {
                    st.melee.ticker = int;
                }
            }
            rec::USE_LEFT => {
                if let Some(p) = e.player_mut() {
                    p.actions.set_use_left(tick, int);
                }
            }
            rec::ENCHANT_SEED => {
                if let Some(p) = e.player_mut() {
                    p.menus.set_enchant_seed(int);
                }
            }
            rec::SCORE => {
                if let Some(st) = state(e) {
                    st.score = int;
                }
                set_meta(e, player::DATA_SCORE_ID.index, MetaValue::Int(int));
            }
            rec::XP_COOLDOWN => {
                if let Some(st) = state(e) {
                    st.xp_delay = int.max(0);
                }
            }
            rec::WARDEN_LEVEL => crate::gameevents::warden_set(e, 0, int),
            rec::WARDEN_COOLDOWN => crate::gameevents::warden_set(e, 1, int),
            rec::WARDEN_SINCE => crate::gameevents::warden_set(e, 2, int),
            rec::REGEN_SATURATED | rec::REGEN_UNSATURATED | rec::STARVATION => {
                if let Some(p) = plugin_mut(e) {
                    p.regen[(f - rec::REGEN_SATURATED) as usize] = int;
                }
            }
            rec::FLYING_FALL => {
                if let Some(p) = plugin_mut(e) {
                    p.flying_fall_damage = v.clamp(-1, 1) as i8;
                }
            }
            rec::IDLE => {
                if let Some(p) = e.player() {
                    p.link.acted();
                }
            }
            rec::HEALTH_SCALE => {
                let scale = dval(v);
                if let Some(p) = plugin_mut(e) {
                    p.health_scale = (scale.is_finite() && scale > 0.0).then_some(scale);
                }
                // The next sync sends the health again with the new scale.
                if let Some(st) = state(e) {
                    st.sent.health = -1.0;
                }
            }
            rec::FALL_DISTANCE => e.fall_distance = dval(v).max(0.0),
            rec::POSE => crate::player_pose::set_pose(e, int.clamp(0, 18)),
            _ => {}
        }
    }

    pub(crate) fn apply_player_action(&mut self, id: i32, kind: i32, args: &[i64], item: &[u8]) {
        let arg = |i: usize| args.get(i).copied().unwrap_or(0);
        let tick = self.tick;
        match kind {
            act::SWING => self.cmd_swing(id, arg(0) != 0),
            act::HEAL => {
                if let Some(e) = self.entities.get_mut(id) {
                    let reason = std::str::from_utf8(item).unwrap_or("CUSTOM");
                    crate::survival::damage::heal(e, dval(arg(0)) as f32, reason, false);
                }
            }
            act::WAKE => {
                self.with_dim(self.dim_of(id), |g| crate::survival::wake_up(g, id));
            }
            act::KNOCKBACK => {
                if let Some(e) = self.entities.get_mut(id) {
                    let why = Push::new(None, "UNKNOWN");
                    let [power, x, z] = [0, 1, 2].map(|i| dval(arg(i)));
                    crate::survival::knockback(e, power, x, z, why);
                    crate::player_events::motion_due(e);
                }
            }
            act::HURT_ANIMATION => {
                let yaw = dval(arg(0)) as f32;
                let packet = magnetite_protocol::packets::play::HurtAnimation { id, yaw };
                self.send_self_and_tracking(id, &packet);
            }
            act::ENTITY_EVENT => {
                let packet = magnetite_protocol::packets::play::EntityEvent {
                    entity_id: id,
                    event: arg(0) as i8,
                };
                self.send_self_and_tracking(id, &packet);
            }
            act::PICKUP_ANIMATION => {
                let packet = magnetite_protocol::packets::play::TakeItemEntity {
                    item_id: arg(0) as i32,
                    collector_id: id,
                    amount: arg(1) as i32,
                };
                self.send_self_and_tracking(id, &packet);
            }
            act::SLOT_BREAK => {
                // Entity events 47 to 52 break the main hand.
                let packet = magnetite_protocol::packets::play::EntityEvent {
                    entity_id: id,
                    event: (47 + arg(0)) as i8,
                };
                let bytes = std::sync::Arc::new(magnetite_protocol::Packet::to_bytes(&packet));
                if arg(1) == 0 {
                    self.send_self_and_tracking(id, &packet);
                } else {
                    for viewer in &args[2..] {
                        if let Some(v) = self.views.get(&(*viewer as i32)) {
                            v.link.send_raw(bytes.clone());
                        }
                    }
                }
            }
            act::DAMAGE_ITEM => {
                const SLOTS: [&str; 6] = ["mainhand", "offhand", "feet", "legs", "chest", "head"];
                let Some(slot) = SLOTS.get(arg(0) as usize) else {
                    return;
                };
                let mut fx = Vec::new();
                if let Some(e) = self.entities.get_mut(id) {
                    let mut rng = magnetite_entity::entity_rng();
                    crate::combat::wear_slot(e, slot, arg(1) as i32, &mut rng, &mut fx);
                }
                self.apply_effects(fx);
            }
            act::RIPTIDE => {
                let item = crate::plugin_events::parse_item(item);
                if let Some(e) = self.entities.get_mut(id) {
                    let until = tick + arg(0).max(0) as u64;
                    crate::vehicles::start_spin(e, until, item, 0);
                }
            }
            act::ATTACK => self.plugin_attack(id, arg(0) as i32),
            act::MOUNT => {
                let _ = self.cmd_mount(arg(0) as i32, arg(1) as i32);
            }
            act::RESET_FLY => {
                if let Some(p) = self.entities.get_mut(id).and_then(|e| e.player_mut()) {
                    p.flying = Default::default();
                }
            }
            act::RESPAWN => crate::survival::respawn_for(self, id, "PLUGIN"),
            act::SAVE => self.write_player(id),
            act::REFRESH_MENU => {
                if let Some(p) = self.entities.get_mut(id).and_then(|e| e.player_mut()) {
                    p.menus
                        .queue_plugin(crate::plugin_menus::op::REFRESH, Vec::new());
                }
            }
            act::RESEND => self.plugin_resend(id, arg(0)),
            act::LOAD => self.plugin_load_player(id),
            act::DISMOUNT => {
                self.cmd_dismount(arg(0) as i32);
            }
            act::DROP
            | act::BREAK
            | act::SLEEP
            | act::OPEN_SIGN
            | act::USE_START
            | act::USE_STOP
            | act::USE_COMPLETE => {
                let a = match kind {
                    act::DROP => Action::Drop(arg(0) != 0),
                    act::BREAK => Action::Break([arg(0) as i32, arg(1) as i32, arg(2) as i32]),
                    act::SLEEP => {
                        Action::Sleep([arg(0) as i32, arg(1) as i32, arg(2) as i32], arg(3) != 0)
                    }
                    act::USE_START => Action::UseStart(arg(0) as u8),
                    act::USE_STOP => Action::UseStop,
                    act::OPEN_SIGN => {
                        Action::OpenSign([arg(0) as i32, arg(1) as i32, arg(2) as i32], arg(3) != 0)
                    }
                    _ => Action::UseComplete,
                };
                if let Some(p) = self.entities.get_mut(id).and_then(plugin_mut) {
                    p.actions.push(a);
                    if self.gathered.on {
                        self.gathered.players.push(id);
                    }
                }
            }
            _ => {}
        }
    }

    // Sends a client what it forgot after a respawn packet of a plugin.
    fn plugin_resend(&mut self, id: i32, what: i64) {
        let Some(e) = self.entities.get_mut(id) else {
            return;
        };
        if what == resend::WORLD {
            if let Some(link) = e.player().map(|p| p.link.clone()) {
                self.send_level_info(id, &link);
            }
            return;
        }
        if what == resend::ABILITIES {
            if let Some(p) = e.player() {
                p.link.send(&p.host.abilities());
            }
            return;
        }
        // The next sync sends health, food, experience, attributes and effects.
        if let Some(st) = state(e) {
            st.started = false;
        }
        if what == resend::ITEMS
            && let Some(p) = e.player_mut()
        {
            p.menus
                .queue_plugin(crate::plugin_menus::op::REFRESH, Vec::new());
            p.link
                .send(&magnetite_protocol::packets::play::SetHeldSlot {
                    slot: p.inventory.selected as i32,
                });
        }
    }

    // Reads the saved data of a player onto the live player.
    fn plugin_load_player(&mut self, id: i32) {
        let Some(uuid) = self.entities.get(id).map(|e| e.uuid) else {
            return;
        };
        let Ok(Some(tag)) = self.store.read_player(uuid) else {
            return;
        };
        self.host.load_pdc(uuid, Some(&tag));
        let Some(e) = self.entities.get_mut(id) else {
            return;
        };
        crate::storage::apply_player(e, &tag);
        // The client gets the loaded inventory and the next sync the loaded health.
        if let Some(p) = e.player_mut() {
            for (slot, item) in p.inventory.slots.iter().enumerate() {
                p.link
                    .send(&magnetite_protocol::packets::play::SetPlayerInventory {
                        slot: slot as i32,
                        item: item.clone(),
                    });
            }
            p.link
                .send(&magnetite_protocol::packets::play::SetHeldSlot {
                    slot: p.inventory.selected as i32,
                });
            p.survival.sent = Default::default();
        }
    }

    // A full player attack on an entity without the reach check.
    fn plugin_attack(&mut self, id: i32, target: i32) {
        if id == target || self.entities.get(target).is_none() {
            return;
        }
        let mut fx = Vec::new();
        {
            let near = |area: &magnetite_entity::Aabb| self.ids_in(area);
            let ours = |_: i32| true;
            let reader = crate::explosion::Reader(&self.chunks);
            let arena = crate::combat::Arena {
                entities: &self.entities,
                tick: self.tick,
                blocks: &reader,
                near: &near,
                ours: &ours,
                teams: Some(&self.world.cmd.scoreboard),
                dragons: &self.dragons,
                shielded: &|who, at| self.spawn_protected(who, at),
            };
            // Safe because the plugin sync runs alone and the attack never borrows the attacker twice.
            let Some(p) = (unsafe { self.entities.get_unchecked(id) }) else {
                return;
            };
            crate::combat::player_attack(&arena, p, target, None, &mut fx);
        }
        self.apply_effects(fx);
    }

    /// Sends a packet to a player and every client tracking it.
    pub(crate) fn send_self_and_tracking<P: magnetite_protocol::Packet>(&mut self, id: i32, p: &P) {
        let bytes = std::sync::Arc::new(p.to_bytes());
        if let Some(v) = self.views.get(&id) {
            v.link.send_raw(bytes.clone());
        }
        self.outbox.push(crate::view::Outgoing::Tracking(id, bytes));
    }

    // Tells players that joined after a plugin moved someone in the tab list where they sit.
    fn send_list_orders(&mut self) {
        let mut ops = self.host.player_ops.lock();
        if ops.orders.is_empty() {
            return;
        }
        let entries: Vec<magnetite_protocol::packets::play::PlayerInfoEntry> = ops
            .orders
            .iter()
            .filter_map(|(id, order)| {
                let uuid = self.views.get(id)?.link.uuid();
                Some(magnetite_protocol::packets::play::PlayerInfoEntry {
                    uuid,
                    list_order: *order,
                    ..Default::default()
                })
            })
            .collect();
        let packet = magnetite_protocol::packets::play::PlayerInfoUpdate {
            actions: magnetite_protocol::packets::play::info_action::UPDATE_LIST_ORDER,
            entries,
        };
        let bytes = std::sync::Arc::new(magnetite_protocol::Packet::to_bytes(&packet));
        for (id, v) in &self.views {
            if ops.told.insert(*id) {
                v.link.send_raw(bytes.clone());
            }
        }
    }
}

// Sets one plugin flag of a player.
fn apply_flag(e: &mut GameEntity, b: i64, on: bool) {
    match b {
        bit::INVULNERABLE => {
            if let Some(p) = plugin_mut(e) {
                p.invulnerable = on;
            }
        }
        bit::GLOWING | bit::INVISIBLE => {
            if let Some(p) = plugin_mut(e) {
                if b == bit::GLOWING {
                    p.glowing = on;
                } else {
                    p.invisible = on;
                }
            }
            crate::survival::effects::sync_flags(e);
        }
        bit::SILENT => set_meta(e, entity::DATA_SILENT.index, MetaValue::Boolean(on)),
        bit::NO_GRAVITY => {
            e.no_gravity = on;
            set_meta(e, entity::DATA_NO_GRAVITY.index, MetaValue::Boolean(on));
        }
        bit::FIXED_POSE => e.plugin_state_mut().fixed_pose = on,
        bit::GLIDING => crate::player_pose::set_gliding(e, on),
        bit::SWIMMING => set_flag_bit(e, 4, on),
        bit::RIPTIDE => {
            let cur = match e.meta.get(living_entity::DATA_LIVING_ENTITY_FLAGS.index) {
                Some(MetaValue::Byte(b)) => *b,
                _ => 0,
            };
            let next = if on { cur | 4 } else { cur & !4 };
            set_meta(
                e,
                living_entity::DATA_LIVING_ENTITY_FLAGS.index,
                MetaValue::Byte(next),
            );
        }
        bit::CAN_PICKUP => {
            if let Some(p) = plugin_mut(e) {
                p.can_pickup = on;
            }
        }
        bit::COLLIDABLE => e.plugin_state_mut().collidable = on,
        bit::NAME_VISIBLE => set_meta(
            e,
            entity::DATA_CUSTOM_NAME_VISIBLE.index,
            MetaValue::Boolean(on),
        ),
        bit::SEEN_CREDITS => {
            if let Some(p) = e.player_mut() {
                p.travel.seen_credits = on;
            }
        }
        bit::AFFECTS_SPAWNING => {
            if let Some(p) = plugin_mut(e) {
                p.affects_spawning = on;
            }
        }
        bit::SLEEP_IGNORED => {
            if let Some(p) = plugin_mut(e) {
                p.sleep_ignored = on;
            }
        }
        bit::FREEZE_LOCKED => {
            if let Some(p) = plugin_mut(e) {
                p.freeze_locked = on;
            }
        }
        bit::SNEAKING => {
            if let Some(p) = e.player() {
                p.host.set_flag(crate::host::flag::SNEAKING, on);
            }
            set_flag_bit(e, 1, on);
        }
        bit::SPRINTING => {
            crate::survival::set_sprinting(e, on);
        }
        bit::WON_GAME => {
            if let Some(p) = e.player_mut() {
                p.travel.won_game = on;
            }
        }
        _ => {}
    }
}

/// Per tick plugin player work.
pub(crate) fn player_tick(ctx: &mut PlayerCtx<'_, '_, '_>) {
    let e = &mut *ctx.player;
    let asleep = e.player().is_some_and(|p| p.survival.sleeping.is_some());
    e.touchless = asleep || crate::survival::is_spectator(e);
    crate::player_equip::tell(e);
    let arrows = meta_int(e, living_entity::DATA_ARROW_COUNT_ID.index);
    let stingers = meta_int(e, living_entity::DATA_STINGER_COUNT_ID.index);
    let Some(p) = plugin_mut(e) else {
        return;
    };
    let mut arrows_next = None;
    let mut stingers_next = None;
    // One arrow falls out after twenty times thirty minus the count.
    if arrows > 0 {
        if p.arrow_timer <= 0 {
            p.arrow_timer = 20 * (30 - arrows);
        }
        p.arrow_timer -= 1;
        if p.arrow_timer <= 0 {
            arrows_next = Some(arrows - 1);
        }
    }
    if stingers > 0 {
        if p.stinger_timer <= 0 {
            p.stinger_timer = 20 * (30 - stingers);
        }
        p.stinger_timer -= 1;
        if p.stinger_timer <= 0 {
            stingers_next = Some(stingers - 1);
        }
    }
    let left = arrows_next.and_then(|n| magnetite_entity::body_hooks::arrows(e, arrows, n, false));
    if let Some(n) = left {
        set_meta(
            e,
            living_entity::DATA_ARROW_COUNT_ID.index,
            MetaValue::Int(n),
        );
    }
    if let Some(n) = stingers_next {
        set_meta(
            e,
            living_entity::DATA_STINGER_COUNT_ID.index,
            MetaValue::Int(n),
        );
    }
    run_actions(ctx);
}

/// Runs the actions plugins gave a player.
pub(crate) fn run_actions(ctx: &mut PlayerCtx<'_, '_, '_>) {
    let Some(p) = plugin_mut(ctx.player) else {
        return;
    };
    for a in std::mem::take(&mut p.actions) {
        match a {
            Action::Drop(all) => crate::interact::plugin_drop(ctx, all),
            Action::Break(pos) => {
                crate::interact::plugin_break(ctx, pos);
            }
            Action::Sleep(pos, force) => crate::survival::sleep(ctx, pos, force),
            Action::UseStart(hand) => crate::interact::plugin_use_start(ctx, hand),
            Action::UseStop => crate::interact::plugin_use_stop(ctx),
            Action::UseComplete => crate::interact::plugin_use_complete(ctx),
            Action::OpenSign(pos, front) => crate::interact::plugin_open_sign(ctx, pos, front),
        }
    }
}

// Puts saved entity data on a shoulder.
pub(crate) fn set_shoulder(e: &mut GameEntity, side: usize, tag: Option<Compound>) {
    let variant = tag.as_ref().and_then(|t| {
        (t.get("id").and_then(Tag::as_str) == Some("minecraft:parrot"))
            .then(|| t.get("Variant").and_then(Tag::as_i64).unwrap_or(0) as i32)
    });
    let index = if side == 0 {
        player::DATA_SHOULDER_PARROT_LEFT.index
    } else {
        player::DATA_SHOULDER_PARROT_RIGHT.index
    };
    if let Some(p) = plugin_mut(e) {
        p.shoulders[side] = tag;
    }
    set_meta(e, index, MetaValue::OptionalUnsignedInt(variant));
}

/// The state a respawned player starts with.
pub(crate) fn respawned(old: &PluginPlayer) -> PluginPlayer {
    // The plugin distances stay.
    PluginPlayer {
        health_scale: old.health_scale,
        sim_distance: old.sim_distance,
        // The parrots on the shoulders stay too.
        shoulders: old.shoulders.clone(),
        ..Default::default()
    }
}

impl Game {
    /// Simulation distance of a player.
    pub(crate) fn player_sim_distance(&self, id: i32) -> i32 {
        // Safe because only the main thread calls this between stages.
        let e = unsafe { self.entities.get_shared(id) };
        // Without its own distance a player gets the one of its world.
        let world = e.map_or(self.dims.active, |e| e.dim);
        e.and_then(plugin)
            .and_then(|p| p.sim_distance)
            .unwrap_or_else(|| {
                crate::host_world_queries::sim_of(world, self.config.simulation_distance)
            })
    }

    /// Distinct chunk and simulation distance pairs.
    pub(crate) fn player_sim_centers(&self) -> Vec<(magnetite_world::ChunkPos, i32)> {
        let mut out: Vec<(magnetite_world::ChunkPos, i32)> = self
            .world_views()
            .filter_map(|(&id, _)| {
                let s = self.entities.published(id)?.read();
                let at = magnetite_world::ChunkPos::new(s.chunk_x, s.chunk_z);
                Some((at, self.player_sim_distance(id)))
            })
            .collect();
        // Players crowd into few chunks.
        out.sort_unstable();
        out.dedup();
        out
    }
}

/// Writes the plugin state of a player into its save.
pub(crate) fn save(e: &GameEntity, tag: &mut Compound) {
    crate::play_times::save(e, tag);
    magnetite_entity::birth::save_lived(tag, e.lived());
    let Some(p) = plugin(e) else {
        return;
    };
    // Vanilla entity fields first.
    if p.invulnerable {
        tag.insert("Invulnerable".into(), Tag::Byte(1));
    }
    if p.glowing {
        tag.insert("Glowing".into(), Tag::Byte(1));
    }
    if meta_bool(e, entity::DATA_SILENT.index) {
        tag.insert("Silent".into(), Tag::Byte(1));
    }
    if e.no_gravity {
        tag.insert("NoGravity".into(), Tag::Byte(1));
    }
    magnetite_entity::save_visual_fire(tag, p.visual_fire);
    if let Some(MetaValue::OptionalComponent(Some(c))) = e.meta.get(entity::DATA_CUSTOM_NAME.index)
    {
        tag.insert("CustomName".into(), c.to_nbt());
    }
    if meta_bool(e, entity::DATA_CUSTOM_NAME_VISIBLE.index) {
        tag.insert("CustomNameVisible".into(), Tag::Byte(1));
    }
    if p.invisible {
        tag.insert("Bukkit.invisible".into(), Tag::Byte(1));
    }
    if p.max_air != 300 {
        tag.insert("Bukkit.MaxAirSupply".into(), Tag::Int(p.max_air));
    }
    if p.freeze_locked {
        tag.insert("Paper.FreezeLock".into(), Tag::Byte(1));
    }
    for (key, side) in [("ShoulderEntityLeft", 0), ("ShoulderEntityRight", 1)] {
        if let Some(c) = &p.shoulders[side] {
            tag.insert(key.into(), Tag::Compound(c.clone()));
        }
    }
    if p.flying_fall_damage >= 0 {
        tag.insert(
            "Paper.FlyingFallDamage".into(),
            Tag::Byte(p.flying_fall_damage),
        );
    }
}

/// Reads the plugin state of a player from its save.
pub(crate) fn load(e: &mut GameEntity, tag: &Compound) {
    let on = |k: &str| tag.get(k).and_then(Tag::as_i64) == Some(1);
    e.set_lived(magnetite_entity::birth::lived(tag));
    let silent = on("Silent");
    let no_gravity = on("NoGravity");
    let name_visible = on("CustomNameVisible");
    let name = tag.get("CustomName").map(magnetite_entity::text_from_tag);
    if let Some(p) = plugin_mut(e) {
        p.invulnerable = on("Invulnerable");
        p.glowing = on("Glowing");
        p.invisible = on("Bukkit.invisible");
        p.max_air = tag
            .get("Bukkit.MaxAirSupply")
            .and_then(Tag::as_i64)
            .map_or(300, |v| v as i32);
        p.freeze_locked = on("Paper.FreezeLock");
        p.visual_fire = magnetite_entity::load_visual_fire(tag);
        p.flying_fall_damage = tag
            .get("Paper.FlyingFallDamage")
            .and_then(Tag::as_i64)
            .map_or(-1, |v| v.clamp(0, 1) as i8);
    }
    e.no_gravity = no_gravity;
    if silent {
        e.meta
            .init(entity::DATA_SILENT.index, MetaValue::Boolean(true));
    }
    if no_gravity {
        e.meta
            .init(entity::DATA_NO_GRAVITY.index, MetaValue::Boolean(true));
    }
    if name_visible {
        e.meta.init(
            entity::DATA_CUSTOM_NAME_VISIBLE.index,
            MetaValue::Boolean(true),
        );
    }
    if name.is_some() {
        e.meta.init(
            entity::DATA_CUSTOM_NAME.index,
            MetaValue::OptionalComponent(name),
        );
    }
    for (key, side) in [("ShoulderEntityLeft", 0), ("ShoulderEntityRight", 1)] {
        let saved = tag.get(key).and_then(Tag::as_compound).cloned();
        if saved.as_ref().is_some_and(|c| !c.is_empty()) {
            set_shoulder(e, side, saved);
        }
    }
    let (invisible, glowing) = persistent_flags(e);
    if invisible {
        set_flag_bit(e, 5, true);
    }
    if glowing {
        set_flag_bit(e, 6, true);
    }
}

#[cfg(test)]
#[path = "plugin_player_tests.rs"]
mod tests;
