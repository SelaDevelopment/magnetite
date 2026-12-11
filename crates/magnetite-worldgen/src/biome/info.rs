// Per biome data used by surface rules and carvers.

use crate::noise::SimplexNoise;
use crate::random::{LegacyRandomSource, Random, WorldgenRandom};
use serde_json::Value;
use std::sync::OnceLock;

/// Climate and carver data of one biome.
#[derive(Debug, Clone)]
pub struct BiomeInfo {
    /// Registry name.
    pub name: String,
    /// Base temperature.
    pub temperature: f32,
    /// True for the frozen temperature modifier.
    pub frozen: bool,
    /// Configured carver names in order.
    pub carvers: Vec<String>,
    /// True when the biome has precipitation.
    pub has_precipitation: bool,
    /// Environment attributes the biome sets, null when it sets none.
    pub attributes: Value,
}

struct TempNoises {
    temperature: SimplexNoise,
    frozen: [SimplexNoise; 3],
    info: SimplexNoise,
}

fn noises() -> &'static TempNoises {
    static N: OnceLock<TempNoises> = OnceLock::new();
    N.get_or_init(|| {
        let mut r = WorldgenRandom::new(Random::Legacy(LegacyRandomSource::new(1234)));
        let temperature = SimplexNoise::with_offset(&mut r, true);
        let mut r = WorldgenRandom::new(Random::Legacy(LegacyRandomSource::new(3456)));
        let frozen = [
            SimplexNoise::with_offset(&mut r, true),
            SimplexNoise::with_offset(&mut r, true),
            SimplexNoise::with_offset(&mut r, true),
        ];
        let mut r = WorldgenRandom::new(Random::Legacy(LegacyRandomSource::new(2345)));
        let info = SimplexNoise::with_offset(&mut r, true);
        TempNoises {
            temperature,
            frozen,
            info,
        }
    })
}

fn frozen_modify(x: i32, z: i32, base: f32) -> f32 {
    let n = noises();
    let (fx, fz) = (x as f64 * 0.05, z as f64 * 0.05);
    let mut stack = 0.0f32;
    for (noise, freq, amp) in [
        (&n.frozen[0], 1.0f64, 0.14285715f32),
        (&n.frozen[1], 0.5, 0.2857143),
        (&n.frozen[2], 0.25, 0.5714286),
    ] {
        stack += amp * noise.get2(fx * freq, fz * freq);
    }
    let large = (stack * 7.0f32) as f64;
    let edge = n.info.get2(x as f64 * 0.2, z as f64 * 0.2) as f64;
    let patches = large + edge;
    if patches < 0.3 {
        let small = n.info.get2(x as f64 * 0.09, z as f64 * 0.09) as f64;
        if small < 0.8 {
            return 0.2;
        }
    }
    base
}

impl BiomeInfo {
    /// Climate, carvers and attributes of a biome from its data pack JSON.
    pub fn parse(name: &str, v: &Value) -> Self {
        let carvers = match v.get("carvers") {
            Some(Value::String(s)) => vec![s.clone()],
            Some(Value::Array(a)) => a
                .iter()
                .filter_map(|c| c.as_str().map(str::to_owned))
                .collect(),
            _ => Vec::new(),
        };
        BiomeInfo {
            name: name.to_owned(),
            temperature: v.get("temperature").and_then(Value::as_f64).unwrap_or(0.5) as f32,
            frozen: v.get("temperature_modifier").and_then(Value::as_str) == Some("frozen"),
            carvers,
            has_precipitation: v
                .get("has_precipitation")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            attributes: v.get("attributes").cloned().unwrap_or(Value::Null),
        }
    }

    /// Temperature at a block including the frozen modifier and height.
    pub fn temperature_at(&self, x: i32, y: i32, z: i32, sea_level: i32) -> f32 {
        let adjusted = if self.frozen {
            frozen_modify(x, z, self.temperature)
        } else {
            self.temperature
        };
        let snow_level = sea_level + 17;
        if y > snow_level {
            let v = noises()
                .temperature
                .get2((x as f32 / 8.0f32) as f64, (z as f32 / 8.0f32) as f64)
                * 8.0f32;
            adjusted - (v + y as f32 - snow_level as f32) * 0.05f32 / 40.0f32
        } else {
            adjusted
        }
    }

    /// True when it is too warm for rain at a block.
    pub fn warm_enough_to_rain(&self, x: i32, y: i32, z: i32, sea_level: i32) -> bool {
        self.temperature_at(x, y, z, sea_level) >= 0.15f32
    }

    /// True when it is cold enough for snow at a block.
    pub fn cold_enough_to_snow(&self, x: i32, y: i32, z: i32, sea_level: i32) -> bool {
        !self.warm_enough_to_rain(x, y, z, sea_level)
    }

    /// True when frozen ocean icebergs melt a little at a block.
    pub fn melts_iceberg_slightly(&self, x: i32, y: i32, z: i32, sea_level: i32) -> bool {
        self.temperature_at(x, y, z, sea_level) > 0.1f32
    }

    /// A true or false environment attribute after the biome layer, given the value below it.
    pub fn flag(&self, attribute: &str, below: bool) -> bool {
        magnetite_data::biomes::apply_flag(self.attributes.get(attribute), below)
    }
}

pub fn biome_info_noise(x: f64, z: f64) -> f32 {
    noises().info.get2(x, z)
}

/// All biomes indexed by network id, data pack biomes included.
pub struct BiomeTable {
    infos: Vec<BiomeInfo>,
}

impl BiomeTable {
    /// The shared table, built again after data pack biomes are added.
    pub fn get() -> &'static BiomeTable {
        static T: magnetite_data::biomes::Table<BiomeTable> = magnetite_data::biomes::Table::new();
        T.get(|| Self::load().expect("biome data"))
    }

    fn load() -> Result<Self, String> {
        let mut infos = Vec::new();
        for (id, name) in magnetite_data::biomes::names().iter().enumerate() {
            let v = magnetite_data::biomes::json(id as u32)
                .ok_or_else(|| format!("missing biome {name}"))?;
            infos.push(BiomeInfo::parse(name, &v));
        }
        Ok(Self { infos })
    }

    /// Info of a biome by network id.
    pub fn info(&self, id: u32) -> &BiomeInfo {
        &self.infos[id as usize]
    }
}
