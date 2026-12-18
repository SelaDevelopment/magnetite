// What a search has to know about the mob it runs for.

use super::kind::{ALL, Costs, PathKind};
use crate::Size;
use crate::entity::{Entity, Level};
use crate::math::{Aabb, Rng, Vec3, mth};
use crate::physics::Shaper;
use magnetite_data::entities::EntityTypeInfo;
use magnetite_data::entity_facts::{self, PathStyle};

/// A mob that looks for a way.
#[derive(Debug, Clone)]
pub(crate) struct Walker {
    pub name: &'static str,
    pub style: PathStyle,
    pub pos: Vec3,
    pub block: [i32; 3],
    pub bbox: Aabb,
    pub width: f32,
    pub height: f32,
    /// Blocks it fills along each axis.
    pub size: [i32; 3],
    pub on_ground: bool,
    pub in_water: bool,
    pub costs: Costs,
    /// It stays at the surface of water.
    pub floats: bool,
    pub opens_doors: bool,
    pub passes_doors: bool,
    pub over_fences: bool,
    /// It stands on lava.
    pub lava_walker: bool,
    pub step: f32,
    /// Blocks it dares to fall.
    pub fall: i32,
    pub min_y: i32,
    pub sea: i32,
    /// The heart of a creaking.
    pub home: Option<[i32; 3]>,
    pub shaper: Shaper,
    pub rng: Rng,
}

/// The body a way has to fit. Mobs that lead a mount plan with the one of the mount.
#[derive(Debug, Clone)]
pub(crate) struct Frame {
    pub id: i32,
    pub kind: &'static EntityTypeInfo,
    pub pos: Vec3,
    pub range: f32,
    size: Size,
    bbox: Aabb,
    on_ground: bool,
    in_water: bool,
    step: f32,
    floats: bool,
    opens_doors: bool,
    passes_doors: bool,
    costs: Vec<(PathKind, f32)>,
    shaper: Shaper,
}

impl Frame {
    /// The body of an entity itself.
    pub fn own<P>(e: &Entity<P>) -> Self {
        let m = e.mob();
        let nav = m.map(|m| &m.nav);
        Self {
            id: e.id,
            kind: e.kind,
            pos: e.pos,
            range: m.map_or(0.0, |m| m.follow_range) as f32,
            size: e.size(),
            bbox: e.bbox(),
            on_ground: e.on_ground,
            in_water: e.in_water,
            step: m.map_or(0.0, |m| m.step_height()),
            floats: nav.is_some_and(|n| n.floats),
            opens_doors: nav.is_some_and(|n| n.opens_doors),
            passes_doors: nav.is_none_or(|n| n.passes_doors),
            costs: nav.map_or_else(Vec::new, |n| n.costs.clone()),
            shaper: e.shaper(),
        }
    }

    /// The body of a mob or of the mount it leads.
    pub fn of<P>(e: &Entity<P>) -> Self {
        e.led_frame().cloned().unwrap_or_else(|| Self::own(e))
    }
}

/// How a mob gets around.
pub(crate) fn style_of<P>(e: &Entity<P>) -> PathStyle {
    let kind = e.led_frame().map_or(e.kind, |f| f.kind);
    entity_facts::of(kind.id).path_style
}

/// Costs of a mob right now. A mob on a strider shares the costs of the strider.
pub(crate) fn costs<P>(e: &Entity<P>, level: &impl Level) -> Costs {
    let strider = || {
        let kind = e.vehicle.and_then(|v| level.kind_of(v))?;
        (crate::entity::kind_name(kind) == "minecraft:strider").then_some(kind)
    };
    let changed = e.mob().map_or(&[][..], |m| &m.nav.costs);
    own_costs(strider().unwrap_or(e.kind.id), changed)
}

// Costs of a type with some changed ones.
fn own_costs(kind: u32, changed: &[(PathKind, f32)]) -> Costs {
    let mut costs = entity_facts::of(kind).path_costs;
    for (kind, cost) in changed {
        costs[*kind as usize] = *cost;
    }
    costs
}

impl Walker {
    pub fn of<P>(e: &Entity<P>, level: &impl Level) -> Self {
        let leads = e.led_frame().is_some();
        let f = Frame::of(e);
        let facts = entity_facts::of(f.kind.id);
        let size = f.size;
        let wide = (size.width + 1.0).floor() as i32;
        let mut costs = if leads {
            own_costs(f.kind.id, &f.costs)
        } else {
            costs(e, level)
        };
        // A sniffer that burns or swims looks for ways through water.
        if e.kind.name == "minecraft:sniffer"
            && (e.in_water || e.mob().is_some_and(|m| m.x.fire_ticks > 0))
        {
            costs[PathKind::Water as usize] = 0.0;
        }
        Self {
            name: f.kind.name,
            style: facts.path_style,
            pos: f.pos,
            block: [f.pos.x, f.pos.y, f.pos.z].map(mth::floor),
            bbox: f.bbox,
            width: size.width,
            height: size.height,
            size: [wide, (size.height + 1.0).floor() as i32, wide],
            on_ground: f.on_ground,
            in_water: f.in_water,
            costs,
            floats: f.floats,
            opens_doors: f.opens_doors,
            passes_doors: f.passes_doors,
            over_fences: facts.over_fences,
            lava_walker: f.kind.name == "minecraft:strider",
            step: f.step,
            fall: if leads { SAFE } else { dares(e, level) },
            min_y: magnetite_data::dims::y_range(e.dim).0,
            sea: level.sea_level(),
            home: e.creaking_home(),
            shaper: f.shaper,
            rng: e.rng.clone(),
        }
    }

    /// The same mob on the ground at another place.
    pub fn at(mut self, pos: Vec3) -> Self {
        self.bbox = self.bbox.move_by(pos - self.pos);
        self.block = [pos.x, pos.y, pos.z].map(mth::floor);
        (self.pos, self.on_ground, self.in_water) = (pos, true, false);
        self
    }

    /// What entering a kind of block costs.
    pub fn cost(&self, kind: PathKind) -> f32 {
        self.costs[kind as usize]
    }

    /// The kind with the number of a bit.
    pub fn kinds(set: u32) -> impl Iterator<Item = PathKind> {
        ALL.into_iter().filter(move |k| set & 1 << *k as u32 != 0)
    }
}

// Blocks every mob dares to fall.
const SAFE: i32 = 3;

// How many blocks a mob falls on purpose. One with a target risks some health.
fn dares<P>(e: &Entity<P>, level: &impl Level) -> i32 {
    let Some(m) = e.mob().filter(|m| m.x.target.is_some()) else {
        return SAFE;
    };
    if e.kind.name == "minecraft:creeper" {
        return (m.health - 1.0 + SAFE as f32).floor() as i32;
    }
    let spare = (m.health - m.max_health * 0.33) as i32;
    (spare - (3 - i32::from(level.difficulty())) * 4).max(0) + SAFE
}
