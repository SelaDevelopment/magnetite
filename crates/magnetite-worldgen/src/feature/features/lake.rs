// The lake feature.

use super::{Feature, Pos, Region};
use crate::biome::BiomeTable;
use crate::feature::behavior;
use crate::feature::block_states::{self, ids};
use crate::feature::provider::{Pred, StateProvider};
use crate::random::{RandomSource, WorldgenRandom};
use crate::shape::GenTick;
use serde_json::Value;
use std::sync::Arc;

type Rng = WorldgenRandom;

struct Lake {
    fluid: StateProvider,
    barrier: StateProvider,
    can_place: Pred,
    can_replace_air: Pred,
    can_replace_barrier: Pred,
}

/// Parses the lake feature.
pub fn parse_lake(v: &Value) -> Arc<dyn Feature> {
    Arc::new(Lake {
        fluid: StateProvider::parse(&v["fluid"]),
        barrier: StateProvider::parse(&v["barrier"]),
        can_place: Pred::parse(&v["can_place_feature"]),
        can_replace_air: Pred::parse(&v["can_replace_with_air_or_fluid"]),
        can_replace_barrier: Pred::parse(&v["can_replace_with_barrier"]),
    })
}

fn gi(x: i32, z: i32, y: i32) -> usize {
    ((x * 16 + z) * 8 + y) as usize
}

fn edge(grid: &[bool], xx: i32, zz: i32, yy: i32) -> bool {
    !grid[gi(xx, zz, yy)]
        && ((xx < 15 && grid[gi(xx + 1, zz, yy)])
            || (xx > 0 && grid[gi(xx - 1, zz, yy)])
            || (zz < 15 && grid[gi(xx, zz + 1, yy)])
            || (zz > 0 && grid[gi(xx, zz - 1, yy)])
            || (yy < 7 && grid[gi(xx, zz, yy + 1)])
            || (yy > 0 && grid[gi(xx, zz, yy - 1)]))
}

impl Feature for Lake {
    fn place(&self, r: &mut Region, rng: &mut Rng, origin: Pos) -> bool {
        if origin.y <= r.min_y + 4 {
            return false;
        }
        let origin = origin.off(-8, -4, -8);
        let mut grid = vec![false; 2048];
        let spots = rng.next_int_bound(4) + 4;
        for _ in 0..spots {
            let xr = rng.next_double() * 6.0 + 3.0;
            let yr = rng.next_double() * 4.0 + 2.0;
            let zr = rng.next_double() * 6.0 + 3.0;
            let xp = rng.next_double() * (16.0 - xr - 2.0) + 1.0 + xr / 2.0;
            let yp = rng.next_double() * (8.0 - yr - 4.0) + 2.0 + yr / 2.0;
            let zp = rng.next_double() * (16.0 - zr - 2.0) + 1.0 + zr / 2.0;
            for xx in 1..15 {
                for zz in 1..15 {
                    for yy in 1..7 {
                        let xd = (xx as f64 - xp) / (xr / 2.0);
                        let yd = (yy as f64 - yp) / (yr / 2.0);
                        let zd = (zz as f64 - zp) / (zr / 2.0);
                        if xd * xd + yd * yd + zd * zd < 1.0 {
                            grid[gi(xx, zz, yy)] = true;
                        }
                    }
                }
            }
        }
        let fluid = self.fluid.state(r, rng, origin);
        for xx in 0..16 {
            for zz in 0..16 {
                for yy in 0..8 {
                    if edge(&grid, xx, zz, yy) {
                        let op = origin.off(xx, yy, zz);
                        let s = r.get(op);
                        if yy >= 4 && behavior::is_liquid(s) {
                            return false;
                        }
                        if yy < 4 && !magnetite_data::blocks::is_solid(s) && s != fluid {
                            return false;
                        }
                        if !self.can_place.test(r, op) {
                            return false;
                        }
                    }
                }
            }
        }
        let air = ids().cave_air.def;
        for xx in 0..16 {
            for zz in 0..16 {
                for yy in 0..8 {
                    if grid[gi(xx, zz, yy)] {
                        let pp = origin.off(xx, yy, zz);
                        if self.can_replace_air.test(r, pp) {
                            r.set(pp, if yy >= 4 { air } else { fluid });
                            if yy >= 4 {
                                r.schedule(GenTick::block([pp.x, pp.y, pp.z], air));
                                r.mark_above(pp);
                            }
                        }
                    }
                }
            }
        }
        let barrier = self.barrier.state(r, rng, origin);
        if !block_states::is_air(barrier) {
            for xx in 0..16 {
                for zz in 0..16 {
                    for yy in 0..8 {
                        if edge(&grid, xx, zz, yy) && (yy < 4 || rng.next_int_bound(2) != 0) {
                            let op = origin.off(xx, yy, zz);
                            let s = r.get(op);
                            if magnetite_data::blocks::is_solid(s)
                                && self.can_replace_barrier.test(r, op)
                            {
                                r.set(op, barrier);
                                r.mark_above(op);
                            }
                        }
                    }
                }
            }
        }
        if block_states::is_water_fluid(fluid) {
            let table = BiomeTable::get();
            for xx in 0..16 {
                for zz in 0..16 {
                    let op = origin.off(xx, 4, zz);
                    let biome = table.info(r.biome_at(op.x, op.y, op.z));
                    if freeze_ok(r, biome, op) && self.can_replace_air.test(r, op) {
                        r.set(op, ids().ice.def);
                    }
                }
            }
        }
        true
    }
}

// shouldFreeze without the neighbour check.
fn freeze_ok(r: &Region, biome: &crate::biome::BiomeInfo, pos: Pos) -> bool {
    if biome.warm_enough_to_rain(pos.x, pos.y, pos.z, r.sea_level) {
        return false;
    }
    if r.in_height(pos.y) {
        let s = r.get(pos);
        if ids().water.is(s) && behavior::fluid_is_source(s) {
            return true;
        }
    }
    false
}
