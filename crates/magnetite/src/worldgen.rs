use crate::Config;
use crate::worlds::{Env, Gen, WorldDef};
use magnetite_chunkgen::ChunkGen;
use magnetite_world::FlatGenerator;
use magnetite_worldgen::Dimension;
use magnetite_worldgen::biome::BiomeSource;
use magnetite_worldgen::generator::WorldGenerator;
use magnetite_worldgen::settings::NoiseGeneratorSettings;

/// Worldgen threads of the main world, half the cores unless set.
pub(crate) fn threads(config: &Config) -> usize {
    match config.worldgen_threads {
        0 => (std::thread::available_parallelism().map_or(4, |n| n.get()) / 2).max(1),
        n => n,
    }
}

/// The vanilla dimension a world resembles, for raw light and structure rules.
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

/// Chunk sources of a world, vanilla terrain or the flat and debug generators.
pub(crate) fn build(
    def: &WorldDef,
    threads: usize,
) -> Result<(Option<ChunkGen>, FlatGenerator), String> {
    let (min_y, height) = magnetite_data::dims::height_of(def.id);
    let (cg, flat) = sources(def, threads)?;
    Ok((cg, flat.with_height(min_y, height)))
}

fn sources(def: &WorldDef, threads: usize) -> Result<(Option<ChunkGen>, FlatGenerator), String> {
    let (min_y, max_y) = magnetite_data::dims::y_range(def.id);
    match &def.generator {
        Gen::Debug => Ok((None, FlatGenerator::debug())),
        Gen::Plugin { base, flags } => crate::plugin_gen::build(def, base, *flags, threads),
        Gen::Flat { layers, biome } => {
            let biome = magnetite_data::biomes::id_of(biome)
                .ok_or_else(|| format!("unknown biome {biome}"))?;
            let mut states = Vec::new();
            for (block, height) in layers {
                let s = magnetite_data::blocks::default_state(block)
                    .ok_or_else(|| format!("unknown block {block}"))?;
                states.extend(std::iter::repeat_n(s, (*height).max(0) as usize));
            }
            states.truncate((max_y - min_y + 1) as usize);
            Ok((
                None,
                FlatGenerator::new(states, biome, min_y, max_y - min_y + 1),
            ))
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
            let stages = crate::plugin_gen::populate_only(def.id, generator);
            let cg = ChunkGen::with_stages(generator, threads, def.id, stages)?;
            Ok((Some(cg), FlatGenerator::default()))
        }
    }
}

/// Starts the generation of the main world, a flat world has none.
pub(crate) fn start(config: &Config, def: &WorldDef) -> (Option<ChunkGen>, FlatGenerator) {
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
