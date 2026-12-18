// Entities moved by piston blocks.

use crate::explosion::Reader;
use crate::game::{Game, GameEntity};
use magnetite_block::{Dir, PistonPush};
use magnetite_entity::{
    Aabb, BlockView, Edges, Vec3, collect_boxes_for, collide_with_shapes, move_box_for, mth,
};
use magnetite_world::ChunkPos;
use parking_lot::Mutex;
use std::collections::HashMap;

// Piston movement of one entity this tick per axis.
type Delta = (i32, [f64; 3]);

// Piston movement each entity already got this tick per axis.
static DELTAS: Mutex<(u64, Vec<Delta>)> = Mutex::new((0, Vec::new()));

// Blocks inside a world border.
struct Fenced<'a>(Reader<'a>, Option<Edges>);

impl BlockView for Fenced<'_> {
    fn border(&self) -> Option<Edges> {
        self.1
    }

    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.0.block(x, y, z)
    }
}

fn aabb(b: &[f64; 6]) -> Aabb {
    Aabb::new(Vec3::new(b[0], b[1], b[2]), Vec3::new(b[3], b[4], b[5]))
}

fn axis(dir: Dir) -> usize {
    match dir {
        Dir::West | Dir::East => 0,
        Dir::Down | Dir::Up => 1,
        _ => 2,
    }
}

fn positive(dir: Dir) -> bool {
    matches!(dir, Dir::East | Dir::Up | Dir::South)
}

// The thin slab a box sweeps through this step.
fn movement_area(b: &Aabb, dir: Dir, amount: f64) -> Aabb {
    let delta = if positive(dir) { amount } else { -amount };
    let (lo, hi) = (delta.min(0.0), delta.max(0.0));
    let a = axis(dir);
    let mut min = [b.min.x, b.min.y, b.min.z];
    let mut max = [b.max.x, b.max.y, b.max.z];
    let edge = if positive(dir) { max[a] } else { min[a] };
    min[a] = edge + lo;
    max[a] = edge + hi;
    Aabb::new(
        Vec3::new(min[0], min[1], min[2]),
        Vec3::new(max[0], max[1], max[2]),
    )
}

// How far a box must move to leave another one behind.
fn movement(outside: &Aabb, dir: Dir, b: &Aabb) -> f64 {
    match dir {
        Dir::East => outside.max.x - b.min.x,
        Dir::West => b.max.x - outside.min.x,
        Dir::Up => outside.max.y - b.min.y,
        Dir::Down => b.max.y - outside.min.y,
        Dir::South => outside.max.z - b.min.z,
        Dir::North => b.max.z - outside.min.z,
    }
}

fn union(boxes: &[Aabb]) -> Aabb {
    let mut u = boxes[0];
    for b in &boxes[1..] {
        u.min = Vec3::new(
            u.min.x.min(b.min.x),
            u.min.y.min(b.min.y),
            u.min.z.min(b.min.z),
        );
        u.max = Vec3::new(
            u.max.x.max(b.max.x),
            u.max.y.max(b.max.y),
            u.max.z.max(b.max.z),
        );
    }
    u
}

fn intersect(a: &Aabb, b: &Aabb) -> Aabb {
    Aabb::new(
        Vec3::new(
            a.min.x.max(b.min.x),
            a.min.y.max(b.min.y),
            a.min.z.max(b.min.z),
        ),
        Vec3::new(
            a.max.x.min(b.max.x),
            a.max.y.min(b.max.y),
            a.max.z.min(b.max.z),
        ),
    )
}

// Entities a piston never moves.
fn ignores_pistons(e: &GameEntity) -> bool {
    let marker_stand = e.kind.name == "minecraft:armor_stand"
        && matches!(
            e.meta.get(magnetite_data::entity_data::armor_stand::DATA_CLIENT_FLAGS.index),
            Some(magnetite_protocol::types::MetaValue::Byte(b)) if b & 16 != 0
        );
    // A stand a plugin keeps in place never moves.
    marker_stand
        || !e.stand_moves()
        || matches!(
            e.kind.name,
            "minecraft:area_effect_cloud"
                | "minecraft:marker"
                | "minecraft:interaction"
                | "minecraft:ominous_item_spawner"
                | "minecraft:block_display"
                | "minecraft:item_display"
                | "minecraft:text_display"
        )
}

impl Game {
    /// Entities of the active world whose box touches an area.
    pub(crate) fn ids_in(&self, area: &Aabb) -> Vec<i32> {
        let mut out = Vec::new();
        let (x0, x1) = (
            mth::floor(area.min.x - 2.0) >> 4,
            mth::floor(area.max.x + 2.0) >> 4,
        );
        let (z0, z1) = (
            mth::floor(area.min.z - 2.0) >> 4,
            mth::floor(area.max.z + 2.0) >> 4,
        );
        for cx in x0..=x1 {
            for cz in z0..=z1 {
                if let Some(cell) = self.chunks.get(&ChunkPos::new(cx, cz)) {
                    // Safe because the commit phase runs while no stage touches chunks.
                    out.extend_from_slice(&unsafe { cell.get() }.entities);
                }
            }
        }
        out.retain(|&id| {
            self.entities.published(id).is_some()
                // Safe because entities do not tick during the commit phase.
                && unsafe { self.entities.get_shared(id) }
                    .is_some_and(|e| !e.removed && e.dim == self.dims.active && e.bbox().intersects(area))
        });
        out
    }

    // Moves an entity by a piston with block collision.
    fn move_by_piston(
        &mut self,
        id: i32,
        dir: Dir,
        amount: f64,
        deltas: &mut HashMap<i32, [f64; 3]>,
    ) {
        let a = axis(dir);
        let signed = if positive(dir) { amount } else { -amount };
        let d = deltas.entry(id).or_insert([0.0; 3]);
        let limited = (signed + d[a]).clamp(-0.51, 0.51);
        let step = limited - d[a];
        d[a] = limited;
        if step.abs() <= 9.999_999_747_378_752e-6 {
            return;
        }
        let mut v = [0.0; 3];
        v[a] = step;
        self.carry(id, Vec3::new(v[0], v[1], v[2]));
    }

    // Moves an entity as far as the blocks around let it.
    fn carry(&mut self, id: i32, want: Vec3) {
        let edges = self.world_info().edges();
        let reader = Fenced(Reader(&self.chunks), edges);
        let Some(e) = self.entities.get_mut(id) else {
            return;
        };
        let mut fx = Vec::new();
        if e.jolt(&mut fx) {
            self.apply_effects(fx);
            return;
        }
        let living = e.mob().is_some() || e.is_player();
        let b = e.bbox();
        // Shapes like powder snow and scaffolding depend on who is pushed.
        let shaper = crate::entities::shaper_of(e);
        let got = if living {
            move_box_for(&reader, b, want, e.on_ground, 0.6, &shaper)
        } else {
            let reach = b.expand_towards(want);
            let mut boxes = collect_boxes_for(&reader, &reach, &shaper);
            if let Some(w) = edges {
                w.walls(e.pos.x, e.pos.z, &reach, &mut boxes);
            }
            collide_with_shapes(want, b, &boxes)
        };
        e.pos = e.pos + got;
        e.needs_sync = true;
        let state = e.pub_state();
        if let Some(p) = self.entities.published(id) {
            p.publish(&state);
        }
    }

    /// Moves the entities the lid of a shulker box touches.
    pub(crate) fn lid_push(&mut self, area: &Aabb, step: Vec3) {
        for id in self.ids_in(area) {
            if self.ent(id).is_some_and(|e| !ignores_pistons(e)) {
                self.carry(id, step);
            }
        }
    }

    /// Moves the entities an opening shulker touches.
    pub(crate) fn shove(&mut self, by: i32, area: &Aabb, step: Vec3) {
        let vehicle = self.ent(by).and_then(|e| e.vehicle);
        for id in self.ids_in(area) {
            let Some(e) = self.ent(id).filter(|e| e.id != by) else {
                continue;
            };
            let rides_along = vehicle.is_some() && e.vehicle == vehicle;
            let ghost = e.no_physics() || crate::survival::is_spectator(e);
            if !rides_along && !ghost && e.kind.name != "minecraft:shulker" {
                self.carry(id, step);
            }
        }
    }

    /// Moves the entities one piston step touches.
    pub(crate) fn piston_push(&mut self, push: &PistonPush) {
        let mut memo = DELTAS.lock();
        if memo.0 != self.tick {
            *memo = (self.tick, Vec::new());
        }
        let mut deltas: HashMap<i32, [f64; 3]> = memo.1.iter().copied().collect();
        let dir = push.dir;
        let progress = push.delta;
        if !push.boxes.is_empty() {
            let shapes: Vec<Aabb> = push.boxes.iter().map(aabb).collect();
            let whole = union(&shapes);
            let sweep = union(&[movement_area(&whole, dir, progress), whole]);
            for id in self.ids_in(&sweep) {
                // Safe because entities do not tick during the commit phase.
                let Some(e) = (unsafe { self.entities.get_shared(id) }) else {
                    continue;
                };
                if ignores_pistons(e) {
                    continue;
                }
                let player = e.is_player();
                if push.bounce
                    && !player
                    && let Some(m) = self.entities.get_mut(id)
                {
                    let st = dir.step();
                    let mut v = [m.vel.x, m.vel.y, m.vel.z];
                    let a = axis(dir);
                    v[a] = st[a] as f64;
                    m.vel = Vec3::new(v[0], v[1], v[2]);
                    m.needs_sync = true;
                    m.sync_velocity = true;
                }
                let Some(eb) = self.entities.get(id).map(|e| e.bbox()) else {
                    continue;
                };
                let mut delta: f64 = 0.0;
                for s in &shapes {
                    let moving = movement_area(s, dir, progress);
                    if moving.intersects(&eb) {
                        delta = delta.max(movement(&moving, dir, &eb));
                        if delta >= progress {
                            break;
                        }
                    }
                }
                if delta <= 0.0 {
                    continue;
                }
                let delta = delta.min(progress) + 0.01;
                self.move_by_piston(id, dir, delta, &mut deltas);
                if push.fix_base {
                    self.fix_within_base(push, id, progress, &mut deltas);
                }
            }
        }
        if let Some(sticky) = push.sticky {
            let area = aabb(&sticky);
            for id in self.ids_in(&area) {
                // Safe because entities do not tick during the commit phase.
                let Some(e) = (unsafe { self.entities.get_shared(id) }) else {
                    continue;
                };
                let p = push.pos;
                let supported = [
                    mth::floor(e.pos.x),
                    mth::floor(e.pos.y - 1.0e-3),
                    mth::floor(e.pos.z),
                ] == p;
                let inside = e.pos.x >= area.min.x
                    && e.pos.x <= area.max.x
                    && e.pos.z >= area.min.z
                    && e.pos.z <= area.max.z;
                if ignores_pistons(e) || !e.on_ground || !(supported || inside) {
                    continue;
                }
                self.move_by_piston(id, dir, progress, &mut deltas);
            }
        }
        memo.1 = deltas.into_iter().collect();
    }

    // Keeps an entity out of a retracting piston base.
    fn fix_within_base(
        &mut self,
        push: &PistonPush,
        id: i32,
        progress: f64,
        deltas: &mut HashMap<i32, [f64; 3]>,
    ) {
        let Some(eb) = self.entities.get(id).map(|e| e.bbox()) else {
            return;
        };
        let p = push.pos;
        let cell = Aabb::new(
            Vec3::new(p[0] as f64, p[1] as f64, p[2] as f64),
            Vec3::new(p[0] as f64 + 1.0, p[1] as f64 + 1.0, p[2] as f64 + 1.0),
        );
        if !eb.intersects(&cell) {
            return;
        }
        let back = push.dir.opposite();
        let delta = movement(&cell, back, &eb) + 0.01;
        let inner = movement(&cell, back, &intersect(&eb, &cell)) + 0.01;
        if (delta - inner).abs() < 0.01 {
            let delta = delta.min(progress) + 0.01;
            self.move_by_piston(id, back, delta, deltas);
        }
    }
}

#[cfg(test)]
#[path = "shove_tests.rs"]
mod tests;
