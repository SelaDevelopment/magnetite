// Bamboo, root systems and fallen trees.

use super::tree::{DCtx, Decorator, JSet, Placed, run_decorator};
use super::{Feature, Pos, Region};
use crate::feature::behavior;
use crate::feature::block_states::{self, ids};
use crate::feature::placement::PlacedFeature;
use crate::feature::pos::{Dir, HORIZONTAL};
use crate::feature::provider::{IntProvider, Pred, StateProvider, block_set, jf, jint};
use crate::feature::region::Hm;
use crate::feature::registry::parse_placed;
use crate::random::{RandomSource, WorldgenRandom};
use serde_json::Value;
use std::sync::Arc;

type Rng = WorldgenRandom;

struct Bamboo {
    probability: f32,
}

/// Parses the bamboo feature.
pub fn parse_bamboo(v: &Value) -> Arc<dyn Feature> {
    Arc::new(Bamboo {
        probability: jf(v, "probability", 0.0) as f32,
    })
}

impl Feature for Bamboo {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        let trunk = block_states::state_of(
            "minecraft:bamboo",
            &[("age", "1"), ("leaves", "none"), ("stage", "0")],
        );
        let final_large =
            block_states::with(block_states::with(trunk, "leaves", "large"), "stage", "1");
        let top_large = block_states::with(trunk, "leaves", "large");
        let top_small = block_states::with(trunk, "leaves", "small");
        let mut placed = 0;
        let mut bamboo = o;
        if r.is_air(bamboo) {
            if behavior::can_survive(r, ids().bamboo.def, bamboo) {
                let height = rng.next_int_bound(12) + 5;
                if rng.next_float() < self.probability {
                    let rad = rng.next_int_bound(4) + 1;
                    for xx in o.x - rad..=o.x + rad {
                        for zz in o.z - rad..=o.z + rad {
                            let xd = xx - o.x;
                            let zd = zz - o.z;
                            if xd * xd + zd * zd <= rad * rad {
                                let pp = Pos {
                                    x: xx,
                                    y: r.height_at(Hm::WorldSurface, xx, zz) - 1,
                                    z: zz,
                                };
                                if block_states::in_tag(
                                    "beneath_bamboo_podzol_replaceable",
                                    r.get(pp),
                                ) {
                                    r.set(pp, ids().podzol.def);
                                }
                            }
                        }
                    }
                }
                let mut i = 0;
                while i < height && r.is_air(bamboo) {
                    r.set(bamboo, trunk);
                    bamboo = bamboo.above();
                    i += 1;
                }
                if bamboo.y - o.y >= 3 {
                    r.set(bamboo, final_large);
                    bamboo = bamboo.below();
                    r.set(bamboo, top_large);
                    bamboo = bamboo.below();
                    r.set(bamboo, top_small);
                }
            }
            placed += 1;
        }
        placed > 0
    }
}

struct RootSystem {
    tree: Arc<PlacedFeature>,
    space: i32,
    test_dist: i32,
    max_dev: i32,
    root_radius: i32,
    replaceable: Arc<Vec<bool>>,
    root_state: StateProvider,
    root_attempts: i32,
    column_max: i32,
    hang_radius: i32,
    hang_span: i32,
    hang_state: StateProvider,
    hang_attempts: i32,
    water: i32,
    allowed: Pred,
}

/// Parses the root system feature.
pub fn parse_root_system(v: &Value) -> Arc<dyn Feature> {
    Arc::new(RootSystem {
        tree: parse_placed(&v["feature"]),
        space: jint(v, "required_vertical_space_for_tree", 1),
        test_dist: jint(v, "level_test_distance", 0),
        max_dev: jint(v, "max_level_deviation", 0),
        root_radius: jint(v, "root_radius", 1),
        replaceable: block_set(&v["root_replaceable"]),
        root_state: StateProvider::parse(&v["root_state_provider"]),
        root_attempts: jint(v, "root_placement_attempts", 1),
        column_max: jint(v, "root_column_max_height", 1),
        hang_radius: jint(v, "hanging_root_radius", 1),
        hang_span: jint(v, "hanging_roots_vertical_span", 1),
        hang_state: StateProvider::parse(&v["hanging_root_state_provider"]),
        hang_attempts: jint(v, "hanging_root_placement_attempts", 1),
        water: jint(v, "allowed_vertical_water_for_tree", 1),
        allowed: Pred::parse(&v["allowed_tree_position"]),
    })
}

impl RootSystem {
    fn space_for_tree(&self, r: &Region, pos: Pos) -> bool {
        let mut up = pos;
        for i in 1..=self.space {
            up = up.above();
            let s = r.get(up);
            if !(block_states::is_air(s)
                || (i + 1 <= self.water && block_states::is_water_fluid(s)))
            {
                return false;
            }
        }
        if self.test_dist > 0 {
            let dirs = [Dir::South, Dir::West, Dir::North, Dir::East];
            for d in dirs {
                let corner = pos.rel_n(d, self.test_dist);
                let below = r.get(corner.below_n(self.max_dev));
                let above = r.get(corner.above_n(self.max_dev));
                if block_states::is_air(below) || !block_states::is_air(above) {
                    return false;
                }
            }
        }
        true
    }

    fn place_dirt_and_tree(&self, r: &mut Region, rng: &mut Rng, origin: Pos) -> bool {
        let mut working = origin;
        for y in 0..self.column_max {
            working = working.above();
            if r.height_at(Hm::WorldSurface, working.x, working.z) < working.y {
                return false;
            }
            if self.allowed.test(r, working) && self.space_for_tree(r, working) {
                let below = working.below();
                if block_states::is_lava_fluid(r.get(below))
                    || !magnetite_data::blocks::is_solid(r.get(below))
                {
                    return false;
                }
                if self.tree.place(r, rng, working, false) {
                    self.place_dirt(r, rng, origin, origin.y + y);
                    return true;
                }
            }
        }
        false
    }

    fn place_dirt(&self, r: &mut Region, rng: &mut Rng, origin: Pos, target: i32) {
        let (ox, oz) = (origin.x, origin.z);
        for y in origin.y..target {
            let mut working = Pos { x: ox, y, z: oz };
            for _ in 0..self.root_attempts {
                let dx =
                    rng.next_int_bound(self.root_radius) - rng.next_int_bound(self.root_radius);
                let dz =
                    rng.next_int_bound(self.root_radius) - rng.next_int_bound(self.root_radius);
                working = working.off(dx, 0, dz);
                if self.replaceable[r.get(working) as usize] {
                    let s = self.root_state.state(r, rng, working);
                    r.set(working, s);
                }
                working.x = ox;
                working.z = oz;
            }
        }
    }

    fn place_roots(&self, r: &mut Region, rng: &mut Rng, pos: Pos) {
        for _ in 0..self.hang_attempts {
            let dx = rng.next_int_bound(self.hang_radius) - rng.next_int_bound(self.hang_radius);
            let dy = rng.next_int_bound(self.hang_span) - rng.next_int_bound(self.hang_span);
            let dz = rng.next_int_bound(self.hang_radius) - rng.next_int_bound(self.hang_radius);
            let working = pos.off(dx, dy, dz);
            if r.is_air(working) {
                let target = self.hang_state.state(r, rng, working);
                if behavior::can_survive(r, target, working)
                    && behavior::state_supports(
                        r.get(working.above()),
                        Dir::Down,
                        behavior::Support::Full,
                    )
                {
                    r.set(working, target);
                }
            }
        }
    }
}

impl Feature for RootSystem {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        if !r.is_air(o) {
            return false;
        }
        if self.place_dirt_and_tree(r, rng, o) {
            self.place_roots(r, rng, o);
        }
        true
    }
}

struct FallenTree {
    trunk: StateProvider,
    length: IntProvider,
    stump: Vec<Decorator>,
    logs: Vec<Decorator>,
}

/// Parses the fallen tree feature.
pub fn parse_fallen(v: &Value) -> Arc<dyn Feature> {
    let decos = |k: &str| -> Vec<Decorator> {
        v[k].as_array()
            .map(|a| a.iter().map(Decorator::parse).collect())
            .unwrap_or_default()
    };
    Arc::new(FallenTree {
        trunk: StateProvider::parse(&v["trunk_provider"]),
        length: IntProvider::parse(&v["log_length"]),
        stump: decos("stump_decorators"),
        logs: decos("log_decorators"),
    })
}

impl FallenTree {
    fn over_ground(&self, r: &Region, p: Pos) -> bool {
        behavior::is_face_sturdy(r, p.below(), Dir::Up)
    }

    fn may_place_on(&self, r: &Region, p: Pos) -> bool {
        super::tree::valid_tree_pos(r, p) && self.over_ground(r, p)
    }

    fn place_log(&self, r: &mut Region, rng: &mut Rng, p: Pos, axis: Option<&str>) -> Pos {
        let mut s = self.trunk.state(r, rng, p);
        if let Some(a) = axis {
            s = block_states::with(s, "axis", a);
        }
        r.set(p, s);
        r.mark_above(p);
        p
    }

    fn decorate(&self, r: &mut Region, rng: &mut Rng, logs: &JSet, decorators: &[Decorator]) {
        if decorators.is_empty() {
            return;
        }
        let mut v = logs.to_vec();
        v.sort_by_key(|q| q.y);
        let ctx = DCtx {
            logs: v,
            leaves: Vec::new(),
            roots: Vec::new(),
        };
        let mut placed = Placed::default();
        let patch = |_r: &mut Region, _rng: &mut Rng, _o: Pos| {};
        for d in decorators {
            run_decorator(d, &mut placed, r, rng, &ctx, &patch);
        }
    }
}

impl Feature for FallenTree {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        let stump = self.place_log(r, rng, o, None);
        let mut set = JSet::new();
        set.insert(stump);
        self.decorate(r, rng, &set, &self.stump);
        let dir = HORIZONTAL[rng.next_int_bound(4) as usize];
        let log_length = self.length.sample(rng) - 2;
        let mut start = o.rel_n(dir, 2 + rng.next_int_bound(2));
        start = start.above();
        for _ in 0..6 {
            if self.may_place_on(r, start) {
                break;
            }
            start = start.below();
        }
        // Check the whole log fits.
        let mut gap = 0;
        let mut cur = start;
        for _ in 0..log_length {
            if !super::tree::valid_tree_pos(r, cur) {
                return true;
            }
            if !self.over_ground(r, cur) {
                gap += 1;
                if gap > 2 {
                    return true;
                }
            } else {
                gap = 0;
            }
            cur = cur.rel(dir);
        }
        let mut fallen = JSet::new();
        let mut pos = start;
        for _ in 0..log_length {
            let q = self.place_log(r, rng, pos, Some(dir.axis()));
            fallen.insert(q);
            pos = pos.rel(dir);
        }
        self.decorate(r, rng, &fallen, &self.logs);
        true
    }
}

struct CoralTree {
    feature: Arc<PlacedFeature>,
}

/// Parses the coral tree feature.
pub fn parse_coral_tree(v: &Value) -> Arc<dyn Feature> {
    Arc::new(CoralTree {
        feature: parse_placed(&v["feature"]),
    })
}

impl Feature for CoralTree {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        let mut pos = o;
        let height = rng.next_int_bound(3) + 1;
        for _ in 0..height {
            if !self.feature.place(r, rng, pos, false) {
                return true;
            }
            pos = pos.above();
        }
        let top = pos;
        let branches = rng.next_int_bound(3) + 2;
        let mut dirs = HORIZONTAL.to_vec();
        crate::feature::pos::shuffle(&mut dirs, rng);
        for dir in dirs.iter().take(branches as usize) {
            let mut mp = top.rel(*dir);
            let branch_height = rng.next_int_bound(5) + 2;
            let mut segment = 0;
            let mut j = 0;
            while j < branch_height && self.feature.place(r, rng, mp, false) {
                segment += 1;
                mp = mp.above();
                if j == 0 || (segment >= 2 && rng.next_float() < 0.25f32) {
                    mp = mp.rel(*dir);
                    segment = 0;
                }
                j += 1;
            }
        }
        true
    }
}

struct CoralClaw {
    feature: Arc<PlacedFeature>,
}

/// Parses the coral claw feature.
pub fn parse_coral_claw(v: &Value) -> Arc<dyn Feature> {
    Arc::new(CoralClaw {
        feature: parse_placed(&v["feature"]),
    })
}

impl Feature for CoralClaw {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        if !self.feature.place(r, rng, o, false) {
            return false;
        }
        let claw = HORIZONTAL[rng.next_int_bound(4) as usize];
        let branches = rng.next_int_bound(2) + 2;
        let mut dirs = vec![claw, claw.clockwise(), claw.counter_clockwise()];
        crate::feature::pos::shuffle(&mut dirs, rng);
        for bd in dirs.iter().take(branches as usize) {
            let mut mp = o;
            let sideways = rng.next_int_bound(2) + 1;
            mp = mp.rel(*bd);
            let (seg_dir, inway);
            if *bd == claw {
                seg_dir = claw;
                inway = rng.next_int_bound(3) + 2;
            } else {
                mp = mp.above();
                let opts = [*bd, Dir::Up];
                seg_dir = opts[rng.next_int_bound(2) as usize];
                inway = rng.next_int_bound(3) + 3;
            }
            let mut i = 0;
            while i < sideways && self.feature.place(r, rng, mp, false) {
                mp = mp.rel(seg_dir);
                i += 1;
            }
            mp = mp.rel(seg_dir.opposite());
            mp = mp.above();
            for _ in 0..inway {
                mp = mp.rel(claw);
                if !self.feature.place(r, rng, mp, false) {
                    break;
                }
                if rng.next_float() < 0.25f32 {
                    mp = mp.above();
                }
            }
        }
        true
    }
}
