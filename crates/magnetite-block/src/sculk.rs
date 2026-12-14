// Sculk shriekers, sculk catalysts and the sculk spreader, plus the block listener entry points.

use crate::behaviour::{Behaviour, PlaceContext};
use crate::level::{Dir, Level, Pos, offset};
use crate::state::{self, block_id};
use crate::update::set_block;
use magnetite_entity::gameevent::{
    Emission, EventTag, GameEvent, Vibrations, center, containing, occluded, valid_vibration,
};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{BlockPos, Particle, ParticleOptions, PositionSource};
use magnetite_world::BlockEntity;

/// Work the game does for sculk blocks, it needs players and spawning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SculkCall {
    /// A shrieker heard or felt a player.
    Shriek {
        /// Shrieker position.
        pos: Pos,
        /// Player behind the vibration.
        player: i32,
    },
    /// A shrieker finished a shriek or broke mid shriek.
    Respond {
        /// Shrieker position.
        pos: Pos,
        /// Warning level of the shriek.
        warning: i32,
    },
}

/// Emits a game event at the center of a block, caused by an entity with an affected state.
pub fn game_event(
    level: &mut dyn Level,
    event: GameEvent,
    pos: Pos,
    by: Option<i32>,
    state: Option<u32>,
) {
    game_event_at(level, event, center(pos), by, state);
}

/// Emits a game event at a point.
pub fn game_event_at(
    level: &mut dyn Level,
    event: GameEvent,
    at: [f64; 3],
    by: Option<i32>,
    state: Option<u32>,
) {
    level.game_event(
        Emission::new(event, at)
            .by(by.map(magnetite_entity::gameevent::Source::by_id))
            .with_state(state),
    );
}

/// Listener radius of a block entity kind that hears game events.
pub fn listener_radius(kind: &str) -> Option<i32> {
    match kind {
        "minecraft:sculk_sensor" => Some(8),
        "minecraft:calibrated_sculk_sensor" => Some(16),
        "minecraft:sculk_shrieker" | "minecraft:sculk_catalyst" => Some(8),
        _ => None,
    }
}

/// Listener radius of a block entity, a range a plugin set on a sensor goes first.
pub fn listener_range(be: &BlockEntity) -> Option<i32> {
    let usual = listener_radius(&be.kind)?;
    if !be.kind.ends_with("sculk_sensor") {
        return Some(usual);
    }
    match be.data.get("Paper.ListenerRange").and_then(Tag::as_i64) {
        Some(r) if r > 0 => Some(r as i32),
        _ => Some(usual),
    }
}

/// True for the sculk catalyst, which hears deaths closest first after the other listeners.
pub fn is_catalyst(kind: &str) -> bool {
    kind == "minecraft:sculk_catalyst"
}

/// A block listener hears an event, true when it took it.
pub fn hear(level: &mut dyn Level, pos: Pos, kind: &str, e: &Emission, time: i64) -> bool {
    match kind {
        "minecraft:sculk_sensor" | "minecraft:calibrated_sculk_sensor" => {
            crate::redstone::sculk_hear(level, pos, e, time)
        }
        "minecraft:sculk_shrieker" => shrieker_hear(level, pos, e, time),
        _ => false,
    }
}

/// Ticks a sculk block entity, true when the kind is one.
pub fn tick_block_entity(level: &mut dyn Level, pos: Pos, kind: &str) -> bool {
    match kind {
        "minecraft:sculk_sensor" | "minecraft:calibrated_sculk_sensor" => {
            crate::redstone::sculk_tick(level, pos)
        }
        "minecraft:sculk_shrieker" => tick_shrieker(level, pos),
        "minecraft:sculk_catalyst" => tick_catalyst(level, pos),
        _ => return false,
    }
    true
}

pub(crate) fn block_center(p: Pos) -> [f64; 3] {
    center(p)
}

// Vanilla areAdjacentChunksTicking for the chunks around a listener.
pub(crate) fn listener_ready(level: &dyn Level, pos: Pos) -> bool {
    (-1..=1)
        .all(|dx| (-1..=1).all(|dz| level.is_loaded([pos[0] + dx * 16, pos[1], pos[2] + dz * 16])))
}

/// Sends a vibration particle that flies from a point to a block.
pub(crate) fn send_vibration_particle(level: &mut dyn Level, from: [f64; 3], to: Pos, ticks: i32) {
    let p = Particle::named(
        "minecraft:vibration",
        ParticleOptions::Vibration {
            source: PositionSource::Block(BlockPos {
                x: to[0],
                y: to[1],
                z: to[2],
            }),
            arrival_ticks: ticks,
        },
    );
    level.particles(p, from, 1, [0.0; 3], 0.0);
}

// Sculk shrieker.

struct Shrieker;

static SHRIEKER: Shrieker = Shrieker;

struct Catalyst;

static CATALYST: Catalyst = Catalyst;

pub(crate) fn lookup(name: &str) -> Option<&'static dyn Behaviour> {
    match name {
        "sculk_shrieker" => Some(&SHRIEKER),
        "sculk_catalyst" => Some(&CATALYST),
        _ => None,
    }
}

fn warning_level(level: &dyn Level, pos: Pos) -> i32 {
    level
        .block_entity(pos)
        .and_then(|b| b.data.get("warning_level"))
        .and_then(Tag::as_i64)
        .unwrap_or(0) as i32
}

fn shrieker_hear(level: &mut dyn Level, pos: Pos, e: &Emission, time: i64) -> bool {
    let s = level.block(pos);
    if !state::is(s, "minecraft:sculk_shrieker") {
        return false;
    }
    let Some(be) = level.block_entity(pos) else {
        return false;
    };
    let mut data = Vibrations::read(&be.data);
    if data.current.is_some() || !valid_vibration(EventTag::ShriekerCanListen, e) {
        return false;
    }
    if state::flag(s, "shrieking") || e.source.and_then(|s| s.player).is_none() {
        return false;
    }
    let dest = center(pos);
    if occluded(|p| level.block(p), e.pos, dest) {
        return false;
    }
    data.schedule(e, dest, time);
    if let Some(be) = level.block_entity_quiet(pos) {
        data.write(&mut be.data);
    }
    true
}

fn tick_shrieker(level: &mut dyn Level, pos: Pos) {
    let Some(be) = level.block_entity(pos) else {
        return;
    };
    let mut data = Vibrations::read(&be.data);
    if data.is_idle() {
        return;
    }
    let ready = listener_ready(level, pos);
    let out = data.tick(level.game_time(), center(pos), || ready);
    if let Some((from, ticks)) = out.particle {
        send_vibration_particle(level, from, pos, ticks);
    }
    if out.changed
        && let Some(be) = level.block_entity_quiet(pos)
    {
        data.write(&mut be.data);
    }
    let Some(v) = out.received else {
        return;
    };
    // The player behind the shooter or the source, resolved by the game.
    let who = v.owner.or(v.source).map(|(id, _)| id);
    if let Some(player) = who {
        level.sculk(SculkCall::Shriek { pos, player });
    }
}

/// Starts a shriek once the game decided to.
pub fn shriek(level: &mut dyn Level, pos: Pos, warning: i32, player: Option<i32>) {
    let s = level.block(pos);
    if !state::is(s, "minecraft:sculk_shrieker") {
        return;
    }
    if let Some(be) = level.block_entity_quiet(pos) {
        be.data.insert("warning_level".into(), Tag::Int(warning));
    }
    set_block(level, pos, state::with_flag(s, "shrieking", true), 2);
    level.schedule_tick(pos, block_id(s), 90, 0);
    level.level_event(3007, pos, 0);
    level.game_event(
        Emission::at_block(GameEvent::Shriek, pos)
            .by(player.map(magnetite_entity::gameevent::Source::by_id)),
    );
}

/// Clears the warning level of a shrieker before a new attempt.
pub fn reset_warning(level: &mut dyn Level, pos: Pos) {
    if let Some(be) = level.block_entity_quiet(pos) {
        be.data.insert("warning_level".into(), Tag::Int(0));
    }
}

impl Behaviour for Shrieker {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let water = magnetite_data::blocks::fluid(level.block(ctx.pos))
            == magnetite_data::blocks::Fluid::Water;
        Some(state::with_flag(default, "waterlogged", water))
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        _dir: crate::level::Dir,
        _np: Pos,
        _n: u32,
    ) -> u32 {
        crate::ticking::fluid_shape_update(level, pos, s);
        s
    }

    fn tick(&self, level: &mut dyn Level, s: u32, pos: Pos) {
        if state::flag(s, "shrieking") {
            set_block(level, pos, state::with_flag(s, "shrieking", false), 3);
            let warning = warning_level(level, pos);
            level.sculk(SculkCall::Respond { pos, warning });
        }
    }

    fn pre_remove(&self, level: &mut dyn Level, s: u32, pos: Pos) {
        if state::flag(s, "shrieking") {
            let warning = warning_level(level, pos);
            level.sculk(SculkCall::Respond { pos, warning });
        }
    }

    fn new_block_entity(&self, _s: u32) -> Option<BlockEntity> {
        Some(BlockEntity::new("minecraft:sculk_shrieker"))
    }
}

// Sculk catalyst.

/// What a catalyst did with a death it heard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Bloom {
    /// The dying entity gave its experience to sculk.
    pub took_xp: bool,
}

/// Blooms a catalyst and spreads a charge from a block, false when no catalyst is there.
pub fn catalyst_bloom(level: &mut dyn Level, pos: Pos, from: Pos, charge: i32) -> bool {
    let s = level.block(pos);
    if !state::is(s, "minecraft:sculk_catalyst") {
        return false;
    }
    let mut cursors = read_cursors(level, pos);
    add_cursors(&mut cursors, from, charge);
    write_cursors(level, pos, &cursors);
    show_bloom(level, pos, s);
    true
}

// The blooming state with its souls and sound.
fn show_bloom(level: &mut dyn Level, pos: Pos, s: u32) {
    set_block(level, pos, state::with_flag(s, "bloom", true), 3);
    level.schedule_tick(pos, block_id(s), 8, 0);
    level.particles(
        Particle::named("minecraft:sculk_soul", ParticleOptions::None),
        [
            pos[0] as f64 + 0.5,
            pos[1] as f64 + 1.15,
            pos[2] as f64 + 0.5,
        ],
        2,
        [0.2, 0.0, 0.2],
        0.0,
    );
    let pitch = 0.6 + level.next_float() * 0.4;
    level.sound(
        center(pos),
        "minecraft:block.sculk_catalyst.bloom",
        2.0,
        pitch,
    );
}

/// A catalyst hears a death.
pub fn catalyst_hear(level: &mut dyn Level, pos: Pos, e: &Emission) -> Option<Bloom> {
    if e.event != GameEvent::EntityDie {
        return None;
    }
    let src = e.source.filter(|s| s.living)?;
    let s = level.block(pos);
    if !state::is(s, "minecraft:sculk_catalyst") {
        return None;
    }
    let mut out = Bloom::default();
    if src.xp_reward > 0 {
        let at = containing([e.pos[0], e.pos[1] + 0.5, e.pos[2]]);
        let mut cursors = read_cursors(level, pos);
        add_cursors(&mut cursors, at, src.xp_reward);
        write_cursors(level, pos, &cursors);
        out.took_xp = true;
    }
    show_bloom(level, pos, s);
    Some(out)
}

impl Behaviour for Catalyst {
    fn tick(&self, level: &mut dyn Level, s: u32, pos: Pos) {
        if state::flag(s, "bloom") {
            set_block(level, pos, state::with_flag(s, "bloom", false), 3);
        }
    }

    fn new_block_entity(&self, _s: u32) -> Option<BlockEntity> {
        Some(BlockEntity::new("minecraft:sculk_catalyst"))
    }
}

// The sculk spreader of a catalyst.

const GROWTH_COST: i32 = 10;
const NO_GROWTH_RADIUS: i32 = 4;
const DECAY_RATE: i32 = 10;
const EXTRA_DECAY: i32 = 5;
const MAX_CURSORS: usize = 32;

#[derive(Debug, Clone, PartialEq)]
struct Cursor {
    pos: Pos,
    charge: i32,
    update_delay: i32,
    decay_delay: i32,
    facings: Option<Vec<Dir>>,
}

fn read_cursors(level: &dyn Level, pos: Pos) -> Vec<Cursor> {
    let Some(Tag::List(list)) = level.block_entity(pos).and_then(|b| b.data.get("cursors")) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for t in list.iter().take(MAX_CURSORS) {
        let Some(c) = t.as_compound() else {
            continue;
        };
        let Some(Tag::IntArray(p)) = c.get("pos") else {
            continue;
        };
        if p.len() != 3 {
            continue;
        }
        let int = |k: &str, d: i64| c.get(k).and_then(Tag::as_i64).unwrap_or(d) as i32;
        let facings = match c.get("facings") {
            Some(Tag::List(f)) => Some(
                f.iter()
                    .filter_map(|d| d.as_str().and_then(Dir::from_name))
                    .collect(),
            ),
            _ => None,
        };
        out.push(Cursor {
            pos: [p[0], p[1], p[2]],
            charge: int("charge", 0).clamp(0, 1000),
            decay_delay: int("decay_delay", 1).clamp(0, 1),
            update_delay: int("update_delay", 0).max(0),
            facings,
        });
    }
    out
}

fn write_cursors(level: &mut dyn Level, pos: Pos, cursors: &[Cursor]) {
    let list = cursors
        .iter()
        .map(|c| {
            let mut t = Compound::new();
            t.insert("pos".into(), Tag::IntArray(c.pos.to_vec()));
            t.insert("charge".into(), Tag::Int(c.charge));
            t.insert("decay_delay".into(), Tag::Int(c.decay_delay));
            t.insert("update_delay".into(), Tag::Int(c.update_delay));
            if let Some(f) = &c.facings {
                t.insert(
                    "facings".into(),
                    Tag::List(f.iter().map(|d| Tag::String(d.name().into())).collect()),
                );
            }
            Tag::Compound(t)
        })
        .collect();
    if let Some(be) = level.block_entity_quiet(pos) {
        be.data.insert("cursors".into(), Tag::List(list));
    }
}

fn add_cursors(cursors: &mut Vec<Cursor>, pos: Pos, mut charge: i32) {
    while charge > 0 {
        let c = charge.min(1000);
        if cursors.len() < MAX_CURSORS {
            cursors.push(Cursor {
                pos,
                charge: c,
                update_delay: 0,
                decay_delay: 1,
                facings: None,
            });
        }
        charge -= c;
    }
}

fn tick_catalyst(level: &mut dyn Level, pos: Pos) {
    let mut cursors = read_cursors(level, pos);
    if cursors.is_empty() {
        return;
    }
    let mut processed: Vec<Cursor> = Vec::new();
    let mut merge_at: Vec<(Pos, usize)> = Vec::new();
    let mut charge_at: Vec<(Pos, i32)> = Vec::new();
    for mut c in std::mem::take(&mut cursors) {
        let cheb = (0..3).map(|i| (c.pos[i] - pos[i]).abs()).max().unwrap_or(0);
        if cheb > 1024 {
            continue;
        }
        update_cursor(&mut c, level, pos);
        if c.charge <= 0 {
            level.level_event(3006, c.pos, 0);
            continue;
        }
        match charge_at.iter_mut().find(|(p, _)| *p == c.pos) {
            Some(e) => e.1 += c.charge,
            None => charge_at.push((c.pos, c.charge)),
        }
        match merge_at.iter().position(|(p, _)| *p == c.pos) {
            None => {
                merge_at.push((c.pos, processed.len()));
                processed.push(c);
            }
            Some(mi) => {
                let ei = merge_at[mi].1;
                if c.charge + processed[ei].charge <= 1000 {
                    processed[ei].charge += c.charge;
                    processed[ei].update_delay = processed[ei].update_delay.min(c.update_delay);
                } else {
                    let smaller = c.charge < processed[ei].charge;
                    processed.push(c);
                    if smaller {
                        merge_at[mi].1 = processed.len() - 1;
                    }
                }
            }
        }
    }
    for (p, charge) in charge_at {
        let faces = merge_at
            .iter()
            .find(|(q, _)| *q == p)
            .and_then(|(_, i)| processed[*i].facings.clone());
        if charge > 0
            && let Some(f) = faces
        {
            let particles = ((charge as f64).ln_1p() / 2.299999952316284) as i32 + 1;
            let packed: i32 = f.iter().map(|d| 1 << d.id()).sum();
            level.level_event(3006, p, (particles << 6) + packed);
        }
    }
    write_cursors(level, pos, &processed);
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Default,
    Sculk,
    Vein,
}

fn kind_of(s: u32) -> Kind {
    match state::name(s) {
        "minecraft:sculk" => Kind::Sculk,
        "minecraft:sculk_vein" => Kind::Vein,
        _ => Kind::Default,
    }
}

fn is_sculk_behaviour(s: u32) -> bool {
    kind_of(s) != Kind::Default
}

fn update_cursor(c: &mut Cursor, level: &mut dyn Level, origin: Pos) {
    if c.charge <= 0 || !level.is_loaded(origin) {
        return;
    }
    if c.update_delay > 0 {
        c.update_delay -= 1;
        return;
    }
    let mut s = level.block(c.pos);
    let mut k = kind_of(s);
    if attempt_spread_vein(level, k, c.pos, s, &c.facings) {
        if k != Kind::Sculk {
            s = level.block(c.pos);
            k = kind_of(s);
        }
        level.sound(center(c.pos), "minecraft:block.sculk.spread", 1.0, 1.0);
    }
    c.charge = use_charge(level, k, c, origin);
    if c.charge <= 0 {
        on_discharged(level, k, s, c.pos);
        return;
    }
    if let Some(t) = movement_pos(level, c.pos) {
        on_discharged(level, k, s, c.pos);
        c.pos = t;
        s = level.block(t);
    }
    if is_sculk_behaviour(s) {
        c.facings = Some(Dir::ALL.into_iter().filter(|d| has_face(s, *d)).collect());
    }
    c.decay_delay = match k {
        Kind::Default => (c.decay_delay - 1).max(0),
        _ => 1,
    };
    c.update_delay = 1;
}

fn has_face(s: u32, d: Dir) -> bool {
    state::has(s, d.name()) && state::flag(s, d.name())
}

fn is_air(s: u32) -> bool {
    matches!(
        state::name(s),
        "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
    )
}

fn water_source(s: u32) -> bool {
    state::is(s, "minecraft:water") && state::int(s, "level") == 0
}

fn has_fluid(s: u32) -> bool {
    magnetite_data::blocks::fluid(s) != magnetite_data::blocks::Fluid::None
}

fn water_fluid(s: u32) -> bool {
    magnetite_data::blocks::fluid(s) == magnetite_data::blocks::Fluid::Water
}

fn can_attach(level: &dyn Level, pos: Pos, d: Dir) -> bool {
    let n = level.block(offset(pos, d));
    crate::redstone::face_covers(n, d.opposite(), 0.0, 1.0)
}

fn vein() -> u32 {
    state::default_of("minecraft:sculk_vein")
}

// Spread types of the vein spreaders, same position, same plane and wrap around.
const ORDER_ALL: [u8; 3] = [0, 1, 2];
const ORDER_SAME: [u8; 1] = [0];

fn spread_pos(kind: u8, pos: Pos, spread: Dir, from: Dir) -> (Pos, Dir) {
    match kind {
        0 => (pos, spread),
        1 => (offset(pos, spread), from),
        _ => (offset(offset(pos, spread), from), spread.opposite()),
    }
}

fn manhattan(a: Pos, b: Pos) -> i32 {
    (0..3).map(|i| (a[i] - b[i]).abs()).sum()
}

fn vein_replaceable(level: &dyn Level, source: Pos, at: Pos, dir: Dir, existing: u32) -> bool {
    let against = level.block(offset(at, dir));
    if matches!(
        state::name(against),
        "minecraft:sculk" | "minecraft:sculk_catalyst" | "minecraft:moving_piston"
    ) {
        return false;
    }
    if manhattan(source, at) == 2 {
        let n = offset(source, dir.opposite());
        if crate::redstone::face_sturdy(level, n, dir) {
            return false;
        }
    }
    if has_fluid(existing) && !water_fluid(existing) {
        return false;
    }
    if crate::ticking::in_tag(existing, "minecraft:fire") {
        return false;
    }
    state::is_replaceable(existing)
        || is_air(existing)
        || state::is(existing, "minecraft:sculk_vein")
        || water_source(existing)
}

fn vein_valid(level: &dyn Level, old: u32, pos: Pos, dir: Dir) -> bool {
    (!state::is(old, "minecraft:sculk_vein") || !has_face(old, dir)) && can_attach(level, pos, dir)
}

fn vein_state(level: &dyn Level, old: u32, pos: Pos, dir: Dir) -> Option<u32> {
    if !vein_valid(level, old, pos, dir) {
        return None;
    }
    let base = if state::is(old, "minecraft:sculk_vein") {
        old
    } else if water_source(old) {
        state::with_flag(vein(), "waterlogged", true)
    } else {
        vein()
    };
    Some(state::with_flag(base, dir.name(), true))
}

fn spread_from(
    level: &mut dyn Level,
    s: u32,
    pos: Pos,
    from: Dir,
    spread: Dir,
    types: &[u8],
) -> bool {
    if spread.axis() == from.axis() {
        return false;
    }
    let other_valid = !state::is(s, "minecraft:sculk_vein");
    if !(other_valid || has_face(s, from) && !has_face(s, spread)) {
        return false;
    }
    for &k in types {
        let (sp, sf) = spread_pos(k, pos, spread, from);
        let existing = level.block(sp);
        if vein_replaceable(level, pos, sp, sf, existing) && vein_valid(level, existing, sp, sf) {
            return match vein_state(level, existing, sp, sf) {
                Some(n) => crate::plugin::spread_if(level, sp, pos, n, 2),
                None => false,
            };
        }
    }
    false
}

fn spread_all(level: &mut dyn Level, s: u32, pos: Pos, types: &[u8]) -> i64 {
    let mut n = 0;
    for face in Dir::ALL {
        if state::is(s, "minecraft:sculk_vein") && !has_face(s, face) {
            continue;
        }
        for d in Dir::ALL {
            if spread_from(level, s, pos, face, d, types) {
                n += 1;
            }
        }
    }
    n
}

fn regrow(level: &mut dyn Level, pos: Pos, existing: u32, faces: &[Dir]) -> bool {
    let mut s = vein();
    let mut any = false;
    for f in faces {
        if can_attach(level, pos, *f) {
            s = state::with_flag(s, f.name(), true);
            any = true;
        }
    }
    if !any {
        return false;
    }
    if has_fluid(existing) {
        s = state::with_flag(s, "waterlogged", true);
    }
    set_block(level, pos, s, 3);
    true
}

fn attempt_spread_vein(
    level: &mut dyn Level,
    k: Kind,
    pos: Pos,
    s: u32,
    facings: &Option<Vec<Dir>>,
) -> bool {
    match (k, facings) {
        (Kind::Default, None) => {
            let here = level.block(pos);
            spread_all(level, here, pos, &ORDER_SAME) > 0
        }
        (Kind::Default, Some(f)) if !f.is_empty() => {
            if !is_air(s) && !water_fluid(s) {
                false
            } else {
                regrow(level, pos, s, f)
            }
        }
        _ => spread_all(level, s, pos, &ORDER_ALL) > 0,
    }
}

fn vein_discharge(level: &mut dyn Level, mut s: u32, pos: Pos) {
    if !state::is(s, "minecraft:sculk_vein") {
        return;
    }
    for d in Dir::ALL {
        if has_face(s, d) && state::is(level.block(offset(pos, d)), "minecraft:sculk") {
            s = state::with_flag(s, d.name(), false);
        }
    }
    if !Dir::ALL.into_iter().any(|d| has_face(s, d)) {
        s = if has_fluid(level.block(pos)) {
            state::default_of("minecraft:water")
        } else {
            0
        };
    }
    set_block(level, pos, s, 3);
}

fn on_discharged(level: &mut dyn Level, k: Kind, s: u32, pos: Pos) {
    if k == Kind::Vein {
        vein_discharge(level, s, pos);
    }
}

fn can_place_growth(level: &dyn Level, pos: Pos) -> bool {
    let above = level.block(offset(pos, Dir::Up));
    if !(is_air(above) || state::is(above, "minecraft:water") && water_fluid(above)) {
        return false;
    }
    let mut count = 0;
    for x in -4..=4 {
        for y in 0..=2 {
            for z in -4..=4 {
                let q = [pos[0] + x, pos[1] + y, pos[2] + z];
                if crate::ticking::in_tag(level.block(q), "minecraft:sculk_growth_inhibitors") {
                    count += 1;
                    if count > 2 {
                        return false;
                    }
                }
            }
        }
    }
    true
}

fn growth_state(level: &mut dyn Level, pos: Pos) -> u32 {
    let mut s = if level.next_int(11) == 0 {
        state::with_flag(
            state::default_of("minecraft:sculk_shrieker"),
            "can_summon",
            false,
        )
    } else {
        state::default_of("minecraft:sculk_sensor")
    };
    if state::has(s, "waterlogged") && has_fluid(level.block(pos)) {
        s = state::with_flag(s, "waterlogged", true);
    }
    s
}

fn dist_sqr(a: Pos, b: Pos) -> f64 {
    (0..3).map(|i| ((a[i] - b[i]) as f64).powi(2)).sum()
}

fn decay_penalty(pos: Pos, origin: Pos, charge: i32) -> i32 {
    let outer = (dist_sqr(pos, origin).sqrt() as f32 - NO_GROWTH_RADIUS as f32).powi(2);
    let reach = ((24 - NO_GROWTH_RADIUS) * (24 - NO_GROWTH_RADIUS)) as f32;
    let factor = (outer / reach).min(1.0);
    1.max((charge as f32 * factor * 0.5) as i32)
}

fn use_charge(level: &mut dyn Level, k: Kind, c: &Cursor, origin: Pos) -> i32 {
    match k {
        Kind::Default => {
            if c.decay_delay > 0 {
                c.charge
            } else {
                0
            }
        }
        Kind::Sculk => {
            let charge = c.charge;
            if charge == 0 || level.next_int(DECAY_RATE) != 0 {
                return charge;
            }
            let close = dist_sqr(c.pos, origin) < (NO_GROWTH_RADIUS * NO_GROWTH_RADIUS) as f64;
            if !close && can_place_growth(level, c.pos) {
                if level.next_int(GROWTH_COST) < charge {
                    let gp = offset(c.pos, Dir::Up);
                    let gs = growth_state(level, gp);
                    // The growth spreads from the cursor and is silent when cancelled.
                    if crate::plugin::spread_if(level, gp, c.pos, gs, 3) {
                        let sound = if state::is(gs, "minecraft:sculk_shrieker") {
                            "minecraft:block.sculk_shrieker.place"
                        } else {
                            "minecraft:block.sculk_sensor.place"
                        };
                        level.sound(center(c.pos), sound, 1.0, 1.0);
                    }
                }
                (charge - GROWTH_COST).max(0)
            } else if level.next_int(EXTRA_DECAY) != 0 {
                charge
            } else {
                charge
                    - if close {
                        1
                    } else {
                        decay_penalty(c.pos, origin, charge)
                    }
            }
        }
        Kind::Vein => {
            if place_sculk(level, c.pos) {
                c.charge - 1
            } else if level.next_int(DECAY_RATE) == 0 {
                (c.charge as f32 * 0.5).floor() as i32
            } else {
                c.charge
            }
        }
    }
}

fn shuffled<T: Copy>(level: &mut dyn Level, list: &[T]) -> Vec<T> {
    let mut v = list.to_vec();
    for i in (2..=v.len()).rev() {
        let j = level.next_int(i as i32) as usize;
        v.swap(i - 1, j);
    }
    v
}

fn place_sculk(level: &mut dyn Level, pos: Pos) -> bool {
    let s = level.block(pos);
    for support in shuffled(level, &Dir::ALL) {
        if !has_face(s, support) {
            continue;
        }
        let sp = offset(pos, support);
        if !crate::ticking::in_tag(level.block(sp), "minecraft:sculk_replaceable") {
            continue;
        }
        let sculk = state::default_of("minecraft:sculk");
        let old = level.block(sp);
        if !crate::plugin::spread_if(level, sp, pos, sculk, 3) {
            return false;
        }
        level.push_entities_up(sp, old, sculk);
        level.sound(center(sp), "minecraft:block.sculk.spread", 1.0, 1.0);
        spread_all(level, sculk, sp, &ORDER_ALL);
        let skip = support.opposite();
        for d in Dir::ALL {
            if d == skip {
                continue;
            }
            let vp = offset(sp, d);
            let vs = level.block(vp);
            if state::is(vs, "minecraft:sculk_vein") {
                vein_discharge(level, vs, vp);
            }
        }
        return true;
    }
    false
}

fn unobstructed(level: &dyn Level, from: Pos, d: Dir) -> bool {
    !crate::redstone::face_sturdy(level, offset(from, d), d.opposite())
}

fn movement_unobstructed(level: &dyn Level, from: Pos, to: Pos) -> bool {
    if manhattan(from, to) == 1 {
        return true;
    }
    let d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let dx = if d[0] < 0 { Dir::West } else { Dir::East };
    let dy = if d[1] < 0 { Dir::Down } else { Dir::Up };
    let dz = if d[2] < 0 { Dir::North } else { Dir::South };
    if d[0] == 0 {
        unobstructed(level, from, dy) || unobstructed(level, from, dz)
    } else if d[1] == 0 {
        unobstructed(level, from, dx) || unobstructed(level, from, dz)
    } else {
        unobstructed(level, from, dx) || unobstructed(level, from, dy)
    }
}

fn substrate_access(level: &dyn Level, s: u32, pos: Pos) -> bool {
    state::is(s, "minecraft:sculk_vein")
        && Dir::ALL.into_iter().any(|d| {
            has_face(s, d)
                && crate::ticking::in_tag(
                    level.block(offset(pos, d)),
                    "minecraft:sculk_replaceable",
                )
        })
}

fn neighbour_offsets() -> Vec<Pos> {
    let mut v = Vec::with_capacity(18);
    for x in -1..=1 {
        for y in -1..=1 {
            for z in -1..=1 {
                if (x == 0 || y == 0 || z == 0) && !(x == 0 && y == 0 && z == 0) {
                    v.push([x, y, z]);
                }
            }
        }
    }
    v
}

fn movement_pos(level: &mut dyn Level, pos: Pos) -> Option<Pos> {
    let mut best = pos;
    for o in shuffled(level, &neighbour_offsets()) {
        let n = [pos[0] + o[0], pos[1] + o[1], pos[2] + o[2]];
        let t = level.block(n);
        if is_sculk_behaviour(t) && movement_unobstructed(level, pos, n) {
            best = n;
            if substrate_access(level, t, n) {
                break;
            }
        }
    }
    (best != pos).then_some(best)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursors_split_by_thousand() {
        let mut c = Vec::new();
        add_cursors(&mut c, [0, 0, 0], 2500);
        assert_eq!(
            c.iter().map(|c| c.charge).collect::<Vec<_>>(),
            vec![1000, 1000, 500]
        );
    }

    #[test]
    fn listener_kinds() {
        assert_eq!(
            listener_radius("minecraft:calibrated_sculk_sensor"),
            Some(16)
        );
        assert_eq!(listener_radius("minecraft:chest"), None);
        assert!(is_catalyst("minecraft:sculk_catalyst"));
    }
}
