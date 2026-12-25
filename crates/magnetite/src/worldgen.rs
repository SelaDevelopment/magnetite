use crate::Config;
use crate::worlds::{Env, Flat, Gen, WorldDef};
use magnetite_chunkgen::{ChunkGen, Serve};
use magnetite_world::FlatGenerator;
use magnetite_worldgen::Dimension;
use magnetite_worldgen::biome::{Biome, BiomeSource};
use magnetite_worldgen::flat::FlatSettings;
use magnetite_worldgen::generator::WorldGenerator;
use magnetite_worldgen::settings::NoiseGeneratorSettings;

/// Worldgen threads of the main world.
pub(crate) fn threads(config: &Config) -> usize {
    match config.worldgen_threads {
        0 => (std::thread::available_parallelism().map_or(4, |n| n.get()) / 2).max(1),
        n => n,
    }
}

/// The vanilla dimension a world resembles.
pub(crate) fn flavor(def: &WorldDef) -> Dimension {
    let ty = magnetite_data::dims::type_of(def.id);
    match def.env {
        Env::Nether => Dimension::Nether,
        Env::End => Dimension::End,
        _ if !ty.has_skylight => Dimension::Nether,
        _ if ty.dragon_fight => Dimension::End,
        _ => Dimension::Overworld,
    }
}

/// Chunk sources of a world.
pub(crate) fn build(
    def: &WorldDef,
    threads: usize,
) -> Result<(Option<ChunkGen>, FlatGenerator), String> {
    let (min_y, height) = magnetite_data::dims::height_of(def.id);
    let (cg, flat) = sources(def, threads)?;
    Ok((cg, flat.with_height(min_y, height)))
}

/// Superflat settings with their ids resolved.
pub(crate) fn flat_settings(flat: &Flat, height: i32) -> Result<FlatSettings, String> {
    let biome = &flat.biome;
    let biome =
        magnetite_data::biomes::id_of(biome).ok_or_else(|| format!("unknown biome {biome}"))?;
    let mut layers = Vec::new();
    for (block, height) in &flat.layers {
        let s = magnetite_data::blocks::default_state(block)
            .ok_or_else(|| format!("unknown block {block}"))?;
        layers.extend(std::iter::repeat_n(s, (*height).max(0) as usize));
    }
    layers.truncate(height.max(0) as usize);
    Ok(FlatSettings {
        layers,
        biome,
        sets: flat.structures.clone(),
        lakes: flat.lakes,
        features: flat.features,
        seeded_rings: false,
    })
}

fn sources(def: &WorldDef, threads: usize) -> Result<(Option<ChunkGen>, FlatGenerator), String> {
    let (min_y, max_y) = magnetite_data::dims::y_range(def.id);
    match &def.generator {
        Gen::Debug => Ok((None, FlatGenerator::debug())),
        Gen::Plugin { base, flags } => crate::plugin_gen::build(def, base, *flags, threads),
        Gen::Flat(flat) => {
            let settings = flat_settings(flat, max_y - min_y + 1)?;
            let layers = settings.layers.clone();
            let fast = FlatGenerator::new(layers, settings.biome, min_y, max_y - min_y + 1);
            // Bare layers need no generator threads.
            if settings.only_layers(def.structures) {
                return Ok((None, fast));
            }
            let key = format!(
                "{}/{}/{}/{}",
                def.key,
                def.seed,
                def.structures,
                def.generator.to_json()
            );
            let generator = magnetite_chunkgen::cached_generator(&key, || {
                let source = BiomeSource::Fixed(Biome::named(&flat.biome));
                let range = (min_y, max_y - min_y + 1);
                let mut g =
                    WorldGenerator::superflat(flavor(def), def.seed, source, range, settings)?;
                g.set_structures(def.structures);
                Ok(g)
            })?;
            let stages = crate::plugin_gen::populate_only(def.id, &generator);
            let cg = ChunkGen::with_stages(generator, threads, def.id, stages)?;
            Ok((Some(cg), fast))
        }
        Gen::Noise { settings, biomes } => {
            let key = format!(
                "{}/{}/{}/{settings}/{biomes}",
                def.key, def.seed, def.structures
            );
            let generator = magnetite_chunkgen::cached_generator(&key, || {
                let s = match settings {
                    serde_json::Value::String(name) => NoiseGeneratorSettings::load(name)?,
                    inline => NoiseGeneratorSettings::from_json(&def.key, inline)?,
                };
                let source = BiomeSource::from_json(biomes)?;
                let mut g = WorldGenerator::custom(
                    flavor(def),
                    def.seed,
                    s,
                    source,
                    (min_y, max_y - min_y + 1),
                )?;
                g.set_structures(def.structures);
                Ok(g)
            })?;
            // Block populators plugins add to the world run through these stages.
            let stages = crate::plugin_gen::populate_only(def.id, &generator);
            let cg = ChunkGen::with_stages(generator, threads, def.id, stages)?;
            Ok((Some(cg), FlatGenerator::default()))
        }
    }
}

/// The chunk source of the main world and what reads it.
pub(crate) struct MainWorld {
    /// Generator with threads. None for a flat world.
    pub chunkgen: Option<ChunkGen>,
    /// Flat generator.
    pub generator: FlatGenerator,
    /// Biome lookup of maps.
    pub atlas: Option<crate::atlas::Atlas>,
    /// Water lookup of maps.
    pub water: Option<crate::maps::WaterAt>,
}

impl MainWorld {
    /// Spawn of a new world.
    pub fn spawn(&self, serve: &mut impl Serve) -> [i32; 3] {
        match &self.chunkgen {
            Some(cg) => cg.spawn_point(magnetite_data::dims::type_of(0).has_ceiling, serve),
            None => crate::worlds::flat_spawn(&self.generator),
        }
    }
}

/// Makes the chunk source of the main world.
pub(crate) fn main_world(
    config: &Config,
    worlds: &crate::worlds::Worlds,
    store: &crate::storage::WorldStore,
) -> MainWorld {
    let (chunkgen, generator) = match worlds.get(0) {
        Some(d) => start(config, d),
        None => (None, FlatGenerator::default()),
    };
    let mut out = MainWorld {
        chunkgen,
        generator,
        atlas: None,
        water: None,
    };
    if let Some(cg) = &out.chunkgen {
        cg.set_storage(store.chunks.clone(), store.time.clone());
        let generator = cg.generator().clone();
        let biomes = generator.clone();
        let sea = cg.sea_level();
        let wet = crate::maps::watery_biomes();
        out.water = Some(std::sync::Arc::new(move |x: i32, z: i32| {
            let b = biomes.biome_at(x >> 2, sea >> 2, z >> 2);
            wet.contains(&*b.name)
        }));
        out.atlas = Some(crate::atlas::Atlas {
            generator,
            saved: store.chunks.clone(),
        });
    }
    out
}

/// Starts the generation of the main world.
fn start(config: &Config, def: &WorldDef) -> (Option<ChunkGen>, FlatGenerator) {
    let threads = threads(config);
    match build(def, threads) {
        Ok((Some(cg), flat)) => {
            tracing::info!(
                "Generating the world with seed {} on {threads} threads",
                def.seed
            );
            (Some(cg), flat)
        }
        Ok(none) => none,
        Err(e) => {
            tracing::error!("world generation failed to start, using a flat world: {e}");
            let (min_y, height) = magnetite_data::dims::height_of(def.id);
            (None, FlatGenerator::default().with_height(min_y, height))
        }
    }
}
