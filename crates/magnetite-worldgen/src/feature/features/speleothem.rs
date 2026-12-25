// Dripstone style speleothems, clusters and large dripstone columns.

use super::{Feature, Pos, Region};
use crate::feature::block_states::{self, ids};
use crate::feature::pos::{Dir, HORIZONTAL, between, between_f, cos, normal, sin};
use crate::feature::provider::{FloatProvider, IntProvider, block_set, jf, jint, jstr};
use crate::feature::region::Hm;
use crate::math::{clamped_map32, clamped_map64};
use crate::random::{RandomSource, WorldgenRandom};
use serde_json::Value;
use std::sync::Arc;

type Rng = WorldgenRandom;

/// A vertical column found by scanning.
#[derive(Clone, Copy)]
pub struct Column {
    /// Floor y when present.
    pub floor: Option<i32>,
    /// Ceiling y when present.
    pub ceiling: Option<i32>,
}

impl Column {
    fn height(&self) -> Option<i32> {
        match (self.floor, self.ceiling) {
            (Some(f), Some(c)) => Some(c - f - 1),
            _ => None,
        }
    }
}

fn scan_direction(
    r: &Region,
    range: i32,
    inside: &dyn Fn(u32) -> bool,
    edge: &dyn Fn(u32) -> bool,
    start_y: i32,
    pos: Pos,
    dir: Dir,
) -> Option<i32> {
    let mut p = pos.at_y(start_y);
    let mut i = 1;
    while i < range && inside(r.get(p)) {
        p = p.rel(dir);
        i += 1;
    }
    if edge(r.get(p)) { Some(p.y) } else { None }
}

/// Scans a column around a position.
pub fn scan(
    r: &Region,
    pos: Pos,
    range: i32,
    inside: &dyn Fn(u32) -> bool,
    edge: &dyn Fn(u32) -> bool,
) -> Option<Column> {
    if !inside(r.get(pos)) {
        return None;
    }
    let ceiling = scan_direction(r, range, inside, edge, pos.y, pos, Dir::Up);
    let floor = scan_direction(r, range, inside, edge, pos.y, pos, Dir::Down);
    Some(Column { floor, ceiling })
}

fn empty_or_water(s: u32) -> bool {
    block_states::is_air(s) || ids().water.is(s)
}

fn empty_water_lava(s: u32) -> bool {
    block_states::is_air(s) || ids().water.is(s) || ids().lava.is(s)
}

fn neither(s: u32) -> bool {
    !empty_or_water(s)
}

struct Common {
    base: block_states::StateRange,
    pointed: block_states::StateRange,
    replaceable: Arc<Vec<bool>>,
}

impl Common {
    fn parse(v: &Value) -> Common {
        Common {
            base: block_states::block(jstr(v, "base_block")),
            pointed: block_states::block(jstr(v, "pointed_block")),
            replaceable: block_set(&v["replaceable_blocks"]),
        }
    }

    fn is_base(&self, s: u32) -> bool {
        self.base.is(s) || self.replaceable[s as usize]
    }

    fn place_base(&self, r: &mut Region, pos: Pos) -> bool {
        if self.replaceable[r.get(pos) as usize] {
            r.set(pos, self.base.def);
            true
        } else {
            false
        }
    }

    fn pointed_state(&self, dir: Dir, thickness: &str) -> u32 {
        let s = block_states::with(self.pointed.def, "vertical_direction", dir.name());
        block_states::with(s, "thickness", thickness)
    }

    fn grow(&self, r: &mut Region, start: Pos, tip: Dir, height: i32, merged: bool) {
        self.grow_with(r, (start, tip), height, merged, false);
    }

    fn grow_with(&self, r: &mut Region, at: (Pos, Dir), height: i32, merged: bool, attach: bool) {
        let (start, tip) = at;
        if !self.is_base(r.get(start.rel(tip.opposite()))) {
            return;
        }
        let mut states = Vec::new();
        if height >= 3 {
            states.push(self.pointed_state(tip, "base"));
            for _ in 0..height - 3 {
                states.push(self.pointed_state(tip, "middle"));
            }
        }
        if height >= 2 {
            states.push(self.pointed_state(tip, "frustum"));
        }
        if height >= 1 {
            states.push(self.pointed_state(tip, if merged { "tip_merge" } else { "tip" }));
        }
        if attach
            && let Some(first) = states.first_mut()
            && block_states::has_prop(*first, "attached")
        {
            *first = block_states::with_bool(*first, "attached", true);
        }
        let mut pos = start;
        for mut s in states {
            if self.pointed.is(s) {
                s = block_states::with_bool(
                    s,
                    "waterlogged",
                    block_states::is_water_fluid(r.get(pos)),
                );
            }
            r.set(pos, s);
            pos = pos.rel(tip);
        }
    }
}

struct Speleothem {
    c: Common,
    taller: f32,
    directional: f32,
    radius2: f32,
    radius3: f32,
}

/// Parses a speleothem.
pub fn parse_speleothem(v: &Value) -> Arc<dyn Feature> {
    Arc::new(Speleothem {
        c: Common::parse(v),
        taller: jf(v, "chance_of_taller_generation", 0.2) as f32,
        directional: jf(v, "chance_of_directional_spread", 0.7) as f32,
        radius2: jf(v, "chance_of_spread_radius2", 0.5) as f32,
        radius3: jf(v, "chance_of_spread_radius3", 0.5) as f32,
    })
}

impl Feature for Speleothem {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        let above = self.c.is_base(r.get(o.above()));
        let below = self.c.is_base(r.get(o.below()));
        let tip = if above && below {
            if rng.next_bool() { Dir::Down } else { Dir::Up }
        } else if above {
            Dir::Down
        } else if below {
            Dir::Up
        } else {
            return false;
        };
        let root = o.rel(tip.opposite());
        self.c.place_base(r, root);
        for d in HORIZONTAL {
            if rng.next_float() > self.directional {
                continue;
            }
            let p1 = root.rel(d);
            self.c.place_base(r, p1);
            if rng.next_float() > self.radius2 {
                continue;
            }
            let p2 = p1.rel(Dir::random(rng));
            self.c.place_base(r, p2);
            if rng.next_float() > self.radius3 {
                continue;
            }
            let p3 = p2.rel(Dir::random(rng));
            self.c.place_base(r, p3);
        }
        let height = if rng.next_float() < self.taller && empty_or_water(r.get(o.rel(tip))) {
            2
        } else {
            1
        };
        self.c.grow(r, o, tip, height, false);
        true
    }
}

struct Cluster {
    c: Common,
    range: i32,
    height: IntProvider,
    radius: IntProvider,
    max_diff: i32,
    deviation: i32,
    thickness: IntProvider,
    density: FloatProvider,
    wetness: FloatProvider,
    chance_max: f32,
    edge_dist: i32,
    center_dist: i32,
    mode: Mode,
    attach: bool,
    water: bool,
}

// Which sides of a scanned column a cluster grows from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Both,
    Floor,
    Ceiling,
}

/// Parses a speleothem cluster.
pub fn parse_cluster(v: &Value) -> Arc<dyn Feature> {
    let opts = &v["placement_options"];
    let mode = match opts.get("placement_mode").and_then(Value::as_str) {
        Some("floor_only") => Mode::Floor,
        Some("ceiling_only") => Mode::Ceiling,
        _ => Mode::Both,
    };
    Arc::new(Cluster {
        mode,
        attach: opts.get("base_block_transformer").and_then(Value::as_str) == Some("set_attached"),
        water: opts
            .get("allow_water_placement")
            .and_then(Value::as_bool)
            .unwrap_or(true),
        c: Common::parse(v),
        range: jint(v, "floor_to_ceiling_search_range", 1),
        height: IntProvider::parse(&v["height"]),
        radius: IntProvider::parse(&v["radius"]),
        max_diff: jint(v, "max_stalagmite_stalactite_height_diff", 0),
        deviation: jint(v, "height_deviation", 1),
        thickness: IntProvider::parse(&v["speleothem_block_layer_thickness"]),
        density: FloatProvider::parse(&v["density"]),
        wetness: FloatProvider::parse(&v["wetness"]),
        chance_max: jf(v, "chance_of_speleothem_at_max_distance_from_center", 0.0) as f32,
        edge_dist: jint(
            v,
            "max_distance_from_edge_affecting_chance_of_speleothem",
            1,
        ),
        center_dist: jint(v, "max_distance_from_center_affecting_height_bias", 1),
    })
}

impl Cluster {
    fn chance(&self, xr: i32, zr: i32, dx: i32, dz: i32) -> f64 {
        let xd = xr - dx.abs();
        let zd = zr - dz.abs();
        let d = xd.min(zd);
        clamped_map32(d as f32, 0.0, self.edge_dist as f32, self.chance_max, 1.0) as f64
    }

    fn height_for(&self, rng: &mut Rng, dx: i32, dz: i32, density: f32, max_h: i32) -> i32 {
        if rng.next_float() > density {
            return 0;
        }
        let d = dx.abs() + dz.abs();
        let mean = clamped_map64(
            d as f64,
            0.0,
            self.center_dist as f64,
            max_h as f64 / 2.0,
            0.0,
        ) as f32;
        normal(rng, mean, self.deviation as f32)
            .max(0.0)
            .min(max_h as f32) as i32
    }

    fn can_pool(&self, r: &Region, pos: Pos) -> bool {
        let s = r.get(pos);
        if !ids().water.is(s) && !self.c.base.is(s) && !self.c.pointed.is(s) {
            if block_states::is_water_fluid(r.get(pos.above())) {
                return false;
            }
            for d in HORIZONTAL {
                if !self.adjacent_ok(r, pos.rel(d)) {
                    return false;
                }
            }
            self.adjacent_ok(r, pos.below())
        } else {
            false
        }
    }

    fn can_place(&self, s: u32) -> bool {
        if self.water {
            empty_or_water(s)
        } else {
            block_states::is_air(s)
        }
    }

    fn max_height(&self, scanned: &Column, cluster_h: i32) -> i32 {
        match scanned.height() {
            Some(h) if self.mode != Mode::Both => cluster_h.min(h),
            _ => cluster_h,
        }
    }

    fn available(&self, r: &Region, base: Pos, dir: Dir, desired: i32) -> i32 {
        let (mut pos, mut n) = (base, 0);
        while n < desired && self.can_place(r.get(pos)) {
            n += 1;
            pos = pos.rel(dir);
        }
        n
    }

    fn adjacent_ok(&self, r: &Region, pos: Pos) -> bool {
        let s = r.get(pos);
        block_states::in_tag("base_stone_overworld", s) || block_states::is_water_fluid(s)
    }

    fn replace_with_base(&self, r: &mut Region, first: Pos, max: i32, dir: Dir) {
        let mut pos = first;
        for _ in 0..max {
            if !self.c.place_base(r, pos) {
                return;
            }
            pos = pos.rel(dir);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn place_column(
        &self,
        r: &mut Region,
        rng: &mut Rng,
        pos: Pos,
        dx: i32,
        dz: i32,
        wet: f32,
        chance: f64,
        cluster_h: i32,
        density: f32,
    ) {
        let Some(scanned) = scan(r, pos, self.range, &|s| self.can_place(s), &neither) else {
            return;
        };
        let base = Column {
            floor: scanned.floor.filter(|_| self.mode != Mode::Ceiling),
            ceiling: scanned.ceiling.filter(|_| self.mode != Mode::Floor),
        };
        let (ceiling, base_floor) = (base.ceiling, base.floor);
        if ceiling.is_none() && base_floor.is_none() {
            return;
        }
        let want_pool = rng.next_float() < wet;
        let mut column = base;
        if want_pool {
            if let Some(bf) = base_floor {
                if self.can_pool(r, pos.at_y(bf)) {
                    column = Column {
                        floor: Some(bf - 1),
                        ceiling: base.ceiling,
                    };
                    r.set(pos.at_y(bf), ids().water.def);
                }
            }
        }
        let floor = column.floor;
        let want_stalactite = rng.next_double() < chance;
        let stalactite_h;
        if let (Some(cy), true) = (ceiling, want_stalactite) {
            if !ids().lava.is(r.get(pos.at_y(cy))) {
                let thick = self.thickness.sample(rng);
                self.replace_with_base(r, pos.at_y(cy), thick, Dir::Up);
                let max_h = match floor {
                    Some(f) if self.mode == Mode::Both => cluster_h.min(cy - f),
                    _ => self.max_height(&scanned, cluster_h),
                };
                stalactite_h = self.height_for(rng, dx, dz, density, max_h);
            } else {
                stalactite_h = 0;
            }
        } else {
            stalactite_h = 0;
        }
        let want_stalagmite = rng.next_double() < chance;
        let stalagmite_h;
        if let (Some(fy), true) = (floor, want_stalagmite) {
            if !ids().lava.is(r.get(pos.at_y(fy))) {
                let thick = self.thickness.sample(rng);
                self.replace_with_base(r, pos.at_y(fy), thick, Dir::Down);
                if ceiling.is_some() {
                    stalagmite_h =
                        0.max(stalactite_h + between(rng, -self.max_diff, self.max_diff));
                } else {
                    let max_h = self.max_height(&scanned, cluster_h);
                    stalagmite_h = self.height_for(rng, dx, dz, density, max_h);
                }
            } else {
                stalagmite_h = 0;
            }
        } else {
            stalagmite_h = 0;
        }
        let (mut act_stalactite, mut act_stalagmite);
        if let (Some(cy), Some(fy)) = (ceiling, floor) {
            if cy - stalactite_h <= fy + stalagmite_h {
                let lowest_bottom = (cy - stalactite_h).max(fy + 1);
                let highest_top = (fy + stalagmite_h).min(cy - 1);
                let bottom = between(rng, lowest_bottom, highest_top + 1);
                act_stalactite = cy - bottom;
                act_stalagmite = (bottom - 1) - fy;
            } else {
                act_stalactite = stalactite_h;
                act_stalagmite = stalagmite_h;
            }
        } else {
            act_stalactite = stalactite_h;
            act_stalagmite = stalagmite_h;
        }
        if let Some(cy) = ceiling {
            act_stalactite = self.available(r, pos.at_y(cy - 1), Dir::Down, act_stalactite);
        }
        if let Some(fy) = floor {
            act_stalagmite = self.available(r, pos.at_y(fy + 1), Dir::Up, act_stalagmite);
        }
        let merge = rng.next_bool()
            && act_stalactite > 0
            && act_stalagmite > 0
            && column.height().is_some()
            && Some(act_stalactite + act_stalagmite) == column.height();
        if let Some(cy) = ceiling {
            let at = (pos.at_y(cy - 1), Dir::Down);
            self.c.grow_with(r, at, act_stalactite, merge, self.attach);
        }
        if let Some(fy) = floor {
            let at = (pos.at_y(fy + 1), Dir::Up);
            self.c.grow_with(r, at, act_stalagmite, merge, self.attach);
        }
    }
}

impl Feature for Cluster {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        if !empty_or_water(r.get(o)) {
            return false;
        }
        let height = self.height.sample(rng);
        let wet = self.wetness.sample(rng);
        let density = self.density.sample(rng);
        let xr = self.radius.sample(rng);
        let zr = self.radius.sample(rng);
        for dx in -xr..=xr {
            for dz in -zr..=zr {
                let chance = self.chance(xr, zr, dx, dz);
                self.place_column(
                    r,
                    rng,
                    o.off(dx, 0, dz),
                    dx,
                    dz,
                    wet,
                    chance,
                    height,
                    density,
                );
            }
        }
        true
    }
}

struct LargeDrip {
    base: block_states::StateRange,
    replaceable: Arc<Vec<bool>>,
    range: i32,
    radius: IntProvider,
    height_scale: FloatProvider,
    max_ratio: f32,
    stalactite_blunt: FloatProvider,
    stalagmite_blunt: FloatProvider,
    wind_speed: FloatProvider,
    min_radius_wind: i32,
    min_blunt_wind: f32,
}

/// Parses a large speleothem.
pub fn parse_large(v: &Value) -> Arc<dyn Feature> {
    let base = match v.get("base_block").and_then(Value::as_str) {
        Some(name) => block_states::block(name),
        None => ids().dripstone_block,
    };
    Arc::new(LargeDrip {
        base,
        replaceable: block_set(&v["replaceable_blocks"]),
        range: jint(v, "floor_to_ceiling_search_range", 30),
        radius: IntProvider::parse(&v["column_radius"]),
        height_scale: FloatProvider::parse(&v["height_scale"]),
        max_ratio: jf(v, "max_column_radius_to_cave_height_ratio", 0.33) as f32,
        stalactite_blunt: FloatProvider::parse(&v["stalactite_bluntness"]),
        stalagmite_blunt: FloatProvider::parse(&v["stalagmite_bluntness"]),
        wind_speed: FloatProvider::parse(&v["wind_speed"]),
        min_radius_wind: jint(v, "min_radius_for_wind", 0),
        min_blunt_wind: jf(v, "min_bluntness_for_wind", 0.0) as f32,
    })
}

fn speleothem_height(xz_dist: f64, radius: f64, scale: f64, bluntness: f64) -> f64 {
    let xz = if xz_dist < bluntness {
        bluntness
    } else {
        xz_dist
    };
    let rr = xz / radius * 0.384;
    let part1 = 0.75 * rr.powf(1.3333333333333333);
    let part2 = rr.powf(0.6666666666666666);
    let part3 = 0.3333333333333333 * rr.ln();
    let h = (scale * (part1 - part2 - part3)).max(0.0);
    h / 0.384 * radius
}

struct Drip {
    base: u32,
    root: Pos,
    up: bool,
    radius: i32,
    bluntness: f64,
    scale: f64,
}

struct Wind {
    origin_y: i32,
    speed: Option<(f64, f64)>,
    max_offset: i32,
}

impl Wind {
    fn offset(&self, p: Pos) -> Pos {
        match self.speed {
            None => p,
            Some((sx, sz)) => {
                let dy = (self.origin_y - p.y) as f64;
                let dx = ((sx * dy).floor() as i32).clamp(-self.max_offset, self.max_offset);
                let dz = ((sz * dy).floor() as i32).clamp(-self.max_offset, self.max_offset);
                p.off(dx, 0, dz)
            }
        }
    }
}

impl Drip {
    fn height_at(&self, check: f32) -> i32 {
        speleothem_height(check as f64, self.radius as f64, self.scale, self.bluntness) as i32
    }

    fn circle_embedded(r: &Region, center: Pos, radius: i32) -> bool {
        if empty_water_lava(r.get(center)) {
            return false;
        }
        let inc = 6.0f32 / radius as f32;
        let mut angle = 0.0f32;
        while angle < 6.2831855f32 {
            let dx = (cos(angle as f64) * radius as f32) as i32;
            let dz = (sin(angle as f64) * radius as f32) as i32;
            if empty_water_lava(r.get(center.off(dx, 0, dz))) {
                return false;
            }
            angle += inc;
        }
        true
    }

    fn move_back(&mut self, r: &Region, wind: &Wind) -> bool {
        while self.radius > 1 {
            let mut new_root = self.root;
            let max_tries = 10.min(self.height_at(0.0));
            for _ in 0..max_tries {
                if ids().lava.is(r.get(new_root)) {
                    return false;
                }
                if Self::circle_embedded(r, wind.offset(new_root), self.radius) {
                    self.root = new_root;
                    return true;
                }
                new_root = new_root.rel(if self.up { Dir::Down } else { Dir::Up });
            }
            self.radius /= 2;
        }
        false
    }

    fn place(&self, r: &mut Region, rng: &mut Rng, wind: &Wind) {
        for dx in -self.radius..=self.radius {
            for dz in -self.radius..=self.radius {
                let cur = ((dx * dx + dz * dz) as f32).sqrt();
                if cur > self.radius as f32 {
                    continue;
                }
                let mut height = self.height_at(cur);
                if height <= 0 {
                    continue;
                }
                if (rng.next_float() as f64) < 0.2 {
                    height = (height as f32 * between_f(rng, 0.8, 1.0)) as i32;
                }
                let mut pos = self.root.off(dx, 0, dz);
                let mut out = false;
                let max_y = if self.up {
                    r.height_at(Hm::WorldSurfaceWg, pos.x, pos.z)
                } else {
                    i32::MAX
                };
                let mut i = 0;
                while i < height && pos.y < max_y {
                    let wp = wind.offset(pos);
                    let s = r.get(wp);
                    if empty_water_lava(s) {
                        out = true;
                        r.set(wp, self.base);
                    } else if out && block_states::in_tag("base_stone_overworld", s) {
                        break;
                    }
                    pos = pos.rel(if self.up { Dir::Up } else { Dir::Down });
                    i += 1;
                }
            }
        }
    }

    fn suitable_for_wind(&self, min_radius: i32, min_blunt: f32) -> bool {
        self.radius >= min_radius && self.bluntness >= min_blunt as f64
    }
}

impl Feature for LargeDrip {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        if !empty_or_water(r.get(o)) {
            return false;
        }
        let rep = self.replaceable.clone();
        let base = self.base;
        let edge = move |s: u32| base.is(s) || rep[s as usize] || ids().lava.is(s);
        let Some(col) = scan(r, o, self.range, &empty_or_water, &edge) else {
            return false;
        };
        let (Some(floor), Some(ceiling)) = (col.floor, col.ceiling) else {
            return false;
        };
        let height = ceiling - floor - 1;
        if height < 4 {
            return false;
        }
        let max_by_height = (height as f32 * self.max_ratio) as i32;
        let (rmin, rmax) = (self.radius.min(), self.radius.max());
        let max_radius = max_by_height.min(rmax).max(rmin);
        let radius = between(rng, rmin, max_radius);
        let mk = |root: Pos, up: bool, rng: &mut Rng, blunt: &FloatProvider| -> Drip {
            let bluntness = blunt.sample(rng) as f64;
            let scale = self.height_scale.sample(rng) as f64;
            Drip {
                base: self.base.def,
                root,
                up,
                radius,
                bluntness,
                scale,
            }
        };
        let mut stalactite = mk(o.at_y(ceiling - 1), false, rng, &self.stalactite_blunt);
        let mut stalagmite = mk(o.at_y(floor + 1), true, rng, &self.stalagmite_blunt);
        let wind = if stalactite.suitable_for_wind(self.min_radius_wind, self.min_blunt_wind)
            && stalagmite.suitable_for_wind(self.min_radius_wind, self.min_blunt_wind)
        {
            let speed = self.wind_speed.sample(rng);
            let dir = between_f(rng, 0.0, 3.1415927f32);
            Wind {
                origin_y: o.y,
                speed: Some((
                    (cos(dir as f64) * speed) as f64,
                    (sin(dir as f64) * speed) as f64,
                )),
                max_offset: (16 - radius).max(0),
            }
        } else {
            Wind {
                origin_y: 0,
                speed: None,
                max_offset: 0,
            }
        };
        let a = stalactite.move_back(r, &wind);
        let b = stalagmite.move_back(r, &wind);
        if a {
            stalactite.place(r, rng, &wind);
        }
        if b {
            stalagmite.place(r, rng, &wind);
        }
        true
    }
}
