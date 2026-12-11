// Features that pick other placed features.

use super::{Feature, Pos, Region};
use crate::feature::block_states;
use crate::feature::placement::PlacedFeature;
use crate::feature::provider::{jf, jint};
use crate::feature::registry::parse_placed;
use crate::random::{RandomSource, WorldgenRandom};
use serde_json::Value;
use std::sync::Arc;

type Rng = WorldgenRandom;

struct RandomSelector {
    features: Vec<(Arc<PlacedFeature>, f32)>,
    default: Arc<PlacedFeature>,
}

impl Feature for RandomSelector {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        for (f, chance) in &self.features {
            if rng.next_float() < *chance {
                return f.place(r, rng, o, false);
            }
        }
        self.default.place(r, rng, o, false)
    }
}

/// Parses the random selector.
pub fn parse_random_selector(v: &Value) -> Arc<dyn Feature> {
    Arc::new(RandomSelector {
        features: v["features"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|e| (parse_placed(&e["feature"]), jf(e, "chance", 0.0) as f32))
                    .collect()
            })
            .unwrap_or_default(),
        default: parse_placed(&v["default"]),
    })
}

struct SimpleRandom {
    features: Vec<Arc<PlacedFeature>>,
}

impl Feature for SimpleRandom {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        let i = rng.next_int_bound(self.features.len() as i32) as usize;
        self.features[i].place(r, rng, o, false)
    }
}

fn placed_list(v: &Value) -> Vec<Arc<PlacedFeature>> {
    match v {
        Value::Array(a) => a.iter().map(parse_placed).collect(),
        Value::Null => Vec::new(),
        other => vec![parse_placed(other)],
    }
}

/// Parses the simple random selector.
pub fn parse_simple_random(v: &Value) -> Arc<dyn Feature> {
    Arc::new(SimpleRandom {
        features: placed_list(&v["features"]),
    })
}

struct WeightedRandom {
    features: Vec<(Arc<PlacedFeature>, i32)>,
}

impl Feature for WeightedRandom {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        if self.features.is_empty() {
            return false;
        }
        let w: Vec<i32> = self.features.iter().map(|e| e.1).collect();
        let i = block_states::pick_weighted(&w, rng);
        self.features[i].0.place(r, rng, o, false)
    }
}

/// Parses the weighted random selector.
pub fn parse_weighted(v: &Value) -> Arc<dyn Feature> {
    Arc::new(WeightedRandom {
        features: v["features"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|e| (parse_placed(&e["data"]), jint(e, "weight", 1)))
                    .collect()
            })
            .unwrap_or_default(),
    })
}

struct BooleanSelector {
    t: Arc<PlacedFeature>,
    f: Arc<PlacedFeature>,
}

impl Feature for BooleanSelector {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        if rng.next_bool() {
            self.t.place(r, rng, o, false)
        } else {
            self.f.place(r, rng, o, false)
        }
    }
}

/// Parses the boolean selector.
pub fn parse_boolean(v: &Value) -> Arc<dyn Feature> {
    Arc::new(BooleanSelector {
        t: parse_placed(&v["feature_true"]),
        f: parse_placed(&v["feature_false"]),
    })
}

struct Sequence {
    features: Vec<Arc<PlacedFeature>>,
}

impl Feature for Sequence {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        for f in &self.features {
            if !f.place(r, rng, o, false) {
                return false;
            }
        }
        true
    }
}

/// Parses the sequence feature.
pub fn parse_sequence(v: &Value) -> Arc<dyn Feature> {
    Arc::new(Sequence {
        features: placed_list(&v["features"]),
    })
}
