// The chunk a new world puts its spawn near.

use crate::biome::climate::{Parameter, quantize_coord};
use crate::density::{SamplerContext, SamplerRef};
use crate::state::RandomState;
use magnetite_world::ChunkPos;

const REACH: f32 = 2048.0;
const FULL_TURN: f64 = std::f64::consts::TAU;

/// Climate a world likes to have at its spawn.
pub type Target = Vec<(String, [f32; 2])>;

struct Finder {
    targets: Vec<Vec<(SamplerRef, Parameter)>>,
    ctx: SamplerContext,
    best: ([i32; 2], i64),
}

impl Finder {
    // Lower is better. Climate counts far more than the distance.
    fn fitness(&mut self, x: i32, z: i32) -> i64 {
        let (qx, qz) = (x >> 2 << 2, z >> 2 << 2);
        let ctx = &mut self.ctx;
        let climate = self
            .targets
            .iter()
            .map(|t| {
                t.iter()
                    .map(|(s, p)| {
                        let off = p.distance(quantize_coord(s.sample_value(ctx, qx, 0, qz)));
                        off * off
                    })
                    .sum::<i64>()
            })
            .min()
            .unwrap_or(i64::MAX);
        let far = i64::from(x) * i64::from(x) + i64::from(z) * i64::from(z);
        climate
            .wrapping_mul((REACH as i64) * (REACH as i64))
            .wrapping_add(far)
    }

    fn rings(&mut self, reach: f32, step: f32) {
        let [cx, cz] = self.best.0;
        let (mut angle, mut radius) = (0.0f32, step);
        while radius <= reach {
            let (sin, cos) = f64::from(angle).sin_cos();
            let at = [
                cx + (sin * f64::from(radius)) as i32,
                cz + (cos * f64::from(radius)) as i32,
            ];
            let fit = self.fitness(at[0], at[1]);
            if fit < self.best.1 {
                self.best = (at, fit);
            }
            angle += step / radius;
            if f64::from(angle) > FULL_TURN {
                angle = 0.0;
                radius += step;
            }
        }
    }
}

/// The chunk with the best spawn climate. Worlds without a target use the first chunk.
pub fn origin(state: &RandomState) -> ChunkPos {
    let wanted = &state.settings().spawn_target;
    let targets: Result<Vec<_>, String> = wanted
        .iter()
        .map(|t| {
            t.iter()
                .map(|(name, [min, max])| {
                    Ok((state.sampler_for(name)?, Parameter::span(*min, *max)))
                })
                .collect::<Result<Vec<_>, String>>()
        })
        .collect();
    let targets = targets.unwrap_or_default();
    if targets.is_empty() {
        return ChunkPos::new(0, 0);
    }
    let mut finder = Finder {
        targets,
        ctx: SamplerContext::with_caches(),
        best: ([0, 0], 0),
    };
    finder.best.1 = finder.fitness(0, 0);
    finder.rings(REACH, 512.0);
    finder.rings(512.0, 32.0);
    let [x, z] = finder.best.0;
    ChunkPos::new(x >> 4, z >> 4)
}
