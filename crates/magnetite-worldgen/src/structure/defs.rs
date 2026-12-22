// Structure and structure set definitions read from the data pack.

use super::jigsaw::{PoolAlias, parse_alias};
use serde_json::Value;
use std::collections::HashSet;
use std::sync::RwLock;

/// Set of biome names.
pub type BiomeSet = HashSet<String>;

fn strip(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

fn add_tag(tag: &str, out: &mut BiomeSet, depth: usize) {
    if depth > 16 {
        return;
    }
    let path = format!("tags/worldgen/biome/{}.json", strip(tag));
    let Some(v) = magnetite_data::files::data_json(&path) else {
        return;
    };
    if let Some(vals) = v.get("values").and_then(Value::as_array) {
        for e in vals {
            let id = e
                .as_str()
                .or_else(|| e.get("id").and_then(Value::as_str))
                .unwrap_or("");
            if let Some(t) = id.strip_prefix('#') {
                add_tag(t, out, depth + 1);
            } else if !id.is_empty() {
                out.insert(norm(id));
            }
        }
    }
}

/// Namespaced form of an id.
pub fn norm(id: &str) -> String {
    if id.contains(':') {
        id.to_owned()
    } else {
        format!("minecraft:{id}")
    }
}

/// Resolves a biome list, tag reference or single id.
pub fn biome_set(v: &Value) -> BiomeSet {
    let mut out = BiomeSet::new();
    let mut one = |s: &str| {
        if let Some(t) = s.strip_prefix('#') {
            add_tag(t, &mut out, 0);
        } else {
            out.insert(norm(s));
        }
    };
    match v {
        Value::String(s) => one(s),
        Value::Array(a) => {
            for e in a {
                if let Some(s) = e.as_str() {
                    one(s);
                }
            }
        }
        _ => {}
    }
    out
}

/// A vertical anchor.
#[derive(Debug, Clone, Copy)]
pub enum Anchor {
    /// Absolute y.
    Absolute(i32),
    /// Offset above the bottom.
    AboveBottom(i32),
    /// Offset below the top.
    BelowTop(i32),
}

impl Anchor {
    fn parse(v: &Value) -> Anchor {
        let g = |k: &str| v.get(k).and_then(Value::as_i64).map(|x| x as i32);
        if let Some(a) = g("absolute") {
            Anchor::Absolute(a)
        } else if let Some(a) = g("above_bottom") {
            Anchor::AboveBottom(a)
        } else {
            Anchor::BelowTop(g("below_top").unwrap_or(0))
        }
    }

    /// Resolves to a y for a dimension range.
    pub fn resolve(&self, min_y: i32, height: i32) -> i32 {
        match *self {
            Anchor::Absolute(y) => y,
            Anchor::AboveBottom(o) => min_y + o,
            Anchor::BelowTop(o) => height - 1 + min_y - o,
        }
    }
}

/// A height provider, constant or uniform.
#[derive(Debug, Clone, Copy)]
pub enum HeightProvider {
    /// Constant anchor.
    Constant(Anchor),
    /// Uniform between two anchors.
    Uniform(Anchor, Anchor),
}

impl HeightProvider {
    fn parse(v: &Value) -> HeightProvider {
        match v.get("type").and_then(Value::as_str).map(strip) {
            Some("uniform") => HeightProvider::Uniform(
                Anchor::parse(v.get("min_inclusive").unwrap_or(&Value::Null)),
                Anchor::parse(v.get("max_inclusive").unwrap_or(&Value::Null)),
            ),
            Some("constant") => {
                HeightProvider::Constant(Anchor::parse(v.get("value").unwrap_or(&Value::Null)))
            }
            _ => HeightProvider::Constant(Anchor::parse(v)),
        }
    }

    /// Samples a y.
    pub fn sample(&self, r: &mut impl crate::random::RandomSource, min_y: i32, height: i32) -> i32 {
        match *self {
            HeightProvider::Constant(a) => a.resolve(min_y, height),
            HeightProvider::Uniform(a, b) => {
                let lo = a.resolve(min_y, height);
                let hi = b.resolve(min_y, height);
                if lo > hi {
                    lo
                } else {
                    r.next_int_bound(hi - lo + 1) + lo
                }
            }
        }
    }
}

/// Terrain adaptation of a structure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Adaptation {
    /// No adaptation.
    None,
    Bury,
    /// Thin beard.
    BeardThin,
    /// Box beard.
    BeardBox,
    Encapsulate,
}

/// Parameters of a jigsaw structure.
#[derive(Debug, Clone)]
pub struct JigsawParams {
    pub start_pool: String,
    /// Start connector name.
    pub start_jigsaw: Option<String>,
    /// Maximum depth.
    pub size: i32,
    pub start_height: HeightProvider,
    /// Expansion hack.
    pub use_expansion_hack: bool,
    /// Heightmap to project to.
    pub project: Option<crate::HeightmapKind>,
    /// Horizontal max distance.
    pub max_h: i32,
    /// Vertical max distance.
    pub max_v: i32,
    /// Pool aliases.
    pub aliases: Vec<PoolAlias>,
    /// Padding at the bottom.
    pub pad_bottom: i32,
    /// Padding at the top.
    pub pad_top: i32,
    /// True when waterlogging is applied.
    pub apply_waterlogging: bool,
}

/// A ruined portal setup.
#[derive(Debug, Clone)]
pub struct PortalSetup {
    /// Placement name.
    pub placement: String,
    pub air_pocket_probability: f32,
    pub mossiness: f32,
    pub can_be_cold: bool,
    pub overgrown: bool,
    pub vines: bool,
    pub replace_with_blackstone: bool,
    pub weight: f32,
}

/// What a structure generates.
#[derive(Debug, Clone)]
pub enum Kind {
    /// Jigsaw assembly.
    Jigsaw(JigsawParams),
    DesertPyramid,
    JungleTemple,
    SwampHut,
    Igloo,
    BuriedTreasure,
    Shipwreck {
        /// Beached variant.
        beached: bool,
    },
    OceanRuin {
        /// Warm variant.
        warm: bool,
        /// Cluster probability.
        cluster: f32,
        /// Large probability.
        large: f32,
    },
    RuinedPortal(Vec<PortalSetup>),
    NetherFossil(HeightProvider),
    EndCity,
    Mineshaft {
        /// Mesa variant.
        mesa: bool,
    },
    /// Nether fortress.
    Fortress,
    Stronghold,
    /// Ocean monument.
    Monument,
    /// Woodland mansion.
    Mansion,
}

/// A structure definition.
#[derive(Debug, Clone)]
pub struct StructureDef {
    /// Registry id with namespace.
    pub id: String,
    /// Generation kind.
    pub kind: Kind,
    /// Allowed biomes.
    pub biomes: BiomeSet,
    /// Generation step name.
    pub step: String,
    /// Terrain adaptation.
    pub adaptation: Adaptation,
}

/// Spread distribution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpreadType {
    /// Uniform.
    Linear,
    Triangular,
}

/// How frequency below one is applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reduction {
    /// Default reducer.
    Default,
    /// Legacy pillager outpost reducer.
    Type1,
    /// Legacy arbitrary salt reducer.
    Type2,
    /// Legacy double reducer.
    Type3,
}

/// A structure set placement.
#[derive(Debug, Clone)]
pub enum Placement {
    /// Random spread on a grid.
    RandomSpread {
        /// Grid spacing in chunks.
        spacing: i32,
        /// Minimum separation in chunks.
        separation: i32,
        /// Spread type.
        spread: SpreadType,
        salt: i32,
        frequency: f32,
        /// Reduction method.
        reduction: Reduction,
        /// Exclusion zone as set id and chunk count.
        exclusion: Option<(String, i32)>,
        locate_offset: (i32, i32, i32),
    },
    ConcentricRings {
        /// Ring distance.
        distance: i32,
        /// Positions in the first ring.
        spread: i32,
        /// Total count.
        count: i32,
        /// Preferred biomes.
        preferred: BiomeSet,
        salt: i32,
        frequency: f32,
        /// Reduction method.
        reduction: Reduction,
        /// Exclusion zone as set id and chunk count.
        exclusion: Option<(String, i32)>,
        locate_offset: (i32, i32, i32),
    },
}

/// A structure set.
#[derive(Debug, Clone)]
pub struct StructureSetDef {
    /// Registry id with namespace.
    pub id: String,
    pub placement: Placement,
    /// Structure indexes with weights.
    pub structures: Vec<(usize, i32)>,
}

/// All structures and sets of the data pack.
#[derive(Debug)]
pub struct Defs {
    /// Structures sorted by id.
    pub structures: Vec<StructureDef>,
    /// Sets sorted by id.
    pub sets: Vec<StructureSetDef>,
}

fn f32_of(v: Option<&Value>, d: f32) -> f32 {
    v.and_then(Value::as_f64).map_or(d, |x| x as f32)
}

fn i32_of(v: Option<&Value>, d: i32) -> i32 {
    v.and_then(Value::as_i64).map_or(d, |x| x as i32)
}

fn parse_kind(v: &Value) -> Option<Kind> {
    let ty = strip(v.get("type")?.as_str()?);
    Some(match ty {
        "jigsaw" => {
            let md = v.get("max_distance_from_center")?;
            let (mh, mv) = match md {
                Value::Number(n) => (n.as_i64()? as i32, 4096),
                o => (
                    i32_of(o.get("horizontal"), 80),
                    i32_of(o.get("vertical"), 4096),
                ),
            };
            let pad = v.get("dimension_padding");
            let (pb, pt) = match pad {
                Some(Value::Number(n)) => (n.as_i64()? as i32, n.as_i64()? as i32),
                Some(o) => (i32_of(o.get("bottom"), 0), i32_of(o.get("top"), 0)),
                None => (0, 0),
            };
            Kind::Jigsaw(JigsawParams {
                start_pool: norm(v.get("start_pool")?.as_str()?),
                start_jigsaw: v.get("start_jigsaw_name").and_then(Value::as_str).map(norm),
                size: i32_of(v.get("size"), 0),
                start_height: HeightProvider::parse(v.get("start_height")?),
                use_expansion_hack: v.get("use_expansion_hack").and_then(Value::as_bool)?,
                project: match v.get("project_start_to_heightmap").and_then(Value::as_str) {
                    Some("WORLD_SURFACE_WG") => Some(crate::HeightmapKind::WorldSurfaceWg),
                    Some("OCEAN_FLOOR_WG") => Some(crate::HeightmapKind::OceanFloorWg),
                    _ => None,
                },
                max_h: mh,
                max_v: mv,
                aliases: v
                    .get("pool_aliases")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(parse_alias).collect())
                    .unwrap_or_default(),
                pad_bottom: pb,
                pad_top: pt,
                apply_waterlogging: v
                    .get("liquid_settings")
                    .and_then(Value::as_str)
                    .is_none_or(|s| s != "ignore_waterlogging"),
            })
        }
        "desert_pyramid" => Kind::DesertPyramid,
        "jungle_temple" => Kind::JungleTemple,
        "swamp_hut" => Kind::SwampHut,
        "igloo" => Kind::Igloo,
        "buried_treasure" => Kind::BuriedTreasure,
        "shipwreck" => Kind::Shipwreck {
            beached: v
                .get("is_beached")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        },
        "ocean_ruin" => Kind::OceanRuin {
            warm: v.get("biome_temp").and_then(Value::as_str) == Some("warm"),
            cluster: f32_of(v.get("cluster_probability"), 0.0),
            large: f32_of(v.get("large_probability"), 0.0),
        },
        "ruined_portal" => Kind::RuinedPortal(
            v.get("setups")?
                .as_array()?
                .iter()
                .map(|s| PortalSetup {
                    placement: s
                        .get("placement")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                    air_pocket_probability: f32_of(s.get("air_pocket_probability"), 0.0),
                    mossiness: f32_of(s.get("mossiness"), 0.0),
                    can_be_cold: s
                        .get("can_be_cold")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    overgrown: s.get("overgrown").and_then(Value::as_bool).unwrap_or(false),
                    vines: s.get("vines").and_then(Value::as_bool).unwrap_or(false),
                    replace_with_blackstone: s
                        .get("replace_with_blackstone")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    weight: f32_of(s.get("weight"), 1.0),
                })
                .collect(),
        ),
        "nether_fossil" => Kind::NetherFossil(HeightProvider::parse(v.get("height")?)),
        "end_city" => Kind::EndCity,
        "mineshaft" => Kind::Mineshaft {
            mesa: v.get("mineshaft_type").and_then(Value::as_str) == Some("mesa"),
        },
        "fortress" => Kind::Fortress,
        "stronghold" => Kind::Stronghold,
        "ocean_monument" => Kind::Monument,
        "woodland_mansion" => Kind::Mansion,
        _ => return None,
    })
}

fn parse_reduction(v: Option<&Value>) -> Reduction {
    match v.and_then(Value::as_str) {
        Some("legacy_type_1") => Reduction::Type1,
        Some("legacy_type_2") => Reduction::Type2,
        Some("legacy_type_3") => Reduction::Type3,
        _ => Reduction::Default,
    }
}

fn parse_placement(v: &Value) -> Option<Placement> {
    let ty = strip(v.get("type")?.as_str()?);
    let off = v
        .get("locate_offset")
        .and_then(Value::as_array)
        .map_or((0, 0, 0), |a| {
            let g = |i: usize| a.get(i).and_then(Value::as_i64).unwrap_or(0) as i32;
            (g(0), g(1), g(2))
        });
    let salt = i32_of(v.get("salt"), 0);
    let frequency = f32_of(v.get("frequency"), 1.0);
    let reduction = parse_reduction(v.get("frequency_reduction_method"));
    let exclusion = v.get("exclusion_zone").map(|z| {
        (
            norm(z.get("other_set").and_then(Value::as_str).unwrap_or("")),
            i32_of(z.get("chunk_count"), 1),
        )
    });
    match ty {
        "random_spread" => Some(Placement::RandomSpread {
            spacing: i32_of(v.get("spacing"), 0),
            separation: i32_of(v.get("separation"), 0),
            spread: if v.get("spread_type").and_then(Value::as_str) == Some("triangular") {
                SpreadType::Triangular
            } else {
                SpreadType::Linear
            },
            salt,
            frequency,
            reduction,
            exclusion,
            locate_offset: off,
        }),
        "concentric_rings" => Some(Placement::ConcentricRings {
            distance: i32_of(v.get("distance"), 0),
            spread: i32_of(v.get("spread"), 0),
            count: i32_of(v.get("count"), 0),
            preferred: biome_set(v.get("preferred_biomes").unwrap_or(&Value::Null)),
            salt,
            frequency,
            reduction,
            exclusion,
            locate_offset: off,
        }),
        _ => None,
    }
}

static DEFS: RwLock<Option<&'static Defs>> = RwLock::new(None);

/// Drops the definitions so the next use reads them again.
pub(crate) fn forget() {
    *DEFS.write().unwrap_or_else(|e| e.into_inner()) = None;
}

impl Defs {
    /// The shared definitions.
    pub fn get() -> &'static Defs {
        if let Some(d) = *DEFS.read().unwrap_or_else(|e| e.into_inner()) {
            return d;
        }
        let mut defs = DEFS.write().unwrap_or_else(|e| e.into_inner());
        defs.get_or_insert_with(|| Box::leak(Box::new(Defs::load())))
    }

    fn load() -> Defs {
        let mut structures = Vec::new();
        for path in magnetite_data::files::list("worldgen/structure/") {
            let Some(v) = magnetite_data::files::data_json(&path) else {
                continue;
            };
            let name = path
                .trim_start_matches("worldgen/structure/")
                .trim_end_matches(".json");
            let Some(kind) = parse_kind(&v) else {
                continue;
            };
            structures.push(StructureDef {
                id: norm(name),
                kind,
                biomes: biome_set(v.get("biomes").unwrap_or(&Value::Null)),
                step: v
                    .get("step")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                adaptation: match v.get("terrain_adaptation").and_then(Value::as_str) {
                    Some("bury") => Adaptation::Bury,
                    Some("beard_thin") => Adaptation::BeardThin,
                    Some("beard_box") => Adaptation::BeardBox,
                    Some("encapsulate") => Adaptation::Encapsulate,
                    _ => Adaptation::None,
                },
            });
        }
        let mut sets = Vec::new();
        for path in magnetite_data::files::list("worldgen/structure_set/") {
            let Some(v) = magnetite_data::files::data_json(&path) else {
                continue;
            };
            let name = path
                .trim_start_matches("worldgen/structure_set/")
                .trim_end_matches(".json");
            let Some(placement) = v.get("placement").and_then(parse_placement) else {
                continue;
            };
            let list = v
                .get("structures")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|e| {
                            let id = norm(e.get("structure")?.as_str()?);
                            let idx = structures.iter().position(|s| s.id == id)?;
                            Some((idx, i32_of(e.get("weight"), 1)))
                        })
                        .collect()
                })
                .unwrap_or_default();
            sets.push(StructureSetDef {
                id: norm(name),
                placement,
                structures: list,
            });
        }
        Defs { structures, sets }
    }

    /// Ordinal of a generation step name.
    pub fn step_ordinal(&self, step: &str) -> i32 {
        const STEPS: [&str; 11] = [
            "raw_generation",
            "lakes",
            "local_modifications",
            "underground_structures",
            "surface_structures",
            "strongholds",
            "underground_ores",
            "underground_decoration",
            "fluid_springs",
            "vegetal_decoration",
            "top_layer_modification",
        ];
        STEPS.iter().position(|s| *s == step).unwrap_or(0) as i32
    }

    /// Index of a structure among the structures of its step.
    pub fn index_in_step(&self, structure: usize) -> i32 {
        let step = self.step_ordinal(&self.structures[structure].step);
        self.structures[..structure]
            .iter()
            .filter(|s| self.step_ordinal(&s.step) == step)
            .count() as i32
    }

    /// Index of a structure by id.
    pub fn structure_index(&self, id: &str) -> Option<usize> {
        let id = norm(id);
        self.structures.iter().position(|s| s.id == id)
    }

    /// Index of a set by id.
    pub fn set_index(&self, id: &str) -> Option<usize> {
        let id = norm(id);
        self.sets.iter().position(|s| s.id == id)
    }
}
