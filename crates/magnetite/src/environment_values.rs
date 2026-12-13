// Values of environment attributes, the modifiers that change them and their debug text.

use magnetite_command::snbt::java_float;
use serde_json::Value as Json;
use std::fmt::Write as _;

/// Value type of an attribute, like AttributeTypes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Bool,
    TriState,
    Float,
    /// A float in degrees.
    Angle,
    /// Red, green and blue from zero to one.
    Rgb,
    /// Red, green, blue and alpha from zero to one.
    Argb,
    MoonPhase,
    Activity,
    BedRule,
    Particle,
    /// A list of ambient particles.
    Particles,
    Music,
    Sounds,
    Spawns,
}

/// One registered attribute, like EnvironmentAttribute.
pub(crate) struct Attr {
    /// Registry id.
    pub(crate) id: &'static str,
    pub(crate) kind: Kind,
    /// Default value in data pack form.
    pub(crate) default: &'static str,
    /// Lowest and highest float value, like AttributeRange.
    pub(crate) range: Option<(f32, f32)>,
    /// Biomes and positions may change it.
    pub(crate) positional: bool,
    /// Biome values blend into each other, like spatiallyInterpolated.
    pub(crate) blended: bool,
}

impl Attr {
    const fn new(id: &'static str, kind: Kind, default: &'static str) -> Self {
        Attr {
            id,
            kind,
            default,
            range: None,
            positional: true,
            blended: false,
        }
    }

    const fn blended(self) -> Self {
        Attr {
            blended: true,
            ..self
        }
    }

    const fn range(self, range: (f32, f32)) -> Self {
        Attr {
            range: Some(range),
            ..self
        }
    }

    const fn fixed(self) -> Self {
        Attr {
            positional: false,
            ..self
        }
    }
}

const UNIT: (f32, f32) = (0.0, 1.0);
const NON_NEGATIVE: (f32, f32) = (0.0, f32::INFINITY);
const SLEEP_WHEN_DARK: &str = r#"{"can_sleep":"when_dark","can_set_spawn":"always","error_message":{"translate":"block.minecraft.bed.no_sleep"}}"#;
const DESTROY_ON_LEAVE: &str = r#"{"can_sleep":"when_dark","can_set_spawn":"never","destroy_on_leave":true,"error_message":{"translate":"block.minecraft.bed.no_sleep"}}"#;

/// Every environment attribute in registry order, like EnvironmentAttributes.
pub(crate) static ATTRS: &[Attr] = &[
    Attr::new("minecraft:visual/fog_color", Kind::Rgb, "\"#000000\"").blended(),
    Attr::new("minecraft:visual/fog_start_distance", Kind::Float, "0.0").blended(),
    Attr::new("minecraft:visual/fog_end_distance", Kind::Float, "1024.0")
        .range(NON_NEGATIVE)
        .blended(),
    Attr::new(
        "minecraft:visual/sky_fog_end_distance",
        Kind::Float,
        "512.0",
    )
    .range(NON_NEGATIVE)
    .blended(),
    Attr::new(
        "minecraft:visual/cloud_fog_end_distance",
        Kind::Float,
        "2048.0",
    )
    .range(NON_NEGATIVE)
    .blended(),
    Attr::new("minecraft:visual/water_fog_color", Kind::Rgb, "\"#050533\"").blended(),
    Attr::new(
        "minecraft:visual/water_fog_start_distance",
        Kind::Float,
        "-8.0",
    )
    .blended(),
    Attr::new(
        "minecraft:visual/water_fog_end_distance",
        Kind::Float,
        "96.0",
    )
    .range(NON_NEGATIVE)
    .blended(),
    Attr::new("minecraft:visual/sky_color", Kind::Rgb, "\"#000000\"").blended(),
    Attr::new(
        "minecraft:visual/sunrise_sunset_color",
        Kind::Argb,
        "\"#00000000\"",
    )
    .blended(),
    Attr::new("minecraft:visual/cloud_color", Kind::Argb, "\"#00000000\"").blended(),
    Attr::new("minecraft:visual/cloud_height", Kind::Float, "192.33").blended(),
    Attr::new("minecraft:visual/sun_angle", Kind::Angle, "0.0").blended(),
    Attr::new("minecraft:visual/moon_angle", Kind::Angle, "0.0").blended(),
    Attr::new("minecraft:visual/star_angle", Kind::Angle, "0.0").blended(),
    Attr::new(
        "minecraft:visual/moon_phase",
        Kind::MoonPhase,
        "\"full_moon\"",
    ),
    Attr::new("minecraft:visual/star_brightness", Kind::Float, "0.0")
        .range(UNIT)
        .blended(),
    Attr::new("minecraft:visual/has_sky_occluder", Kind::Bool, "false"),
    Attr::new(
        "minecraft:visual/block_light_tint",
        Kind::Rgb,
        "\"#ffd88c\"",
    )
    .blended(),
    Attr::new("minecraft:visual/sky_light_color", Kind::Rgb, "\"#ffffff\"").blended(),
    Attr::new("minecraft:visual/sky_light_factor", Kind::Float, "1.0")
        .range(UNIT)
        .blended(),
    Attr::new(
        "minecraft:visual/night_vision_color",
        Kind::Rgb,
        "\"#999999\"",
    )
    .blended(),
    Attr::new(
        "minecraft:visual/ambient_light_color",
        Kind::Rgb,
        "\"#000000\"",
    )
    .blended(),
    Attr::new(
        "minecraft:visual/default_dripstone_particle",
        Kind::Particle,
        r#"{"type":"minecraft:dripping_dripstone_water"}"#,
    ),
    Attr::new("minecraft:visual/ambient_particles", Kind::Particles, "[]"),
    Attr::new("minecraft:audio/background_music", Kind::Music, "{}"),
    Attr::new("minecraft:audio/music_volume", Kind::Float, "1.0").range(UNIT),
    Attr::new("minecraft:audio/ambient_sounds", Kind::Sounds, "{}"),
    Attr::new("minecraft:audio/firefly_bush_sounds", Kind::Bool, "false"),
    Attr::new("minecraft:gameplay/sky_light_level", Kind::Float, "15.0")
        .range((0.0, 15.0))
        .fixed(),
    Attr::new("minecraft:gameplay/can_start_raid", Kind::Bool, "true"),
    Attr::new("minecraft:gameplay/water_evaporates", Kind::Bool, "false"),
    Attr::new(
        "minecraft:gameplay/bed_rule",
        Kind::BedRule,
        SLEEP_WHEN_DARK,
    ),
    Attr::new(
        "minecraft:gameplay/straw_bed_rule",
        Kind::BedRule,
        DESTROY_ON_LEAVE,
    ),
    Attr::new(
        "minecraft:gameplay/respawn_anchor_works",
        Kind::Bool,
        "false",
    ),
    Attr::new(
        "minecraft:gameplay/nether_portal_spawns_piglin",
        Kind::Bool,
        "false",
    ),
    Attr::new("minecraft:gameplay/fast_lava", Kind::Bool, "false").fixed(),
    Attr::new(
        "minecraft:gameplay/increased_fire_burnout",
        Kind::Bool,
        "false",
    ),
    Attr::new(
        "minecraft:gameplay/eyeblossom_open",
        Kind::TriState,
        "\"default\"",
    ),
    Attr::new(
        "minecraft:gameplay/turtle_egg_hatch_chance",
        Kind::Float,
        "0.002",
    )
    .range(UNIT),
    Attr::new("minecraft:gameplay/piglins_zombify", Kind::Bool, "true"),
    Attr::new("minecraft:gameplay/snow_golem_melts", Kind::Bool, "false"),
    Attr::new("minecraft:gameplay/creaking_active", Kind::Bool, "false"),
    Attr::new(
        "minecraft:gameplay/surface_slime_spawn_chance",
        Kind::Float,
        "0.0",
    )
    .range(UNIT),
    Attr::new(
        "minecraft:gameplay/cat_waking_up_gift_chance",
        Kind::Float,
        "0.0",
    )
    .range(UNIT),
    Attr::new("minecraft:gameplay/bees_stay_in_hive", Kind::Bool, "false"),
    Attr::new("minecraft:gameplay/monsters_burn", Kind::Bool, "false"),
    Attr::new(
        "minecraft:gameplay/can_pillager_patrol_spawn",
        Kind::Bool,
        "true",
    ),
    Attr::new(
        "minecraft:gameplay/natural_mob_spawns",
        Kind::Spawns,
        r#"{"spawns_by_category":{},"spawn_costs":{}}"#,
    ),
    Attr::new(
        "minecraft:gameplay/creature_world_gen_spawn_probability",
        Kind::Float,
        "0.1",
    )
    .range((0.0, 0.999_999_9)),
    Attr::new(
        "minecraft:gameplay/villager_activity",
        Kind::Activity,
        "\"minecraft:idle\"",
    ),
    Attr::new(
        "minecraft:gameplay/baby_villager_activity",
        Kind::Activity,
        "\"minecraft:idle\"",
    ),
];

/// Index of an attribute by id, the minecraft namespace assumed when missing.
pub(crate) fn index_of(id: &str) -> Option<usize> {
    let full = full_id(id);
    ATTRS.iter().position(|a| a.id == full)
}

/// The default value of an attribute, like EnvironmentAttribute.defaultValue.
pub(crate) fn default_value(attr: usize) -> Val {
    static D: std::sync::OnceLock<Vec<Val>> = std::sync::OnceLock::new();
    D.get_or_init(|| {
        ATTRS
            .iter()
            .map(|a| {
                let json = serde_json::from_str(a.default).unwrap_or(Json::Null);
                parse(a.kind, &json).unwrap_or(Val::Bool(false))
            })
            .collect()
    })[attr]
        .clone()
}

/// A value clamped into the range of its attribute, like EnvironmentAttribute.sanitizeValue.
pub(crate) fn sanitize(attr: usize, v: Val) -> Val {
    match (ATTRS[attr].range, v) {
        (Some((lo, hi)), Val::Float(f)) if !(lo..=hi).contains(&f) => Val::Float(f.clamp(lo, hi)),
        (_, v) => v,
    }
}

/// A value or modifier argument, like the objects vanilla attribute types hold.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Val {
    Bool(bool),
    Float(f32),
    Vec3([f32; 3]),
    /// Red, green, blue and alpha.
    Vec4([f32; 4]),
    /// A Java enum constant by its serialized name.
    Enum(&'static str),
    /// An activity id.
    Activity(String),
    /// A particle type id.
    Particle(String),
    /// Ambient particle types with their chances.
    Particles(Vec<(String, f32)>),
    Music(Box<Music>),
    Sounds(Box<Sounds>),
    Bed(Box<Bed>),
    Spawns(Box<Spawns>),
    /// A float and the share it blends in, like FloatWithAlpha.
    Alpha(f32, f32),
    /// Brightness and factor, like ColorModifier.BlendToGray.
    Gray(f32, f32),
}

/// A music choice, like Music.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Song {
    sound: String,
    min_delay: i32,
    max_delay: i32,
    replace: bool,
}

/// Background music, like BackgroundMusic.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Music {
    default: Option<Song>,
    creative: Option<Song>,
    underwater: Option<Song>,
}

/// Cave mood sounds, like AmbientMoodSettings.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Mood {
    sound: String,
    tick_delay: i32,
    search: i32,
    offset: f64,
}

/// Ambient sounds, like AmbientSounds.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Sounds {
    looped: Option<String>,
    mood: Option<Mood>,
    additions: Vec<(String, f64)>,
}

/// Rules of a bed, like BedRule.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Bed {
    sleep: &'static str,
    set_spawn: &'static str,
    destroy_on_use: bool,
    destroy_on_leave: bool,
    /// Plain text of the error message.
    error: Option<String>,
}

/// One weighted spawn, like MobSpawnSettings.SpawnerData.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Spawner {
    entity: String,
    min: i32,
    max: i32,
    /// Int provider type of the count.
    provider: String,
    weight: i32,
}

/// Natural mob spawns, like MobSpawnSettings.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Spawns {
    categories: Vec<(String, Vec<Spawner>)>,
    /// Entity, energy budget and charge.
    costs: Vec<(String, f64, f64)>,
}

/// Mob categories in enum order, like MobCategory.values.
const CATEGORIES: [&str; 8] = [
    "monster",
    "creature",
    "ambient",
    "axolotls",
    "underground_water_creature",
    "water_creature",
    "water_ambient",
    "misc",
];
const TRI_STATES: [&str; 3] = ["true", "false", "default"];
const MOON_PHASES: [&str; 8] = [
    "full_moon",
    "waning_gibbous",
    "third_quarter",
    "waning_crescent",
    "new_moon",
    "waxing_crescent",
    "first_quarter",
    "waxing_gibbous",
];
const BED_RULES: [&str; 3] = ["always", "when_dark", "never"];

/// A modifier operation, like AttributeModifier.OperationId.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Op {
    Override,
    AlphaBlend,
    Add,
    Subtract,
    Multiply,
    BlendToGray,
    Minimum,
    Maximum,
    And,
    Nand,
    Or,
    Nor,
    Xor,
    Xnor,
    Append,
    Overlay,
}

const OPS: [(Op, &str); 16] = [
    (Op::Override, "override"),
    (Op::AlphaBlend, "alpha_blend"),
    (Op::Add, "add"),
    (Op::Subtract, "subtract"),
    (Op::Multiply, "multiply"),
    (Op::BlendToGray, "blend_to_gray"),
    (Op::Minimum, "minimum"),
    (Op::Maximum, "maximum"),
    (Op::And, "and"),
    (Op::Nand, "nand"),
    (Op::Or, "or"),
    (Op::Nor, "nor"),
    (Op::Xor, "xor"),
    (Op::Xnor, "xnor"),
    (Op::Append, "append"),
    (Op::Overlay, "overlay"),
];

impl Op {
    /// Serialized name.
    pub(crate) fn name(self) -> &'static str {
        OPS.iter()
            .find(|(o, _)| *o == self)
            .map_or("override", |(_, n)| n)
    }

    /// Operation of a serialized name.
    pub(crate) fn parse(name: &str) -> Option<Op> {
        OPS.iter().find(|(_, n)| *n == name).map(|(o, _)| *o)
    }
}

/// A modifier with its argument, like EnvironmentAttributeMap.Entry.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Entry {
    pub(crate) op: Op,
    pub(crate) arg: Val,
}

impl Entry {
    /// Reads a map entry, a bare value first and a modifier with an argument after, like the either codec.
    pub(crate) fn parse(kind: Kind, v: &Json) -> Option<Entry> {
        if let Some(arg) = parse(kind, v) {
            return Some(Entry {
                op: Op::Override,
                arg,
            });
        }
        let op = Op::parse(v.get("modifier")?.as_str()?)?;
        let arg = parse_arg(kind, op, v.get("argument")?)?;
        Some(Entry { op, arg })
    }

    /// The value after this entry, like Entry.applyModifier.
    pub(crate) fn apply(&self, subject: &Val) -> Val {
        apply(self.op, subject, &self.arg)
    }

    /// Debug text of the modifier, like EnvironmentAttributeDebugFormat.describeModifier.
    pub(crate) fn describe(&self) -> String {
        describe_modifier(self.op, &self.arg)
    }
}

/// Debug text of a modifier and its argument.
pub(crate) fn describe_modifier(op: Op, arg: &Val) -> String {
    format!("{}({})", op.name(), describe(arg))
}

fn full_id(s: &str) -> String {
    if s.contains(':') {
        s.to_owned()
    } else {
        format!("minecraft:{s}")
    }
}

fn int(v: &Json) -> Option<i32> {
    v.as_i64()
        .or_else(|| v.as_f64().map(|f| f as i64))
        .and_then(|n| i32::try_from(n).ok())
}

fn float(v: &Json) -> Option<f32> {
    v.as_f64().map(|f| f as f32)
}

fn unit(v: &Json) -> Option<f32> {
    float(v).filter(|f| (0.0..=1.0).contains(f))
}

// A true or false value, a number in the inline definitions of commands.
fn truth(v: &Json) -> Option<bool> {
    v.as_bool().or_else(|| v.as_i64().map(|n| n as i8 != 0))
}

fn flag(v: &Json, key: &str) -> Option<bool> {
    v.get(key).map_or(Some(false), truth)
}

fn named(names: &[&'static str], s: &str) -> Option<&'static str> {
    names.iter().copied().find(|n| *n == s)
}

/// A color channel from zero to one, like ARGB.from8BitChannel.
fn channel(c: u32) -> f32 {
    (c & 0xFF) as f32 / 255.0
}

/// Red, green and blue of a packed color, like ARGB.vector3fFromRGB24.
pub(crate) fn rgb24(c: u32) -> [f32; 3] {
    [channel(c >> 16), channel(c >> 8), channel(c)]
}

/// Red, green, blue and alpha of a packed color, like ARGB.vector4fFromARGB32.
pub(crate) fn argb32(c: u32) -> [f32; 4] {
    [
        channel(c >> 16),
        channel(c >> 8),
        channel(c),
        channel(c >> 24),
    ]
}

/// A packed color from channels, like ARGB.colorFromFloat.
pub(crate) fn color_from_float(a: f32, r: f32, g: f32, b: f32) -> u32 {
    let c = |v: f32| ((v * 255.0).floor() as i32 as u32) & 0xFF;
    (c(a) << 24) | (c(r) << 16) | (c(g) << 8) | c(b)
}

/// A packed color with its alpha replaced, like ARGB.color with a float alpha.
pub(crate) fn with_alpha(alpha: f32, rgb: u32) -> u32 {
    ((((alpha * 255.0).floor() as i32 as u32) & 0xFF) << 24) | (rgb & 0xFF_FFFF)
}

fn hex(s: &str, digits: usize) -> Option<u32> {
    let h = s.strip_prefix('#')?;
    if h.len() != digits || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(h, 16).ok()
}

fn floats<const N: usize>(v: &Json) -> Option<[f32; N]> {
    let a = v.as_array().filter(|a| a.len() == N)?;
    let mut out = [0.0; N];
    for (o, x) in out.iter_mut().zip(a) {
        *o = float(x)?;
    }
    Some(out)
}

fn rgb(v: &Json) -> Option<[f32; 3]> {
    match v {
        Json::String(s) => hex(s, 6).map(rgb24),
        Json::Number(_) => int(v).map(|c| rgb24(c as u32)),
        _ => floats(v),
    }
}

fn argb(v: &Json) -> Option<[f32; 4]> {
    match v {
        Json::String(s) => hex(s, 8).map(argb32),
        Json::Number(_) => int(v).map(|c| argb32(c as u32)),
        _ => floats(v),
    }
}

fn particle_type(v: &Json) -> Option<String> {
    Some(full_id(v.get("type")?.as_str()?))
}

// A sound event holder by registered name, like Holder.getRegisteredName.
fn sound(v: &Json) -> Option<String> {
    match v {
        Json::String(s) => Some(full_id(s)),
        Json::Object(o) if o.contains_key("sound_id") => Some("[unregistered]".into()),
        _ => None,
    }
}

fn song(v: &Json) -> Option<Song> {
    Some(Song {
        sound: sound(v.get("sound")?)?,
        min_delay: int(v.get("min_delay")?)?,
        max_delay: int(v.get("max_delay")?)?,
        replace: flag(v, "replace_current_music")?,
    })
}

fn music(v: &Json) -> Option<Music> {
    let o = v.as_object()?;
    let pick = |k: &str| match o.get(k) {
        None => Some(None),
        Some(s) => song(s).map(Some),
    };
    Some(Music {
        default: pick("default")?,
        creative: pick("creative")?,
        underwater: pick("underwater")?,
    })
}

fn addition(v: &Json) -> Option<(String, f64)> {
    Some((sound(v.get("sound")?)?, v.get("tick_chance")?.as_f64()?))
}

fn sounds(v: &Json) -> Option<Sounds> {
    let o = v.as_object()?;
    let looped = match o.get("loop") {
        None => None,
        Some(s) => Some(sound(s)?),
    };
    let mood = match o.get("mood") {
        None => None,
        Some(m) => Some(Mood {
            sound: sound(m.get("sound")?)?,
            tick_delay: int(m.get("tick_delay")?)?,
            search: int(m.get("block_search_extent")?)?,
            offset: m.get("offset")?.as_f64()?,
        }),
    };
    // A single addition may stand without a list, like compactListCodec.
    let additions = match o.get("additions") {
        None => Vec::new(),
        Some(Json::Array(a)) => a.iter().map(addition).collect::<Option<_>>()?,
        Some(one) => vec![addition(one)?],
    };
    Some(Sounds {
        looped,
        mood,
        additions,
    })
}

fn bed(v: &Json) -> Option<Bed> {
    let rule = |k: &str| named(&BED_RULES, v.get(k)?.as_str()?);
    let error = v
        .get("error_message")
        .map(|m| magnetite_command::lang::render(&magnetite_text::Component::from_json(m)));
    Some(Bed {
        sleep: rule("can_sleep")?,
        set_spawn: rule("can_set_spawn")?,
        destroy_on_use: flag(v, "destroy_on_use")?,
        destroy_on_leave: flag(v, "destroy_on_leave")?,
        error,
    })
}

// Lowest and highest count with the provider type, like IntProvider minInclusive and maxInclusive.
fn count(v: &Json, depth: u32) -> Option<(i32, i32, String)> {
    if let Some(n) = int(v) {
        return Some((n, n, "minecraft:constant".into()));
    }
    let ty = full_id(v.get("type")?.as_str()?);
    let num = |k: &str| v.get(k).and_then(int);
    let (lo, hi) = match ty.as_str() {
        "minecraft:constant" => {
            let n = num("value")?;
            (n, n)
        }
        "minecraft:clamped" if depth < 8 => {
            let (a, b, _) = count(v.get("source")?, depth + 1)?;
            (num("min_inclusive")?.max(a), num("max_inclusive")?.min(b))
        }
        "minecraft:weighted_list" if depth < 8 => {
            let all: Vec<(i32, i32, String)> = v
                .get("distribution")?
                .as_array()?
                .iter()
                .map(|e| count(e.get("data")?, depth + 1))
                .collect::<Option<_>>()?;
            let lo = all.iter().map(|e| e.0).min()?;
            let hi = all.iter().map(|e| e.1).max()?;
            (lo, hi)
        }
        _ => (
            num("min_inclusive").or_else(|| num("min"))?,
            num("max_inclusive").or_else(|| num("max"))?,
        ),
    };
    Some((lo, hi, ty))
}

fn spawner(v: &Json) -> Option<Spawner> {
    let (min, max, provider) = count(v.get("count")?, 0)?;
    Some(Spawner {
        entity: full_id(v.get("type")?.as_str()?),
        min,
        max,
        provider,
        weight: int(v.get("weight")?)?,
    })
}

fn spawns(v: &Json) -> Option<Spawns> {
    let by_category = v.get("spawns_by_category")?.as_object()?;
    let costs = v.get("spawn_costs")?.as_object()?;
    let categories = by_category
        .iter()
        .filter_map(|(k, list)| {
            let cat = named(&CATEGORIES, k)?;
            let list = list.as_array()?.iter().filter_map(spawner).collect();
            Some((cat.to_owned(), list))
        })
        .collect();
    let costs = costs
        .iter()
        .filter_map(|(k, c)| {
            Some((
                full_id(k),
                c.get("energy_budget")?.as_f64()?,
                c.get("charge")?.as_f64()?,
            ))
        })
        .collect();
    Some(Spawns { categories, costs })
}

/// Reads a value of a type from data pack JSON, none when it does not fit.
pub(crate) fn parse(kind: Kind, v: &Json) -> Option<Val> {
    Some(match kind {
        Kind::Bool => Val::Bool(truth(v)?),
        Kind::TriState => Val::Enum(match truth(v) {
            Some(b) => TRI_STATES[usize::from(!b)],
            None => named(&TRI_STATES, v.as_str()?)?,
        }),
        Kind::Float | Kind::Angle => Val::Float(float(v)?),
        Kind::Rgb => Val::Vec3(rgb(v)?),
        Kind::Argb => Val::Vec4(argb(v)?),
        Kind::MoonPhase => Val::Enum(named(&MOON_PHASES, v.as_str()?)?),
        Kind::Activity => {
            let id = full_id(v.as_str()?);
            if !magnetite_data::registries::ACTIVITY
                .names
                .contains(&id.as_str())
            {
                return None;
            }
            Val::Activity(id)
        }
        Kind::BedRule => Val::Bed(Box::new(bed(v)?)),
        Kind::Particle => Val::Particle(particle_type(v)?),
        Kind::Particles => Val::Particles(
            v.as_array()?
                .iter()
                .map(|p| {
                    Some((
                        particle_type(p.get("particle")?)?,
                        unit(p.get("probability")?)?,
                    ))
                })
                .collect::<Option<_>>()?,
        ),
        Kind::Music => Val::Music(Box::new(music(v)?)),
        Kind::Sounds => Val::Sounds(Box::new(sounds(v)?)),
        Kind::Spawns => Val::Spawns(Box::new(spawns(v)?)),
    })
}

/// Reads the argument of a modifier for a type, like AttributeModifier.argumentCodec.
pub(crate) fn parse_arg(kind: Kind, op: Op, v: &Json) -> Option<Val> {
    use Kind::{Angle, Argb, Float, Rgb};
    match (kind, op) {
        (_, Op::Override) | (Kind::Particles, Op::Append) | (Kind::Spawns, Op::Overlay) => {
            parse(kind, v)
        }
        (Kind::Bool, Op::And | Op::Nand | Op::Or | Op::Nor | Op::Xor | Op::Xnor) => {
            v.as_bool().map(Val::Bool)
        }
        (Float | Angle, Op::AlphaBlend) => match v {
            Json::Number(_) => float(v).map(|f| Val::Alpha(f, 1.0)),
            _ => {
                let alpha = match v.get("alpha") {
                    None => 1.0,
                    Some(a) => unit(a)?,
                };
                Some(Val::Alpha(float(v.get("value")?)?, alpha))
            }
        },
        (Float | Angle, Op::Add | Op::Subtract | Op::Multiply | Op::Minimum | Op::Maximum) => {
            float(v).map(Val::Float)
        }
        (Rgb | Argb, Op::AlphaBlend) | (Argb, Op::Multiply) => argb(v).map(Val::Vec4),
        (Rgb, Op::Add | Op::Subtract | Op::Multiply) | (Argb, Op::Add | Op::Subtract) => {
            rgb(v).map(Val::Vec3)
        }
        (Rgb | Argb, Op::BlendToGray) => Some(Val::Gray(
            unit(v.get("brightness")?)?,
            unit(v.get("factor")?)?,
        )),
        _ => None,
    }
}

fn lerp(t: f32, a: f32, b: f32) -> f32 {
    a + t * (b - a)
}

// Component lerp like the JOML vector lerp, which does not fuse by default.
fn lerp_n<const N: usize>(t: f32, a: [f32; N], b: [f32; N]) -> [f32; N] {
    std::array::from_fn(|i| lerp(t, a[i], b[i]))
}

fn greyscale(c: [f32; 3]) -> f32 {
    c[0] * 0.3 + c[1] * 0.59 + c[2] * 0.11
}

fn blend_rgb(destination: [f32; 3], source: [f32; 4]) -> [f32; 3] {
    if source[3] == 0.0 {
        return destination;
    }
    lerp_n(source[3], destination, [source[0], source[1], source[2]])
}

fn blend_argb(destination: [f32; 4], source: [f32; 4]) -> [f32; 4] {
    let (da, sa) = (destination[3], source[3]);
    if sa == 1.0 {
        return source;
    }
    if sa == 0.0 {
        return destination;
    }
    let alpha = sa + da * (1.0 - sa);
    let ch = |d: f32, s: f32| (s * sa + d * (alpha - sa)) / alpha;
    [
        ch(destination[0], source[0]),
        ch(destination[1], source[1]),
        ch(destination[2], source[2]),
        alpha,
    ]
}

fn to_gray<const N: usize>(c: [f32; N], brightness: f32, factor: f32) -> [f32; N] {
    let g = (greyscale([c[0], c[1], c[2]]) * brightness).clamp(0.0, 1.0);
    let mut target = c;
    target[..3].fill(g);
    lerp_n(factor, c, target)
}

/// The value after a modifier, like AttributeModifier.apply.
pub(crate) fn apply(op: Op, s: &Val, a: &Val) -> Val {
    use Val::{Alpha, Bool, Float, Gray, Particles, Spawns, Vec3, Vec4};
    match (op, s, a) {
        (Op::Override, _, _) => a.clone(),
        (Op::And, Bool(s), Bool(a)) => Bool(*a && *s),
        (Op::Nand, Bool(s), Bool(a)) => Bool(!*a || !*s),
        (Op::Or, Bool(s), Bool(a)) => Bool(*a || *s),
        (Op::Nor, Bool(s), Bool(a)) => Bool(!*a && !*s),
        (Op::Xor, Bool(s), Bool(a)) => Bool(*a ^ *s),
        (Op::Xnor, Bool(s), Bool(a)) => Bool(*a == *s),
        (Op::AlphaBlend, Float(s), Alpha(v, alpha)) => Float(lerp(*alpha, *s, *v)),
        (Op::Add, Float(s), Float(a)) => Float(s + a),
        (Op::Subtract, Float(s), Float(a)) => Float(s - a),
        (Op::Multiply, Float(s), Float(a)) => Float(s * a),
        (Op::Minimum, Float(s), Float(a)) => Float(s.min(*a)),
        (Op::Maximum, Float(s), Float(a)) => Float(s.max(*a)),
        (Op::AlphaBlend, Vec3(d), Vec4(src)) => Vec3(blend_rgb(*d, *src)),
        (Op::AlphaBlend, Vec4(d), Vec4(src)) => Vec4(blend_argb(*d, *src)),
        (Op::Add, Vec3(l), Vec3(r)) => Vec3(std::array::from_fn(|i| (l[i] + r[i]).min(1.0))),
        (Op::Add, Vec4(l), Vec3(r)) => Vec4(std::array::from_fn(|i| {
            if i < 3 { (l[i] + r[i]).min(1.0) } else { l[3] }
        })),
        (Op::Subtract, Vec3(l), Vec3(r)) => Vec3(std::array::from_fn(|i| (l[i] - r[i]).max(0.0))),
        (Op::Subtract, Vec4(l), Vec3(r)) => Vec4(std::array::from_fn(|i| {
            if i < 3 { (l[i] - r[i]).max(0.0) } else { l[3] }
        })),
        (Op::Multiply, Vec3(l), Vec3(r)) => Vec3(std::array::from_fn(|i| l[i] * r[i])),
        (Op::Multiply, Vec4(l), Vec4(r)) => Vec4(std::array::from_fn(|i| l[i] * r[i])),
        (Op::BlendToGray, Vec3(c), Gray(b, f)) => Vec3(to_gray(*c, *b, *f)),
        (Op::BlendToGray, Vec4(c), Gray(b, f)) => Vec4(to_gray(*c, *b, *f)),
        (Op::Append, Particles(s), Particles(a)) => {
            if a.is_empty() {
                Particles(s.clone())
            } else if s.is_empty() {
                Particles(a.clone())
            } else {
                Particles(s.iter().chain(a).cloned().collect())
            }
        }
        (Op::Overlay, Spawns(first), Spawns(second)) => Spawns(Box::new(overlay(first, second))),
        _ => s.clone(),
    }
}

// Spawns of the second where it defines them and of the first elsewhere, like MobSpawnSettingsModifier.Overlay.
fn overlay(first: &Spawns, second: &Spawns) -> Spawns {
    let bare = |s: &Spawns| s.categories.is_empty() && s.costs.is_empty();
    if bare(first) {
        return second.clone();
    }
    if bare(second) {
        return first.clone();
    }
    let category = |s: &Spawns, c: &str| s.categories.iter().find(|e| e.0 == c).cloned();
    let covers_categories = first
        .categories
        .iter()
        .all(|(c, _)| category(second, c).is_some());
    let covers_costs = first
        .costs
        .iter()
        .all(|(k, ..)| second.costs.iter().any(|e| e.0 == *k));
    if covers_categories && covers_costs {
        return second.clone();
    }
    let categories = CATEGORIES
        .iter()
        .filter_map(|c| category(second, c).or_else(|| category(first, c)))
        .collect();
    let mut costs = first.costs.clone();
    for cost in &second.costs {
        match costs.iter_mut().find(|e| e.0 == cost.0) {
            Some(e) => *e = cost.clone(),
            None => costs.push(cost.clone()),
        }
    }
    Spawns { categories, costs }
}

/// When a blend of values that do not interpolate switches over, like LerpFunction.ofStep.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Step {
    /// Between keyframes, at the end.
    Keyframe,
    /// Into weather, at once.
    StateChange,
    /// Between biomes, halfway.
    Spatial,
}

/// A value between two others, like the lerp functions of the attribute types.
pub(crate) fn blend(t: f32, from: &Val, to: &Val, step: Step) -> Val {
    use Val::{Alpha, Float, Gray, Particles, Vec3, Vec4};
    match (from, to) {
        (Float(a), Float(b)) => Float(lerp(t, *a, *b)),
        (Vec3(a), Vec3(b)) => Vec3(lerp_n(t, *a, *b)),
        (Vec4(a), Vec4(b)) => Vec4(lerp_n(t, *a, *b)),
        (Alpha(v0, a0), Alpha(v1, a1)) => Alpha(lerp(t, *v0, *v1), lerp(t, *a0, *a1)),
        (Gray(b0, f0), Gray(b1, f1)) => Gray(lerp(t, *b0, *b1), lerp(t, *f0, *f1)),
        (Particles(a), Particles(b)) => Particles(cross_fade(t, a, b)),
        _ => {
            let at = match step {
                Step::Keyframe => 1.0,
                Step::StateChange => 0.0,
                Step::Spatial => 0.5,
            };
            if t >= at { to.clone() } else { from.clone() }
        }
    }
}

// Both lists with their chances faded, like LerpFunction.ofListCrossFade.
fn cross_fade(t: f32, from: &[(String, f32)], to: &[(String, f32)]) -> Vec<(String, f32)> {
    if t == 0.0 {
        return from.to_vec();
    }
    if t == 1.0 {
        return to.to_vec();
    }
    let fade = |list: &[(String, f32)], k: f32| {
        list.iter()
            .map(|(id, p)| (id.clone(), p * k))
            .collect::<Vec<_>>()
    };
    let mut out = fade(from, 1.0 - t);
    out.extend(fade(to, t));
    out
}

/// Java String.format with four decimals, which rounds the shortest digits half up.
pub(crate) fn fixed4(v: f64) -> String {
    const PLACES: usize = 4;
    if v.is_nan() {
        return "NaN".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    let sci = format!("{:e}", v.abs());
    let (mantissa, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let shortest = mantissa
        .bytes()
        .filter(u8::is_ascii_digit)
        .map(|b| b - b'0');
    // Digits with the decimal point after the whole ones.
    let (mut digits, mut whole): (Vec<u8>, usize) = if exp >= 0 {
        (shortest.collect(), exp as usize + 1)
    } else {
        let mut d = vec![0; exp.unsigned_abs() as usize];
        d.extend(shortest);
        (d, 1)
    };
    digits.resize(digits.len().max(whole + PLACES + 1), 0);
    let round_up = digits[whole + PLACES] >= 5;
    digits.truncate(whole + PLACES);
    if round_up {
        let mut i = digits.len();
        loop {
            if i == 0 {
                digits.insert(0, 1);
                whole += 1;
                break;
            }
            i -= 1;
            if digits[i] == 9 {
                digits[i] = 0;
            } else {
                digits[i] += 1;
                break;
            }
        }
    }
    let text = |d: &[u8]| d.iter().map(|d| char::from(b'0' + d)).collect::<String>();
    let int = text(&digits[..whole]);
    let int = int.trim_start_matches('0');
    let sign = if v.is_sign_negative() { "-" } else { "" };
    let int = if int.is_empty() { "0" } else { int };
    format!("{sign}{int}.{}", text(&digits[whole..]))
}

fn java_f32(v: f32) -> String {
    java_float(f64::from(v), true)
}

fn java_f64(v: f64) -> String {
    java_float(v, false)
}

/// Debug text of a value, like EnvironmentAttributeDebugFormat.describeValue.
pub(crate) fn describe(v: &Val) -> String {
    let f = |x: f32| fixed4(f64::from(x));
    match v {
        Val::Bool(b) => b.to_string(),
        Val::Float(x) => f(*x),
        Val::Vec3(c) => format!("({}, {}, {})", f(c[0]), f(c[1]), f(c[2])),
        Val::Vec4(c) => format!("({}, {}, {}, {})", f(c[0]), f(c[1]), f(c[2]), f(c[3])),
        Val::Alpha(value, alpha) => format!("({}, alpha={})", f(*value), f(*alpha)),
        // Vanilla prints the record itself.
        Val::Gray(b, k) => format!(
            "BlendToGray[brightness={}, factor={}]",
            java_f32(*b),
            java_f32(*k)
        ),
        // Vanilla prints Java enum constants by name.
        Val::Enum(name) => name.to_ascii_uppercase(),
        Val::Activity(id) => id.strip_prefix("minecraft:").unwrap_or(id).to_owned(),
        // Vanilla prints the particle object, its type id is the stable part of it.
        Val::Particle(id) => id.clone(),
        Val::Particles(list) if list.is_empty() => "none".into(),
        Val::Particles(list) => list
            .iter()
            .map(|(id, p)| format!("{id}, {}", java_f32(*p)))
            .collect::<Vec<_>>()
            .join("; "),
        Val::Music(m) => describe_music(m),
        Val::Sounds(s) => describe_sounds(s),
        Val::Bed(b) => describe_bed(b),
        Val::Spawns(s) => describe_spawns(s),
    }
}

fn describe_music(m: &Music) -> String {
    let parts: Vec<String> = [
        ("default", &m.default),
        ("creative", &m.creative),
        ("underwater", &m.underwater),
    ]
    .into_iter()
    .filter_map(|(label, s)| {
        let s = s.as_ref()?;
        Some(format!(
            "{label}: {} (delay: {}-{}, replace: {})",
            s.sound, s.min_delay, s.max_delay, s.replace
        ))
    })
    .collect();
    if parts.is_empty() {
        "none".into()
    } else {
        parts.join("; ")
    }
}

fn describe_sounds(s: &Sounds) -> String {
    let mut parts = Vec::new();
    if let Some(l) = &s.looped {
        parts.push(format!("loop: {l}"));
    }
    if let Some(m) = &s.mood {
        parts.push(format!(
            "mood: {} (delay: {}, search: {}, offset: {})",
            m.sound,
            m.tick_delay,
            m.search,
            java_f64(m.offset)
        ));
    }
    for (sound, chance) in &s.additions {
        parts.push(format!("addition: {sound} (chance: {})", java_f64(*chance)));
    }
    if parts.is_empty() {
        "none".into()
    } else {
        parts.join("; ")
    }
}

fn describe_bed(b: &Bed) -> String {
    let mut out = format!(
        "sleep: {}, set spawn: {}, destroy on use: {}, destroy on leave: {}",
        b.sleep, b.set_spawn, b.destroy_on_use, b.destroy_on_leave
    );
    if let Some(e) = &b.error {
        out.push_str(", error: ");
        out.push_str(e);
    }
    out
}

fn describe_spawns(s: &Spawns) -> String {
    if s.categories.is_empty() {
        return "no spawns".into();
    }
    let mut out = String::new();
    for (category, entries) in &s.categories {
        if !out.is_empty() {
            out.push_str("; ");
        }
        let total: i32 = entries.iter().map(|e| e.weight).sum();
        let _ = write!(out, "{category}: [");
        for (i, e) in entries.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            // Math.round of a float share, half up.
            let share = if total == 0 {
                0
            } else {
                (100.0 * e.weight as f32 / total as f32 + 0.5).floor() as i32
            };
            let _ = write!(
                out,
                "{}*({}-{}) ({}) x{} ({share}%)",
                e.entity, e.min, e.max, e.provider, e.weight
            );
        }
        out.push(']');
    }
    for (entity, energy, charge) in &s.costs {
        let _ = write!(
            out,
            "; cost/{entity}: energy {}, charge {}",
            java_f64(*energy),
            java_f64(*charge)
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_table_matches_the_registry_in_order() {
        let ids: Vec<&str> = ATTRS.iter().map(|a| a.id).collect();
        assert_eq!(ids, magnetite_data::registries::ENVIRONMENT_ATTRIBUTE.names);
        for (i, a) in ATTRS.iter().enumerate() {
            let json: Json = serde_json::from_str(a.default).unwrap();
            assert!(parse(a.kind, &json).is_some(), "{} default", a.id);
            assert_eq!(index_of(a.id), Some(i));
        }
        assert_eq!(
            index_of("visual/sky_color"),
            index_of("minecraft:visual/sky_color")
        );
        assert_eq!(index_of("minecraft:visual/nope"), None);
    }

    #[test]
    fn fixed_decimals_round_the_shortest_digits_half_up_like_java() {
        assert_eq!(fixed4(0.0), "0.0000");
        assert_eq!(fixed4(-0.0), "-0.0000");
        assert_eq!(fixed4(1024.0), "1024.0000");
        assert_eq!(fixed4(f64::from(192.33f32)), "192.3300");
        assert_eq!(fixed4(0.03125), "0.0313");
        assert_eq!(fixed4(0.99996), "1.0000");
        assert_eq!(fixed4(-8.0), "-8.0000");
        assert_eq!(fixed4(f64::from(0.6f32)), "0.6000");
        assert_eq!(fixed4(f64::from(0.002f32)), "0.0020");
        assert_eq!(fixed4(123_456_789.5), "123456789.5000");
        assert_eq!(fixed4(1.0e-7), "0.0000");
        assert_eq!(fixed4(f64::NAN), "NaN");
        assert_eq!(fixed4(f64::INFINITY), "Infinity");
    }

    #[test]
    fn values_describe_like_vanilla() {
        let p = |kind: Kind, v: Json| parse(kind, &v).unwrap();
        assert_eq!(describe(&p(Kind::Float, json!(15.0))), "15.0000");
        assert_eq!(describe(&p(Kind::Bool, json!(true))), "true");
        assert_eq!(
            describe(&p(Kind::Rgb, json!("#78a7ff"))),
            "(0.4706, 0.6549, 1.0000)"
        );
        assert_eq!(
            describe(&p(Kind::Argb, json!("#ccffffff"))),
            "(1.0000, 1.0000, 1.0000, 0.8000)"
        );
        assert_eq!(
            describe(&p(Kind::Rgb, json!([0.5, 0.25, 1.0]))),
            "(0.5000, 0.2500, 1.0000)"
        );
        assert_eq!(
            describe(&p(Kind::MoonPhase, json!("full_moon"))),
            "FULL_MOON"
        );
        assert_eq!(describe(&p(Kind::TriState, json!(true))), "TRUE");
        assert_eq!(describe(&p(Kind::TriState, json!("default"))), "DEFAULT");
        assert_eq!(
            describe(&p(Kind::Activity, json!("minecraft:idle"))),
            "idle"
        );
        assert!(parse(Kind::Activity, &json!("minecraft:nope")).is_none());
        assert_eq!(
            describe(&p(
                Kind::Particle,
                json!({"type": "minecraft:dripping_dripstone_lava"})
            )),
            "minecraft:dripping_dripstone_lava"
        );
        assert_eq!(describe(&p(Kind::Particles, json!([]))), "none");
        assert_eq!(
            describe(&p(
                Kind::Particles,
                json!([
                    {"particle": {"type": "minecraft:white_ash"}, "probability": 0.118093334},
                    {"particle": {"type": "ash"}, "probability": 0.00625}
                ])
            )),
            "minecraft:white_ash, 0.118093334; minecraft:ash, 0.00625"
        );
        assert_eq!(describe(&Val::Alpha(4.0, 0.3125)), "(4.0000, alpha=0.3125)");
        assert_eq!(
            describe(&Val::Gray(0.6, 0.75)),
            "BlendToGray[brightness=0.6, factor=0.75]"
        );
    }

    #[test]
    fn special_values_describe_like_vanilla() {
        let p = |kind: Kind, v: Json| describe(&parse(kind, &v).unwrap());
        assert_eq!(p(Kind::Music, json!({})), "none");
        assert_eq!(
            p(
                Kind::Music,
                json!({
                    "default": {"sound": "minecraft:music.game", "min_delay": 12000, "max_delay": 24000},
                    "underwater": {"sound": "music.under_water", "min_delay": 1, "max_delay": 2, "replace_current_music": true}
                })
            ),
            "default: minecraft:music.game (delay: 12000-24000, replace: false); underwater: minecraft:music.under_water (delay: 1-2, replace: true)"
        );
        assert_eq!(p(Kind::Sounds, json!({})), "none");
        assert_eq!(
            p(
                Kind::Sounds,
                json!({
                    "loop": "minecraft:ambient.basalt_deltas.loop",
                    "mood": {"sound": "minecraft:ambient.cave", "tick_delay": 6000, "block_search_extent": 8, "offset": 2.0},
                    "additions": {"sound": "minecraft:ambient.basalt_deltas.additions", "tick_chance": 0.0111}
                })
            ),
            "loop: minecraft:ambient.basalt_deltas.loop; mood: minecraft:ambient.cave (delay: 6000, search: 8, offset: 2.0); addition: minecraft:ambient.basalt_deltas.additions (chance: 0.0111)"
        );
        assert_eq!(
            p(Kind::Sounds, json!({"loop": {"sound_id": "minecraft:x"}})),
            "loop: [unregistered]"
        );
        assert_eq!(
            p(
                Kind::BedRule,
                json!({"can_sleep": "never", "can_set_spawn": "never", "destroy_on_use": true})
            ),
            "sleep: never, set spawn: never, destroy on use: true, destroy on leave: false"
        );
        assert_eq!(
            p(
                Kind::BedRule,
                serde_json::from_str(SLEEP_WHEN_DARK).unwrap()
            ),
            "sleep: when_dark, set spawn: always, destroy on use: false, destroy on leave: false, error: You can sleep only at night or during thunderstorms"
        );
        assert_eq!(
            p(
                Kind::Spawns,
                json!({"spawns_by_category": {}, "spawn_costs": {}})
            ),
            "no spawns"
        );
        assert_eq!(
            p(
                Kind::Spawns,
                json!({
                    "spawns_by_category": {
                        "creature": [
                            {"type": "minecraft:sheep", "count": 4, "weight": 12},
                            {"type": "minecraft:horse", "count": {"type": "minecraft:uniform", "min_inclusive": 2, "max_inclusive": 6}, "weight": 5}
                        ],
                        "monster": []
                    },
                    "spawn_costs": {"minecraft:enderman": {"energy_budget": 0.15, "charge": 0.7}}
                })
            ),
            "creature: [minecraft:sheep*(4-4) (minecraft:constant) x12 (71%), minecraft:horse*(2-6) (minecraft:uniform) x5 (29%)]; monster: []; cost/minecraft:enderman: energy 0.15, charge 0.7"
        );
    }

    #[test]
    fn entries_read_bare_values_and_modifiers() {
        let e = |kind: Kind, v: Json| Entry::parse(kind, &v).unwrap();
        let sky = e(Kind::Rgb, json!("#78a7ff"));
        assert_eq!(sky.op, Op::Override);
        assert_eq!(sky.describe(), "override((0.4706, 0.6549, 1.0000))");
        let fog = e(
            Kind::Float,
            json!({"modifier": "multiply", "argument": 0.85}),
        );
        assert_eq!(fog.describe(), "multiply(0.8500)");
        assert_eq!(fog.apply(&Val::Float(96.0)), Val::Float(96.0 * 0.85));
        let blend = e(
            Kind::Float,
            json!({"modifier": "alpha_blend", "argument": {"value": 4.0, "alpha": 0.5}}),
        );
        assert_eq!(blend.apply(&Val::Float(12.0)), Val::Float(8.0));
        assert!(
            Entry::parse(
                Kind::Bool,
                &json!({"modifier": "multiply", "argument": true})
            )
            .is_none()
        );
        assert!(Entry::parse(Kind::Float, &json!({"modifier": "or", "argument": 1.0})).is_none());
    }

    #[test]
    fn modifiers_change_values_like_vanilla() {
        use Val::*;
        assert_eq!(apply(Op::Or, &Bool(false), &Bool(true)), Bool(true));
        assert_eq!(apply(Op::And, &Bool(true), &Bool(false)), Bool(false));
        assert_eq!(apply(Op::Xnor, &Bool(false), &Bool(false)), Bool(true));
        assert_eq!(apply(Op::Maximum, &Float(0.002), &Float(1.0)), Float(1.0));
        assert_eq!(
            apply(
                Op::Multiply,
                &Vec3([0.5, 1.0, 0.25]),
                &Vec3([0.5, 0.5, 1.0])
            ),
            Vec3([0.25, 0.5, 0.25])
        );
        assert_eq!(
            apply(
                Op::Add,
                &Vec4([0.75, 0.0, 0.5, 0.4]),
                &Vec3([0.5, 0.25, 0.25])
            ),
            Vec4([1.0, 0.25, 0.75, 0.4])
        );
        // A gray blend keeps alpha and lands between the color and its gray.
        let Vec4(g) = apply(
            Op::BlendToGray,
            &Vec4([1.0, 0.0, 0.0, 0.5]),
            &Gray(1.0, 1.0),
        ) else {
            panic!("not a color");
        };
        assert!(
            (g[0] - 0.3).abs() < 1e-6 && (g[1] - 0.3).abs() < 1e-6 && g[3] == 0.5,
            "{g:?}"
        );
        let Vec3(c) = apply(
            Op::AlphaBlend,
            &Vec3([0.0; 3]),
            &Vec4([1.0, 1.0, 1.0, 0.25]),
        ) else {
            panic!("not a color");
        };
        assert_eq!(c, [0.25; 3]);
        let ash = Particles(vec![("minecraft:ash".into(), 0.5)]);
        let spore = Particles(vec![("minecraft:spore".into(), 0.1)]);
        assert_eq!(
            apply(Op::Append, &ash, &spore),
            Particles(vec![
                ("minecraft:ash".into(), 0.5),
                ("minecraft:spore".into(), 0.1)
            ])
        );
        assert_eq!(
            blend(0.5, &ash, &spore, Step::Spatial),
            Particles(vec![
                ("minecraft:ash".into(), 0.25),
                ("minecraft:spore".into(), 0.05)
            ])
        );
        assert_eq!(
            blend(0.4, &Bool(false), &Bool(true), Step::Spatial),
            Bool(false)
        );
        assert_eq!(
            blend(0.5, &Bool(false), &Bool(true), Step::Spatial),
            Bool(true)
        );
        assert_eq!(
            blend(0.9, &Bool(false), &Bool(true), Step::Keyframe),
            Bool(false)
        );
        assert_eq!(
            blend(0.01, &Bool(false), &Bool(true), Step::StateChange),
            Bool(true)
        );
    }

    #[test]
    fn overlay_keeps_categories_the_second_spawns_do_not_define() {
        let s = |v: Json| parse(Kind::Spawns, &v).unwrap();
        let first = s(json!({
            "spawns_by_category": {"monster": [{"type": "minecraft:zombie", "count": 4, "weight": 100}]},
            "spawn_costs": {"minecraft:zombie": {"energy_budget": 0.1, "charge": 0.2}}
        }));
        let second = s(json!({
            "spawns_by_category": {"ambient": [{"type": "minecraft:bat", "count": 8, "weight": 10}]},
            "spawn_costs": {}
        }));
        let empty = s(json!({"spawns_by_category": {}, "spawn_costs": {}}));
        assert_eq!(apply(Op::Overlay, &empty, &second), second);
        assert_eq!(
            describe(&apply(Op::Overlay, &first, &second)),
            "monster: [minecraft:zombie*(4-4) (minecraft:constant) x100 (100%)]; ambient: [minecraft:bat*(8-8) (minecraft:constant) x10 (100%)]; cost/minecraft:zombie: energy 0.1, charge 0.2"
        );
    }
}
