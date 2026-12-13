use crate::density::{Compiler, SamplerRef};
use crate::noise::NoiseStack;
use crate::random::{PositionalRandomFactory, RandomSource};
use crate::settings::NoiseGeneratorSettings;
use crate::surface::GenContext;
use std::sync::{Arc, Mutex};

type Res<T> = Result<T, String>;

/// Compiled samplers of the aquifer configuration.
pub(crate) struct AquiferSamplers {
    pub barrier: SamplerRef,
    pub floodedness: SamplerRef,
    pub spread: SamplerRef,
    pub lava: SamplerRef,
    pub exclusion: SamplerRef,
    pub surface_level: SamplerRef,
}

/// Compiled samplers of the noise router.
pub struct Router {
    pub temperature: SamplerRef,
    pub vegetation: SamplerRef,
    /// Continentalness.
    pub continents: SamplerRef,
    pub erosion: SamplerRef,
    pub depth: SamplerRef,
    pub ridges: SamplerRef,
    pub chunk_surface_level: SamplerRef,
    pub final_density: SamplerRef,
}

/// Seed dependent generation state shared by all chunks of a world.
pub struct RandomState {
    seed: i64,
    settings: NoiseGeneratorSettings,
    anchors: GenContext,
    router: Router,
    aquifer: Option<AquiferSamplers>,
    aquifer_factory: PositionalRandomFactory,
    root_factory: PositionalRandomFactory,
    compiler: Mutex<Compiler>,
}

impl RandomState {
    /// Builds the state for a seed and noise settings, with vertical anchors over the noise height range.
    pub fn new(seed: i64, settings: NoiseGeneratorSettings) -> Res<Self> {
        let (min_y, height) = (settings.min_y, settings.height);
        Self::for_height(seed, settings, min_y, height)
    }

    /// Builds the state for a world whose build range limits where vertical anchors resolve.
    pub fn for_height(
        seed: i64,
        settings: NoiseGeneratorSettings,
        min_y: i32,
        height: i32,
    ) -> Res<Self> {
        let anchors = GenContext {
            min_y: min_y.max(settings.min_y),
            height: height.min(settings.height),
            sea_level: settings.sea_level,
        };
        let mut c = Compiler::new(
            seed,
            settings.legacy_random_source,
            [anchors.min_y, anchors.height, anchors.sea_level],
        );
        let compile = |c: &mut Compiler, v: &serde_json::Value| -> Res<SamplerRef> {
            let id = c.parse(v)?;
            c.sampler(id)
        };
        let r = &settings.router;
        let router = Router {
            temperature: compile(&mut c, &r.temperature)?,
            vegetation: compile(&mut c, &r.vegetation)?,
            continents: compile(&mut c, &r.continents)?,
            erosion: compile(&mut c, &r.erosion)?,
            depth: compile(&mut c, &r.depth)?,
            ridges: compile(&mut c, &r.ridges)?,
            chunk_surface_level: compile(&mut c, &r.chunk_surface_level)?,
            final_density: compile(&mut c, &r.final_density)?,
        };
        let aquifer = settings
            .aquifers
            .as_ref()
            .map(|a| {
                Ok::<_, String>(AquiferSamplers {
                    barrier: compile(&mut c, &a.barrier)?,
                    floodedness: compile(&mut c, &a.fluid_level_floodedness)?,
                    spread: compile(&mut c, &a.fluid_level_spread)?,
                    lava: compile(&mut c, &a.lava)?,
                    exclusion: compile(&mut c, &a.exclusion)?,
                    surface_level: compile(&mut c, &a.surface_level)?,
                })
            })
            .transpose()?;
        let aquifer_factory = c
            .factory()
            .from_hash_of("minecraft:aquifer")
            .fork_positional();
        Ok(Self {
            seed,
            settings,
            anchors,
            router,
            aquifer,
            aquifer_factory,
            root_factory: c.factory(),
            compiler: Mutex::new(c),
        })
    }

    /// The root positional random factory of the state.
    pub fn root_factory(&self) -> PositionalRandomFactory {
        self.root_factory
    }

    /// Positional factory for a named random.
    pub fn positional_for(&self, name: &str) -> PositionalRandomFactory {
        self.root_factory.from_hash_of(name).fork_positional()
    }

    /// Compiles an inline or referenced density function.
    pub fn sampler_from_json(&self, v: &serde_json::Value) -> Res<SamplerRef> {
        let mut c = self.compiler.lock().unwrap_or_else(|e| e.into_inner());
        let id = c.parse(v)?;
        c.sampler(id)
    }
    /// The world seed.
    pub fn seed(&self) -> i64 {
        self.seed
    }

    /// Height range and sea level that vertical anchors resolve against.
    pub(crate) fn anchors(&self) -> GenContext {
        self.anchors
    }

    /// The noise settings.
    pub fn settings(&self) -> &NoiseGeneratorSettings {
        &self.settings
    }

    /// The compiled router.
    pub fn router(&self) -> &Router {
        &self.router
    }

    pub(crate) fn aquifer_samplers(&self) -> Option<&AquiferSamplers> {
        self.aquifer.as_ref()
    }

    pub(crate) fn aquifer_factory(&self) -> PositionalRandomFactory {
        self.aquifer_factory
    }

    /// Compiles a registered density function by name.
    pub fn sampler_for(&self, name: &str) -> Res<SamplerRef> {
        let mut c = self.compiler.lock().unwrap_or_else(|e| e.into_inner());
        let id = c.named(name)?;
        c.sampler(id)
    }

    /// The noise instance for a registered noise name.
    pub fn noise(&self, name: &str) -> Res<Arc<NoiseStack>> {
        let mut c = self.compiler.lock().unwrap_or_else(|e| e.into_inner());
        c.noise(name)
    }
}
