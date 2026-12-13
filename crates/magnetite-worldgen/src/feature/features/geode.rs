// The amethyst geode feature.

use super::{Feature, Pos, Region};
use crate::feature::behavior;
use crate::feature::block_states::{self, ids};
use crate::feature::pos::{DIRS, between_closed};
use crate::feature::provider::{IntProvider, StateProvider, block_set, jbool, jf, jint};
use crate::noise::{Noise, create_parity};
use crate::random::{LegacyRandomSource, Random, RandomSource, WorldgenRandom};
use serde_json::Value;
use std::sync::Arc;

type Rng = WorldgenRandom;

struct Geode {
    filling: StateProvider,
    inner: StateProvider,
    alternate: StateProvider,
    middle: StateProvider,
    outer: StateProvider,
    inner_placements: Vec<u32>,
    cannot_replace: Arc<Vec<bool>>,
    invalid: Arc<Vec<bool>>,
    layers: [f64; 4],
    crack_chance: f64,
    crack_size: f64,
    crack_offset: i32,
    potential: f64,
    alt_chance: f64,
    require_alt: bool,
    wall: IntProvider,
    points: IntProvider,
    point_offset: IntProvider,
    min_gen: i32,
    max_gen: i32,
    noise_mult: f64,
    invalid_threshold: i32,
}

/// Parses the geode feature.
pub fn parse_geode(v: &Value) -> Arc<dyn Feature> {
    let b = &v["blocks"];
    let layers = &v["layers"];
    let crack = &v["crack"];
    let uni = |k: &str, a: i32, z: i32| -> IntProvider {
        v.get(k)
            .map(IntProvider::parse)
            .unwrap_or(IntProvider::Uniform(a, z))
    };
    Arc::new(Geode {
        filling: StateProvider::parse(&b["filling_provider"]),
        inner: StateProvider::parse(&b["inner_layer_provider"]),
        alternate: StateProvider::parse(&b["alternate_inner_layer_provider"]),
        middle: StateProvider::parse(&b["middle_layer_provider"]),
        outer: StateProvider::parse(&b["outer_layer_provider"]),
        inner_placements: b["inner_placements"]
            .as_array()
            .map(|a| a.iter().map(block_states::state_from_json).collect())
            .unwrap_or_default(),
        cannot_replace: block_set(&b["cannot_replace"]),
        invalid: block_set(&b["invalid_blocks"]),
        layers: [
            jf(layers, "filling", 1.7),
            jf(layers, "inner_layer", 2.2),
            jf(layers, "middle_layer", 3.2),
            jf(layers, "outer_layer", 4.2),
        ],
        crack_chance: jf(crack, "generate_crack_chance", 1.0),
        crack_size: jf(crack, "base_crack_size", 2.0),
        crack_offset: jint(crack, "crack_point_offset", 2),
        potential: jf(v, "use_potential_placements_chance", 0.35),
        alt_chance: jf(v, "use_alternate_layer0_chance", 0.0),
        require_alt: jbool(v, "placements_require_layer0_alternate", true),
        wall: uni("outer_wall_distance", 4, 5),
        points: uni("distribution_points", 3, 4),
        point_offset: uni("point_offset", 1, 2),
        min_gen: jint(v, "min_gen_offset", -16),
        max_gen: jint(v, "max_gen_offset", 16),
        noise_mult: jf(v, "noise_multiplier", 0.05),
        invalid_threshold: jint(v, "invalid_blocks_threshold", 0),
    })
}

fn inv_sqrt(x: f64) -> f64 {
    1.0 / x.sqrt()
}

fn dist_sqr(a: Pos, b: Pos) -> f64 {
    let (dx, dy, dz) = ((a.x - b.x) as f64, (a.y - b.y) as f64, (a.z - b.z) as f64);
    dx * dx + dy * dy + dz * dz
}

impl Feature for Geode {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        let mut points: Vec<(Pos, i32)> = Vec::new();
        let num_points = self.points.sample(rng);
        let params = create_parity(-4, &[1.0]);
        let mut nr = WorldgenRandom::new(Random::Legacy(LegacyRandomSource::new(r.seed)));
        let noise = params.create(&mut nr);
        let mut crack_points: Vec<Pos> = Vec::new();
        let crack_adjust = num_points as f64 / self.wall.max() as f64;
        let inner_air = 1.0 / self.layers[0].sqrt();
        let innermost = 1.0 / (self.layers[1] + crack_adjust).sqrt();
        let inner_crust = 1.0 / (self.layers[2] + crack_adjust).sqrt();
        let outer_crust = 1.0 / (self.layers[3] + crack_adjust).sqrt();
        let extra = if num_points > 3 { crack_adjust } else { 0.0 };
        let crack_size = 1.0 / (self.crack_size + rng.next_double() / 2.0 + extra).sqrt();
        let should_crack = (rng.next_float() as f64) < self.crack_chance;
        let mut invalid_points = 0;
        for _ in 0..num_points {
            let x = self.wall.sample(rng);
            let y = self.wall.sample(rng);
            let z = self.wall.sample(rng);
            let pos = o.off(x, y, z);
            let s = r.get(pos);
            if block_states::is_air(s) || self.invalid[s as usize] {
                invalid_points += 1;
                if invalid_points > self.invalid_threshold {
                    return false;
                }
            }
            points.push((pos, self.point_offset.sample(rng)));
        }
        if should_crack {
            let idx = rng.next_int_bound(4);
            let co = num_points * 2 + 1;
            let (cx, cz) = match idx {
                0 => (co, 0),
                1 => (0, co),
                2 => (co, co),
                _ => (0, 0),
            };
            crack_points.push(o.off(cx, 7, cz));
            crack_points.push(o.off(cx, 5, cz));
            crack_points.push(o.off(cx, 1, cz));
        }
        let mut potential: Vec<Pos> = Vec::new();
        let can_replace = |s: u32| !self.cannot_replace[s as usize];
        let safe_set = |r: &mut Region, q: Pos, s: u32| {
            if can_replace(r.get(q)) {
                r.set(q, s);
            }
        };
        let lo = self.min_gen;
        let hi = self.max_gen;
        for inside in between_closed(o.off(lo, lo, lo), o.off(hi, hi, hi)) {
            let noise_offset = noise.get(inside.x as f64, inside.y as f64, inside.z as f64) as f64
                * self.noise_mult;
            let mut dist_shell = 0.0;
            for (pt, off) in &points {
                dist_shell += inv_sqrt(dist_sqr(inside, *pt) + *off as f64) + noise_offset;
            }
            if dist_shell < outer_crust {
                continue;
            }
            if dist_shell >= inner_air {
                let s = self.filling.state(r, rng, inside);
                safe_set(r, inside, s);
            } else {
                let mut dist_crack = 0.0;
                for pt in &crack_points {
                    dist_crack +=
                        inv_sqrt(dist_sqr(inside, *pt) + self.crack_offset as f64) + noise_offset;
                }
                if should_crack && dist_crack >= crack_size {
                    safe_set(r, inside, ids().air.def);
                    for d in DIRS {
                        r.schedule_fluid(inside.rel(d));
                    }
                } else if dist_shell >= innermost {
                    let use_alt = (rng.next_float() as f64) < self.alt_chance;
                    let s = if use_alt {
                        self.alternate.state(r, rng, inside)
                    } else {
                        self.inner.state(r, rng, inside)
                    };
                    safe_set(r, inside, s);
                    if (!self.require_alt || use_alt) && (rng.next_float() as f64) < self.potential
                    {
                        potential.push(inside);
                    }
                } else if dist_shell >= inner_crust {
                    let s = self.middle.state(r, rng, inside);
                    safe_set(r, inside, s);
                } else if dist_shell >= outer_crust {
                    let s = self.outer.state(r, rng, inside);
                    safe_set(r, inside, s);
                }
            }
        }
        for crystal in potential {
            let mut state = self.inner_placements
                [rng.next_int_bound(self.inner_placements.len() as i32) as usize];
            for d in DIRS {
                if block_states::has_prop(state, "facing") {
                    state = block_states::with(state, "facing", d.name());
                }
                let pp = crystal.rel(d);
                let ps = r.get(pp);
                if block_states::has_prop(state, "waterlogged") {
                    state = block_states::with_bool(
                        state,
                        "waterlogged",
                        behavior::fluid_is_source(ps),
                    );
                }
                if block_states::is_air(ps)
                    || (ids().water.is(ps) && block_states::int_prop(ps, "level") == Some(0))
                {
                    safe_set(r, pp, state);
                    break;
                }
            }
        }
        true
    }
}
