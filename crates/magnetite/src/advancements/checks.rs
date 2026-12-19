// The predicates behind triggers and loot conditions.

use super::facts::{DmgF, EntF, ItemF};
use super::pred::{Cx, norm, same_id};
use magnetite_command::cond::in_tag;
use magnetite_data::registries;
use magnetite_entity::item_fn::json_to_nbt;
use magnetite_entity::slot_source::{SlotOwner, slot_range};
use magnetite_entity::{item_sub, loot};
use magnetite_nbt::{Compound, Tag};
use serde_json::{Map, Value, json};

#[cfg(test)]
thread_local! {
    /// Parts no check knows that were compiled on this thread.
    pub(super) static UNKNOWN: std::cell::RefCell<Vec<String>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Notes a part no check knows. Such a part never holds.
pub(super) fn unknown(part: &str) {
    #[cfg(test)]
    UNKNOWN.with(|u| u.borrow_mut().push(part.to_owned()));
    tracing::debug!("unknown condition part {part}");
}

fn short(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

fn centre(p: [i32; 3]) -> [f64; 3] {
    p.map(|v| f64::from(v) + 0.5)
}

/// An id, a tag or a list of them.
pub(super) enum Ids {
    Id(String, String),
    Tag(String),
    Any(Vec<Ids>),
    Never,
}

impl Ids {
    pub(super) fn of(v: &Value) -> Ids {
        match v {
            Value::String(s) => match s.strip_prefix('#') {
                Some(t) => Ids::Tag(t.to_owned()),
                None => {
                    let (ns, path) = s.split_once(':').unwrap_or(("minecraft", s));
                    Ids::Id(ns.to_owned(), path.to_owned())
                }
            },
            Value::Array(a) => Ids::Any(a.iter().map(Ids::of).collect()),
            _ => {
                unknown("ids");
                Ids::Never
            }
        }
    }

    pub(super) fn matches(&self, id: &str, kind: &str) -> bool {
        match self {
            Ids::Id(ns, path) => {
                id.split_once(':').unwrap_or(("minecraft", id)) == (ns.as_str(), path.as_str())
            }
            Ids::Tag(t) => in_tag(kind, t, id),
            Ids::Any(list) => list.iter().any(|x| x.matches(id, kind)),
            Ids::Never => false,
        }
    }

    /// The ids a value must be one of.
    pub(super) fn need(&self) -> Option<Vec<String>> {
        match self {
            Ids::Id(ns, path) => Some(vec![format!("{ns}:{path}")]),
            Ids::Any(list) => list
                .iter()
                .map(Ids::need)
                .collect::<Option<Vec<_>>>()
                .map(|l| l.concat()),
            Ids::Tag(_) => None,
            Ids::Never => Some(Vec::new()),
        }
    }
}

/// A number or a bounded range of numbers.
#[derive(Clone, Copy)]
pub(super) enum Range {
    Exact(f64),
    Between(Option<f64>, Option<f64>),
    Never,
}

impl Range {
    pub(super) fn of(v: &Value) -> Range {
        match v {
            Value::Number(n) => n.as_f64().map_or(Range::Never, Range::Exact),
            Value::Object(o) => Range::Between(
                o.get("min").and_then(Value::as_f64),
                o.get("max").and_then(Value::as_f64),
            ),
            _ => {
                unknown("range");
                Range::Never
            }
        }
    }

    pub(super) fn has(self, x: f64) -> bool {
        match self {
            Range::Exact(n) => n == x,
            Range::Between(lo, hi) => lo.is_none_or(|m| x >= m) && hi.is_none_or(|m| x <= m),
            Range::Never => false,
        }
    }

    // Whether the root of a value is in the range.
    fn has_square(self, x: f64) -> bool {
        match self {
            Range::Exact(n) => n * n == x,
            Range::Between(lo, hi) => {
                lo.is_none_or(|m| x >= m * m) && hi.is_none_or(|m| x <= m * m)
            }
            Range::Never => false,
        }
    }
}

fn range(v: &Value, key: &str) -> Option<Range> {
    v.get(key).map(Range::of)
}

fn within(r: Option<Range>, x: impl Into<f64>) -> bool {
    r.is_none_or(|r| r.has(x.into()))
}

fn flag(v: &Value, key: &str) -> Option<bool> {
    v.get(key).and_then(Value::as_bool)
}

// The entries of an object value.
fn entries(v: &Value) -> impl Iterator<Item = (&String, &Value)> {
    v.as_object().into_iter().flatten()
}

/// An item predicate.
#[derive(Default)]
pub(super) struct ItemP {
    items: Option<Ids>,
    count: Option<Range>,
    // Components and component predicates.
    rest: Option<Value>,
}

impl ItemP {
    pub(super) fn of(v: &Value) -> ItemP {
        let mut out = ItemP::default();
        let mut rest = Map::new();
        for (k, w) in entries(v) {
            match k.as_str() {
                "items" => out.items = Some(Ids::of(w)),
                "count" => out.count = Some(Range::of(w)),
                "components" | "predicates" => {
                    rest.insert(k.clone(), w.clone());
                }
                _ => unknown(k),
            }
        }
        if !rest.is_empty() {
            out.rest = Some(Value::Object(rest));
        }
        out
    }

    pub(super) fn test(&self, it: &ItemF) -> bool {
        let id = if it.is_empty() {
            "minecraft:air"
        } else {
            &it.id
        };
        self.items.as_ref().is_none_or(|i| i.matches(id, "item"))
            && within(self.count, it.count)
            && self
                .rest
                .as_ref()
                .is_none_or(|p| loot::item_predicate(p, Some(&it.saved())))
    }

    /// The ids a non empty item must have.
    pub(super) fn need(&self) -> Option<Vec<String>> {
        self.items.as_ref().and_then(Ids::need)
    }
}

enum PropWant {
    Is(String),
    Between(Option<String>, Option<String>),
    Never,
}

/// Values a state must have.
pub(super) struct StateP(Vec<(String, PropWant)>);

// Every value of a property and the one a state has.
type Prop<'a> = (&'a [&'a str], &'a str);

impl StateP {
    pub(super) fn of(v: &Value) -> StateP {
        let want = |w: &Value| match w {
            Value::String(s) => PropWant::Is(s.clone()),
            Value::Bool(_) | Value::Number(_) => PropWant::Is(w.to_string()),
            Value::Object(r) => {
                let text = |b: &Value| b.as_str().map_or_else(|| b.to_string(), str::to_owned);
                PropWant::Between(r.get("min").map(text), r.get("max").map(text))
            }
            _ => {
                unknown("state value");
                PropWant::Never
            }
        };
        StateP(entries(v).map(|(k, w)| (k.clone(), want(w))).collect())
    }

    fn holds<'a>(&self, prop: impl Fn(&str) -> Option<Prop<'a>>) -> bool {
        self.0.iter().all(|(name, want)| {
            let Some((values, have)) = prop(name) else {
                return false;
            };
            // True sorts after false.
            let rank = |v: &str| {
                let at = values.iter().position(|x| *x == v)?;
                Some(if values[0] == "true" { 1 - at } else { at })
            };
            match want {
                PropWant::Is(s) => have == s,
                PropWant::Between(lo, hi) => {
                    let at = rank(have);
                    lo.as_ref()
                        .is_none_or(|m| rank(m).is_some_and(|m| at >= Some(m)))
                        && hi
                            .as_ref()
                            .is_none_or(|m| rank(m).is_some_and(|m| at <= Some(m)))
                }
                PropWant::Never => false,
            }
        })
    }

    pub(super) fn test(&self, state: u32) -> bool {
        let Some(info) = magnetite_data::blocks::block_of_state(state) else {
            return false;
        };
        self.holds(|name| {
            let mut idx = (state - info.first_state) as usize;
            for (have, values) in info.properties.iter().rev() {
                let n = values.len();
                if *have == name {
                    return Some((*values, values[idx % n]));
                }
                idx /= n;
            }
            None
        })
    }
}

/// A block predicate.
pub(super) struct BlockP {
    blocks: Option<Ids>,
    state: Option<StateP>,
    // Saved data and components of the block entity.
    data: Option<Value>,
}

impl BlockP {
    pub(super) fn of(v: &Value) -> BlockP {
        let mut data = Map::new();
        for (k, w) in entries(v) {
            match k.as_str() {
                "nbt" | "components" | "predicates" => {
                    data.insert(k.clone(), w.clone());
                }
                "blocks" | "state" | "type" | "condition" => {}
                _ => unknown(k),
            }
        }
        BlockP {
            blocks: v.get("blocks").map(Ids::of),
            state: v.get("state").map(StateP::of),
            data: (!data.is_empty()).then_some(Value::Object(data)),
        }
    }

    /// Whether a block of a state at a position passes.
    pub(super) fn test(&self, cx: &Cx, at: [i32; 3], state: u32) -> bool {
        let name = magnetite_block::state::name(state);
        self.blocks
            .as_ref()
            .is_none_or(|b| b.matches(name, "block"))
            && self.state.as_ref().is_none_or(|s| s.test(state))
            && self.data.as_ref().is_none_or(|p| {
                let key = magnetite_world::local_key(at[0], at[1], at[2]);
                let be = cx.chunk(at).and_then(|c| c.block_entities.get(&key));
                crate::host_loot_env::holds_data(p, be.map(|b| (b, at)))
            })
    }
}

/// A fluid predicate.
pub(super) struct FluidP {
    fluids: Option<Ids>,
    state: Option<StateP>,
}

// The fluid of a block with its level and whether it is a source.
fn fluid_of(state: u32) -> (&'static str, Option<(usize, bool)>) {
    use magnetite_data::blocks::{Fluid, fluid};
    let name = match fluid(state) {
        Fluid::None => return ("minecraft:empty", None),
        Fluid::Water => "minecraft:water",
        Fluid::Lava => "minecraft:lava",
    };
    let block = magnetite_block::state::name(state);
    let level = matches!(short(block), "water" | "lava")
        .then(|| magnetite_block::state::prop(state, "level")?.parse().ok())
        .flatten()
        .unwrap_or(0);
    let flow = match level {
        0 => (8, true),
        1..=7 => (8 - level, false),
        _ => (8, false),
    };
    (name, Some(flow))
}

impl FluidP {
    pub(super) fn of(v: &Value) -> FluidP {
        for (k, _) in entries(v) {
            if !matches!(k.as_str(), "fluids" | "state") {
                unknown(k);
            }
        }
        FluidP {
            fluids: v.get("fluids").map(Ids::of),
            state: v.get("state").map(StateP::of),
        }
    }

    pub(super) fn test(&self, state: u32) -> bool {
        const LEVELS: [&str; 8] = ["1", "2", "3", "4", "5", "6", "7", "8"];
        const FLAGS: [&str; 2] = ["true", "false"];
        let (name, flow) = fluid_of(state);
        self.fluids
            .as_ref()
            .is_none_or(|f| f.matches(name, "fluid"))
            && self.state.as_ref().is_none_or(|s| {
                s.holds(|k| {
                    let (level, source) = flow?;
                    match k {
                        "source" => Some((&FLAGS[..], FLAGS[usize::from(!source)])),
                        "level" => Some((&LEVELS[..], LEVELS[level - 1])),
                        _ => None,
                    }
                })
            })
    }
}

pub(super) enum LocCheck {
    Position([Option<Range>; 3]),
    Dimension(String),
    Biomes(Ids),
    Structures(Value),
    Smokey(bool),
    Light(Option<Range>),
    Block(BlockP),
    Fluid(FluidP),
    CanSeeSky(bool),
    Never,
}

/// A location predicate.
pub(super) struct LocP(pub Vec<LocCheck>);

impl LocP {
    pub(super) fn of(v: &Value) -> LocP {
        // The cheap checks go first.
        const ORDER: [&str; 9] = [
            "position",
            "dimension",
            "biomes",
            "structures",
            "smokey",
            "light",
            "block",
            "fluid",
            "can_see_sky",
        ];
        let is = |w: &Value| w.as_bool().unwrap_or(true);
        let known = ORDER.iter().filter_map(|k| Some((*k, v.get(k)?)));
        let mut out: Vec<LocCheck> = known
            .map(|(k, w)| match k {
                "position" => LocCheck::Position(["x", "y", "z"].map(|a| range(w, a))),
                "dimension" => LocCheck::Dimension(w.as_str().unwrap_or("").to_owned()),
                "biomes" => LocCheck::Biomes(Ids::of(w)),
                "structures" => LocCheck::Structures(w.clone()),
                "smokey" => LocCheck::Smokey(is(w)),
                "light" => LocCheck::Light(range(w, "light")),
                "block" => LocCheck::Block(BlockP::of(w)),
                "fluid" => LocCheck::Fluid(FluidP::of(w)),
                _ => LocCheck::CanSeeSky(is(w)),
            })
            .collect();
        for (k, _) in entries(v) {
            if !ORDER.contains(&k.as_str()) {
                unknown(k);
                out.push(LocCheck::Never);
            }
        }
        LocP(out)
    }

    pub(super) fn test(&self, cx: &Cx, pos: [f64; 3]) -> bool {
        let at = pos.map(|v| v.floor() as i32);
        self.0.iter().all(|c| match c {
            LocCheck::Position(axes) => axes.iter().zip(pos).all(|(r, p)| within(*r, p)),
            LocCheck::Dimension(d) => same_id(d, cx.dim),
            LocCheck::Biomes(ids) => cx.biome_is(ids, at),
            LocCheck::Structures(w) => cx.structure_is(w, at),
            LocCheck::Smokey(want) => {
                let block = |p| cx.block(p).unwrap_or(0);
                cx.chunk(at).is_some() && *want == crate::hives::smoked(at, block)
            }
            LocCheck::Light(r) => cx
                .light(at)
                .is_some_and(|[sky, block]| within(*r, block.max(sky - cx.sky_darken()))),
            LocCheck::Block(b) => cx.block(at).is_some_and(|s| b.test(cx, at, s)),
            LocCheck::Fluid(f) => cx.block(at).is_some_and(|s| f.test(s)),
            LocCheck::CanSeeSky(want) => *want == cx.light(at).is_some_and(|[sky, _]| sky >= 15),
            LocCheck::Never => false,
        })
    }
}

/// A distance predicate between two points.
pub(super) struct DistP {
    axes: [Option<Range>; 3],
    horizontal: Option<Range>,
    absolute: Option<Range>,
}

impl DistP {
    pub(super) fn of(v: &Value) -> DistP {
        DistP {
            axes: ["x", "y", "z"].map(|a| range(v, a)),
            horizontal: range(v, "horizontal"),
            absolute: range(v, "absolute"),
        }
    }

    pub(super) fn test(&self, a: [f64; 3], b: [f64; 3]) -> bool {
        let [x, y, z] = [0, 1, 2].map(|i| (a[i] - b[i]) as f32);
        let square = |r: Option<Range>, s: f32| r.is_none_or(|r| r.has_square(f64::from(s)));
        self.axes
            .iter()
            .zip([x, y, z])
            .all(|(r, d)| within(*r, d.abs()))
            && square(self.horizontal, x * x + z * z)
            && square(self.absolute, x * x + y * y + z * z)
    }
}

struct EffectWant {
    id: Option<i32>,
    amplifier: Option<Range>,
    duration: Option<Range>,
    ambient: Option<bool>,
    visible: Option<bool>,
}

/// Effects an entity must have.
pub(super) struct EffectsP(Vec<EffectWant>);

impl EffectsP {
    pub(super) fn of(v: &Value) -> EffectsP {
        let want = |(name, w): (&String, &Value)| EffectWant {
            id: registries::MOB_EFFECT.id(name).map(|i| i as i32),
            amplifier: range(w, "amplifier"),
            duration: range(w, "duration"),
            ambient: flag(w, "ambient"),
            visible: flag(w, "visible"),
        };
        EffectsP(entries(v).map(want).collect())
    }

    pub(super) fn test(&self, e: &EntF) -> bool {
        e.seen.living
            && self.0.iter().all(|w| {
                let have = e.effects.iter().find(|x| Some(x.effect) == w.id);
                have.is_some_and(|x| {
                    within(w.amplifier, x.amplifier)
                        && within(w.duration, x.duration)
                        && w.ambient.is_none_or(|a| a == x.ambient)
                        && w.visible.is_none_or(|v| v == x.visible)
                })
            })
    }
}

// Whether an advancement or some of its criteria must be done.
enum Done {
    All(bool),
    Criteria(Vec<(String, bool)>),
}

type Stat = (crate::stats::Kind, i32);

/// The player part of an entity predicate.
#[derive(Default)]
pub(super) struct PlayerP {
    level: Option<Range>,
    food: [Option<Range>; 2],
    modes: Option<Vec<String>>,
    // A missing stat never holds.
    stats: Vec<(Option<Stat>, Option<Range>)>,
    recipes: Vec<(String, bool)>,
    advancements: Vec<(String, Done)>,
    // A bit of the pressed keys and whether it must be set.
    input: Vec<(u8, bool)>,
    looking_at: Option<Box<EntP>>,
}

impl PlayerP {
    fn of(v: &Value) -> PlayerP {
        const KEYS: [(&str, u8); 7] = [
            ("forward", 1),
            ("backward", 2),
            ("left", 4),
            ("right", 8),
            ("jump", 16),
            ("sneak", 32),
            ("sprint", 64),
        ];
        let mut out = PlayerP::default();
        let is = |w: &Value| w.as_bool().unwrap_or(true);
        for (k, w) in entries(v) {
            match k.as_str() {
                "level" => out.level = Some(Range::of(w)),
                "food" => out.food = ["level", "saturation"].map(|k| range(w, k)),
                "gamemode" => {
                    let one = |m: &Value| m.as_str().map(str::to_owned);
                    out.modes = Some(match w {
                        Value::Array(list) => list.iter().filter_map(one).collect(),
                        w => one(w).into_iter().collect(),
                    });
                }
                "stats" => {
                    let list = w.as_array().into_iter().flatten();
                    out.stats = list.map(|s| (stat_of(s), range(s, "value"))).collect();
                }
                "recipes" => out.recipes = entries(w).map(|(k, w)| (norm(k), is(w))).collect(),
                "advancements" => {
                    let done = |w: &Value| match w {
                        Value::Object(_) => {
                            Done::Criteria(entries(w).map(|(c, w)| (c.clone(), is(w))).collect())
                        }
                        w => Done::All(is(w)),
                    };
                    out.advancements = entries(w).map(|(k, w)| (norm(k), done(w))).collect();
                }
                "input" => {
                    let wanted = KEYS.iter().filter_map(|&(k, b)| Some((b, flag(w, k)?)));
                    out.input = wanted.collect();
                }
                "looking_at" => out.looking_at = Some(Box::new(EntP::of(w))),
                _ => unknown(k),
            }
        }
        out
    }

    fn test(&self, cx: &Cx, id: i32) -> bool {
        let Some(e) = cx.game.ent(id) else {
            return false;
        };
        let Some(p) = e.player() else {
            return false;
        };
        let [level, saturation] = self.food;
        let mode = crate::combat::mode_name(p.game_mode);
        let recipes = magnetite_inventory::recipe::recipes();
        within(self.level, p.survival.xp_level)
            && within(level, p.survival.food)
            && within(saturation, p.survival.saturation)
            && self
                .modes
                .as_ref()
                .is_none_or(|m| m.iter().any(|m| m == mode))
            && self.stats.iter().all(|(stat, r)| {
                stat.is_some_and(|(kind, value)| within(*r, p.stats.get(kind, value)))
            })
            && self.recipes.iter().all(|(id, want)| {
                let r = recipes.get(id);
                *want == r.is_some_and(|r| p.menus.knows(r.display_id))
            })
            && self.earned(e)
            && self
                .input
                .iter()
                .all(|&(bit, want)| want == (p.plugin.input & bit != 0))
            && self.looking_at.as_ref().is_none_or(|want| {
                let seen = cx.game.looked_at(e);
                let from = Some(e.pos.to_array());
                seen.is_some_and(|t| want.test(cx, &EntF::of(t), from) && cx.game.sees(e, t))
            })
    }

    fn earned(&self, e: &crate::game::GameEntity) -> bool {
        if self.advancements.is_empty() {
            return true;
        }
        let reg = magnetite_command::advancement::registry();
        self.advancements.iter().all(|(id, want)| {
            let Some(a) = reg.map.get(id) else {
                return false;
            };
            let done = |c: Option<&str>| super::earned(e, a, c);
            match want {
                Done::All(want) => *want == done(None),
                Done::Criteria(list) => list.iter().all(|(c, want)| {
                    a.criteria.iter().any(|x| x.name == *c) && *want == done(Some(c.as_str()))
                }),
            }
        })
    }
}

// The stat of a stat check.
fn stat_of(s: &Value) -> Option<Stat> {
    let text = |k: &str| s.get(k).and_then(Value::as_str);
    let kind = crate::stats::kind_named(text("type")?)?;
    Some((kind, crate::stats::value_id(kind, text("stat")?)?))
}

pub(super) enum EntCheck {
    Type(Ids),
    /// Flags and other parts the shared facts of an entity answer.
    Seen(Value),
    Location(LocP),
    SteppingOn(LocP),
    AffectedBy(LocP),
    Distance(DistP),
    Effects(EffectsP),
    Equipment(Vec<(String, ItemP)>),
    Vehicle(EntP),
    Passenger(EntP),
    Target(EntP),
    Team(String),
    Slots(Vec<(Vec<i32>, ItemP)>),
    /// Tags of which one or all or none must be there.
    Tags([Option<Vec<String>>; 3]),
    Nbt(Option<Tag>),
    Player(PlayerP),
    Bolt(Option<Range>, Option<EntP>),
    /// A component every entity has and whether it must be exactly this.
    Component(String, bool, Value),
    Never,
}

/// An entity predicate.
pub(super) struct EntP(pub Vec<EntCheck>);

// Component checks of an entity.
fn component_checks(part: &str, v: &Value) -> Vec<EntCheck> {
    let (common, own): (Map<_, _>, Map<_, _>) = v
        .as_object()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .partition(|(id, _)| matches!(short(id), "custom_name" | "custom_data"));
    let exact = part == "components";
    let mut out: Vec<EntCheck> = common
        .into_iter()
        .map(|(id, w)| EntCheck::Component(short(&id).to_owned(), exact, w))
        .collect();
    if !own.is_empty() {
        out.push(EntCheck::Seen(json!({ part: own })));
    }
    out
}

impl EntP {
    pub(super) fn of(v: &Value) -> EntP {
        let mut out = Vec::new();
        for (k, w) in entries(v) {
            out.push(match short(k) {
                // The type goes first.
                "entity_type" => {
                    out.insert(0, EntCheck::Type(Ids::of(w)));
                    continue;
                }
                "location" => EntCheck::Location(LocP::of(w)),
                "stepping_on" => EntCheck::SteppingOn(LocP::of(w)),
                "movement_affected_by" => EntCheck::AffectedBy(LocP::of(w)),
                "distance" => EntCheck::Distance(DistP::of(w)),
                "effects" => EntCheck::Effects(EffectsP::of(w)),
                "equipment" => EntCheck::Equipment(
                    entries(w).map(|(s, p)| (s.clone(), ItemP::of(p))).collect(),
                ),
                "vehicle" => EntCheck::Vehicle(EntP::of(w)),
                "passenger" => EntCheck::Passenger(EntP::of(w)),
                "targeted_entity" => EntCheck::Target(EntP::of(w)),
                "team" => EntCheck::Team(w.as_str().unwrap_or("").to_owned()),
                "slots" => EntCheck::Slots(
                    entries(w)
                        .map(|(s, p)| (slot_range(s).unwrap_or_default(), ItemP::of(p)))
                        .collect(),
                ),
                "entity_tags" => EntCheck::Tags(["any_of", "all_of", "none_of"].map(|k| {
                    let names = w.get(k)?.as_array()?.iter().filter_map(Value::as_str);
                    Some(names.map(str::to_owned).collect())
                })),
                "nbt" => EntCheck::Nbt(match w {
                    Value::String(s) => magnetite_command::snbt::parse(s).ok(),
                    w => Some(json_to_nbt(w)),
                }),
                "type_specific/player" => EntCheck::Player(PlayerP::of(w)),
                "type_specific/lightning" => EntCheck::Bolt(
                    range(w, "blocks_set_on_fire"),
                    w.get("entity_struck").map(EntP::of),
                ),
                part @ ("components" | "predicates") => {
                    out.extend(component_checks(part, w));
                    continue;
                }
                part @ ("flags"
                | "movement"
                | "periodic_tick"
                | "type_specific/fishing_hook"
                | "type_specific/cube_mob"
                | "type_specific/raider"
                | "type_specific/sheep") => EntCheck::Seen(json!({ part: w })),
                _ => {
                    unknown(k);
                    EntCheck::Never
                }
            });
        }
        EntP(out)
    }

    /// Whether an entity passes with distances measured from a point.
    pub(super) fn test(&self, cx: &Cx, e: &EntF, from: Option<[f64; 3]>) -> bool {
        let passes = |p: &EntP, id: i32| cx.entity(id).is_some_and(|o| p.test(cx, &o, from));
        self.0.iter().all(|c| match c {
            EntCheck::Type(ids) => ids.matches(&e.seen.kind, "entity_type"),
            EntCheck::Seen(v) => e.seen.matches(v),
            EntCheck::Location(l) => l.test(cx, e.pos),
            EntCheck::SteppingOn(l) => e.seen.moving.on_ground && l.test(cx, centre(e.stands_on)),
            EntCheck::AffectedBy(l) => l.test(cx, centre(e.below)),
            EntCheck::Distance(d) => from.is_some_and(|from| d.test(from, e.pos)),
            EntCheck::Effects(p) => p.test(e),
            EntCheck::Equipment(list) => {
                e.seen.living
                    && list.iter().all(|(slot, p)| {
                        let worn = e.seen.equipment.iter().find(|(s, _)| s == slot);
                        p.test(&worn.map_or_else(ItemF::air, |(_, i)| ItemF::of(i)))
                    })
            }
            EntCheck::Vehicle(p) => e.vehicle.is_some_and(|v| passes(p, v)),
            EntCheck::Passenger(p) => e.passengers.iter().any(|&o| passes(p, o)),
            EntCheck::Target(p) => e.target.is_some_and(|t| passes(p, t)),
            EntCheck::Team(name) => cx
                .game
                .command_target(e.seen.id)
                .map(|t| magnetite_command::util::holder_name(&t))
                .and_then(|h| cx.game.world.cmd.scoreboard.team_of(&h))
                .is_some_and(|t| t.name == *name),
            EntCheck::Slots(list) => list.iter().all(|(slots, p)| {
                let owner = SlotOwner::Entity(e.seen.id);
                slots
                    .iter()
                    .filter_map(|&s| cx.game.slot_nbt(owner, s))
                    .any(|i| p.test(&ItemF::from_saved(&i)))
            }),
            EntCheck::Tags([any, all, none]) => {
                let have = cx.game.world.cmd.tags_of(&e.uuid);
                let one = |l: &Vec<String>| l.iter().any(|t| have.contains(t));
                any.as_ref().is_none_or(one)
                    && !none.as_ref().is_some_and(one)
                    && all
                        .as_ref()
                        .is_none_or(|l| l.iter().all(|t| have.contains(t)))
            }
            EntCheck::Nbt(want) => want.as_ref().is_some_and(|want| {
                let have = e.data(cx.game).map(Tag::Compound);
                item_sub::nbt_matches(want, have.as_ref())
            }),
            EntCheck::Player(p) => p.test(cx, e.seen.id),
            EntCheck::Bolt(fires, struck) => e.bolt.as_ref().is_some_and(|(lit, hit)| {
                within(*fires, *lit)
                    && struck
                        .as_ref()
                        .is_none_or(|p| hit.iter().any(|&o| passes(p, o)))
            }),
            EntCheck::Component(id, exact, want) => {
                let held = Tag::Compound(e.common(cx.game));
                let held = Compound::from_iter([("components".to_owned(), held)]);
                if *exact {
                    item_sub::component_is(&held, id, &json_to_nbt(want))
                } else {
                    item_sub::test(id, want, &held)
                }
            }
            EntCheck::Never => false,
        })
    }
}

/// A damage source predicate.
pub(super) struct SourceP {
    tags: Vec<(Ids, bool)>,
    source: Option<EntP>,
    direct: Option<EntP>,
    is_direct: Option<bool>,
}

// Whether an entity is there and passes a check that may be missing.
fn passes(cx: &Cx, p: &Option<EntP>, e: Option<&EntF>) -> bool {
    let from = cx.player_pos();
    p.as_ref()
        .is_none_or(|p| e.is_some_and(|e| p.test(cx, e, Some(from))))
}

impl SourceP {
    pub(super) fn of(v: &Value) -> SourceP {
        let tag = |t: &Value| {
            let id = t.get("id").map_or(Ids::Never, Ids::of);
            (id, flag(t, "expected").unwrap_or(true))
        };
        let tags = v.get("tags").and_then(Value::as_array);
        SourceP {
            tags: tags.into_iter().flatten().map(tag).collect(),
            source: v.get("source_entity").map(EntP::of),
            direct: v.get("direct_entity").map(EntP::of),
            is_direct: flag(v, "is_direct"),
        }
    }

    pub(super) fn test(&self, cx: &Cx, d: &DmgF) -> bool {
        self.tags
            .iter()
            .all(|(t, want)| t.matches(&d.kind, "damage_type") == *want)
            && passes(cx, &self.direct, d.direct_f.as_ref())
            && passes(cx, &self.source, d.source_f.as_ref())
            && self
                .is_direct
                .is_none_or(|want| want == (d.source == d.direct))
    }
}

/// A damage predicate.
pub(super) struct DmgP {
    dealt: Option<Range>,
    taken: Option<Range>,
    blocked: Option<bool>,
    source: Option<EntP>,
    kind: Option<SourceP>,
}

impl DmgP {
    pub(super) fn of(v: &Value) -> DmgP {
        DmgP {
            dealt: range(v, "dealt"),
            taken: range(v, "taken"),
            blocked: flag(v, "blocked"),
            source: v.get("source_entity").map(EntP::of),
            kind: v.get("type").map(SourceP::of),
        }
    }

    pub(super) fn test(&self, cx: &Cx, d: &DmgF) -> bool {
        within(self.dealt, d.dealt)
            && within(self.taken, d.taken)
            && self.blocked.is_none_or(|b| b == d.blocked)
            && passes(cx, &self.source, d.source_f.as_ref())
            && self.kind.as_ref().is_none_or(|p| p.test(cx, d))
    }
}
