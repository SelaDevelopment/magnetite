use std::collections::HashMap;
use std::sync::OnceLock;

/// Static info for one block.
#[derive(Debug)]
pub struct BlockInfo {
    /// Block id.
    pub name: &'static str,
    /// First global state id.
    pub first_state: u32,
    /// Default state id.
    pub default_state: u32,
    /// Number of states.
    pub state_count: u32,
    /// Properties in declaration order; the last varies fastest.
    pub properties: &'static [(&'static str, &'static [&'static str])],
}

impl BlockInfo {
    /// State id for the given property values; unspecified ones use the default state.
    pub fn state_with(&self, values: &[(&str, &str)]) -> Option<u32> {
        let mut idx = self.default_state - self.first_state;
        let mut stride = 1;
        for (pname, vals) in self.properties.iter().rev() {
            let n = vals.len() as u32;
            if let Some((_, v)) = values.iter().find(|(k, _)| k == pname) {
                let cur = (idx / stride) % n;
                let new = vals.iter().position(|x| x == v)? as u32;
                idx = idx - cur * stride + new * stride;
            }
            stride *= n;
        }
        Some(self.first_state + idx)
    }
}

include!(concat!(env!("OUT_DIR"), "/blocks.rs"));

fn by_name_map() -> &'static HashMap<&'static str, usize> {
    static MAP: OnceLock<HashMap<&'static str, usize>> = OnceLock::new();
    MAP.get_or_init(|| {
        BLOCKS
            .iter()
            .enumerate()
            .map(|(i, b)| (b.name, i))
            .collect()
    })
}

/// Block by id.
pub fn by_name(name: &str) -> Option<&'static BlockInfo> {
    let map = by_name_map();
    map.get(name)
        .or_else(|| map.get(format!("minecraft:{name}").as_str()))
        .map(|&i| &BLOCKS[i])
}

/// Default state id of a block.
pub fn default_state(name: &str) -> Option<u32> {
    by_name(name).map(|b| b.default_state)
}

/// Block owning a global state id.
pub fn block_of_state(state: u32) -> Option<&'static BlockInfo> {
    let i = BLOCKS.partition_point(|b| b.first_state <= state);
    BLOCKS
        .get(i.checked_sub(1)?)
        .filter(|b| state < b.first_state + b.state_count)
}

/// Movement values shared by all states of a block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlockMovement {
    /// Ground friction.
    pub friction: f32,
    /// Speed multiplier for entities on or in the block.
    pub speed_factor: f32,
    /// Jump multiplier for entities on or in the block.
    pub jump_factor: f32,
    /// Bounce restitution.
    pub bounce: f32,
}

/// Physics tables generated from the extractor.
mod physics {
    include!(concat!(env!("OUT_DIR"), "/block_physics.rs"));
}

/// Fluid held by a block state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fluid {
    /// No fluid.
    None,
    /// Water or flowing water.
    Water,
    /// Lava or flowing lava.
    Lava,
}

const SOLID: u8 = 1;
const SOLID_RENDER: u8 = 2;
const REPLACEABLE: u8 = 4;
const AIR: u8 = 8;
const LARGE_COLLISION: u8 = 16;
const WALKS_THROUGH: u8 = 32;
const SWIMS_THROUGH: u8 = 64;

fn flags(state: u32) -> u8 {
    physics::STATE_FLAGS
        .get(state as usize)
        .copied()
        .unwrap_or(0)
}

/// Collision boxes of a state in block space.
pub fn collision_boxes(state: u32) -> &'static [[f64; 6]] {
    physics::STATE_SHAPE
        .get(state as usize)
        .map_or(&[], |&i| physics::SHAPES[i as usize])
}

/// True if the state counts as solid in the legacy sense.
pub fn is_solid(state: u32) -> bool {
    flags(state) & SOLID != 0
}

/// True when walking mobs find ways through the state.
pub fn walks_through(state: u32) -> bool {
    flags(state) & WALKS_THROUGH != 0
}

/// True when swimming mobs find ways through the state.
pub fn swims_through(state: u32) -> bool {
    flags(state) & SWIMS_THROUGH != 0
}

/// True when the collision shape fills one face completely. Faces count down, up, north, south, west and east.
pub fn face_full(state: u32, face: u8) -> bool {
    let boxes = collision_boxes(state);
    let (depth, across, along) = match face {
        0 | 1 => (1, 0, 2),
        2 | 3 => (2, 0, 1),
        _ => (0, 2, 1),
    };
    let far = face % 2 == 1;
    (0..256).all(|i| {
        let (u, v) = (
            (f64::from(i % 16) + 0.5) / 16.0,
            (f64::from(i / 16) + 0.5) / 16.0,
        );
        boxes.iter().any(|b| {
            let touches = if far {
                b[depth + 3] >= 1.0
            } else {
                b[depth] <= 0.0
            };
            touches
                && (b[across]..=b[across + 3]).contains(&u)
                && (b[along]..=b[along + 3]).contains(&v)
        })
    })
}

/// True if the state renders as a full opaque cube.
pub fn is_solid_render(state: u32) -> bool {
    flags(state) & SOLID_RENDER != 0
}

/// True if placing a block may replace this state.
pub fn is_replaceable(state: u32) -> bool {
    flags(state) & REPLACEABLE != 0
}

/// True for air states.
pub fn is_air_state(state: u32) -> bool {
    flags(state) & AIR != 0
}

/// True if the collision shape reaches outside its block.
pub fn has_large_collision(state: u32) -> bool {
    flags(state) & LARGE_COLLISION != 0
}

/// Light emitted by a state.
pub fn light_emission(state: u32) -> u8 {
    physics::STATE_LIGHT
        .get(state as usize)
        .copied()
        .unwrap_or(0)
}

/// Fluid held by a state.
pub fn fluid(state: u32) -> Fluid {
    match physics::STATE_FLUID.get(state as usize) {
        Some(1) => Fluid::Water,
        Some(2) => Fluid::Lava,
        _ => Fluid::None,
    }
}

/// Fluid height of the state alone.
pub fn fluid_own_height(state: u32) -> f32 {
    let amount = physics::STATE_FLUID_AMOUNT
        .get(state as usize)
        .copied()
        .unwrap_or(0);
    amount as f32 / 9.0
}

/// A fluid state property as a number.
pub fn fluid_property(state: u32, name: &str) -> Option<i32> {
    if fluid(state) == Fluid::None {
        return None;
    }
    match name {
        "source" => {
            let block = block_of_state(state)?;
            let liquid = matches!(block.name, "minecraft:water" | "minecraft:lava");
            Some(i32::from(!liquid || state == block.first_state))
        }
        "level" => Some((fluid_own_height(state) * 9.0).round() as i32),
        _ => None,
    }
}

/// Parses a value of a fluid state property.
pub fn parse_fluid_property(name: &str, value: &str) -> Option<i32> {
    match (name, value) {
        ("source", "true") => Some(1),
        ("source", "false") => Some(0),
        ("level", v) => v.parse().ok().filter(|n| (1..=8).contains(n)),
        _ => None,
    }
}

/// Movement values of the block owning a state.
pub fn movement(state: u32) -> BlockMovement {
    let i = BLOCKS.partition_point(|b| b.first_state <= state);
    i.checked_sub(1)
        .and_then(|i| physics::BLOCK_MOVEMENT.get(i))
        .copied()
        .unwrap_or(BlockMovement {
            friction: 0.6,
            speed_factor: 1.0,
            jump_factor: 1.0,
            bounce: 0.0,
        })
}
