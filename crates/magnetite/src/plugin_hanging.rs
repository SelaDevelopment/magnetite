// Where frames and paintings hang that plugins spawn.

use crate::host::GameHost;
use crate::host_ops::Pending;
use crate::vehicles::painting_variants;
use crate::world_access::game;
use magnetite_entity::{Aabb, BlockView, Entity, Rng, STEPS, collect_boxes};
use magnetite_jvm::Host;
use magnetite_nbt::{Compound, Tag};

// Sides of a block in the order the wall behind is looked for.
const WALLS: [u8; 6] = [EAST, NORTH, WEST, SOUTH, UP, DOWN];
const DOWN: u8 = 0;
const UP: u8 = 1;
const NORTH: u8 = 2;
const SOUTH: u8 = 3;
const WEST: u8 = 4;
const EAST: u8 = 5;

// Blocks of a world with the writes of plugins.
struct Blocks<'a>(&'a GameHost, u8);

impl BlockView for Blocks<'_> {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        let mut out = [0];
        let ok = self.0.block_states(i32::from(self.1), &[x, y, z], &mut out) == 0;
        if ok { out[0].max(0) as u32 } else { 0 }
    }
}

// True when another hanging entity is in the way.
fn taken(host: &GameHost, dim: u8, area: &Aabb) -> bool {
    let meets = |h: Option<([i32; 3], u8, Aabb)>| h.is_some_and(|h| h.2.intersects(area));
    let live = game(|g| {
        let ids = g.entities.ids();
        ids.into_iter()
            .filter_map(|id| g.ent(id))
            .any(|e| e.dim == dim && !e.removed && meets(e.hanging()))
    });
    live == Some(true) || {
        let ops = host.ops.lock();
        ops.pending.iter().any(|p| match p {
            Pending::Spawn(d, e) if !ops.kept.contains(&e.id) => {
                *d == dim && !e.removed && meets(e.hanging())
            }
            _ => false,
        })
    }
}

/// Gives a frame or painting its side and a random art when it has a wall.
pub(crate) fn hang(
    host: &GameHost,
    dim: u8,
    at: [i32; 3],
    painting: bool,
    random: bool,
    rng: &mut Rng,
) -> Compound {
    let blocks = Blocks(host, dim);
    let area = |dir: u8, size: [i32; 2]| {
        if painting {
            magnetite_entity::painting_box(at, dir, size[0], size[1])
        } else {
            magnetite_entity::frame_box(at, dir, false)
        }
    };
    // Only frames hang on floors and ceilings.
    let sides = if painting { 4 } else { WALLS.len() };
    let wall = WALLS.into_iter().take(sides).find(|side| {
        let step = STEPS[*side as usize];
        let state = blocks.block(at[0] + step[0], at[1] + step[1], at[2] + step[2]);
        let room = area(side ^ 1, [1, 1]);
        magnetite_entity::hangs_on(state)
            && collect_boxes(&blocks, &room).is_empty()
            && !taken(host, dim, &room)
    });
    // It hangs in the air without a wall.
    let dir = wall.unwrap_or(SOUTH) ^ 1;
    let mut tag = Compound::new();
    if !painting {
        tag.insert("Facing".into(), Tag::Byte(dir as i8));
        return tag;
    }
    let turn = match dir {
        WEST => 1,
        NORTH => 2,
        EAST => 3,
        _ => 0,
    };
    tag.insert("facing".into(), Tag::Byte(turn));
    if random && wall.is_some() {
        let fits: Vec<_> = painting_variants()
            .into_iter()
            .filter(|&(_, size)| {
                Entity::<()>::can_hang(&blocks, at, dir, Some(size))
                    && !taken(host, dim, &area(dir, size))
            })
            .collect();
        let name = magnetite_entity::pick_painting(&fits, rng).and_then(|(id, _)| {
            let arts = magnetite_data::network::registry("minecraft:painting_variant")?;
            arts.entries.get(id as usize).map(|e| e.id.clone())
        });
        if let Some(name) = name {
            tag.insert("variant".into(), Tag::String(name));
        }
    }
    tag
}
