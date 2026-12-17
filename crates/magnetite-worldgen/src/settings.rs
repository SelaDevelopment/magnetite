use serde_json::Value;

type Res<T> = Result<T, String>;

/// Density function definitions of a noise router.
#[derive(Debug, Clone)]
pub struct RouterJson {
    pub temperature: Value,
    pub vegetation: Value,
    /// Continentalness.
    pub continents: Value,
    pub erosion: Value,
    pub depth: Value,
    pub ridges: Value,
    pub chunk_surface_level: Value,
    pub final_density: Value,
}

/// Aquifer density function definitions as data pack JSON.
#[derive(Debug, Clone)]
pub struct AquiferJson {
    /// Barrier noise.
    pub barrier: Value,
    pub fluid_level_floodedness: Value,
    pub fluid_level_spread: Value,
    /// Lava noise.
    pub lava: Value,
    /// Exclusion function.
    pub exclusion: Value,
    /// Preliminary surface level.
    pub surface_level: Value,
}

/// Noise generator settings from the data pack.
#[derive(Debug, Clone)]
pub struct NoiseGeneratorSettings {
    /// Registry name with the namespace.
    pub name: String,
    /// Lowest generated block y.
    pub min_y: i32,
    /// Generated height in blocks.
    pub height: i32,
    /// The last fallback block of the material rule.
    pub solid_block: u32,
    /// Default fluid block state.
    pub default_fluid: u32,
    pub sea_level: i32,
    /// Name of the surface material rule.
    pub material_rule: String,
    /// Use the legacy random source.
    pub legacy_random_source: bool,
    /// Router definitions.
    pub router: RouterJson,
    /// Aquifer definitions when enabled.
    pub aquifers: Option<AquiferJson>,
    /// Climates a world likes to have at its spawn.
    pub spawn_target: Vec<crate::origin::Target>,
}

// The bounds of one climate of a spawn target.
fn bounds(v: &Value) -> Option<[f32; 2]> {
    let one = |v: &Value| v.as_f64().map(|f| f as f32);
    match v {
        Value::Array(a) if a.len() == 2 => Some([one(&a[0])?, one(&a[1])?]),
        Value::Object(o) => Some([one(o.get("min")?)?, one(o.get("max")?)?]),
        v => one(v).map(|f| [f, f]),
    }
}

pub(crate) fn block_state(v: &Value) -> Res<u32> {
    match v {
        Value::String(s) => {
            magnetite_data::blocks::default_state(s).ok_or_else(|| format!("unknown block {s}"))
        }
        Value::Object(o) => {
            let name = o
                .get("Name")
                .and_then(Value::as_str)
                .ok_or("block state without Name")?;
            let info = magnetite_data::blocks::by_name(name)
                .ok_or_else(|| format!("unknown block {name}"))?;
            match o.get("Properties").and_then(Value::as_object) {
                None => Ok(info.default_state),
                Some(p) => {
                    let props: Vec<(&str, &str)> = p
                        .iter()
                        .filter_map(|(k, v)| v.as_str().map(|v| (k.as_str(), v)))
                        .collect();
                    info.state_with(&props)
                        .ok_or_else(|| format!("bad properties for {name}"))
                }
            }
        }
        _ => Err("bad block state".into()),
    }
}

// Follows the last entries of nested sequences to the block every material rule ends with.
fn fallback_block(rule: &Value) -> Res<u32> {
    let mut cur = rule.clone();
    for _ in 0..64 {
        if let Value::String(name) = &cur {
            let short = name.strip_prefix("minecraft:").unwrap_or(name);
            cur = magnetite_data::files::data_json(&format!("worldgen/material_rule/{short}.json"))
                .ok_or_else(|| format!("unknown material rule {name}"))?;
            continue;
        }
        let o = cur.as_object().ok_or("material rule must be an object")?;
        let ty = o.get("type").and_then(Value::as_str).unwrap_or_default();
        match ty.strip_prefix("minecraft:").unwrap_or(ty) {
            "sequence" => {
                cur = o
                    .get("sequence")
                    .and_then(Value::as_array)
                    .and_then(|a| a.last())
                    .cloned()
                    .ok_or("empty material rule sequence")?;
            }
            "block" => return block_state(o.get("result_state").ok_or("missing result_state")?),
            other => {
                return Err(format!(
                    "material rule ends with {other} instead of a block"
                ));
            }
        }
    }
    Err("material rule nests too deep".into())
}

fn get(o: &serde_json::Map<String, Value>, k: &str) -> Res<Value> {
    o.get(k).cloned().ok_or_else(|| format!("missing {k}"))
}

impl NoiseGeneratorSettings {
    /// Loads settings by short name such as overworld.
    pub fn load(name: &str) -> Res<Self> {
        let short = name.strip_prefix("minecraft:").unwrap_or(name);
        let v = magnetite_data::files::data_json(&format!("worldgen/noise_settings/{short}.json"))
            .ok_or_else(|| format!("unknown noise settings {name}"))?;
        Self::from_json(name, &v)
    }

    /// Settings of a superflat world. It has no noise at all.
    pub fn flat() -> Res<Self> {
        let none = || Value::from(0);
        Ok(Self {
            name: "minecraft:flat".into(),
            min_y: crate::flat::MIN_Y,
            height: crate::flat::DEPTH,
            sea_level: crate::flat::SEA_LEVEL,
            router: RouterJson {
                temperature: none(),
                vegetation: none(),
                continents: none(),
                erosion: none(),
                depth: none(),
                ridges: none(),
                chunk_surface_level: none(),
                final_density: none(),
            },
            aquifers: None,
            spawn_target: Vec::new(),
            ..Self::load("overworld")?
        })
    }

    /// Settings from data pack JSON.
    pub fn from_json(name: &str, v: &Value) -> Res<Self> {
        let short = name.strip_prefix("minecraft:").unwrap_or(name);
        let o = v.as_object().ok_or("settings must be an object")?;
        let noise = o
            .get("noise")
            .and_then(Value::as_object)
            .ok_or("missing noise")?;
        let r = o
            .get("noise_router")
            .and_then(Value::as_object)
            .ok_or("missing noise_router")?;
        let aquifers = o
            .get("aquifers")
            .and_then(Value::as_object)
            .map(|a| {
                Ok::<_, String>(AquiferJson {
                    barrier: get(a, "barrier")?,
                    fluid_level_floodedness: get(a, "fluid_level_floodedness")?,
                    fluid_level_spread: get(a, "fluid_level_spread")?,
                    lava: get(a, "lava")?,
                    exclusion: get(a, "exclusion")?,
                    surface_level: get(a, "surface_level")?,
                })
            })
            .transpose()?;
        let min_y = noise
            .get("min_y")
            .and_then(Value::as_i64)
            .ok_or("missing min_y")?;
        let height = noise
            .get("height")
            .and_then(Value::as_i64)
            .ok_or("missing height")?;
        check_noise_height(min_y, height)?;
        let material_rule = o
            .get("material_rule")
            .and_then(Value::as_str)
            .ok_or("missing material_rule")?
            .to_owned();
        Ok(Self {
            name: if short.contains(':') {
                short.to_owned()
            } else {
                format!("minecraft:{short}")
            },
            min_y: min_y as i32,
            height: height as i32,
            solid_block: fallback_block(&Value::String(material_rule.clone()))?,
            default_fluid: block_state(o.get("default_fluid").ok_or("missing default_fluid")?)?,
            sea_level: o
                .get("sea_level")
                .and_then(Value::as_i64)
                .ok_or("missing sea_level")? as i32,
            material_rule,
            legacy_random_source: o
                .get("legacy_random_source")
                .and_then(Value::as_bool)
                .ok_or("missing legacy_random_source")?,
            router: RouterJson {
                temperature: get(r, "temperature")?,
                vegetation: get(r, "vegetation")?,
                continents: get(r, "continents")?,
                erosion: get(r, "erosion")?,
                depth: get(r, "depth")?,
                ridges: get(r, "ridges")?,
                chunk_surface_level: get(r, "chunk_surface_level")?,
                final_density: get(r, "final_density")?,
            },
            aquifers,
            spawn_target: o
                .get("spawn_target")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_object)
                .map(|t| {
                    t.iter()
                        .filter_map(|(k, v)| Some((k.clone(), bounds(v)?)))
                        .collect()
                })
                .collect(),
        })
    }
}

// The vanilla limits of the noise min_y and height.
fn check_noise_height(min_y: i64, height: i64) -> Result<(), String> {
    use magnetite_data::dims::{LOWEST_Y, MAX_HEIGHT, TOP_Y};
    if !(i64::from(LOWEST_Y)..i64::from(TOP_Y)).contains(&min_y)
        || !(0..=i64::from(MAX_HEIGHT)).contains(&height)
    {
        return Err(format!(
            "noise min_y {min_y} or height {height} out of range"
        ));
    }
    if min_y + height > i64::from(TOP_Y) {
        return Err(format!("min_y + height cannot be higher than: {TOP_Y}"));
    }
    if height % 16 != 0 || min_y % 16 != 0 {
        return Err("noise min_y and height have to be multiples of 16".into());
    }
    Ok(())
}
