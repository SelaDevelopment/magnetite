// Checks whether a player can really move where its client says.

use crate::entities::{LeaseView, shaper_of};
use crate::game::{GameEntity, Shared};
use crate::host::flag;
use magnetite_block::Pos;
use magnetite_block::state::{name, prop};
use magnetite_data::packets::play::serverbound as sb;

use magnetite_entity::work_hooks::{MoveFail, fail_move};
use magnetite_entity::{Aabb, BlockView, Edges, Shaper, Vec3, collect_boxes_for, move_box_for};
use magnetite_lattice::TileLease;
use magnetite_nbt::Tag;
use magnetite_protocol::packets::play::{BlockEntityData, BlockUpdate};
use magnetite_protocol::read_varint;
use magnetite_protocol::types::BlockPos;
use magnetite_world::{Chunk, ChunkPos};
use std::sync::atomic::Ordering;

/// Squared blocks a move may miss its target by.
const MISS: f64 = 0.0625;
const EPS: f64 = 9.999999747378752e-6;
/// Squared blocks per packet on foot and while gliding.
const WALK_LIMIT: f64 = 100.0;
const GLIDE_LIMIT: f64 = 300.0;
/// More packets than this in one tick count as one.
pub(crate) const MOST_PACKETS: usize = 5;
/// Squared blocks no player gets away from where the tick began.
const MOST_AWAY: f64 = 10_000.0;
/// Blocks all moves of one tick may add up to.
const MOST_WAY: f64 = 200.0;

/// One thing a player did in a tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Step {
    /// It moved.
    To([f64; 3]),
    /// It used a block.
    Used(Pos),
    /// It dug at a block.
    Dug(Pos),
}

/// Where plugins last saw a player.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Told {
    // Place with yaw and pitch.
    place: [f64; 5],
    // Where the player stood after its last move.
    stood: Option<[f64; 3]>,
}

fn place(e: &GameEntity, at: [f64; 3], look: [f32; 2]) -> Told {
    let [x, y, z] = at;
    Told {
        place: [x, y, z, f64::from(look[0]), f64::from(look[1])],
        stood: Some(e.pos.to_array()),
    }
}

/// Starts over when something else moved the player.
pub(crate) fn remember(e: &mut GameEntity, look: [f32; 2]) {
    let at = e.pos.to_array();
    let fresh = place(e, at, look);
    if let Some(p) = e.player_mut()
        && p.told.stood != Some(at)
    {
        p.told = fresh;
    }
}

/// The place a move started from once it is large enough to tell plugins.
pub(crate) fn news(e: &GameEntity, to: [f64; 3]) -> Option<[f64; 5]> {
    let from = e.player()?.told.place;
    let far: f64 = (0..3).map(|i| (to[i] - from[i]).powi(2)).sum();
    let turned = (f64::from(e.yaw) - from[3]).abs() + (f64::from(e.pitch) - from[4]).abs();
    (far > 1.0 / 256.0 || turned > 10.0).then_some(from)
}

/// Notes where the player stands without telling plugins.
pub(crate) fn arrived(e: &mut GameEntity) {
    let at = e.pos.to_array();
    if let Some(p) = e.player_mut() {
        p.told.stood = Some(at);
    }
}

/// Plugins know where the player stands now.
pub(crate) fn told_all(e: &mut GameEntity) {
    let told = place(e, e.pos.to_array(), [e.yaw, e.pitch]);
    if let Some(p) = e.player_mut() {
        p.told = told;
    }
}

/// The block a use or dig packet names.
pub(crate) fn block_step(id: i32, body: &[u8]) -> Option<Step> {
    if !matches!(id, sb::USE_ITEM_ON | sb::PLAYER_ACTION) {
        return None;
    }
    let mut r = body;
    let first = read_varint(&mut r).ok()?;
    let v = i64::from_be_bytes(r.get(..8)?.try_into().ok()?);
    let pos = [
        (v >> 38) as i32,
        (v << 52 >> 52) as i32,
        (v << 26 >> 38) as i32,
    ];
    match id {
        sb::USE_ITEM_ON => Some(Step::Used(pos)),
        _ if matches!(first, 0 | 2) => Some(Step::Dug(pos)),
        _ => None,
    }
}

// Blocks around a player. What is not loaded holds nobody back.
struct Near<'a, 'l> {
    view: &'a LeaseView<'a, 'l>,
    // Blocks that may already be open or gone.
    gone: &'a [Pos],
}

impl BlockView for Near<'_, '_> {
    fn border(&self) -> Option<Edges> {
        self.view.border()
    }

    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        if self.gone.contains(&[x, y, z]) {
            return 0;
        }
        match self.view.lease.chunk(ChunkPos::new(x >> 4, z >> 4)) {
            Ok(Some(c)) => c.block((x & 15) as usize, y, (z & 15) as usize),
            _ => 0,
        }
    }
}

fn join(a: Aabb, b: Aabb) -> Aabb {
    let low = |f: fn(Vec3) -> f64| f(a.min).min(f(b.min));
    let high = |f: fn(Vec3) -> f64| f(a.max).max(f(b.max));
    Aabb::new(
        Vec3::new(low(|v| v.x), low(|v| v.y), low(|v| v.z)),
        Vec3::new(high(|v| v.x), high(|v| v.y), high(|v| v.z)),
    )
}

// Why one step is wrong and whether it may also be inside a new block.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Faults {
    wrong: bool,
    // The player stood free before.
    free: bool,
    clipped: bool,
}

fn faults(view: &impl BlockView, e: &GameEntity, shape: &Shaper, from: Vec3, to: Vec3) -> Faults {
    let size = e.size();
    let (old, new) = (size.at(from), size.at(to));
    let inner = old.deflate(EPS);
    let way = join(inner, new.deflate(EPS));
    let walled = |b: &Aabb| view.border().is_some_and(|w| w.stops(from.x, from.z, b));
    // Most moves touch nothing at all.
    if !walled(&way) && collect_boxes_for(view, &way, shape).is_empty() {
        return Faults::default();
    }
    let step = e
        .player()
        .map_or(0.6, |p| p.survival.attrs.value("step_height")) as f32;
    let went = move_box_for(view, old, to - from, e.on_ground, step, shape);
    let miss = to - from - went;
    let mut pre = *shape;
    pre.placement = true;
    pre.bottom = old.min.y;
    Faults {
        wrong: miss.x * miss.x + miss.z * miss.z > MISS,
        free: !walled(&inner) && collect_boxes_for(view, &inner, shape).is_empty(),
        clipped: collect_boxes_for(view, &new.deflate(EPS), &pre)
            .iter()
            .any(|b| !b.intersects(&inner)),
    }
}

/// Sends the blocks below a player again that stands on nothing.
pub(crate) fn show_ground(
    view: &impl BlockView,
    lease: &TileLease<'_>,
    tick: u64,
    e: &mut GameEntity,
) {
    const PAUSE: u64 = 200;
    let due = e.player().is_some_and(|p| p.ground_due <= tick);
    if !due || !e.on_ground || e.vehicle.is_some() || crate::survival::is_spectator(e) {
        return;
    }
    let body = e.bbox();
    let mut below = body;
    (below.min.y, below.max.y) = (body.min.y - EPS, body.min.y);
    if !collect_boxes_for(view, &below, &shaper_of(e)).is_empty() {
        return;
    }
    let Some(p) = e.player_mut() else {
        return;
    };
    p.ground_due = tick + PAUSE;
    let low = body.min.y - 9.999999747378752e-6;
    let mut sent = Vec::with_capacity(4);
    for (x, z) in [
        (body.min.x, body.min.z),
        (body.max.x, body.min.z),
        (body.min.x, body.max.z),
        (body.max.x, body.max.z),
    ] {
        let at = [x, low, z].map(|v| v.floor() as i32);
        let chunk = lease.chunk(ChunkPos::new(at[0] >> 4, at[2] >> 4));
        let Some(chunk) = chunk.ok().flatten().filter(|_| !sent.contains(&at)) else {
            continue;
        };
        sent.push(at);
        let state = chunk.block((at[0] & 15) as usize, at[1], (at[2] & 15) as usize);
        let [x, y, z] = at;
        let pos = BlockPos { x, y, z };
        p.link.send(&BlockUpdate {
            pos,
            state: state as i32,
        });
        let tile = chunk.block_entity(at[0] & 15, at[1], at[2] & 15);
        if let Some((kind, tag)) = tile.and_then(|be| Chunk::block_entity_update(be, state)) {
            let tag = Tag::Compound(tag);
            p.link.send(&BlockEntityData { pos, kind, tag });
        }
    }
}

// Doors swing and weak blocks break on the client first.
fn gone(view: &LeaseView<'_, '_>, e: &GameEntity, steps: &[Step]) -> Vec<Pos> {
    let mut out = Vec::new();
    for s in steps {
        match *s {
            Step::Used(p) => {
                let state = view.block(p[0], p[1], p[2]);
                if prop(state, "open").is_some() {
                    let same = |y: i32| {
                        let near = view.block(p[0], p[1] + y, p[2]);
                        name(near) == name(state)
                    };
                    out.push(p);
                    out.extend(
                        [-1, 1]
                            .into_iter()
                            .filter(|y| same(*y))
                            .map(|y| [p[0], p[1] + y, p[2]]),
                    );
                }
            }
            Step::Dug(p) => {
                let state = view.block(p[0], p[1], p[2]);
                if crate::interact::breaks_now(e, p, state) {
                    out.push(p);
                }
            }
            Step::To(_) => {}
        }
    }
    out
}

// How far a player may get in one tick.
fn limit(e: &GameEntity, gliding: bool, packets: usize) -> f64 {
    let packets = if packets > MOST_PACKETS { 1 } else { packets } as f64;
    let most = if gliding { GLIDE_LIMIT } else { WALK_LIMIT } * packets;
    // Plugins may make players faster.
    let own = e.player().map_or(0.0, |p| {
        let a = p.host.abilities();
        if p.host.flags.load(Ordering::Relaxed) & flag::FLYING != 0 {
            f64::from(a.fly_speed) * 20.0
        } else {
            f64::from(a.walk_speed) * 10.0
        }
    });
    most.max((10.0 * packets * own).powi(2))
}

// Asks plugins about a bad move. True when it may pass.
fn forgiven(e: &GameEntity, why: MoveFail, from: Vec3, to: Vec3) -> bool {
    let rot = [f64::from(e.yaw), f64::from(e.pitch)];
    let spot = |v: Vec3| [v.x, v.y, v.z, rot[0], rot[1]];
    let (passes, logs) = fail_move(e.id, why, spot(from), spot(to));
    if !passes
        && logs
        && let Some(p) = e.player()
    {
        let (who, d) = (&p.link.profile.name, to - from);
        match why {
            MoveFail::TooQuick => {
                tracing::warn!("{who} moved too quickly! {},{},{}", d.x, d.y, d.z);
            }
            _ => tracing::warn!("{who} moved wrongly!"),
        }
    }
    passes
}

/// False when a player must stay where it was before this tick.
pub(crate) fn allows(
    lease: &TileLease<'_>,
    shared: &Shared<'_>,
    e: &GameEntity,
    steps: &[Step],
) -> bool {
    let rules = shared.world.rules;
    let gliding = crate::player_pose::gliding(e);
    let timed = rules.is_none_or(|r| r.movement_check && (!gliding || r.elytra_check));
    let first = e.pos;
    let free = crate::survival::is_spectator(e);
    let grace = e.player().is_none_or(|p| p.survival.impulse_grace > 0);
    let creative = e.player().is_some_and(|p| p.creative);
    let view = LeaseView::new(lease, shared);
    let shape = shaper_of(e);
    let (mut at, mut packets, mut way) = (first, 0, 0.0);
    for (i, s) in steps.iter().enumerate() {
        let Step::To(to) = *s else { continue };
        let to = Vec3::from_array(to);
        packets += 1;
        let far = to.distance_sqr(first) - e.vel.length_sqr();
        if timed
            && far > WALK_LIMIT
            && far > limit(e, gliding, packets)
            && !forgiven(e, MoveFail::TooQuick, at, to)
        {
            return false;
        }
        if !free && to != at {
            way += to.distance_sqr(at).sqrt();
            // The blocks on a longer way take too much time to look at.
            if to.distance_sqr(first) > MOST_AWAY || way > MOST_WAY {
                return false;
            }
            let near = |gone: &[Pos]| faults(&Near { view: &view, gone }, e, &shape, at, to);
            let mut bad = near(&[]);
            if bad.wrong || bad.clipped {
                let gone = gone(&view, e, &steps[..i]);
                if !gone.is_empty() {
                    bad = near(&gone);
                }
            }
            let wrong = bad.wrong && !creative && !grace;
            let refused = wrong && !forgiven(e, MoveFail::Wrong, at, to) && bad.free;
            // Plugins get a second say before the player goes back.
            if (refused || bad.clipped) && !forgiven(e, MoveFail::Clipped, at, to) {
                return false;
            }
        }
        at = to;
    }
    true
}

#[cfg(test)]
#[path = "move_check_tests.rs"]
mod tests;
