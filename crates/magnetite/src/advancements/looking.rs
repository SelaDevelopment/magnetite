// What a player looks at.

use crate::explosion::Reader;
use crate::game::{Game, GameEntity};
use magnetite_entity::{Aabb, Vec3, clip_blocks, clip_box, mth};
use magnetite_world::ChunkPos;

// Blocks a look reaches.
const LOOK_RANGE: f64 = 100.0;

// Blocks between two entities that can still see each other.
const SIGHT_RANGE: f64 = 128.0;

fn eye(e: &GameEntity) -> Vec3 {
    e.pos + Vec3::new(0.0, e.eye_height(), 0.0)
}

fn holds(b: &Aabb, p: Vec3) -> bool {
    let (lo, hi, p) = (b.min.to_array(), b.max.to_array(), p.to_array());
    (0..3).all(|i| p[i] >= lo[i] && p[i] <= hi[i])
}

impl Game {
    /// The nearest entity on the line a player looks along.
    pub(super) fn looked_at(&self, e: &GameEntity) -> Option<&GameEntity> {
        let from = eye(e);
        let way = mth::view_vector(e.yaw, e.pitch) * LOOK_RANGE;
        let to = from + way;
        let area = Aabb::new(from, from).expand_towards(way);
        let area = area.inflate(1.0, 1.0, 1.0);
        let chunks = self.chunk_map_of(e.dim)?;
        let cells = |a: f64, b: f64| (a.floor() as i32 >> 4)..=(b.floor() as i32 >> 4);
        let mut best: Option<(f64, &GameEntity)> = None;
        for x in cells(area.min.x - 2.0, area.max.x + 2.0) {
            for z in cells(area.min.z - 2.0, area.max.z + 2.0) {
                let Some(cell) = chunks.get(&ChunkPos::new(x, z)) else {
                    continue;
                };
                // Safe because judging only reads while no stage holds chunks.
                for &id in &unsafe { cell.get() }.entities {
                    let Some(o) = self.adv_peek(id) else { continue };
                    let b = o.bbox();
                    if id == e.id
                        || o.removed
                        || o.dim != e.dim
                        || crate::survival::is_spectator(o)
                        || !b.intersects(&area)
                        || holds(&b, from)
                    {
                        continue;
                    }
                    if let Some(t) = clip_box(from, to, &b)
                        && best.is_none_or(|(near, _)| t < near)
                    {
                        best = Some((t, o));
                    }
                }
            }
        }
        best.map(|(_, o)| o)
    }

    /// Whether no block stands between the eyes of two entities.
    pub(super) fn sees(&self, e: &GameEntity, other: &GameEntity) -> bool {
        let (from, to) = (eye(e), eye(other));
        let Some(chunks) = self.chunk_map_of(e.dim).filter(|_| e.dim == other.dim) else {
            return false;
        };
        from.distance_sqr(to) <= SIGHT_RANGE * SIGHT_RANGE
            && clip_blocks(&Reader(chunks), from, to).is_none()
    }
}
