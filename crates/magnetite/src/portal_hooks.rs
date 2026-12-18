// Plugin events of portals.

use crate::game::GameEntity;
use magnetite_entity::plugin_hooks::{self as hooks, Answer, Payload, ids};

/// Where a portal leads before its exit is found.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Exit {
    pub dim: u8,
    /// Position and rotation.
    pub at: [f64; 5],
    /// Blocks around the position that may hold a portal.
    pub search: i32,
    /// Whether a portal may be built.
    pub create: bool,
    /// Blocks around the position a new portal may stand in.
    pub room: i32,
}

fn who(p: &mut Payload, e: &GameEntity) {
    p.entity(e.id, e.kind.name, e.pos.to_array());
}

fn doubles(p: &mut Payload, list: &[f64]) {
    for v in list {
        p.double(*v);
    }
}

fn read<const N: usize>(a: &mut Answer) -> Option<[f64; N]> {
    let mut out = [0.0; N];
    for v in &mut out {
        *v = a.double()?;
    }
    out.iter().all(|v| v.is_finite()).then_some(out)
}

fn read_dim(a: &mut Answer) -> Option<u8> {
    u8::try_from(a.int()?).ok()
}

/// An entity is inside a portal block. True when cancelled.
pub(crate) fn inside(e: &GameEntity, at: [i32; 3]) -> bool {
    hooks::cancelled(ids::INSIDE_BLOCK, |p| {
        who(p, e);
        p.pos(at);
    })
}

/// An entity stands in a portal. True when cancelled.
pub(crate) fn enter(e: &GameEntity, kind: i32, at: [i32; 3]) -> bool {
    hooks::cancelled(ids::PORTAL_ENTER, |p| {
        who(p, e);
        p.int(kind).pos(at);
    })
}

/// An entity stood in a portal long enough. Returns the world it goes to and none when cancelled.
pub(crate) fn ready(e: &GameEntity, kind: i32, to: u8) -> Option<u8> {
    let Some(mut a) = hooks::fire(ids::PORTAL_READY, |p| {
        who(p, e);
        p.int(kind).int(i32::from(to));
    }) else {
        return Some(to);
    };
    if a.cancelled() {
        return None;
    }
    if a.is_empty() {
        Some(to)
    } else {
        read_dim(&mut a)
    }
}

/// An entity is about to go through a portal. None when cancelled.
pub(crate) fn travel(e: &GameEntity, kind: i32, exit: Exit) -> Option<Exit> {
    let Some(mut a) = hooks::fire(ids::PORTAL_TRAVEL, |p| {
        who(p, e);
        p.int(kind).int(i32::from(exit.dim));
        doubles(p, &exit.at);
        p.int(exit.search)
            .int(i32::from(exit.create))
            .int(exit.room);
    }) else {
        return Some(exit);
    };
    if a.cancelled() {
        return None;
    }
    if a.is_empty() {
        return Some(exit);
    }
    Some(Exit {
        dim: read_dim(&mut a)?,
        at: read(&mut a)?,
        search: a.int()?.clamp(0, 512),
        create: a.int()? != 0,
        room: a.int()?.clamp(0, 64),
    })
}

/// An entity is about to go through an end gateway. None when cancelled.
pub(crate) fn gateway(
    e: &GameEntity,
    gate: [i32; 3],
    dim: u8,
    at: [f64; 5],
) -> Option<(u8, [f64; 5])> {
    let Some(mut a) = hooks::fire(ids::GATEWAY_TRAVEL, |p| {
        who(p, e);
        p.pos(gate).int(i32::from(dim));
        doubles(p, &at);
    }) else {
        return Some((dim, at));
    };
    if a.cancelled() {
        return None;
    }
    if a.is_empty() {
        return Some((dim, at));
    }
    Some((read_dim(&mut a)?, read(&mut a)?))
}

/// An entity comes out of a portal with a new speed. Returns where and how fast.
pub(crate) fn leave(
    e: &GameEntity,
    dim: u8,
    at: [f64; 5],
    speed: [f64; 3],
) -> (u8, [f64; 5], [f64; 3]) {
    let same = (dim, at, speed);
    let Some(mut a) = hooks::fire(ids::PORTAL_EXIT, |p| {
        who(p, e);
        p.int(i32::from(dim));
        doubles(p, &at);
        doubles(p, &e.vel.to_array());
        doubles(p, &speed);
    }) else {
        return same;
    };
    if a.cancelled() || a.is_empty() {
        return same;
    }
    let changed = (|| Some((read_dim(&mut a)?, read(&mut a)?, read(&mut a)?)))();
    changed.unwrap_or(same)
}

#[cfg(test)]
#[path = "portal_hooks_tests.rs"]
mod tests;
