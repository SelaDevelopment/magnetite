// Cave and canyon carvers with the vanilla carving mask.

mod provider;

use crate::random::{LegacyRandomSource, RandomSource, WorldgenRandom};
use crate::surface::GenContext;
use provider::{FloatProvider, HeightProvider, IntProvider};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::OnceLock;

type Res<T> = Result<T, String>;

const RANGE: i32 = 4;
const SIN_SCALE: f64 = 10430.378350470453;

fn sin_table() -> &'static [f32; 65536] {
    static T: OnceLock<Box<[f32; 65536]>> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = Box::new([0.0f32; 65536]);
        for (i, v) in t.iter_mut().enumerate() {
            *v = (i as f64 / SIN_SCALE).sin() as f32;
        }
        t
    })
}

// Vanilla table based sine.
fn sin(i: f64) -> f32 {
    sin_table()[((i * SIN_SCALE) as i64 & 65535) as usize]
}

// Vanilla table based cosine.
fn cos(i: f64) -> f32 {
    sin_table()[((i * SIN_SCALE + 16384.0) as i64 & 65535) as usize]
}

fn floor(v: f64) -> i32 {
    v.floor() as i32
}

/// Marks carved blocks of one chunk.
pub(crate) struct CarvingMask {
    min_y: i32,
    max_y: i32,
    height: i32,
    bits: Vec<u64>,
    any: bool,
}

impl CarvingMask {
    pub fn new(min_y: i32, max_y: i32) -> Self {
        let height = max_y - min_y + 1;
        Self {
            min_y,
            max_y,
            height,
            bits: vec![0; (256 * height as usize).div_ceil(64)],
            any: false,
        }
    }

    fn index(&self, x: i32, y: i32, z: i32) -> usize {
        (y - self.min_y + (z + (x << 4)) * self.height) as usize
    }

    fn carve(&mut self, x: i32, y: i32, z: i32) {
        let i = self.index(x, y, z);
        self.bits[i >> 6] |= 1 << (i & 63);
        self.any = true;
    }

    fn get(&self, i: usize) -> bool {
        self.bits[i >> 6] >> (i & 63) & 1 != 0
    }

    pub fn is_empty(&self) -> bool {
        !self.any
    }

    /// Visits carved runs per column from x then z then ascending y.
    pub fn visit(&self, mut f: impl FnMut(i32, i32, i32, i32)) {
        for x in 0..16 {
            for z in 0..16 {
                let base = ((z + (x << 4)) * self.height) as usize;
                let mut y = 0;
                while y < self.height {
                    if !self.get(base + y as usize) {
                        y += 1;
                        continue;
                    }
                    let start = y;
                    while y < self.height && self.get(base + y as usize) {
                        y += 1;
                    }
                    f(x, z, start + self.min_y, y - 1 + self.min_y);
                }
            }
        }
    }
}

struct Chunk {
    min_x: i32,
    min_z: i32,
}

impl Chunk {
    fn new(x: i32, z: i32) -> Self {
        Self {
            min_x: x * 16,
            min_z: z * 16,
        }
    }
}

fn can_reach(chunk: &Chunk, x: f64, z: f64, step: i32, total: i32, thickness: f32) -> bool {
    let xd = x - (chunk.min_x + 8) as f64;
    let zd = z - (chunk.min_z + 8) as f64;
    let remaining = (total - step) as f64;
    let rr = (thickness + 2.0f32 + 16.0f32) as f64;
    xd * xd + zd * zd - remaining * remaining <= rr * rr
}

#[allow(clippy::too_many_arguments)]
fn carve_ellipsoid(
    chunk: &Chunk,
    x: f64,
    y: f64,
    z: f64,
    hr: f64,
    vr: f64,
    mask: &mut CarvingMask,
    mut skip: impl FnMut(f64, f64, f64, i32) -> bool,
) {
    let cx = (chunk.min_x + 8) as f64;
    let cz = (chunk.min_z + 8) as f64;
    let max_delta = 16.0 + hr * 2.0;
    if (x - cx).abs() > max_delta || (z - cz).abs() > max_delta {
        return;
    }
    let min_xi = (floor(x - hr) - chunk.min_x - 1).max(0);
    let max_xi = (floor(x + hr) - chunk.min_x).min(15);
    let min_y = (floor(y - vr) - 1).max(mask.min_y);
    let max_y = (floor(y + vr) + 1).min(mask.max_y);
    let min_zi = (floor(z - hr) - chunk.min_z - 1).max(0);
    let max_zi = (floor(z + hr) - chunk.min_z).min(15);
    for xi in min_xi..=max_xi {
        let wx = chunk.min_x + xi;
        let xd = (wx as f64 + 0.5 - x) / hr;
        for zi in min_zi..=max_zi {
            let wz = chunk.min_z + zi;
            let zd = (wz as f64 + 0.5 - z) / hr;
            if xd * xd + zd * zd >= 1.0 {
                continue;
            }
            let mut wy = max_y;
            while wy > min_y {
                let yd = (wy as f64 - 0.5 - y) / vr;
                if !skip(xd, yd, zd, wy) {
                    mask.carve(xi, wy, zi);
                }
                wy -= 1;
            }
        }
    }
}

pub(crate) struct Cave {
    probability: f32,
    y: HeightProvider,
    count: IntProvider,
    thickness: FloatProvider,
    weird_thickness_bias: bool,
    room_vertical: FloatProvider,
    horizontal: FloatProvider,
    vertical: FloatProvider,
    start_vertical: FloatProvider,
    floor_level: FloatProvider,
}

pub(crate) struct Shape {
    distance_factor: FloatProvider,
    thickness: FloatProvider,
    width_smoothness: i32,
    horizontal_radius_factor: FloatProvider,
    vertical_default: f32,
    vertical_center: f32,
    y_scale: FloatProvider,
}

pub(crate) struct Canyon {
    probability: f32,
    y: HeightProvider,
    vertical_rotation: FloatProvider,
    shape: Shape,
}

/// A configured carver.
pub(crate) enum Carver {
    Cave(Box<Cave>),
    Canyon(Box<Canyon>),
}

fn fld<'a>(o: &'a serde_json::Map<String, Value>, k: &str) -> Res<&'a Value> {
    o.get(k).ok_or_else(|| format!("missing carver field {k}"))
}

impl Carver {
    fn parse(v: &Value) -> Res<Self> {
        let o = v.as_object().ok_or("carver must be an object")?;
        let ty = o.get("type").and_then(Value::as_str).unwrap_or("");
        let prob = fld(o, "probability")?.as_f64().ok_or("bad probability")? as f32;
        match ty.strip_prefix("minecraft:").unwrap_or(ty) {
            "cave" => Ok(Carver::Cave(Box::new(Cave {
                probability: prob,
                y: HeightProvider::parse(fld(o, "y")?)?,
                count: IntProvider::parse(fld(o, "count")?)?,
                thickness: FloatProvider::parse(fld(o, "thickness")?)?,
                weird_thickness_bias: o
                    .get("weird_thickness_bias")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                room_vertical: FloatProvider::parse(fld(o, "room_vertical_radius_multiplier")?)?,
                horizontal: FloatProvider::parse(fld(o, "horizontal_radius_multiplier")?)?,
                vertical: FloatProvider::parse(fld(o, "vertical_radius_multiplier")?)?,
                start_vertical: match o.get("start_vertical_radius_multiplier") {
                    Some(v) => FloatProvider::parse(v)?,
                    None => FloatProvider::Constant(1.0),
                },
                floor_level: FloatProvider::parse(fld(o, "floor_level")?)?,
            }))),
            "canyon" => {
                let s = fld(o, "shape")?.as_object().ok_or("bad shape")?;
                Ok(Carver::Canyon(Box::new(Canyon {
                    probability: prob,
                    y: HeightProvider::parse(fld(o, "y")?)?,
                    vertical_rotation: FloatProvider::parse(fld(o, "vertical_rotation")?)?,
                    shape: Shape {
                        distance_factor: FloatProvider::parse(fld(s, "distance_factor")?)?,
                        thickness: FloatProvider::parse(fld(s, "thickness")?)?,
                        width_smoothness: fld(s, "width_smoothness")?
                            .as_i64()
                            .ok_or("bad smoothness")?
                            as i32,
                        horizontal_radius_factor: FloatProvider::parse(fld(
                            s,
                            "horizontal_radius_factor",
                        )?)?,
                        vertical_default: fld(s, "vertical_radius_default_factor")?
                            .as_f64()
                            .ok_or("bad factor")? as f32,
                        vertical_center: fld(s, "vertical_radius_center_factor")?
                            .as_f64()
                            .ok_or("bad factor")? as f32,
                        y_scale: FloatProvider::parse(fld(s, "y_scale")?)?,
                    },
                })))
            }
            other => Err(format!("unknown carver type {other}")),
        }
    }

    /// Loads a configured carver by name.
    pub fn named(name: &str) -> Res<&'static Carver> {
        static C: OnceLock<std::sync::Mutex<HashMap<String, &'static Carver>>> = OnceLock::new();
        let mut map = C
            .get_or_init(Default::default)
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(c) = map.get(name) {
            return Ok(c);
        }
        let short = name.strip_prefix("minecraft:").unwrap_or(name);
        let v = magnetite_data::files::data_json(&format!("worldgen/carver/{short}.json"))
            .ok_or_else(|| format!("unknown carver {name}"))?;
        let c: &'static Carver = Box::leak(Box::new(Self::parse(&v)?));
        map.insert(name.to_owned(), c);
        Ok(c)
    }

    /// True when a chunk starts this carver.
    pub fn is_start_chunk(&self, random: &mut WorldgenRandom) -> bool {
        let p = match self {
            Carver::Cave(c) => c.probability,
            Carver::Canyon(c) => c.probability,
        };
        random.next_float() <= p
    }

    /// Carves into the mask of a chunk from a source chunk.
    pub fn carve(
        &self,
        gctx: &GenContext,
        random: &mut WorldgenRandom,
        chunk: (i32, i32),
        source: (i32, i32),
        mask: &mut CarvingMask,
    ) {
        let chunk = Chunk::new(chunk.0, chunk.1);
        match self {
            Carver::Cave(c) => c.carve(gctx, random, &chunk, source, mask),
            Carver::Canyon(c) => c.carve(gctx, random, &chunk, source, mask),
        }
    }
}

impl Cave {
    fn carve(
        &self,
        gctx: &GenContext,
        random: &mut WorldgenRandom,
        chunk: &Chunk,
        source: (i32, i32),
        mask: &mut CarvingMask,
    ) {
        let max_distance = (RANGE * 2 - 1) << 4;
        let cave_count = self.count.sample(random);
        for _ in 0..cave_count {
            let x = (source.0 * 16 + random.next_int_bound(16)) as f64;
            let y = self.y.sample(random, gctx) as f64;
            let z = (source.1 * 16 + random.next_int_bound(16)) as f64;
            let hrm = self.horizontal.sample(random) as f64;
            let vrm = self.vertical.sample(random) as f64;
            let start_vrm = self.start_vertical.sample(random) as f64;
            let floor_level = self.floor_level.sample(random) as f64;
            let skip = |xd: f64, yd: f64, zd: f64, _wy: i32| {
                if yd <= floor_level {
                    true
                } else {
                    xd * xd + yd * yd + zd * zd >= 1.0
                }
            };
            let mut tunnels = 1;
            if random.next_int_bound(4) == 0 {
                let y_scale = self.room_vertical.sample(random) as f64;
                let thickness = 1.0f32 + random.next_float() * 6.0f32;
                let hr = 1.5 + (sin(1.5707963705062866) * thickness) as f64;
                let vr = hr * y_scale;
                carve_ellipsoid(chunk, x + 1.0, y, z, hr, vr, mask, skip);
                tunnels += random.next_int_bound(4);
            }
            for _ in 0..tunnels {
                let horizontal_rotation = random.next_float() * 6.2831855f32;
                let vertical_rotation = (random.next_float() - 0.5f32) / 4.0f32;
                let thickness = self.thickness_of(random);
                let distance = max_distance - random.next_int_bound(max_distance / 4);
                let seed = random.next_long();
                create_tunnel(
                    chunk,
                    seed,
                    (x, y, z),
                    (hrm, vrm),
                    thickness,
                    (horizontal_rotation, vertical_rotation),
                    0,
                    distance,
                    start_vrm,
                    mask,
                    &skip,
                );
            }
        }
    }

    fn thickness_of(&self, random: &mut WorldgenRandom) -> f32 {
        let mut t = self.thickness.sample(random);
        if self.weird_thickness_bias && random.next_int_bound(10) == 0 {
            t *= random.next_float() * random.next_float() * 3.0f32 + 1.0f32;
        }
        t
    }
}

#[allow(clippy::too_many_arguments)]
fn create_tunnel(
    chunk: &Chunk,
    tunnel_seed: i64,
    pos: (f64, f64, f64),
    radius_mult: (f64, f64),
    thickness: f32,
    rotation: (f32, f32),
    step: i32,
    dist: i32,
    y_scale: f64,
    mask: &mut CarvingMask,
    skip: &dyn Fn(f64, f64, f64, i32) -> bool,
) {
    let (mut x, mut y, mut z) = pos;
    let (mut horizontal_rotation, mut vertical_rotation) = rotation;
    let mut random = LegacyRandomSource::new(tunnel_seed);
    let split_point = random.next_int_bound(dist / 2) + dist / 4;
    let steep = random.next_int_bound(6) == 0;
    let mut y_rota = 0.0f32;
    let mut x_rota = 0.0f32;
    for current in step..dist {
        let horizontal_radius = 1.5
            + (sin((std::f32::consts::PI * current as f32 / dist as f32) as f64) * thickness)
                as f64;
        let vertical_radius = horizontal_radius * y_scale;
        let cos_x = cos(vertical_rotation as f64);
        x += (cos(horizontal_rotation as f64) * cos_x) as f64;
        y += sin(vertical_rotation as f64) as f64;
        z += (sin(horizontal_rotation as f64) * cos_x) as f64;
        vertical_rotation *= if steep { 0.92f32 } else { 0.7f32 };
        vertical_rotation += x_rota * 0.1f32;
        horizontal_rotation += y_rota * 0.1f32;
        x_rota *= 0.9f32;
        y_rota *= 0.75f32;
        x_rota += (random.next_float() - random.next_float()) * random.next_float() * 2.0f32;
        y_rota += (random.next_float() - random.next_float()) * random.next_float() * 4.0f32;
        if current == split_point && thickness > 1.0f32 {
            for sign in [-1.0f32, 1.0f32] {
                let seed = random.next_long();
                let t = random.next_float() * 0.5f32 + 0.5f32;
                create_tunnel(
                    chunk,
                    seed,
                    (x, y, z),
                    radius_mult,
                    t,
                    (
                        horizontal_rotation + sign * 1.5707964f32,
                        vertical_rotation / 3.0f32,
                    ),
                    current,
                    dist,
                    1.0,
                    mask,
                    skip,
                );
            }
            return;
        }
        if random.next_int_bound(4) != 0 {
            if !can_reach(chunk, x, z, current, dist, thickness) {
                return;
            }
            carve_ellipsoid(
                chunk,
                x,
                y,
                z,
                horizontal_radius * radius_mult.0,
                vertical_radius * radius_mult.1,
                mask,
                skip,
            );
        }
    }
}

impl Canyon {
    fn carve(
        &self,
        gctx: &GenContext,
        random: &mut WorldgenRandom,
        chunk: &Chunk,
        source: (i32, i32),
        mask: &mut CarvingMask,
    ) {
        let max_distance = (RANGE * 2 - 1) * 16;
        let x = (source.0 * 16 + random.next_int_bound(16)) as f64;
        let y = self.y.sample(random, gctx);
        let z = (source.1 * 16 + random.next_int_bound(16)) as f64;
        let horizontal_rotation = random.next_float() * 6.2831855f32;
        let vertical_rotation = self.vertical_rotation.sample(random);
        let y_scale = self.shape.y_scale.sample(random) as f64;
        let thickness = self.shape.thickness.sample(random);
        let distance = (max_distance as f32 * self.shape.distance_factor.sample(random)) as i32;
        let seed = random.next_long();
        self.do_carve(
            gctx,
            chunk,
            seed,
            (x, y as f64, z),
            thickness,
            (horizontal_rotation, vertical_rotation),
            distance,
            y_scale,
            mask,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn do_carve(
        &self,
        gctx: &GenContext,
        chunk: &Chunk,
        tunnel_seed: i64,
        pos: (f64, f64, f64),
        thickness: f32,
        rotation: (f32, f32),
        distance: i32,
        y_scale: f64,
        mask: &mut CarvingMask,
    ) {
        let (mut x, mut y, mut z) = pos;
        let (mut horizontal_rotation, mut vertical_rotation) = rotation;
        let mut random = LegacyRandomSource::new(tunnel_seed);
        let widths = self.init_width_factors(gctx, &mut random);
        let mut y_rota = 0.0f32;
        let mut x_rota = 0.0f32;
        for current in 0..distance {
            let mut horizontal_radius = 1.5
                + (sin((current as f32 * std::f32::consts::PI / distance as f32) as f64)
                    * thickness) as f64;
            let vertical_radius = horizontal_radius * y_scale;
            horizontal_radius *= self.shape.horizontal_radius_factor.sample(&mut random) as f64;
            let vertical_radius =
                self.update_vertical_radius(&mut random, vertical_radius, distance, current);
            let xc = cos(vertical_rotation as f64);
            let xs = sin(vertical_rotation as f64);
            x += (cos(horizontal_rotation as f64) * xc) as f64;
            y += xs as f64;
            z += (sin(horizontal_rotation as f64) * xc) as f64;
            vertical_rotation *= 0.7f32;
            vertical_rotation += x_rota * 0.05f32;
            horizontal_rotation += y_rota * 0.05f32;
            x_rota *= 0.8f32;
            y_rota *= 0.5f32;
            x_rota += (random.next_float() - random.next_float()) * random.next_float() * 2.0f32;
            y_rota += (random.next_float() - random.next_float()) * random.next_float() * 4.0f32;
            if random.next_int_bound(4) != 0 {
                if !can_reach(chunk, x, z, current, distance, thickness) {
                    return;
                }
                let min_y = gctx.min_y;
                carve_ellipsoid(
                    chunk,
                    x,
                    y,
                    z,
                    horizontal_radius,
                    vertical_radius,
                    mask,
                    |xd, yd, zd, wy| {
                        let yi = (wy - min_y) as usize;
                        (xd * xd + zd * zd) * widths[yi - 1] as f64 + yd * yd / 6.0 >= 1.0
                    },
                );
            }
        }
    }

    fn init_width_factors(&self, gctx: &GenContext, random: &mut LegacyRandomSource) -> Vec<f32> {
        let mut out = vec![0.0f32; gctx.height as usize];
        let mut factor = 1.0f32;
        for (i, slot) in out.iter_mut().enumerate() {
            if i == 0 || random.next_int_bound(self.shape.width_smoothness) == 0 {
                factor = 1.0f32 + random.next_float() * random.next_float();
            }
            *slot = factor * factor;
        }
        out
    }

    fn update_vertical_radius(
        &self,
        random: &mut LegacyRandomSource,
        vertical_radius: f64,
        distance: i32,
        current: i32,
    ) -> f64 {
        let multiplier = 1.0f32 - (0.5f32 - current as f32 / distance as f32).abs() * 2.0f32;
        let factor = self.shape.vertical_default + self.shape.vertical_center * multiplier;
        let r = random.next_float() * (1.0f32 - 0.75f32) + 0.75f32;
        factor as f64 * vertical_radius * r as f64
    }
}
