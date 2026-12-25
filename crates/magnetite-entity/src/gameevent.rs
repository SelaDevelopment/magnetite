// Vanilla game events and the vibration system shared by blocks and mobs.

use crate::Gone;
use crate::entity::{Body, Effect, Entity};
use crate::math::{Vec3, mth};
use crate::plugin_hooks::{self as hooks, ids};
use magnetite_data::entity_data::entity;
use magnetite_data::entity_facts;
use magnetite_data::network::FromTags;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::MetaValue;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{PoisonError, RwLock, RwLockReadGuard};
use uuid::Uuid;

macro_rules! events {
    ($($v:ident = $n:literal),* $(,)?) => {
        /// A game event in registry order.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum GameEvent {
            $(
                #[doc = concat!("The ", $n, " event.")]
                $v,
            )*
            /// An event of a plugin.
            Added(u16),
        }

        // The vanilla events without the ones of plugins.
        enum Order {
            $($v),*
        }

        impl GameEvent {
            /// Every vanilla event in registry order.
            pub const ALL: &'static [GameEvent] = &[$(GameEvent::$v),*];

            /// Registry id.
            pub fn id(self) -> u32 {
                match self {
                    $(GameEvent::$v => Order::$v as u32,)*
                    GameEvent::Added(n) => Self::ALL.len() as u32 + u32::from(n),
                }
            }

            /// Registry name without the vanilla namespace.
            pub fn short(self) -> &'static str {
                match self {
                    $(GameEvent::$v => $n,)*
                    GameEvent::Added(n) => changes().added.get(usize::from(n)).copied().unwrap_or(""),
                }
            }
        }
    };
}

events! {
    BlockActivate = "block_activate",
    BlockAttach = "block_attach",
    BlockChange = "block_change",
    BlockClose = "block_close",
    BlockDeactivate = "block_deactivate",
    BlockDestroy = "block_destroy",
    BlockDetach = "block_detach",
    BlockOpen = "block_open",
    BlockPlace = "block_place",
    Bounce = "bounce",
    ContainerClose = "container_close",
    ContainerOpen = "container_open",
    Drink = "drink",
    Eat = "eat",
    ElytraGlide = "elytra_glide",
    EntityDamage = "entity_damage",
    EntityDie = "entity_die",
    EntityDismount = "entity_dismount",
    EntityInteract = "entity_interact",
    EntityMount = "entity_mount",
    EntityPlace = "entity_place",
    EntityAction = "entity_action",
    Equip = "equip",
    Explode = "explode",
    Flap = "flap",
    FluidPickup = "fluid_pickup",
    FluidPlace = "fluid_place",
    HitGround = "hit_ground",
    InstrumentPlay = "instrument_play",
    ItemInteractFinish = "item_interact_finish",
    ItemInteractStart = "item_interact_start",
    JukeboxPlay = "jukebox_play",
    JukeboxStopPlay = "jukebox_stop_play",
    LightningStrike = "lightning_strike",
    NoteBlockPlay = "note_block_play",
    PrimeFuse = "prime_fuse",
    ProjectileLand = "projectile_land",
    ProjectileShoot = "projectile_shoot",
    SculkSensorTendrilsClicking = "sculk_sensor_tendrils_clicking",
    Shear = "shear",
    Shriek = "shriek",
    Splash = "splash",
    Step = "step",
    Swim = "swim",
    Teleport = "teleport",
    Unequip = "unequip",
    Resonate1 = "resonate_1",
    Resonate2 = "resonate_2",
    Resonate3 = "resonate_3",
    Resonate4 = "resonate_4",
    Resonate5 = "resonate_5",
    Resonate6 = "resonate_6",
    Resonate7 = "resonate_7",
    Resonate8 = "resonate_8",
    Resonate9 = "resonate_9",
    Resonate10 = "resonate_10",
    Resonate11 = "resonate_11",
    Resonate12 = "resonate_12",
    Resonate13 = "resonate_13",
    Resonate14 = "resonate_14",
    Resonate15 = "resonate_15",
}

// What plugins changed about the game events.
struct Changes {
    // Names of the events of plugins.
    added: Vec<&'static str>,
    // Ranges by registry id.
    ranges: BTreeMap<u32, i32>,
}

static CHANGES: RwLock<Changes> = RwLock::new(Changes {
    added: Vec::new(),
    ranges: BTreeMap::new(),
});
// True once a plugin changed something.
static CHANGED: AtomicBool = AtomicBool::new(false);

fn changes() -> RwLockReadGuard<'static, Changes> {
    CHANGES.read().unwrap_or_else(PoisonError::into_inner)
}

/// Sets the range of an event and adds the event when nobody knows it.
pub fn define(name: &str, range: i32) -> GameEvent {
    let known = GameEvent::from_name(name);
    let mut all = CHANGES.write().unwrap_or_else(PoisonError::into_inner);
    let event = known.unwrap_or_else(|| {
        all.added.push(name.to_owned().leak());
        GameEvent::Added((all.added.len() - 1) as u16)
    });
    all.ranges.insert(event.id(), range);
    CHANGED.store(true, Ordering::Release);
    event
}

/// Every event with the ones of plugins in registry order.
pub fn all_events() -> Vec<GameEvent> {
    let added = changes().added.len() as u16;
    let ours = (0..added).map(GameEvent::Added);
    GameEvent::ALL.iter().copied().chain(ours).collect()
}

/// Game event tags listeners filter by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventTag {
    /// Sculk sensors.
    Vibrations,
    /// Wardens.
    WardenCanListen,
    /// Sculk shriekers.
    ShriekerCanListen,
    /// Allays.
    AllayCanListen,
    /// Events a sneaking entity does not make.
    IgnoreSneaking,
}

impl EventTag {
    fn name(self) -> &'static str {
        match self {
            EventTag::Vibrations => "minecraft:vibrations",
            EventTag::WardenCanListen => "minecraft:warden_can_listen",
            EventTag::ShriekerCanListen => "minecraft:shrieker_can_listen",
            EventTag::AllayCanListen => "minecraft:allay_can_listen",
            EventTag::IgnoreSneaking => "minecraft:ignore_vibrations_sneaking",
        }
    }

    fn bits(self) -> u128 {
        static BITS: FromTags<[u128; 5]> = FromTags::new();
        let all = BITS.get(|| {
            let tags = magnetite_data::network::tags().get("minecraft:game_event");
            let mut out = [0u128; 5];
            for (i, t) in [
                EventTag::Vibrations,
                EventTag::WardenCanListen,
                EventTag::ShriekerCanListen,
                EventTag::AllayCanListen,
                EventTag::IgnoreSneaking,
            ]
            .into_iter()
            .enumerate()
            {
                let ids = tags.and_then(|m| m.get(t.name()));
                for &id in ids.map_or(&[][..], |v| v.as_slice()) {
                    if (0..128).contains(&id) {
                        out[i] |= 1 << id;
                    }
                }
            }
            out
        });
        all[self as usize]
    }
}

impl GameEvent {
    /// Event by registry id.
    pub fn from_id(id: u32) -> Option<GameEvent> {
        if let Some(e) = Self::ALL.get(id as usize) {
            return Some(*e);
        }
        let n = id as usize - Self::ALL.len();
        (n < changes().added.len()).then_some(GameEvent::Added(n as u16))
    }

    /// Event by name with or without the namespace.
    pub fn from_name(name: &str) -> Option<GameEvent> {
        let n = name.strip_prefix("minecraft:").unwrap_or(name);
        if let Some(e) = Self::ALL.iter().find(|e| e.short() == n) {
            return Some(*e);
        }
        if !CHANGED.load(Ordering::Acquire) {
            return None;
        }
        let at = changes().added.iter().position(|a| *a == name)?;
        Some(GameEvent::Added(at as u16))
    }

    /// Registry name with the namespace.
    pub fn name(self) -> String {
        match self {
            GameEvent::Added(_) => self.short().to_owned(),
            _ => format!("minecraft:{}", self.short()),
        }
    }

    /// Blocks around the source whose sections are searched for listeners.
    pub fn radius(self) -> i32 {
        if CHANGED.load(Ordering::Acquire)
            && let Some(range) = changes().ranges.get(&self.id())
        {
            return *range;
        }
        match self {
            GameEvent::JukeboxPlay | GameEvent::JukeboxStopPlay => 10,
            GameEvent::Shriek => 32,
            _ => 16,
        }
    }

    /// True when the event is in a game event tag.
    pub fn is(self, tag: EventTag) -> bool {
        let bit = 1u128.checked_shl(self.id()).unwrap_or(0);
        tag.bits() & bit != 0
    }

    /// Vibration frequency from one to fifteen.
    pub fn frequency(self) -> i32 {
        use GameEvent::*;
        match self {
            Step | Swim | Flap => 1,
            ProjectileLand | HitGround | Splash | Bounce => 2,
            ItemInteractFinish | ProjectileShoot | InstrumentPlay => 3,
            EntityAction | ElytraGlide | Unequip => 4,
            EntityDismount | Equip => 5,
            EntityInteract | Shear | EntityMount => 6,
            EntityDamage => 7,
            Drink | Eat => 8,
            ContainerClose | BlockClose | BlockDeactivate | BlockDetach => 9,
            ContainerOpen | BlockOpen | BlockActivate | BlockAttach | PrimeFuse | NoteBlockPlay => {
                10
            }
            BlockChange => 11,
            BlockDestroy | FluidPickup => 12,
            BlockPlace | FluidPlace => 13,
            EntityPlace | LightningStrike | Teleport => 14,
            EntityDie | Explode => 15,
            Added(_) => 0,
            e => (e.id() + 1).saturating_sub(Resonate1.id()) as i32,
        }
    }

    /// Resonance event of a frequency from one to fifteen.
    pub fn resonance(frequency: i32) -> Option<GameEvent> {
        let i = usize::try_from(frequency).ok()?.checked_sub(1)?;
        (i < 15).then(|| Self::ALL[GameEvent::Resonate1.id() as usize + i])
    }
}

/// Redstone strength of a vibration heard at a distance.
pub fn redstone_strength(distance: f32, radius: i32) -> i32 {
    let scale = 15.0 / radius as f64;
    (15 - mth::floor(scale * distance as f64)).max(1)
}

/// The entity that caused an event.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Source {
    /// Network id.
    pub id: i32,
    /// UUID.
    pub uuid: Uuid,
    /// Entity type registry id.
    pub kind: u32,
    /// Living entity.
    pub living: bool,
    /// Spectating player.
    pub spectator: bool,
    /// Sneaking.
    pub careful: bool,
    /// Wardens and wool items make no vibrations.
    pub dampens: bool,
    /// A warden may target it.
    pub targetable: bool,
    /// The player behind it.
    pub player: Option<i32>,
    /// Shooter of a projectile.
    pub owner: Option<(i32, Uuid)>,
    /// Experience a sculk catalyst takes when this entity dies.
    pub xp_reward: i32,
    /// Experience orbs this entity drops on death unless a catalyst takes them.
    pub xp_drop: i32,
    /// Who killed this entity.
    pub killer: Option<i32>,
    /// Only the id is known.
    pub unresolved: bool,
}

impl Source {
    /// Source known only by id.
    pub fn by_id(id: i32) -> Self {
        Self {
            id,
            uuid: Uuid::nil(),
            kind: 0,
            living: false,
            spectator: false,
            careful: false,
            dampens: false,
            targetable: false,
            player: None,
            owner: None,
            xp_reward: 0,
            xp_drop: 0,
            killer: None,
            unresolved: true,
        }
    }

    /// Id and UUID pair saved with a vibration.
    pub fn handle(&self) -> (i32, Uuid) {
        (self.id, self.uuid)
    }
}

/// One emitted game event.
#[derive(Debug, Clone, PartialEq)]
pub struct Emission {
    pub event: GameEvent,
    /// Source position.
    pub pos: [f64; 3],
    /// Entity that caused it.
    pub source: Option<Source>,
    /// Block state it affected.
    pub state: Option<u32>,
}

/// Asks plugins whether a listener hears an event. They see it as cancelled when it can not.
pub fn hears(at: [f64; 3], e: &Emission, able: bool) -> bool {
    let asked = hooks::fire(ids::HEARD, |p| {
        p.pos(at.map(|v| v.floor() as i32))
            .str(&e.event.name())
            .int(e.source.map_or(-1, |s| s.id))
            .int(i32::from(able));
    });
    asked.map_or(able, |a| !a.cancelled())
}

impl Emission {
    /// Event without a source.
    pub fn new(event: GameEvent, pos: [f64; 3]) -> Self {
        Self {
            event,
            pos,
            source: None,
            state: None,
        }
    }

    /// Event at the center of a block.
    pub fn at_block(event: GameEvent, pos: [i32; 3]) -> Self {
        Self::new(event, center(pos))
    }

    /// Adds the causing entity.
    pub fn by(mut self, source: Option<Source>) -> Self {
        self.source = source;
        self
    }

    /// Adds the affected block state.
    pub fn with_state(mut self, state: Option<u32>) -> Self {
        self.state = state;
        self
    }

    /// Block position of the source.
    pub fn block_pos(&self) -> [i32; 3] {
        containing(self.pos)
    }
}

/// Center of a block.
pub fn center(p: [i32; 3]) -> [f64; 3] {
    [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5]
}

/// Block holding a point.
pub fn containing(p: [f64; 3]) -> [i32; 3] {
    [mth::floor(p[0]), mth::floor(p[1]), mth::floor(p[2])]
}

/// Squared distance of two block positions.
pub fn block_dist_sqr(a: [i32; 3], b: [i32; 3]) -> i64 {
    (0..3)
        .map(|i| {
            let d = i64::from(a[i].abs_diff(b[i]));
            d.saturating_mul(d)
        })
        .fold(0, i64::saturating_add)
}

/// True when a listener at a point hears an event at another.
pub fn in_listener_range(listener: [f64; 3], source: [f64; 3], radius: i32) -> bool {
    block_dist_sqr(containing(listener), containing(source)) <= (radius as i64) * (radius as i64)
}

fn state_table(tag: &str) -> Vec<bool> {
    let ids = magnetite_data::network::tags()
        .get("minecraft:block")
        .and_then(|t| t.get(tag));
    let ids = ids.map_or(&[][..], |v| v.as_slice());
    (0..magnetite_data::blocks::STATE_COUNT)
        .map(|s| {
            magnetite_data::blocks::block_of_state(s)
                .and_then(|b| magnetite_data::registries::BLOCK.id(b.name))
                .is_some_and(|id| ids.contains(&(id as i32)))
        })
        .collect()
}

/// True for wool.
pub fn occludes(state: u32) -> bool {
    static T: FromTags<Vec<bool>> = FromTags::new();
    T.get(|| state_table("minecraft:occludes_vibration_signals"))
        .get(state as usize)
        .copied()
        .unwrap_or(false)
}

/// True for wool blocks, carpets, slabs and stairs.
pub fn dampens(state: u32) -> bool {
    static T: FromTags<Vec<bool>> = FromTags::new();
    T.get(|| state_table("minecraft:dampens_vibrations"))
        .get(state as usize)
        .copied()
        .unwrap_or(false)
}

/// True for items that make an item entity silent.
pub fn item_dampens(item: i32) -> bool {
    magnetite_data::network::tags()
        .get("minecraft:item")
        .and_then(|t| t.get("minecraft:dampens_vibrations"))
        .is_some_and(|ids| ids.contains(&item))
}

// True when a block on the line matches.
fn line_hits(block: &impl Fn([i32; 3]) -> u32, from: [f64; 3], to: [f64; 3]) -> bool {
    if from == to {
        return false;
    }
    let lerp = |t: f64, a: f64, b: f64| a + t * (b - a);
    let (tx, ty, tz) = (
        lerp(-1.0e-7, to[0], from[0]),
        lerp(-1.0e-7, to[1], from[1]),
        lerp(-1.0e-7, to[2], from[2]),
    );
    let (fx, fy, fz) = (
        lerp(-1.0e-7, from[0], to[0]),
        lerp(-1.0e-7, from[1], to[1]),
        lerp(-1.0e-7, from[2], to[2]),
    );
    let mut cur = [mth::floor(fx), mth::floor(fy), mth::floor(fz)];
    if occludes(block(cur)) {
        return true;
    }
    let (dx, dy, dz) = (tx - fx, ty - fy, tz - fz);
    let sign = |d: f64| {
        if d > 0.0 {
            1
        } else if d < 0.0 {
            -1
        } else {
            0
        }
    };
    let (sx, sy, sz) = (sign(dx), sign(dy), sign(dz));
    let delta = |s: i32, d: f64| if s == 0 { f64::MAX } else { s as f64 / d };
    let (ddx, ddy, ddz) = (delta(sx, dx), delta(sy, dy), delta(sz, dz));
    let frac = |v: f64| v - v.floor();
    let start = |s: i32, d: f64, v: f64| d * if s > 0 { 1.0 - frac(v) } else { frac(v) };
    let (mut t_x, mut t_y, mut t_z) = (start(sx, ddx, fx), start(sy, ddy, fy), start(sz, ddz, fz));
    while t_x <= 1.0 || t_y <= 1.0 || t_z <= 1.0 {
        if t_x < t_y {
            if t_x < t_z {
                cur[0] += sx;
                t_x += ddx;
            } else {
                cur[2] += sz;
                t_z += ddz;
            }
        } else if t_y < t_z {
            cur[1] += sy;
            t_y += ddy;
        } else {
            cur[2] += sz;
            t_z += ddz;
        }
        if occludes(block(cur)) {
            return true;
        }
    }
    false
}

/// True when wool blocks every nudged line between two points.
pub fn occluded(block: impl Fn([i32; 3]) -> u32, origin: [f64; 3], dest: [f64; 3]) -> bool {
    let from = center(containing(origin));
    let to = center(containing(dest));
    const NUDGE: f64 = 9.999_999_747_378_752e-6;
    for d in [
        [0.0, -1.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, -1.0],
        [0.0, 0.0, 1.0],
        [-1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
    ] {
        let nudged = [
            from[0] + d[0] * NUDGE,
            from[1] + d[1] * NUDGE,
            from[2] + d[2] * NUDGE,
        ];
        if !line_hits(&block, nudged, to) {
            return false;
        }
    }
    true
}

/// The player whose careful step keeps a listener of these events from hearing it.
pub fn avoided_by(tag: EventTag, e: &Emission) -> Option<i32> {
    let s = e.source.as_ref()?;
    let player = magnetite_data::entities::by_id(s.kind)?.name == "minecraft:player";
    let hushed = s.careful && !s.spectator && e.event.is(EventTag::IgnoreSneaking);
    (player && hushed && e.event.is(tag)).then_some(s.id)
}

/// Shared vibration listener checks.
pub fn valid_vibration(tag: EventTag, e: &Emission) -> bool {
    if !e.event.is(tag) {
        return false;
    }
    if let Some(s) = &e.source {
        if s.spectator {
            return false;
        }
        if s.careful && e.event.is(EventTag::IgnoreSneaking) {
            return false;
        }
        if s.dampens {
            return false;
        }
    }
    e.state.is_none_or(|st| !dampens(st))
}

/// A vibration on its way to a listener.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VibrationInfo {
    pub event: GameEvent,
    /// Distance it travels.
    pub distance: f32,
    /// Origin.
    pub pos: [f64; 3],
    /// Entity that caused it.
    pub source: Option<(i32, Uuid)>,
    /// Shooter of the projectile that caused it.
    pub owner: Option<(i32, Uuid)>,
}

fn uuid_tag(id: &Uuid) -> Tag {
    let b = id.as_u128();
    Tag::IntArray(vec![
        (b >> 96) as i32,
        (b >> 64) as i32,
        (b >> 32) as i32,
        b as i32,
    ])
}

fn uuid_from(t: &Tag) -> Option<Uuid> {
    let Tag::IntArray(a) = t else {
        return None;
    };
    (a.len() == 4).then(|| {
        Uuid::from_u128(
            a.iter()
                .fold(0u128, |acc, &x| (acc << 32) | x as u32 as u128),
        )
    })
}

fn handle_of(c: &Compound, key: &str, id_key: &str) -> Option<(i32, Uuid)> {
    let uuid = c.get(key).and_then(uuid_from)?;
    let id = c.get(id_key).and_then(Tag::as_i64).unwrap_or(-1) as i32;
    Some((id, uuid))
}

impl VibrationInfo {
    /// Saved form.
    pub fn to_nbt(&self) -> Compound {
        let mut c = Compound::new();
        c.insert("game_event".into(), Tag::String(self.event.name()));
        c.insert("distance".into(), Tag::Float(self.distance));
        c.insert(
            "pos".into(),
            Tag::List(self.pos.iter().map(|&v| Tag::Double(v)).collect()),
        );
        if let Some((id, uuid)) = self.source {
            c.insert("source".into(), uuid_tag(&uuid));
            c.insert("source_id".into(), Tag::Int(id));
        }
        if let Some((id, uuid)) = self.owner {
            c.insert("projectile_owner".into(), uuid_tag(&uuid));
            c.insert("projectile_owner_id".into(), Tag::Int(id));
        }
        c
    }

    /// Reads the saved form.
    pub fn from_nbt(c: &Compound) -> Option<Self> {
        let event = GameEvent::from_name(c.get("game_event")?.as_str()?)?;
        let distance = match c.get("distance")? {
            Tag::Float(v) => *v,
            Tag::Double(v) => *v as f32,
            _ => return None,
        };
        let Some(Tag::List(p)) = c.get("pos") else {
            return None;
        };
        let mut pos = [0.0; 3];
        for (i, t) in p.iter().take(3).enumerate() {
            pos[i] = match t {
                Tag::Double(v) => *v,
                Tag::Float(v) => *v as f64,
                _ => return None,
            };
        }
        Some(Self {
            event,
            distance,
            pos,
            source: handle_of(c, "source", "source_id"),
            owner: handle_of(c, "projectile_owner", "projectile_owner_id"),
        })
    }
}

/// Vibration state of one listener.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Vibrations {
    /// Vibration travelling to the listener.
    pub current: Option<VibrationInfo>,
    /// Ticks until it arrives.
    pub travel: i32,
    /// Best candidate heard and the tick it was heard.
    pub candidate: Option<(VibrationInfo, i64)>,
    /// Resend the particle after a load.
    pub reload: bool,
}

/// What one vibration tick did.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TickOut {
    /// A vibration particle to send from a point that takes some ticks to arrive.
    pub particle: Option<([f64; 3], i32)>,
    /// The vibration that arrived.
    pub received: Option<VibrationInfo>,
    /// The state changed and should be saved.
    pub changed: bool,
}

impl Vibrations {
    /// True when nothing is pending.
    pub fn is_idle(&self) -> bool {
        self.current.is_none() && self.candidate.is_none() && !self.reload
    }

    /// Saved form in the vanilla listener layout.
    pub fn to_nbt(&self) -> Compound {
        let mut c = Compound::new();
        if let Some(v) = &self.current {
            c.insert("event".into(), Tag::Compound(v.to_nbt()));
        }
        let mut sel = Compound::new();
        match &self.candidate {
            Some((v, tick)) => {
                sel.insert("event".into(), Tag::Compound(v.to_nbt()));
                sel.insert("tick".into(), Tag::Long(*tick));
            }
            None => {
                sel.insert("tick".into(), Tag::Long(-1));
            }
        }
        c.insert("selector".into(), Tag::Compound(sel));
        c.insert("event_delay".into(), Tag::Int(self.travel));
        // Vanilla ignores this key.
        if !self.reload {
            c.insert("particle_sent".into(), Tag::Byte(1));
        }
        c
    }

    /// Reads the saved form.
    pub fn from_nbt(c: &Compound) -> Self {
        let current = c
            .get("event")
            .and_then(Tag::as_compound)
            .and_then(VibrationInfo::from_nbt);
        let sel = c.get("selector").and_then(Tag::as_compound);
        let candidate = sel.and_then(|s| {
            let v = s
                .get("event")
                .and_then(Tag::as_compound)
                .and_then(VibrationInfo::from_nbt)?;
            Some((v, s.get("tick").and_then(Tag::as_i64).unwrap_or(-1)))
        });
        Self {
            current,
            travel: c
                .get("event_delay")
                .and_then(Tag::as_i64)
                .unwrap_or(0)
                .max(0) as i32,
            candidate,
            reload: !c.contains_key("particle_sent"),
        }
    }

    /// Reads the listener compound of saved data.
    pub fn read(data: &Compound) -> Self {
        data.get("listener")
            .and_then(Tag::as_compound)
            .map(Self::from_nbt)
            .unwrap_or_default()
    }

    /// Writes the listener compound into saved data.
    pub fn write(&self, data: &mut Compound) {
        data.insert("listener".into(), Tag::Compound(self.to_nbt()));
    }

    /// Adds a candidate heard this tick.
    pub fn add_candidate(&mut self, v: VibrationInfo, tick: i64) {
        let replace = match &self.candidate {
            None => true,
            Some((_, t)) if *t != tick => false,
            Some((old, _)) => {
                if v.distance < old.distance {
                    true
                } else if v.distance > old.distance {
                    false
                } else {
                    v.event.frequency() > old.event.frequency()
                }
            }
        };
        if replace {
            self.candidate = Some((v, tick));
        }
    }

    /// Schedules a heard event toward a listener.
    pub fn schedule(&mut self, e: &Emission, dest: [f64; 3], tick: i64) {
        let d = Vec3::from_array(e.pos)
            .distance_sqr(Vec3::from_array(dest))
            .sqrt() as f32;
        let owner = e.source.and_then(|s| s.owner);
        self.add_candidate(
            VibrationInfo {
                event: e.event,
                distance: d,
                pos: e.pos,
                source: e.source.map(|s| s.handle()),
                owner,
            },
            tick,
        );
    }

    /// One tick of the vibration ticker.
    pub fn tick(&mut self, time: i64, dest: [f64; 3], ready: impl FnOnce() -> bool) -> TickOut {
        let mut out = TickOut::default();
        if self.current.is_none()
            && let Some((v, t)) = self.candidate
            && t < time
        {
            self.current = Some(v);
            self.travel = travel_ticks(v.distance);
            out.particle = Some((v.pos, self.travel));
            out.changed = true;
            self.candidate = None;
        }
        let Some(cur) = self.current else {
            if self.reload {
                self.reload = false;
                out.changed = true;
            }
            return out;
        };
        let mut changed = self.travel > 0;
        if self.reload {
            self.reload = false;
            let initial = travel_ticks(cur.distance);
            let alpha = if initial > 0 {
                1.0 - self.travel as f64 / initial as f64
            } else {
                1.0
            };
            let at = [
                cur.pos[0] + alpha * (dest[0] - cur.pos[0]),
                cur.pos[1] + alpha * (dest[1] - cur.pos[1]),
                cur.pos[2] + alpha * (dest[2] - cur.pos[2]),
            ];
            out.particle = Some((at, self.travel));
        }
        self.travel = (self.travel - 1).max(0);
        if self.travel <= 0 {
            changed = if ready() {
                out.received = Some(cur);
                self.current = None;
                true
            } else {
                false
            };
        }
        out.changed |= changed;
        out
    }
}

/// Ticks a vibration takes over a distance.
pub fn travel_ticks(distance: f32) -> i32 {
    mth::floor(distance as f64)
}

/// Distance in blocks between two block positions.
pub fn block_distance(a: [i32; 3], b: [i32; 3]) -> f32 {
    (block_dist_sqr(a, b) as f64).sqrt() as f32
}

impl<P> Entity<P> {
    /// Facts about this entity as the cause of a game event.
    pub fn game_source(&self) -> Source {
        let living = self.kind.is_living();
        let mut s = Source {
            id: self.id,
            uuid: self.uuid,
            kind: self.kind.id,
            living,
            spectator: false,
            careful: false,
            dampens: false,
            targetable: living && self.is_alive() && self.kind.name != "minecraft:armor_stand",
            player: None,
            owner: None,
            xp_reward: 0,
            xp_drop: 0,
            killer: None,
            unresolved: false,
        };
        match &self.body {
            Body::Item(i) => s.dampens = item_dampens(i.stack.item),
            Body::Mob(m) => {
                s.dampens = m.x.name == "warden";
                s.targetable &= m.x.name != "warden";
            }
            Body::Thing(t) => {
                let projectile = !matches!(
                    t.kind,
                    crate::thing::ThingKind::Tnt { .. }
                        | crate::thing::ThingKind::Static
                        | crate::thing::ThingKind::Crystal
                        | crate::thing::ThingKind::Lightning
                );
                if projectile {
                    s.owner = t.owner.map(|o| (o, Uuid::nil()));
                    if t.owner_is_player {
                        s.player = t.owner;
                    }
                }
            }
            Body::Player(_) => s.player = Some(self.id),
            _ => {}
        }
        if self.player_rider
            && let Some(&rider) = self.passengers.first()
        {
            s.player = s.player.or(Some(rider));
        }
        s
    }

    /// Queues a game event caused by this entity at its position.
    pub fn game_event(&self, event: GameEvent, fx: &mut Vec<Effect>) {
        self.game_event_at(event, self.pos.to_array(), None, fx);
    }

    /// Queues a game event caused by this entity at a point with an affected block state.
    pub fn game_event_at(
        &self,
        event: GameEvent,
        pos: [f64; 3],
        state: Option<u32>,
        fx: &mut Vec<Effect>,
    ) {
        fx.push(Effect::GameEvent(Box::new(Emission {
            event,
            pos,
            source: Some(self.game_source()),
            state,
        })));
    }
}

/// Distances an entity walked and flew.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Walk {
    /// Distance walked.
    pub move_dist: f32,
    /// Distance moved in any direction.
    pub fly_dist: f32,
    /// Walk distance of the next step.
    pub next_step: f32,
    /// Fly distance of the next flap.
    pub next_flap: f32,
    /// Wing speed of chickens and parrots.
    pub flap_speed: f32,
    /// Touched water last tick.
    pub was_in_water: bool,
    /// A crouching player.
    pub crouching: bool,
    /// A swimming player.
    pub swimming: bool,
    /// Bounced off a block in the last move.
    pub bounced: bool,
    /// Ticks of elytra flight.
    pub glide: u32,
    /// Steps a ridden horse took without a stop.
    pub gallop: u32,
    /// Loudness of the amethyst chime.
    pub crystal: f32,
    /// Age at the last amethyst chime.
    pub crystal_tick: u32,
}

impl Default for Walk {
    fn default() -> Self {
        Self {
            move_dist: 0.0,
            fly_dist: 0.0,
            next_step: 1.0,
            next_flap: 1.0,
            flap_speed: 0.0,
            was_in_water: false,
            crouching: false,
            swimming: false,
            bounced: false,
            glide: 0,
            gallop: 0,
            crystal: 0.0,
            crystal_tick: 0,
        }
    }
}

fn is_air(state: u32) -> bool {
    magnetite_data::blocks::block_of_state(state).is_some_and(|b| {
        matches!(
            b.name,
            "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
        )
    })
}

pub(crate) fn climbable(state: u32) -> bool {
    static T: FromTags<Vec<bool>> = FromTags::new();
    let t = T.get(|| {
        let mut v = state_table("minecraft:climbable");
        if let Some(b) = magnetite_data::blocks::by_name("minecraft:powder_snow") {
            for s in b.first_state..b.first_state + b.state_count {
                v[s as usize] = true;
            }
        }
        v
    });
    t.get(state as usize).copied().unwrap_or(false)
}

/// How a moving entity makes sounds and events.
fn emits_events(kind: &str) -> bool {
    !matches!(
        kind,
        "minecraft:experience_orb"
            | "minecraft:falling_block"
            | "minecraft:item"
            | "minecraft:tnt"
            | "minecraft:end_crystal"
            | "minecraft:shulker"
            | "minecraft:arrow"
            | "minecraft:spectral_arrow"
            | "minecraft:trident"
            | "minecraft:fishing_bobber"
    )
}

/// Moving entities that make events but no step sounds.
fn emits_sounds(kind: &str) -> bool {
    !matches!(
        kind,
        "minecraft:bat"
            | "minecraft:squid"
            | "minecraft:glow_squid"
            | "minecraft:breeze"
            | "minecraft:endermite"
            | "minecraft:guardian"
            | "minecraft:elder_guardian"
            | "minecraft:silverfish"
    ) && !kind.ends_with("minecart")
        && !kind.ends_with("boat")
        && !kind.ends_with("raft")
}

// Block sounds that ring under hooves.
const WOODEN: [&str; 5] = ["wood", "nether_wood", "stem", "cherry_wood", "bamboo_wood"];
const CRYSTAL: usize = 0;
const INSIDE_STEP: usize = 1;
const COMBINATION_STEP: usize = 2;
const CAMEL_SAND: usize = 3;

fn in_block_tag(state: u32, which: usize) -> bool {
    static T: FromTags<[Vec<bool>; 4]> = FromTags::new();
    let t = T.get(|| {
        [
            state_table("minecraft:crystal_sound_blocks"),
            state_table("minecraft:inside_step_sound_blocks"),
            state_table("minecraft:combination_step_sound_blocks"),
            state_table("minecraft:camel_sand_step_sound_blocks"),
        ]
    });
    t[which].get(state as usize).copied().unwrap_or(false)
}

impl<P> Entity<P> {
    // Walk distance of the next step.
    fn next_step(&self) -> f32 {
        let d = self.walk.move_dist;
        match self.kind.name {
            "minecraft:warden" => d + 0.55,
            "minecraft:turtle" => d + 0.15,
            "minecraft:strider" => d + 0.6,
            _ => (d as i32) as f32 + 1.0,
        }
    }

    // Wing beats of flying mobs.
    fn flap(&mut self) -> bool {
        let age = self.age as i64;
        match self.kind.name {
            "minecraft:chicken" | "minecraft:parrot"
                if self.walk.fly_dist > self.walk.next_flap =>
            {
                self.walk.next_flap = self.walk.fly_dist + self.walk.flap_speed / 2.0;
                true
            }
            "minecraft:bee" => !self.on_ground && age % 2 == 0,
            "minecraft:allay" => !self.on_ground,
            "minecraft:bat" => !self.bat_rests() && age % 10 == 0,
            "minecraft:phantom" => (self.id as i64 * 3 + age) % 25 == 0,
            "minecraft:vex" => age % 4 == 0,
            _ => false,
        }
    }

    // True when the block made a step.
    fn step_from(
        &mut self,
        view: &impl crate::physics::BlockView,
        at: ([i32; 3], u32),
        how: (bool, bool, bool),
        movement: Vec3,
        fx: &mut Vec<Effect>,
    ) -> bool {
        let (pos, state) = at;
        let (sound, vibrate, on_rails) = how;
        if is_air(state) {
            return false;
        }
        let crouched = self.walk.crouching && movement.y == 0.0;
        if !(self.on_ground || climbable(state) || crouched || on_rails) || self.walk.swimming {
            return false;
        }
        if sound {
            self.step_sound(view, pos, state, fx);
            if in_block_tag(state, CRYSTAL) && self.age >= self.walk.crystal_tick + 20 {
                self.crystal_chime(fx);
            }
        }
        if vibrate {
            self.game_event_at(GameEvent::Step, self.pos.to_array(), Some(state), fx);
        }
        true
    }

    /// Step, swim and flap events after a move.
    pub fn movement_events(
        &mut self,
        view: &impl crate::physics::BlockView,
        movement: Vec3,
        fx: &mut Vec<Effect>,
    ) {
        if matches!(self.kind.name, "minecraft:chicken" | "minecraft:parrot") {
            let up = if self.on_ground || self.vehicle.is_some() {
                -1.0
            } else {
                4.0
            };
            self.walk.flap_speed = (self.walk.flap_speed + up * 0.3).clamp(0.0, 1.0);
        }
        let silent = !emits_events(self.kind.name) || self.passes_blocks();
        if silent || self.vehicle.is_some() {
            return;
        }
        let sounds = emits_sounds(self.kind.name);
        let on_rails =
            matches!(self.body, Body::Thing(_)) && self.kind.name.ends_with("minecart") && {
                let p = containing(self.pos.to_array());
                magnetite_data::blocks::block_of_state(view.block(p[0], p[1], p[2]))
                    .is_some_and(|b| b.name.ends_with("rail"))
            };
        let moved = (movement.length() * 0.6000000238418579) as f32;
        let flat = ((movement.x * movement.x + movement.z * movement.z).sqrt() * 0.6000000238418579)
            as f32;
        let support = self.on_pos(1.0e-5);
        let support_state = view.block(support[0], support[1], support[2]);
        self.walk.move_dist += if climbable(support_state) {
            moved
        } else {
            flat
        };
        self.walk.fly_dist += moved;
        let effect = self.on_pos(0.2);
        let effect_state = view.block(effect[0], effect[1], effect[2]);
        if self.walk.move_dist > self.walk.next_step && !is_air(support_state) {
            let only = support == effect;
            let mut produced = self.step_from(
                view,
                (effect, effect_state),
                (sounds, only, on_rails),
                movement,
                fx,
            );
            if !only {
                produced |= self.step_from(
                    view,
                    (support, support_state),
                    (false, true, on_rails),
                    movement,
                    fx,
                );
            }
            if produced {
                self.walk.next_step = self.next_step();
            } else if self.in_water {
                self.walk.next_step = self.next_step();
                if sounds {
                    self.swim_sound(fx);
                }
                self.game_event(GameEvent::Swim, fx);
            }
        } else if is_air(support_state) && self.flap() {
            self.game_event(GameEvent::Flap, fx);
        }
    }

    // Sends a sound of this entity.
    fn entity_sound(&mut self, name: &str, volume: f32, pitch: f32, fx: &mut Vec<Effect>) {
        if matches!(
            self.meta.get(entity::DATA_SILENT.index),
            Some(MetaValue::Boolean(true))
        ) {
            return;
        }
        let source = entity_facts::of(self.kind.id).source;
        let seed = self.rng.next_long();
        let Some(packet) = crate::sound::sound_packet(name, source, self.pos, volume, pitch, seed)
        else {
            return;
        };
        if self.is_player() {
            fx.push(Effect::Tracking {
                id: self.id,
                packet,
            });
        } else {
            fx.push(Effect::Sound {
                pos: self.pos,
                packet,
            });
        }
    }

    // Vanilla playStepSound with the player and mob overrides.
    fn step_sound(
        &mut self,
        view: &impl crate::physics::BlockView,
        pos: [i32; 3],
        state: u32,
        fx: &mut Vec<Effect>,
    ) {
        let block = magnetite_data::block_data::sound(state);
        if self.is_player() {
            if self.in_water {
                self.swim_sound(fx);
                self.entity_sound(block.step, block.volume * 0.05, block.pitch * 0.8, fx);
                return;
            }
            let above = view.block(pos[0], pos[1] + 1, pos[2]);
            let top = magnetite_data::block_data::sound(above);
            if in_block_tag(above, COMBINATION_STEP) {
                self.entity_sound(top.step, top.volume * 0.15, top.pitch, fx);
                self.entity_sound(block.step, block.volume * 0.05, block.pitch * 0.8, fx);
            } else if in_block_tag(above, INSIDE_STEP) {
                self.entity_sound(top.step, top.volume * 0.15, top.pitch, fx);
            } else {
                self.entity_sound(block.step, block.volume * 0.15, block.pitch, fx);
            }
            return;
        }
        let facts = entity_facts::of(self.kind.id);
        let baby = self.is_young();
        match self.kind.name {
            "minecraft:horse"
            | "minecraft:donkey"
            | "minecraft:mule"
            | "minecraft:skeleton_horse"
            | "minecraft:zombie_horse" => self.hoof_sound(view, pos, state, fx),
            "minecraft:strider" if self.in_lava => {
                self.entity_sound("minecraft:entity.strider.step_lava", 1.0, 1.0, fx);
            }
            "minecraft:camel" | "minecraft:camel_husk" if in_block_tag(state, CAMEL_SAND) => {
                let name = format!("{}_sand", facts.step.map_or("", |s| s.0));
                let volume = facts.step.map_or(1.0, |s| s.1);
                self.entity_sound(&name, volume, 1.0, fx);
            }
            "minecraft:turtle" if baby => {
                self.entity_sound("minecraft:entity.turtle.shamble_baby", 0.15, 1.0, fx);
            }
            _ if facts.silent_steps => {}
            _ => match facts.step {
                Some((name, volume)) => self.entity_sound(name, volume, 1.0, fx),
                None => self.entity_sound(block.step, block.volume * 0.15, block.pitch, fx),
            },
        }
    }

    // Hooves ring on wood and gallop under a rider.
    fn hoof_sound(
        &mut self,
        view: &impl crate::physics::BlockView,
        pos: [i32; 3],
        state: u32,
        fx: &mut Vec<Effect>,
    ) {
        if magnetite_data::blocks::fluid(state) != magnetite_data::blocks::Fluid::None {
            return;
        }
        let above = view.block(pos[0], pos[1] + 1, pos[2]);
        let snowy = magnetite_data::blocks::block_of_state(above)
            .is_some_and(|b| b.name == "minecraft:snow");
        let block = magnetite_data::block_data::sound(if snowy { above } else { state });
        let (volume, pitch) = (block.volume * 0.15, block.pitch);
        let chested = matches!(self.kind.name, "minecraft:donkey" | "minecraft:mule");
        let baby = self.is_young();
        if self.is_vehicle() && !chested {
            self.walk.gallop += 1;
            if self.walk.gallop <= 5 {
                self.entity_sound("minecraft:entity.horse.step_wood", volume, pitch, fx);
            } else if self.walk.gallop.is_multiple_of(3) {
                self.entity_sound("minecraft:entity.horse.gallop", volume, pitch, fx);
                if self.kind.name == "minecraft:horse" && self.rng.next_int(10) == 0 {
                    let breath = if baby {
                        "minecraft:entity.baby_horse.breathe"
                    } else {
                        "minecraft:entity.horse.breathe"
                    };
                    self.entity_sound(breath, block.volume * 0.6, pitch, fx);
                }
            }
        } else if WOODEN
            .iter()
            .any(|w| block.step == format!("minecraft:block.{w}.step"))
        {
            self.entity_sound("minecraft:entity.horse.step_wood", volume, pitch, fx);
        } else if baby {
            self.entity_sound("minecraft:entity.baby_horse.step", volume, pitch, fx);
        } else {
            self.entity_sound("minecraft:entity.horse.step", volume, pitch, fx);
        }
    }

    // Louder with speed.
    fn swim_sound(&mut self, fx: &mut Vec<Effect>) {
        let v = self.vel;
        let k = if self.player_rider { 0.4 } else { 0.35 };
        let speed = (v.x * v.x * 0.2 + v.y * v.y + v.z * v.z * 0.2).sqrt() as f32;
        let mut volume = (speed * k).min(1.0);
        let mut name = entity_facts::of(self.kind.id).swim;
        if self.kind.name == "minecraft:skeleton_horse" {
            (name, volume) = self.bone_swim(volume);
        }
        let pitch = 1.0 + (self.rng.next_float() - self.rng.next_float()) * 0.4;
        self.entity_sound(name, volume, pitch, fx);
    }

    // A skeleton horse walks on the ground of a lake.
    pub(crate) fn bone_swim(&mut self, volume: f32) -> (&'static str, f32) {
        const STEP: &str = "minecraft:entity.skeleton_horse.step_water";
        const GALLOP: &str = "minecraft:entity.skeleton_horse.gallop_water";
        const SWIM: &str = "minecraft:entity.skeleton_horse.swim";
        if !self.on_ground {
            return (SWIM, (volume * 25.0).min(0.1));
        }
        if self.passengers.is_empty() {
            return (STEP, 0.3);
        }
        self.walk.gallop += 1;
        let name = match self.walk.gallop {
            0..=5 => STEP,
            n if n.is_multiple_of(3) => GALLOP,
            _ => SWIM,
        };
        (name, 0.3)
    }

    // Falling in at speed is louder.
    fn splash_sound(&mut self, fx: &mut Vec<Effect>) {
        // A steered vehicle takes the volume from its rider that does not move by itself.
        if self.thing().is_some() && self.player_rider {
            return;
        }
        let v = self.vel;
        let speed = ((v.x * v.x * 0.2 + v.y * v.y + v.z * v.z * 0.2).sqrt() as f32 * 0.2).min(1.0);
        let facts = entity_facts::of(self.kind.id);
        let name = if speed < 0.25 {
            facts.splash
        } else {
            facts.fast_splash
        };
        let pitch = 1.0 + (self.rng.next_float() - self.rng.next_float()) * 0.4;
        self.entity_sound(name, speed, pitch, fx);
    }

    // The chime grows louder while walking on crystal.
    fn crystal_chime(&mut self, fx: &mut Vec<Effect>) {
        let since = self.age.saturating_sub(self.walk.crystal_tick) as i32;
        let i = (self.walk.crystal * 0.997f32.powi(since) + 0.07).min(1.0);
        self.walk.crystal = i;
        let pitch = 0.5 + i * self.rng.next_float() * 1.2;
        let volume = 0.1 + i * 1.2;
        self.entity_sound("minecraft:block.amethyst_block.chime", volume, pitch, fx);
        self.walk.crystal_tick = self.age;
    }

    /// Hit ground and bounce events after a move.
    pub fn touch_events(
        &mut self,
        view: &impl crate::physics::BlockView,
        landed: f64,
        fx: &mut Vec<Effect>,
    ) {
        if landed > 0.0 {
            let at = self.support.unwrap_or_else(|| self.on_pos(0.2));
            let state = view.block(at[0], at[1], at[2]);
            self.game_event_at(GameEvent::HitGround, self.pos.to_array(), Some(state), fx);
        }
        if std::mem::take(&mut self.walk.bounced) {
            self.bounce_sound(view, fx);
            self.game_event(GameEvent::Bounce, fx);
        }
    }

    // A shelf mushroom sounds under what bounces on it.
    fn bounce_sound(&mut self, view: &impl crate::physics::BlockView, fx: &mut Vec<Effect>) {
        const BOUNCE: &str = "minecraft:block.shelf_mushroom.bounce";
        if matches!(self.body, Body::Item(_)) || self.kind.name == "minecraft:tnt" {
            return;
        }
        let at = self.on_pos(0.2);
        let block = magnetite_data::blocks::block_of_state(view.block(at[0], at[1], at[2]));
        if block.is_none_or(|b| b.name != "minecraft:shelf_mushroom") {
            return;
        }
        let pos = Vec3::from_array(center(self.on_pos(0.500001)));
        let seed = self.rng.next_long();
        let sound = crate::sound::sound_packet(BOUNCE, crate::sound::BLOCKS, pos, 1.0, 1.0, seed);
        fx.extend(sound.map(|packet| Effect::Sound { pos, packet }));
    }

    /// Hit ground, bounce and splash events after a move.
    pub fn landing_events(
        &mut self,
        view: &impl crate::physics::BlockView,
        landed: f64,
        fx: &mut Vec<Effect>,
    ) {
        self.touch_events(view, landed, fx);
        self.splash_events(fx);
    }

    /// Removes the entity and tells listeners when it was killed.
    pub(crate) fn end_by(&mut self, why: Gone, fx: &mut Vec<Effect>) {
        if self.removed {
            return;
        }
        self.remove(why, fx);
        if why == Gone::Death {
            self.game_event(GameEvent::EntityDie, fx);
        }
    }

    /// A splash when the entity first touches water.
    pub fn splash_events(&mut self, fx: &mut Vec<Effect>) {
        let was = std::mem::replace(&mut self.walk.was_in_water, self.in_water);
        if self.in_water && !was && self.age > 1 {
            self.splash_sound(fx);
            self.game_event(GameEvent::Splash, fx);
        }
    }
}

/// Listener radius of an entity kind that hears game events.
pub fn entity_listener_radius(kind: &str) -> Option<i32> {
    matches!(kind, "minecraft:warden" | "minecraft:allay").then_some(16)
}

impl<P> Entity<P> {
    /// A mob ate.
    pub fn ate(&mut self, fx: &mut Vec<Effect>) {
        if self.kind.name == "minecraft:sheep" && crate::mob_hooks::regrow_wool(self) {
            return;
        }
        self.game_event(GameEvent::Eat, fx);
        let Some(m) = self.mob_mut() else {
            return;
        };
        if m.x.name != "sheep" {
            return;
        }
        m.sheared = false;
        let (age, color) = (m.x.age, m.sheep_color);
        self.meta.set(
            magnetite_data::entity_data::sheep::DATA_WOOL_ID.index,
            magnetite_protocol::types::MetaValue::Byte(color as i8),
        );
        if age < 0 {
            // A lamb grows faster after eating.
            self.apply_age((age + 60 * 20).min(0));
        }
    }

    /// Where the entity listens from.
    pub fn listener_pos(&self) -> [f64; 3] {
        [self.pos.x, self.pos.y + self.eye_height(), self.pos.z]
    }

    /// A listening entity hears a game event.
    pub fn hear_game_event(
        &mut self,
        e: &Emission,
        time: i64,
        view: &impl crate::physics::BlockView,
    ) -> bool {
        if self.removed || self.mob().is_none() {
            return false;
        }
        match self.kind.name {
            "minecraft:warden" => self.warden_hear(e, time, view),
            "minecraft:allay" => self.allay_hear(e, time, view),
            _ => false,
        }
    }

    // Both allay listeners.
    fn allay_hear(
        &mut self,
        e: &Emission,
        time: i64,
        view: &impl crate::physics::BlockView,
    ) -> bool {
        let at = self.listener_pos();
        let mut heard = false;
        if matches!(e.event, GameEvent::JukeboxPlay | GameEvent::JukeboxStopPlay)
            && in_listener_range(at, e.pos, GameEvent::JukeboxPlay.radius())
        {
            self.allay_jukebox(e.block_pos(), e.event == GameEvent::JukeboxPlay);
            heard = true;
        }
        let mut v = std::mem::take(&mut self.m().x.vibrations).unwrap_or_default();
        if v.current.is_none()
            && valid_vibration(EventTag::AllayCanListen, e)
            && hears(at, e, self.allay_listens(e.block_pos()))
            && !occluded(|p| view.block(p[0], p[1], p[2]), e.pos, at)
        {
            v.schedule(e, at, time);
            heard = true;
        }
        self.m().x.vibrations = Some(v);
        heard
    }

    // Vibration ticker of an allay.
    pub(crate) fn allay_vibrations(
        &mut self,
        level: &impl crate::entity::Level,
        fx: &mut Vec<Effect>,
    ) {
        let Some(mut v) = self.m().x.vibrations.take() else {
            return;
        };
        let out = v.tick(level.tick() as i64, self.listener_pos(), || true);
        self.m().x.vibrations = Some(v);
        if let Some((from, ticks)) = out.particle {
            use magnetite_protocol::Packet;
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
            let packet = magnetite_protocol::packets::play::LevelParticles {
                particle: p,
                override_limiter: false,
                always_show: false,
                x: from[0],
                y: from[1],
                z: from[2],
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
                pos: Vec3::from_array(from),
                packet: std::sync::Arc::new(packet.to_bytes()),
            });
        }
        if let Some(r) = out.received
            && r.event == GameEvent::NoteBlockPlay
        {
            self.allay_hears_note(containing(r.pos));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_order_matches() {
        let reg = &magnetite_data::registries::GAME_EVENT;
        assert_eq!(reg.len(), GameEvent::ALL.len());
        for (i, e) in GameEvent::ALL.iter().enumerate() {
            assert_eq!(reg.name(i as u32), Some(e.name().as_str()), "{e:?}");
        }
    }

    #[test]
    fn frequencies_and_tags() {
        assert_eq!(GameEvent::Step.frequency(), 1);
        assert_eq!(GameEvent::BlockPlace.frequency(), 13);
        assert_eq!(GameEvent::Explode.frequency(), 15);
        assert_eq!(GameEvent::Resonate7.frequency(), 7);
        assert_eq!(GameEvent::Shriek.frequency(), 0);
        assert_eq!(GameEvent::resonance(15), Some(GameEvent::Resonate15));
        assert_eq!(GameEvent::resonance(0), None);
        assert!(GameEvent::Step.is(EventTag::Vibrations));
        assert!(GameEvent::Step.is(EventTag::IgnoreSneaking));
        assert!(!GameEvent::BlockPlace.is(EventTag::IgnoreSneaking));
        assert!(GameEvent::Shriek.is(EventTag::WardenCanListen));
        assert!(!GameEvent::Shriek.is(EventTag::Vibrations));
        assert!(GameEvent::SculkSensorTendrilsClicking.is(EventTag::ShriekerCanListen));
        assert!(GameEvent::NoteBlockPlay.is(EventTag::AllayCanListen));
        assert_eq!(GameEvent::JukeboxPlay.radius(), 10);
        assert_eq!(GameEvent::Shriek.radius(), 32);
    }

    #[test]
    fn redstone_strength_like_vanilla() {
        assert_eq!(redstone_strength(0.0, 8), 15);
        assert_eq!(redstone_strength(1.0, 8), 14);
        assert_eq!(redstone_strength(8.0, 8), 1);
        assert_eq!(redstone_strength(4.0, 16), 12);
    }

    fn wool() -> u32 {
        magnetite_data::blocks::default_state("minecraft:white_wool").unwrap()
    }

    #[test]
    fn wool_occludes_a_line() {
        let w = wool();
        let wall = |p: [i32; 3]| if p[0] == 2 { w } else { 0 };
        assert!(occluded(wall, [0.5, 0.5, 0.5], [4.5, 0.5, 0.5]));
        let hole = |p: [i32; 3]| if p[0] == 2 && p[1] != 0 { w } else { 0 };
        assert!(!occluded(hole, [0.5, 0.5, 0.5], [4.5, 0.5, 0.5]));
        assert!(!occluded(|_| 0, [0.5, 0.5, 0.5], [4.5, 0.5, 0.5]));
        assert!(dampens(w));
        assert!(occludes(w));
    }

    #[test]
    fn open_side_lets_some_lines_through() {
        let w = wool();
        let walls = [[5, 0, 0], [4, 0, 1], [4, 0, -1], [4, 1, 0]];
        let at = |p: [i32; 3]| if walls.contains(&p) { w } else { 0 };
        let open: Vec<i32> = (-2..=2)
            .filter(|z| !occluded(at, [0.5, 0.0, *z as f64 + 0.5], [4.5, 0.5, 0.5]))
            .collect();
        assert!(open.contains(&0), "open rows {open:?}");
    }

    fn info(d: f32, e: GameEvent) -> VibrationInfo {
        VibrationInfo {
            event: e,
            distance: d,
            pos: [0.0; 3],
            source: None,
            owner: None,
        }
    }

    #[test]
    fn selector_prefers_close_then_frequent_in_one_tick() {
        let mut v = Vibrations::default();
        v.add_candidate(info(5.0, GameEvent::Step), 10);
        v.add_candidate(info(4.0, GameEvent::Step), 10);
        assert_eq!(v.candidate.unwrap().0.distance, 4.0);
        v.add_candidate(info(4.0, GameEvent::BlockPlace), 10);
        assert_eq!(v.candidate.unwrap().0.event, GameEvent::BlockPlace);
        v.add_candidate(info(1.0, GameEvent::Step), 11);
        assert_eq!(v.candidate.unwrap().0.event, GameEvent::BlockPlace);
    }

    #[test]
    fn ticker_travels_then_arrives() {
        let mut v = Vibrations::default();
        v.add_candidate(info(3.5, GameEvent::Step), 10);
        assert!(v.tick(10, [0.0; 3], || true).particle.is_none());
        let t = v.tick(11, [0.0; 3], || true);
        assert_eq!(t.particle.map(|p| p.1), Some(3));
        assert!(t.received.is_none());
        assert!(v.tick(12, [0.0; 3], || true).received.is_none());
        assert!(v.tick(13, [0.0; 3], || false).received.is_none());
        assert!(v.tick(14, [0.0; 3], || true).received.is_some());
        assert!(v.is_idle());
    }

    #[test]
    fn nbt_round_trip() {
        let v = Vibrations {
            current: Some(VibrationInfo {
                source: Some((7, Uuid::from_u128(99))),
                ..info(2.0, GameEvent::Eat)
            }),
            travel: 2,
            candidate: Some((info(1.0, GameEvent::Step), 5)),
            reload: false,
        };
        let back = Vibrations::from_nbt(&v.to_nbt());
        assert_eq!(back.current, v.current);
        assert_eq!(back.candidate, v.candidate);
        assert_eq!(back.travel, 2);
        assert!(!back.reload);
        let mut vanilla = v.to_nbt();
        vanilla.shift_remove("particle_sent");
        assert!(Vibrations::from_nbt(&vanilla).reload);
    }
}
