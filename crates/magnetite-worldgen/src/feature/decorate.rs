// Biome decoration.

use super::placement::PlacedFeature;
use super::pos::p;
use super::region::Region;
use super::registry::{self, biome_features};
use crate::flat::OwnFeatures;
use crate::random::{Random, WorldgenRandom, XoroshiroRandomSource};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

/// Features of one generation step in sorted order.
pub struct StepData {
    /// Placed features in order.
    pub features: Vec<Arc<PlacedFeature>>,
    /// Index of a placed feature name in the list.
    pub index: HashMap<String, usize>,
}

/// Sorted features of all generation steps for one biome source.
pub struct FeatureOrder {
    /// One entry per step.
    pub steps: Vec<StepData>,
    own: Option<Arc<OwnFeatures>>,
}

// Feature names of a biome by step.
fn steps_of(own: Option<&Arc<OwnFeatures>>, biome: u32) -> &[Vec<String>] {
    match own {
        Some(own) if own.biome == biome => &own.steps,
        _ => &biome_features()[biome as usize].steps,
    }
}

type Key = (usize, usize);

fn dfs(
    edges: &BTreeMap<Key, BTreeSet<Key>>,
    discovered: &mut BTreeSet<Key>,
    visiting: &mut BTreeSet<Key>,
    out: &mut Vec<Key>,
    current: Key,
) -> bool {
    if discovered.contains(&current) {
        return false;
    }
    if visiting.contains(&current) {
        return true;
    }
    visiting.insert(current);
    if let Some(next) = edges.get(&current) {
        for n in next {
            if dfs(edges, discovered, visiting, out, *n) {
                return true;
            }
        }
    }
    visiting.remove(&current);
    discovered.insert(current);
    out.push(current);
    false
}

impl FeatureOrder {
    /// Sorts the features of the biomes.
    pub fn build(biomes: &[u32]) -> Result<FeatureOrder, String> {
        Self::build_with(biomes, None)
    }

    /// Sorts the features of the biomes of which one may have its own.
    pub fn build_with(
        biomes: &[u32],
        own: Option<Arc<OwnFeatures>>,
    ) -> Result<FeatureOrder, String> {
        let mut index_of: HashMap<String, usize> = HashMap::new();
        let mut names: Vec<String> = Vec::new();
        let mut edges: BTreeMap<Key, BTreeSet<Key>> = BTreeMap::new();
        let mut max_step = 0;
        for &b in biomes {
            let steps = steps_of(own.as_ref(), b);
            max_step = max_step.max(steps.len());
            let mut list: Vec<Key> = Vec::new();
            for (i, step) in steps.iter().enumerate() {
                for n in step {
                    let idx = *index_of.entry(n.clone()).or_insert_with(|| {
                        names.push(n.clone());
                        names.len() - 1
                    });
                    list.push((i, idx));
                }
            }
            for i in 0..list.len() {
                let set = edges.entry(list[i]).or_default();
                if i + 1 < list.len() {
                    set.insert(list[i + 1]);
                }
            }
        }
        let mut discovered = BTreeSet::new();
        let mut visiting = BTreeSet::new();
        let mut sorted: Vec<Key> = Vec::new();
        let keys: Vec<Key> = edges.keys().copied().collect();
        for k in keys {
            if !discovered.contains(&k)
                && dfs(&edges, &mut discovered, &mut visiting, &mut sorted, k)
            {
                return Err("feature order cycle found".to_owned());
            }
        }
        sorted.reverse();
        let mut steps = Vec::new();
        for s in 0..max_step {
            let mut features = Vec::new();
            let mut index = HashMap::new();
            for (st, idx) in &sorted {
                if *st == s {
                    let name = &names[*idx];
                    index.insert(name.clone(), features.len());
                    features.push(registry::placed(name));
                }
            }
            steps.push(StepData { features, index });
        }
        Ok(FeatureOrder { steps, own })
    }
}

/// Structure placement hook called before the features of each step.
pub trait StepHook {
    /// Places structures of a step into the region.
    fn structures(
        &mut self,
        region: &mut Region,
        step: usize,
        rng: &mut WorldgenRandom,
        decoration_seed: i64,
    );
}

/// A hook that places nothing.
pub struct NoStructures;

impl StepHook for NoStructures {
    fn structures(&mut self, _r: &mut Region, _s: usize, _rng: &mut WorldgenRandom, _d: i64) {}
}

/// Number of vanilla decoration steps.
pub const STEP_COUNT: usize = 11;

/// Applies the biome decoration of the center chunk of a region.
pub fn apply(region: &mut Region, order: &FeatureOrder, seed: i64, hook: &mut dyn StepHook) {
    let (cx, cz) = (region.cx, region.cz);
    let mut rng = WorldgenRandom::new(Random::Xoroshiro(XoroshiroRandomSource::new(0)));
    let origin = p(cx * 16, region.min_y, cz * 16);
    let decoration_seed = rng.set_decoration_seed(seed, origin.x, origin.z);
    let possible = region.biome_ids();
    let step_count = STEP_COUNT.max(order.steps.len());
    for step in 0..step_count {
        hook.structures(region, step, &mut rng, decoration_seed);
        if step >= order.steps.len() {
            continue;
        }
        let data = &order.steps[step];
        let mut wanted: BTreeSet<usize> = BTreeSet::new();
        for &b in &possible {
            let steps = steps_of(order.own.as_ref(), b);
            if step < steps.len() {
                for n in &steps[step] {
                    if let Some(i) = data.index.get(n) {
                        wanted.insert(*i);
                    }
                }
            }
        }
        for idx in wanted {
            let feature = &data.features[idx];
            rng.set_feature_seed(decoration_seed, idx as i32, step as i32);
            feature.place(region, &mut rng, origin, true);
        }
    }
}
