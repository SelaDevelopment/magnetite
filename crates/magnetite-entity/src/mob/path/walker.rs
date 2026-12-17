// What a search has to know about the mob it runs for.

use super::kind::{ALL, Costs, PathKind};
use crate::entity::{Entity, Level};
use crate::math::{Aabb, Rng, Vec3, mth};
use crate::physics::Shaper;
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

/// How a mob gets around.
pub(crate) fn style_of<P>(e: &Entity<P>) -> PathStyle {
    entity_facts::of(e.kind.id).path_style
}

/// Costs of a mob right now. A mob on a strider shares the costs of the strider.
pub(crate) fn costs<P>(e: &Entity<P>, level: &impl Level) -> Costs {
    let strider = || {
        let kind = e.vehicle.and_then(|v| level.kind_of(v))?;
        (crate::entity::kind_name(kind) == "minecraft:strider").then_some(kind)
    };
    let mut costs = entity_facts::of(strider().unwrap_or(e.kind.id)).path_costs;
    if let Some(m) = e.mob() {
        for (kind, cost) in &m.nav.costs {
            costs[*kind as usize] = *cost;
        }
    }
    costs
}

impl Walker {
    pub fn of<P>(e: &Entity<P>, level: &impl Level) -> Self {
        let facts = entity_facts::of(e.kind.id);
        let size = e.size();
        let wide = (size.width + 1.0).floor() as i32;
        let m = e.mob();
        let nav = m.map(|m| &m.nav);
        let step = m.map_or(0.0, |m| m.step_height());
        let mut costs = costs(e, level);
        // A sniffer that burns or swims looks for ways through water.
        if e.kind.name == "minecraft:sniffer"
            && (e.in_water || m.is_some_and(|m| m.x.fire_ticks > 0))
        {
            costs[PathKind::Water as usize] = 0.0;
        }
        Self {
            name: e.kind.name,
            style: style_of(e),
            pos: e.pos,
            block: [e.pos.x, e.pos.y, e.pos.z].map(mth::floor),
            bbox: e.bbox(),
            width: size.width,
            height: size.height,
            size: [wide, (size.height + 1.0).floor() as i32, wide],
            on_ground: e.on_ground,
            in_water: e.in_water,
            costs,
            floats: nav.is_some_and(|n| n.floats),
            opens_doors: nav.is_some_and(|n| n.opens_doors),
            passes_doors: nav.is_none_or(|n| n.passes_doors),
            over_fences: facts.over_fences,
            lava_walker: e.kind.name == "minecraft:strider",
            step,
            fall: dares(e, level),
            min_y: magnetite_data::dims::y_range(e.dim).0,
            sea: level.sea_level(),
            home: e.creaking_home(),
            shaper: e.shaper(),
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

// How many blocks a mob falls on purpose. One with a target risks some health.
fn dares<P>(e: &Entity<P>, level: &impl Level) -> i32 {
    const SAFE: i32 = 3;
    let Some(m) = e.mob().filter(|m| m.x.target.is_some()) else {
        return SAFE;
    };
    if e.kind.name == "minecraft:creeper" {
        return (m.health - 1.0 + SAFE as f32).floor() as i32;
    }
    let spare = (m.health - m.max_health * 0.33) as i32;
    (spare - (3 - i32::from(level.difficulty())) * 4).max(0) + SAFE
}
