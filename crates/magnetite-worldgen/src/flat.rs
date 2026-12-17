// Superflat worlds with structures, lakes and features.

use crate::feature::block_states::has_fluid;
use crate::feature::{Pos, Region, biome_features};
use crate::grid::tag_states;
use crate::structure::defs::{Defs, norm};
use magnetite_data::blocks::is_air_state;
use std::collections::HashSet;
use std::sync::Arc;

/// Lowest y a superflat generator names.
pub const MIN_Y: i32 = 0;
/// Depth a superflat generator names.
pub const DEPTH: i32 = 384;
/// Sea level of every superflat world.
pub const SEA_LEVEL: i32 = -63;

// Decoration steps by number.
const LAKES: usize = 1;
const UNDERGROUND_STRUCTURES: usize = 3;
const SURFACE_STRUCTURES: usize = 4;

/// What a superflat world is made of.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FlatSettings {
    /// Block states from the bottom up.
    pub layers: Vec<u32>,
    /// Biome id of the settings.
    pub biome: u32,
    /// Structure sets that may generate. None allows every set.
    pub sets: Option<Vec<String>>,
    /// Adds lava lakes.
    pub lakes: bool,
    /// Adds the features of the biome.
    pub features: bool,
    /// Places structure rings by the world seed as noise worlds do.
    pub seeded_rings: bool,
}

impl FlatSettings {
    // Every layer is air.
    fn is_void(&self) -> bool {
        self.layers.iter().all(|&s| is_air_state(s))
    }

    // The void biome keeps its platform.
    fn decorates(&self) -> bool {
        let void = magnetite_world::biome_id("minecraft:the_void");
        self.features && (self.biome == void || !self.is_void())
    }

    /// True when nothing but the layers can generate.
    pub fn only_layers(&self, structures: bool) -> bool {
        if self.lakes || self.decorates() {
            return false;
        }
        let name = magnetite_data::biomes::name_of(self.biome).map(norm);
        let defs = Defs::get;
        !structures
            || self.sets.as_ref().is_some_and(Vec::is_empty)
            || !defs().sets.iter().any(|set| {
                let fits = |i: usize| {
                    let biomes = &defs().structures[i].biomes;
                    name.as_ref().is_some_and(|n| biomes.contains(n))
                };
                self.allows(&set.id) && set.structures.iter().any(|s| fits(s.0))
            })
    }

    fn allows(&self, set: &str) -> bool {
        let sets = self.sets.as_ref();
        sets.is_none_or(|all| all.iter().any(|s| norm(s) == norm(set)))
    }

    // The features of the biome as the world changes them.
    fn steps(&self) -> Vec<Vec<String>> {
        let mut out: Vec<Vec<String>> = Vec::new();
        let mut add = |step: usize, name: &str| {
            if out.len() <= step {
                out.resize(step + 1, Vec::new());
            }
            out[step].push(name.to_owned());
        };
        if self.lakes {
            add(LAKES, "lake_lava_underground");
            add(LAKES, "lake_lava_surface");
        }
        let all = biome_features().get(self.biome as usize);
        for (step, names) in all.into_iter().flat_map(|b| b.steps.iter().enumerate()) {
            let structures = [UNDERGROUND_STRUCTURES, SURFACE_STRUCTURES].contains(&step);
            if !self.decorates() || structures || (self.lakes && step == LAKES) {
                continue;
            }
            for name in names {
                add(step, name);
            }
        }
        out
    }
}

/// Features of one biome that replace the ones of the data pack.
#[derive(Debug, Default)]
pub struct OwnFeatures {
    /// Biome id they belong to.
    pub biome: u32,
    /// Placed feature names by step.
    pub steps: Vec<Vec<String>>,
    names: HashSet<String>,
}

impl OwnFeatures {
    /// True when the biome lists a placed feature.
    pub fn has(&self, name: &str) -> bool {
        self.names.contains(name)
    }
}

/// The superflat parts of a world generator.
pub(crate) struct Flat {
    settings: FlatSettings,
    // Layers of the terrain stage with gaps for the late ones.
    terrain: Vec<u32>,
    // Layers that wait for the last decoration step.
    late: Vec<(i32, u32)>,
    features: Arc<OwnFeatures>,
}

impl Flat {
    pub fn new(settings: FlatSettings) -> Self {
        let motion = tag_states("blocks_motion_in_heightmap");
        let blocks = |s: u32| motion.get(s as usize).copied().unwrap_or(false) || has_fluid(s);
        let mut terrain = settings.layers.clone();
        let mut late = Vec::new();
        for (i, s) in terrain.iter_mut().enumerate() {
            if !is_air_state(*s) && !blocks(*s) {
                late.push((i as i32, std::mem::take(s)));
            }
        }
        let steps = settings.steps();
        let features = OwnFeatures {
            biome: settings.biome,
            names: steps.iter().flatten().cloned().collect(),
            steps,
        };
        Self {
            settings,
            terrain,
            late,
            features: Arc::new(features),
        }
    }

    /// Block states of the terrain stage from the bottom up.
    pub fn terrain(&self) -> &[u32] {
        &self.terrain
    }

    pub fn features(&self) -> &Arc<OwnFeatures> {
        &self.features
    }

    /// True when a structure set may generate.
    pub fn allows(&self, set: &str) -> bool {
        self.settings.allows(set)
    }

    pub fn seeded_rings(&self) -> bool {
        self.settings.seeded_rings
    }

    /// Fills the late layers of the center chunk where it is still empty.
    pub fn fill_late(&self, region: &mut Region) {
        let (x0, z0) = (region.cx * 16, region.cz * 16);
        for &(i, state) in &self.late {
            for c in 0..256 {
                let p = Pos {
                    x: x0 + (c >> 4),
                    y: region.min_y + i,
                    z: z0 + (c & 15),
                };
                if region.in_height(p.y) && is_air_state(region.get(p)) {
                    region.set(p, state);
                }
            }
        }
    }
}
