// Bees, pollinating flowers and carrying nectar to a hive.

use crate::entity::{Effect, Entity, Level};
use crate::math::{Vec3, mth};
use magnetite_data::entity_data::bee;
use magnetite_protocol::types::MetaValue;
use std::collections::HashSet;
use std::sync::OnceLock;

const NECTAR: i8 = 8;

/// What a bee is doing.
#[derive(Debug, Clone, Default)]
pub struct BeeState {
    nectar: bool,
    flower: Option<[i32; 3]>,
    hive: Option<[i32; 3]>,
    timer: i32,
    work: i32,
}

impl BeeState {
    /// Whether the bee carries nectar.
    pub fn nectar(&self) -> bool {
        self.nectar
    }

    /// The hive and the flower the bee remembers.
    pub fn places(&self) -> (Option<[i32; 3]>, Option<[i32; 3]>) {
        (self.hive, self.flower)
    }

    /// State of a bee loaded from a save, with its nectar, hive and flower.
    pub fn saved(nectar: bool, hive: Option<[i32; 3]>, flower: Option<[i32; 3]>) -> Self {
        Self {
            nectar,
            hive,
            flower,
            ..Self::default()
        }
    }
}

fn flowers() -> &'static HashSet<i32> {
    static S: OnceLock<HashSet<i32>> = OnceLock::new();
    S.get_or_init(|| {
        magnetite_data::network::tags()
            .get("minecraft:block")
            .and_then(|t| t.get("minecraft:flowers"))
            .map(|v| v.iter().copied().collect())
            .unwrap_or_default()
    })
}

fn is_flower(state: u32) -> bool {
    magnetite_data::blocks::block_of_state(state)
        .and_then(|b| magnetite_data::registries::BLOCK.id(b.name))
        .is_some_and(|id| flowers().contains(&(id as i32)))
}

fn is_hive(state: u32) -> bool {
    magnetite_data::blocks::block_of_state(state)
        .is_some_and(|b| matches!(b.name, "minecraft:beehive" | "minecraft:bee_nest"))
}

// Nearest block in a box around a point that passes the test.
fn nearest(
    level: &impl Level,
    at: Vec3,
    radius: i32,
    test: impl Fn(u32) -> bool,
) -> Option<[i32; 3]> {
    let c = [mth::floor(at.x), mth::floor(at.y), mth::floor(at.z)];
    let mut best: Option<([i32; 3], i32)> = None;
    for dx in -radius..=radius {
        for dy in -radius / 2..=radius / 2 {
            for dz in -radius..=radius {
                let d = dx * dx + dy * dy + dz * dz;
                if best.is_some_and(|b| b.1 <= d) {
                    continue;
                }
                let p = [c[0] + dx, c[1] + dy, c[2] + dz];
                if test(level.block(p[0], p[1], p[2])) {
                    best = Some((p, d));
                }
            }
        }
    }
    best.map(|b| b.0)
}

// The nearest bee home with space within 20 blocks from the poi index, like LocateHiveGoal.
fn locate_hive(level: &impl Level, at: Vec3) -> Option<[i32; 3]> {
    let c = [mth::floor(at.x), mth::floor(at.y), mth::floor(at.z)];
    let Some(mut homes) = level.pois_in_range("minecraft:bee_home", c, 20) else {
        // Levels without an index look at the blocks around.
        return nearest(level, at, 12, is_hive);
    };
    homes.retain(|h| level.hive_bees(*h).is_none_or(|n| n < 3));
    let d = |h: &[i32; 3]| (0..3).map(|i| i64::from(h[i] - c[i]).pow(2)).sum::<i64>();
    homes.into_iter().min_by_key(d)
}

impl<P> Entity<P> {
    /// One tick of bee behaviour, steering toward flowers and the hive.
    pub(crate) fn bee_ai(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let mut st = self.m().x.bee.take().unwrap_or_default();
        st.timer -= 1;
        let pos = self.pos;
        if st.nectar {
            if st.hive.is_none() && st.timer <= 0 {
                st.timer = 100;
                st.hive = locate_hive(level, pos);
            }
            if let Some(h) = st.hive {
                let at = Vec3::new(h[0] as f64 + 0.5, h[1] as f64 + 0.5, h[2] as f64 + 0.5);
                if !is_hive(level.block(h[0], h[1], h[2])) {
                    st.hive = None;
                } else if at.distance_sqr(pos) < 4.0 {
                    if let Some(tag) = crate::nbt::entity_to_nbt(self) {
                        fx.push(Effect::HiveEnter {
                            pos: h,
                            nectar: true,
                            data: Box::new(tag),
                        });
                        self.remove(fx);
                    }
                } else {
                    self.m().x.fly_to = Some(at);
                }
            }
        } else {
            if st.flower.is_none() && st.timer <= 0 {
                st.timer = 60;
                st.flower = nearest(level, pos, 6, is_flower);
            }
            if let Some(f) = st.flower {
                let at = Vec3::new(f[0] as f64 + 0.5, f[1] as f64 + 0.9, f[2] as f64 + 0.5);
                if !is_flower(level.block(f[0], f[1], f[2])) {
                    st.flower = None;
                } else if at.distance_sqr(pos) < 1.0 {
                    self.vel = self.vel * 0.5;
                    st.work += 1;
                    if st.work >= 80 {
                        st.work = 0;
                        st.nectar = true;
                        st.flower = None;
                        self.set_bee_flag(NECTAR, true);
                    }
                } else {
                    self.m().x.fly_to = Some(at);
                }
            }
        }
        self.m().x.bee = Some(st);
    }

    fn set_bee_flag(&mut self, bit: i8, on: bool) {
        let idx = bee::DATA_FLAGS_ID.index;
        let cur = match self.meta.get(idx) {
            Some(MetaValue::Byte(b)) => *b,
            _ => 0,
        };
        let v = if on { cur | bit } else { cur & !bit };
        self.meta.set(idx, MetaValue::Byte(v));
    }
}
