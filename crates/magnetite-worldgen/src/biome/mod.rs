mod climate;
mod info;
mod zoom;

pub use climate::{Parameter, ParameterPoint, RTree, TargetPoint, quantize_coord};
pub use info::{BiomeInfo, BiomeTable, biome_info_noise};
pub use zoom::{ZoomTable, obfuscate_seed, zoom_quart};

use crate::density::{DensityVolume, SamplerContext};
use crate::state::Router;
use serde_json::Value;
use std::sync::Arc;

type Res<T> = Result<T, String>;

/// A biome with its registry name and network id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Biome {
    /// Registry name with the namespace.
    pub name: Arc<str>,
    /// Synced network id.
    pub id: u32,
}

impl Biome {
    /// Looks up a biome by registry name.
    pub fn named(name: &str) -> Self {
        Self {
            name: Arc::from(name),
            id: magnetite_world::biome_id(name),
        }
    }

    /// Looks up a biome, an error for one neither vanilla nor a data pack has.
    pub fn checked(name: &str) -> Res<Self> {
        let name = magnetite_data::biomes::full(name);
        magnetite_data::biomes::id_of(&name)
            .map(|id| Self {
                name: Arc::from(name.as_str()),
                id,
            })
            .ok_or_else(|| format!("unknown biome {name}"))
    }
}

/// Ids of the biomes in a vanilla biome tag, empty for an unknown tag.
pub(crate) fn tag_ids(tag: &str) -> Vec<u32> {
    let mut names = Vec::new();
    let _ = biome_names(&Value::String(format!("#{tag}")), &mut names, 0);
    names.iter().map(|n| magnetite_world::biome_id(n)).collect()
}

// Biome names of a list or a biome tag, tags resolved from the biome tag files.
fn biome_names(v: &Value, out: &mut Vec<String>, depth: u32) -> Res<()> {
    match v {
        Value::Array(list) => {
            for e in list {
                biome_names(e, out, depth)?;
            }
            Ok(())
        }
        Value::String(s) => match s.strip_prefix('#') {
            Some(tag) if depth < 8 => {
                let short = tag.strip_prefix("minecraft:").unwrap_or(tag);
                let t =
                    magnetite_data::files::data_json(&format!("tags/worldgen/biome/{short}.json"))
                        .ok_or_else(|| format!("unknown biome tag {tag}"))?;
                biome_names(t.get("values").unwrap_or(&Value::Null), out, depth + 1)
            }
            Some(tag) => Err(format!("biome tag {tag} nests too deep")),
            None => {
                out.push(s.clone());
                Ok(())
            }
        },
        Value::Object(o) => match o.get("id") {
            Some(id) => biome_names(id, out, depth),
            None => Ok(()),
        },
        _ => Ok(()),
    }
}

/// Multi noise parameter list with its search tree.
pub struct ParameterList {
    biomes: Vec<Biome>,
    tree: RTree,
}

fn parse_parameter(v: &Value) -> Res<Parameter> {
    let f = |x: &Value| {
        x.as_f64()
            .map(|d| d as f32)
            .ok_or_else(|| format!("bad climate value {x}"))
    };
    match v {
        Value::Number(_) => {
            let a = f(v)?;
            Ok(Parameter::span(a, a))
        }
        Value::Array(a) if a.len() == 2 => Ok(Parameter::span(f(&a[0])?, f(&a[1])?)),
        Value::Object(o) => {
            let g = |k: &str| o.get(k).ok_or_else(|| format!("missing {k}")).and_then(f);
            Ok(Parameter::span(g("min")?, g("max")?))
        }
        _ => Err(format!("bad climate parameter {v}")),
    }
}

impl ParameterList {
    /// Parses a parameter list from the data pack report format.
    pub fn from_json(v: &Value) -> Res<Self> {
        let list = v
            .get("biomes")
            .and_then(Value::as_array)
            .ok_or("missing biomes")?;
        let mut points = Vec::new();
        let mut biomes = Vec::new();
        for e in list {
            let p = e.get("parameters").ok_or("missing parameters")?;
            let field = |k: &str| {
                p.get(k)
                    .ok_or_else(|| format!("missing {k}"))
                    .and_then(parse_parameter)
            };
            let offset = p
                .get("offset")
                .and_then(Value::as_f64)
                .ok_or("missing offset")? as f32;
            let off = quantize_coord(offset);
            points.push(ParameterPoint {
                space: [
                    field("temperature")?,
                    field("humidity")?,
                    field("continentalness")?,
                    field("erosion")?,
                    field("depth")?,
                    field("weirdness")?,
                    Parameter { min: off, max: off },
                ],
            });
            biomes.push(Biome::checked(
                e.get("biome")
                    .and_then(Value::as_str)
                    .ok_or("missing biome")?,
            )?);
        }
        Ok(Self {
            biomes,
            tree: RTree::new(&points),
        })
    }

    /// The preset by name, overworld or nether.
    pub fn preset(name: &str) -> Res<Self> {
        let short = name.strip_prefix("minecraft:").unwrap_or(name);
        let bytes =
            magnetite_data::files::report(&format!("biome_parameters/minecraft/{short}.json"))
                .ok_or_else(|| format!("unknown biome preset {name}"))?;
        let v: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        Self::from_json(&v)
    }

    /// Best biome for a climate point.
    pub fn find(&self, target: &TargetPoint) -> &Biome {
        &self.biomes[self.tree.search(target)]
    }
}

/// The biomes of the end dimension.
pub struct EndBiomes {
    end: Biome,
    highlands: Biome,
    midlands: Biome,
    islands: Biome,
    barrens: Biome,
}

/// Biomes a plugin picks, like a Bukkit biome provider.
pub trait PluginBiomes: Send + Sync {
    /// True when the plugin reads climate values, so they are sampled for it.
    fn wants_climate(&self) -> bool;
    /// Biome id at a quart position, with the six climate values when wanted.
    fn biome(&self, qx: i32, qy: i32, qz: i32, climate: Option<[f32; 6]>) -> u32;
    /// Biome ids of a chunk by quart y, then z, then x, with climate values per quart when wanted.
    fn chunk(
        &self,
        chunk_x: i32,
        chunk_z: i32,
        min_qy: i32,
        quarts_y: i32,
        climate: Option<&[[f32; 6]]>,
    ) -> Vec<u32>;
    /// Every biome id the plugin may give.
    fn possible(&self) -> Vec<u32>;
}

/// A plugin biome provider and the vanilla source it stands in for.
pub struct PluginSource {
    /// The plugin side.
    pub provider: Arc<dyn PluginBiomes>,
    /// The vanilla source of the world.
    pub vanilla: Box<BiomeSource>,
}

// Biome of a network id, plains for ids the registry lacks.
fn biome_of_id(id: u32) -> Biome {
    let name = magnetite_data::biomes::name_of(id).unwrap_or("minecraft:plains");
    Biome {
        name: Arc::from(name),
        id,
    }
}

// The six climate values at a block position.
fn climate_at(router: &Router, ctx: &mut SamplerContext, bx: i32, by: i32, bz: i32) -> [f32; 6] {
    [
        router.temperature.sample_value(ctx, bx, by, bz),
        router.vegetation.sample_value(ctx, bx, by, bz),
        router.continents.sample_value(ctx, bx, by, bz),
        router.erosion.sample_value(ctx, bx, by, bz),
        router.depth.sample_value(ctx, bx, by, bz),
        router.ridges.sample_value(ctx, bx, by, bz),
    ]
}

/// Where biomes come from.
pub enum BiomeSource {
    /// Multi noise parameter list.
    MultiNoise(ParameterList),
    /// The end islands layout.
    End(EndBiomes),
    /// A single biome.
    Fixed(Biome),
    /// Biomes in diagonal stripes, with the quart shift of the stripe size.
    Checkerboard(Vec<Biome>, i32),
    /// A plugin biome provider.
    Plugin(PluginSource),
}

impl BiomeSource {
    /// Distinct biome ids of the source in vanilla possible biome order.
    pub fn possible_biome_ids(&self) -> Vec<u32> {
        let mut out: Vec<u32> = Vec::new();
        let mut push = |id: u32| {
            if !out.contains(&id) {
                out.push(id);
            }
        };
        match self {
            BiomeSource::MultiNoise(list) => {
                for b in &list.biomes {
                    push(b.id);
                }
            }
            BiomeSource::End(e) => {
                for b in [&e.end, &e.highlands, &e.midlands, &e.islands, &e.barrens] {
                    push(b.id);
                }
            }
            BiomeSource::Fixed(b) => push(b.id),
            BiomeSource::Checkerboard(list, _) => list.iter().for_each(|b| push(b.id)),
            BiomeSource::Plugin(p) => p.provider.possible().into_iter().for_each(push),
        }
        out
    }

    /// Parses a biome source from data pack JSON, like the dimension generator field.
    pub fn from_json(v: &Value) -> Res<Self> {
        let kind = v.get("type").and_then(Value::as_str).unwrap_or("");
        match kind.strip_prefix("minecraft:").unwrap_or(kind) {
            "multi_noise" => {
                if let Some(preset) = v.get("preset").and_then(Value::as_str) {
                    let short = preset.strip_prefix("minecraft:").unwrap_or(preset);
                    let path =
                        format!("worldgen/multi_noise_biome_source_parameter_list/{short}.json");
                    let base = magnetite_data::files::data_json(&path)
                        .and_then(|p| p.get("preset").and_then(Value::as_str).map(str::to_owned))
                        .unwrap_or_else(|| preset.to_owned());
                    return Ok(BiomeSource::MultiNoise(ParameterList::preset(&base)?));
                }
                let list = v
                    .get("biomes")
                    .and_then(Value::as_array)
                    .ok_or("multi_noise needs a preset or biomes")?;
                for e in list {
                    Biome::checked(e.get("biome").and_then(Value::as_str).unwrap_or(""))?;
                }
                Ok(BiomeSource::MultiNoise(ParameterList::from_json(v)?))
            }
            "fixed" => Ok(BiomeSource::Fixed(Biome::checked(
                v.get("biome")
                    .and_then(Value::as_str)
                    .ok_or("fixed needs a biome")?,
            )?)),
            "the_end" => Ok(BiomeSource::end()),
            "checkerboard" => {
                let mut names = Vec::new();
                biome_names(v.get("biomes").unwrap_or(&Value::Null), &mut names, 0)?;
                let biomes = names
                    .iter()
                    .map(|n| Biome::checked(n))
                    .collect::<Res<Vec<_>>>()?;
                if biomes.is_empty() {
                    return Err("checkerboard needs biomes".to_owned());
                }
                let scale = v
                    .get("scale")
                    .and_then(Value::as_i64)
                    .unwrap_or(2)
                    .clamp(0, 62);
                Ok(BiomeSource::Checkerboard(biomes, scale as i32 + 2))
            }
            other => Err(format!("unknown biome source {other}")),
        }
    }

    /// The end biome source.
    pub fn end() -> Self {
        BiomeSource::End(EndBiomes {
            end: Biome::named("minecraft:the_end"),
            highlands: Biome::named("minecraft:end_highlands"),
            midlands: Biome::named("minecraft:end_midlands"),
            islands: Biome::named("minecraft:small_end_islands"),
            barrens: Biome::named("minecraft:end_barrens"),
        })
    }

    fn end_biome(
        e: &EndBiomes,
        router: &Router,
        ctx: &mut SamplerContext,
        qx: i32,
        qy: i32,
        qz: i32,
    ) -> Biome {
        let bx = qx << 2;
        let by = qy << 2;
        let bz = qz << 2;
        let chunk_x = bx >> 4;
        let chunk_z = bz >> 4;
        if (chunk_x as i64) * (chunk_x as i64) + (chunk_z as i64) * (chunk_z as i64) <= 4096 {
            return e.end.clone();
        }
        let wx = ((bx >> 4) * 2 + 1) * 8;
        let wz = ((bz >> 4) * 2 + 1) * 8;
        let h = router.erosion.sample_value(ctx, wx, by, wz) as f64;
        if h > 0.25 {
            e.highlands.clone()
        } else if h >= -0.0625 {
            e.midlands.clone()
        } else if h < -0.21875 {
            e.islands.clone()
        } else {
            e.barrens.clone()
        }
    }

    /// Biome for one quart position using point sampling.
    pub fn biome_at(
        &self,
        router: &Router,
        ctx: &mut SamplerContext,
        qx: i32,
        qy: i32,
        qz: i32,
    ) -> Biome {
        match self {
            BiomeSource::Fixed(b) => b.clone(),
            BiomeSource::Checkerboard(list, shift) => {
                let n = list.len() as i32;
                list[((qx >> shift) + (qz >> shift)).rem_euclid(n) as usize].clone()
            }
            BiomeSource::End(e) => Self::end_biome(e, router, ctx, qx, qy, qz),
            BiomeSource::Plugin(p) => {
                let climate = p
                    .provider
                    .wants_climate()
                    .then(|| climate_at(router, ctx, qx << 2, qy << 2, qz << 2));
                biome_of_id(p.provider.biome(qx, qy, qz, climate))
            }
            BiomeSource::MultiNoise(list) => {
                let (bx, by, bz) = (qx << 2, qy << 2, qz << 2);
                let t = TargetPoint::from_floats(
                    router.temperature.sample_value(ctx, bx, by, bz),
                    router.vegetation.sample_value(ctx, bx, by, bz),
                    router.continents.sample_value(ctx, bx, by, bz),
                    router.erosion.sample_value(ctx, bx, by, bz),
                    router.depth.sample_value(ctx, bx, by, bz),
                    router.ridges.sample_value(ctx, bx, by, bz),
                );
                list.find(&t).clone()
            }
        }
    }

    /// Biomes of a chunk column in section order, indexed by quart y, then z, then x.
    pub fn fill_chunk(
        &self,
        router: &Router,
        chunk_x: i32,
        chunk_z: i32,
        min_y: i32,
        height: i32,
    ) -> Vec<Biome> {
        if let BiomeSource::Plugin(p) = self {
            return Self::plugin_chunk(p, router, chunk_x, chunk_z, min_y, height)
                .into_iter()
                .map(biome_of_id)
                .collect();
        }
        let min_qx = chunk_x * 4;
        let min_qz = chunk_z * 4;
        let min_qy = min_y >> 2;
        let size_y = height >> 2;
        let mut ctx = SamplerContext::with_caches();
        let mut out: Vec<Option<Biome>> = vec![None; (size_y * 16) as usize];
        let mut buffers: Option<[Vec<f32>; 6]> = None;
        let volume =
            DensityVolume::new(4, size_y, 4, min_qx << 2, min_qy << 2, min_qz << 2, 4, 4, 4);
        if let BiomeSource::MultiNoise(_) = self {
            let fns = [
                &router.temperature,
                &router.vegetation,
                &router.continents,
                &router.erosion,
                &router.depth,
                &router.ridges,
            ];
            let mut bufs: Vec<Vec<f32>> = Vec::new();
            for f in fns {
                let mut b = vec![0.0f32; volume.size()];
                f.sample_volume(&mut ctx, &mut b, &volume);
                bufs.push(b);
            }
            buffers = bufs.try_into().ok();
        }
        let sections = height >> 4;
        for section in 0..sections {
            let qy0 = (min_y >> 4) * 4 + section * 4;
            for x in 0..4 {
                for y in 0..4 {
                    for z in 0..4 {
                        let (qx, qy, qz) = (min_qx + x, qy0 + y, min_qz + z);
                        let biome = match (self, &buffers) {
                            (BiomeSource::MultiNoise(list), Some(b)) => {
                                let i = volume.index(qx - min_qx, qy - min_qy, qz - min_qz);
                                let t = TargetPoint::from_floats(
                                    b[0][i], b[1][i], b[2][i], b[3][i], b[4][i], b[5][i],
                                );
                                list.find(&t).clone()
                            }
                            _ => self.biome_at(router, &mut ctx, qx, qy, qz),
                        };
                        out[(((qy - min_qy) * 4 + z) * 4 + x) as usize] = Some(biome);
                    }
                }
            }
        }
        out.into_iter()
            .map(|b| b.expect("every quart is filled"))
            .collect()
    }

    // Biome ids of a chunk from a plugin provider, one call for the whole chunk.
    fn plugin_chunk(
        p: &PluginSource,
        router: &Router,
        chunk_x: i32,
        chunk_z: i32,
        min_y: i32,
        height: i32,
    ) -> Vec<u32> {
        let (min_qy, size_y) = (min_y >> 2, height >> 2);
        let climate = p.provider.wants_climate().then(|| {
            let mut ctx = SamplerContext::with_caches();
            let mut out = Vec::with_capacity((size_y * 16) as usize);
            for qy in 0..size_y {
                for z in 0..4 {
                    for x in 0..4 {
                        let (bx, bz) = ((chunk_x * 4 + x) << 2, (chunk_z * 4 + z) << 2);
                        out.push(climate_at(router, &mut ctx, bx, (min_qy + qy) << 2, bz));
                    }
                }
            }
            out
        });
        let mut ids = p
            .provider
            .chunk(chunk_x, chunk_z, min_qy, size_y, climate.as_deref());
        let fill = ids.first().copied().unwrap_or(0);
        ids.resize((size_y * 16) as usize, fill);
        ids
    }

    /// Like fill_chunk but returns the ids only, which skips the shared name clones.
    pub fn fill_chunk_ids(
        &self,
        router: &Router,
        chunk_x: i32,
        chunk_z: i32,
        min_y: i32,
        height: i32,
    ) -> Vec<u32> {
        if let BiomeSource::Plugin(p) = self {
            return Self::plugin_chunk(p, router, chunk_x, chunk_z, min_y, height);
        }
        let BiomeSource::MultiNoise(list) = self else {
            return self
                .fill_chunk(router, chunk_x, chunk_z, min_y, height)
                .iter()
                .map(|b| b.id)
                .collect();
        };
        let min_qx = chunk_x * 4;
        let min_qz = chunk_z * 4;
        let min_qy = min_y >> 2;
        let size_y = height >> 2;
        let mut ctx = SamplerContext::with_caches();
        let volume =
            DensityVolume::new(4, size_y, 4, min_qx << 2, min_qy << 2, min_qz << 2, 4, 4, 4);
        let fns = [
            &router.temperature,
            &router.vegetation,
            &router.continents,
            &router.erosion,
            &router.depth,
            &router.ridges,
        ];
        let mut b: Vec<Vec<f32>> = Vec::with_capacity(6);
        for f in fns {
            let mut buf = ctx.acquire(volume.size());
            f.sample_volume(&mut ctx, &mut buf, &volume);
            b.push(buf);
        }
        let mut out = vec![0u32; (size_y * 16) as usize];
        let sections = height >> 4;
        for section in 0..sections {
            let qy0 = (min_y >> 4) * 4 + section * 4;
            for x in 0..4 {
                for y in 0..4 {
                    for z in 0..4 {
                        let (qx, qy, qz) = (min_qx + x, qy0 + y, min_qz + z);
                        let i = volume.index(qx - min_qx, qy - min_qy, qz - min_qz);
                        let t = TargetPoint::from_floats(
                            b[0][i], b[1][i], b[2][i], b[3][i], b[4][i], b[5][i],
                        );
                        out[(((qy - min_qy) * 4 + z) * 4 + x) as usize] = list.find(&t).id;
                    }
                }
            }
        }
        for buf in b {
            ctx.release(buf);
        }
        out
    }
}
