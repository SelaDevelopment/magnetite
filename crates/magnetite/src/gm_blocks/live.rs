// Places templates into the live world with vanilla setBlock side effects, like placeInWorld.

use crate::game::Game;
use magnetite_block::ticking::{fluid_at, fluid_of, place_liquid};
use magnetite_block::{Dir, Level, Pos, behaviour, flags, offset, set_block, update_neighbors_at};
use magnetite_nbt::{Compound, Tag};
use magnetite_worldgen::random::{LegacyRandomSource, RandomSource};
use magnetite_worldgen::structure::template::Template;
use magnetite_worldgen::structure::{Mirror, Rotation, geom::transform, states};
use std::collections::HashSet;

/// How a template goes into the world, like StructurePlaceSettings and the update flags.
pub(crate) struct Placement {
    pub mirror: Mirror,
    /// Rotation around the origin.
    pub rotation: Rotation,
    /// Template entities stay out.
    pub ignore_entities: bool,
    /// Shapes are right already, so no neighbour shape updates follow.
    pub known_shape: bool,
    /// Integrity of a block rot processor sharing one random, none for a whole placement.
    pub integrity: Option<f32>,
    /// Seed of the randoms, zero takes the clock like createRandom.
    pub seed: i64,
    /// Vanilla setBlock flags.
    pub flags: u32,
}

/// Random of a seed like StructureBlockEntity createRandom, the clock for seed zero.
pub(crate) fn create_random(seed: i64) -> LegacyRandomSource {
    let s = if seed == 0 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64)
    } else {
        seed
    };
    LegacyRandomSource::new(s)
}

/// A block a template places, with its position, state and block entity data.
pub(crate) type Placed = (Pos, u32, Option<Compound>);

/// The palette a placement uses and its blocks after the block rot processor, in placement order.
pub(crate) fn processed(t: &Template, origin: Pos, p: &Placement) -> (usize, Vec<Placed>) {
    if t.palettes.is_empty() {
        return (0, Vec::new());
    }
    let mut rng = p.integrity.map(|_| create_random(p.seed));
    // Like getRandomPalette, which draws from the shared random when there is one.
    let index = match rng.as_mut() {
        Some(r) => r.next_int_bound(t.palettes.len() as i32) as usize,
        None => t.palette_index((origin[0], origin[1], origin[2])),
    };
    let mut out = Vec::new();
    for b in &t.palettes[index] {
        if let (Some(r), Some(i)) = (rng.as_mut(), p.integrity)
            && r.next_float() > i
        {
            continue;
        }
        let q = transform(b.pos, p.mirror, p.rotation, (0, 0, 0));
        out.push((
            [q.0 + origin[0], q.1 + origin[1], q.2 + origin[2]],
            b.state,
            b.nbt.as_ref().map(|n| (**n).clone()),
        ));
    }
    (index, out)
}

/// Containers that roll a loot seed when placed, like RandomizableContainer.
fn randomizable(kind: &str) -> bool {
    matches!(
        kind.strip_prefix("minecraft:").unwrap_or(kind),
        "chest"
            | "trapped_chest"
            | "barrel"
            | "crafter"
            | "dispenser"
            | "dropper"
            | "hopper"
            | "shulker_box"
            | "decorated_pot"
    )
}

fn is_source(f: Option<magnetite_block::ticking::FluidState>) -> bool {
    f.is_some_and(|f| f.source)
}

// Like LiquidBlockContainer placeLiquid, only a water source fills a waterloggable block.
fn fill(level: &mut dyn Level, pos: Pos, f: magnetite_block::ticking::FluidState) {
    if f.source && f.is_water() {
        let s = level.block(pos);
        place_liquid(level, pos, s, f);
    }
}

// Like Block updateFromNeighbourShapes.
fn from_neighbour_shapes(level: &mut dyn Level, s: u32, pos: Pos) -> u32 {
    let mut new = s;
    for d in Dir::SHAPE_ORDER {
        let n = offset(pos, d);
        let ns = level.block(n);
        new = behaviour(new).update_shape(level, new, pos, d, n, ns);
    }
    new
}

// Like updateShapeAtEdge, each face between a placed block and an outside one updates both.
fn shapes_at_edge(level: &mut dyn Level, placed: &[Pos], fl: u32) {
    let inside: HashSet<Pos> = placed.iter().copied().collect();
    let fl = fl & !flags::NEIGHBORS;
    for &p in placed {
        for d in Dir::ALL {
            let n = offset(p, d);
            if inside.contains(&n) {
                continue;
            }
            let s = level.block(p);
            let ns = level.block(n);
            let new = behaviour(s).update_shape(level, s, p, d, n, ns);
            if new != s {
                set_block(level, p, new, fl);
            }
            let new_n = behaviour(ns).update_shape(level, ns, n, d.opposite(), p, new);
            if new_n != ns {
                set_block(level, n, new_n, fl);
            }
        }
    }
}

/// Places a template at an origin, false when it has nothing to place.
pub(crate) fn place(game: &mut Game, t: &Template, origin: Pos, p: &Placement) -> bool {
    if t.palettes.is_empty() {
        return false;
    }
    let (index, blocks) = processed(t, origin, p);
    if (t.palettes[index].is_empty() && (p.ignore_entities || t.entities.is_empty()))
        || t.size.0 < 1
        || t.size.1 < 1
        || t.size.2 < 1
    {
        return false;
    }
    let mut loot = create_random(p.seed);
    let barrier = magnetite_block::state::default_of("minecraft:barrier");
    game.with_level(|level| {
        let mut placed: Vec<Pos> = Vec::new();
        let mut locked: Vec<Pos> = Vec::new();
        let mut to_fill: Vec<Pos> = Vec::new();
        for (pos, s0, nbt) in &blocks {
            let pos = *pos;
            let prev = fluid_at(level, pos);
            let state = states::rotate(states::mirror(*s0, p.mirror), p.rotation);
            if nbt.is_some() {
                set_block(level, pos, barrier, 820);
            }
            if !set_block(level, pos, state, p.flags) {
                continue;
            }
            placed.push(pos);
            if let Some(nbt) = nbt
                && let Some(be) = level.block_entity_mut(pos)
            {
                let mut data = nbt.clone();
                for k in ["id", "x", "y", "z"] {
                    data.shift_remove(k);
                }
                // The seed is drawn for every container, a container without a table drops it.
                if randomizable(&be.kind) {
                    let seed = loot.next_long();
                    if data.contains_key("LootTable") {
                        data.insert("LootTableSeed".into(), Tag::Long(seed));
                    }
                }
                be.data = data;
            }
            if is_source(fluid_of(state)) {
                locked.push(pos);
            } else if magnetite_block::state::has(state, "waterlogged") {
                if let Some(f) = prev {
                    fill(level, pos, f);
                }
                if !is_source(prev) {
                    to_fill.push(pos);
                }
            }
        }
        let dirs = [Dir::Up, Dir::North, Dir::East, Dir::South, Dir::West];
        let mut filled = true;
        while filled && !to_fill.is_empty() {
            filled = false;
            to_fill.retain(|&pos| {
                let mut source = fluid_at(level, pos);
                for d in dirs {
                    if is_source(source) {
                        break;
                    }
                    let n = offset(pos, d);
                    let f = fluid_at(level, n);
                    if is_source(f) && !locked.contains(&n) {
                        source = f;
                    }
                }
                match source {
                    Some(f) if f.source => {
                        if magnetite_block::state::has(level.block(pos), "waterlogged") {
                            fill(level, pos, f);
                            filled = true;
                            return false;
                        }
                        true
                    }
                    _ => true,
                }
            });
        }
        if !placed.is_empty() && !p.known_shape {
            shapes_at_edge(level, &placed, p.flags);
        }
        for &pos in &placed {
            if !p.known_shape {
                let s = level.block(pos);
                let new = from_neighbour_shapes(level, s, pos);
                if new != s {
                    set_block(
                        level,
                        pos,
                        new,
                        (p.flags & !flags::NEIGHBORS) | flags::KNOWN_SHAPE,
                    );
                }
                update_neighbors_at(level, pos, magnetite_block::state::block_id(new));
            }
            if level.block_entity(pos).is_some() {
                level.block_entity_mut(pos);
            }
        }
    });
    if !p.ignore_entities {
        place_entities(game, t, origin, p);
    }
    true
}

// Entity position inside a template after a mirror and a rotation, like the Vec3 transform.
fn transform_vec(v: (f64, f64, f64), mirror: Mirror, rot: Rotation) -> (f64, f64, f64) {
    let (mut x, y, mut z) = v;
    match mirror {
        Mirror::LeftRight => z = 1.0 - z,
        Mirror::FrontBack => x = 1.0 - x,
        Mirror::None => {}
    }
    match rot {
        Rotation::Ccw90 => (z, y, 1.0 - x),
        Rotation::Cw90 => (1.0 - z, y, x),
        Rotation::Cw180 => (1.0 - x, y, 1.0 - z),
        Rotation::None => (x, y, z),
    }
}

fn wrap_degrees(v: f32) -> f32 {
    let mut a = v % 360.0;
    if a >= 180.0 {
        a -= 360.0;
    }
    if a < -180.0 {
        a += 360.0;
    }
    a
}

fn turn(d: Dir, rot: Rotation) -> Dir {
    match rot {
        Rotation::Cw90 => d.clockwise(),
        Rotation::Cw180 => d.opposite(),
        Rotation::Ccw90 => d.counter_clockwise(),
        Rotation::None => d,
    }
}

// Facing of a hanging entity after placement, like HangingEntity rotate then mirror.
fn hanging(d: Dir, mirror: Mirror, rot: Rotation) -> Dir {
    let d = turn(d, rot);
    let flip = matches!(
        (mirror, d.axis()),
        (Mirror::LeftRight, "z") | (Mirror::FrontBack, "x")
    );
    if flip { d.opposite() } else { d }
}

// Painting facing values in 2D data order, south west north east.
const PLANE_2D: [Dir; 4] = [Dir::South, Dir::West, Dir::North, Dir::East];

/// Turns the saved data of a template entity for its new place, like placeEntities.
pub(crate) fn entity_tag(
    nbt: &Compound,
    pos: (f64, f64, f64),
    block: Pos,
    mirror: Mirror,
    rot: Rotation,
) -> Compound {
    let mut tag = nbt.clone();
    tag.insert(
        "Pos".into(),
        Tag::List(vec![
            Tag::Double(pos.0),
            Tag::Double(pos.1),
            Tag::Double(pos.2),
        ]),
    );
    tag.shift_remove("UUID");
    if tag.contains_key("block_pos") {
        tag.insert("block_pos".into(), Tag::IntArray(block.to_vec()));
    }
    let (yaw, pitch) = match tag.get("Rotation") {
        Some(Tag::List(l)) if l.len() >= 2 => {
            let f = |t: &Tag| match t {
                Tag::Float(f) => *f,
                Tag::Double(d) => *d as f32,
                _ => 0.0,
            };
            (f(&l[0]), f(&l[1]))
        }
        _ => (0.0, 0.0),
    };
    let a = wrap_degrees(yaw);
    let rotated = match rot {
        Rotation::Cw180 => a + 180.0,
        Rotation::Ccw90 => a + 270.0,
        Rotation::Cw90 => a + 90.0,
        Rotation::None => a,
    };
    let mirrored = match mirror {
        Mirror::FrontBack => -a,
        Mirror::LeftRight => 180.0 - a,
        Mirror::None => a,
    };
    let new_yaw = rotated + mirrored - yaw;
    tag.insert(
        "Rotation".into(),
        Tag::List(vec![Tag::Float(new_yaw), Tag::Float(pitch)]),
    );
    if let Some(f) = tag.get("Facing").and_then(Tag::as_i64)
        && let Some(d) = Dir::from_id(f as i32)
        && d.is_horizontal()
    {
        let n = hanging(d, mirror, rot);
        tag.insert("Facing".into(), Tag::Byte(n.id() as i8));
    }
    if let Some(f) = tag.get("facing").and_then(Tag::as_i64)
        && let Some(&d) = PLANE_2D.get(f as usize)
    {
        let n = hanging(d, mirror, rot);
        let v = PLANE_2D.iter().position(|&x| x == n).unwrap_or(0);
        tag.insert("facing".into(), Tag::Byte(v as i8));
    }
    tag
}

/// Saved data of the template entities at their place in the world, like placeEntities.
pub(crate) fn placed_entities(t: &Template, origin: Pos, p: &Placement) -> Vec<Compound> {
    t.entities
        .iter()
        .map(|e| {
            let b = transform(e.block_pos, p.mirror, p.rotation, (0, 0, 0));
            let block = [b.0 + origin[0], b.1 + origin[1], b.2 + origin[2]];
            let v = transform_vec(e.pos, p.mirror, p.rotation);
            let at = (
                v.0 + f64::from(origin[0]),
                v.1 + f64::from(origin[1]),
                v.2 + f64::from(origin[2]),
            );
            entity_tag(&e.nbt, at, block, p.mirror, p.rotation)
        })
        .collect()
}

fn place_entities(game: &mut Game, t: &Template, origin: Pos, p: &Placement) {
    let mut knots = Vec::new();
    for tag in placed_entities(t, origin, p) {
        game.spawn_saved_entity(&tag, None, &mut knots);
    }
}
