// Trigger conditions, predicates and loot conditions, compiled once from JSON.

use super::facts::{Arg, DmgF, EntF, Event, ItemF};
use crate::game::{Game, GameEntity};
use magnetite_command::cond::in_tag;
use magnetite_command::util::nbt_to_json;
use serde_json::Value;
use std::cell::{OnceCell, RefCell};
use std::sync::LazyLock;

/// What conditions can look at.
pub(crate) struct Cx<'a> {
    pub game: &'a Game,
    pub dim: &'a str,
    // The world the player is in, whose blocks, biomes and structures location checks read.
    world: u8,
    entity: Option<&'a GameEntity>,
    // Facts of the player, taken only when a condition looks at them.
    player: OnceCell<EntF>,
    // The last biome lookup, most location checks ask for the same block.
    biome: RefCell<Option<([i32; 3], Option<String>)>>,
    // Structure starts of the last chunk a structure check looked at.
    starts: RefCell<Option<([i32; 2], Starts)>>,
}

type Starts = Vec<std::sync::Arc<magnetite_worldgen::structure::StructureStart>>;

impl<'a> Cx<'a> {
    pub(crate) fn new(game: &'a Game, entity: &'a GameEntity, dim: &'a str) -> Self {
        Self {
            game,
            dim,
            world: entity.dim,
            entity: Some(entity),
            player: OnceCell::new(),
            biome: RefCell::new(None),
            starts: RefCell::new(None),
        }
    }

    /// Context with player facts given up front.
    #[cfg(test)]
    pub(crate) fn with_player(game: &'a Game, player: EntF, dim: &'a str) -> Self {
        Self {
            game,
            dim,
            world: game.dims.active,
            entity: None,
            player: OnceCell::from(player),
            biome: RefCell::new(None),
            starts: RefCell::new(None),
        }
    }

    // Context of a loot roll, whose origin distance checks measure from.
    fn of_roll(game: &'a Game, world: u8, from: [f64; 3]) -> Self {
        let origin = EntF {
            pos: from,
            ..Default::default()
        };
        Self {
            game,
            dim: crate::dimension::name(world),
            world,
            entity: None,
            player: OnceCell::from(origin),
            biome: RefCell::new(None),
            starts: RefCell::new(None),
        }
    }

    fn player(&self) -> &EntF {
        self.player
            .get_or_init(|| self.entity.map(EntF::of).unwrap_or_default())
    }

    // The player position as its facts have it, without taking the other facts.
    fn player_pos(&self) -> [f64; 3] {
        match (self.player.get(), self.entity) {
            (Some(p), _) => p.pos,
            (None, Some(e)) => [e.pos.x, e.pos.y, e.pos.z],
            (None, None) => [0.0; 3],
        }
    }

    fn with_biome<R>(&self, pos: [i32; 3], f: impl FnOnce(Option<&str>) -> R) -> R {
        let mut b = self.biome.borrow_mut();
        if b.as_ref().is_none_or(|(at, _)| *at != pos) {
            *b = Some((pos, super::biome_in(self.game, self.world, pos)));
        }
        f(b.as_ref().and_then(|(_, name)| name.as_deref()))
    }

    fn biome_is(&self, ids: &Ids, pos: [i32; 3]) -> bool {
        self.with_biome(pos, |name| {
            name.is_some_and(|name| ids.matches(name, "worldgen/biome"))
        })
    }

    fn structure_is(&self, want: &Value, pos: [i32; 3]) -> bool {
        let mut s = self.starts.borrow_mut();
        let chunk = [pos[0] >> 4, pos[2] >> 4];
        if s.as_ref().is_none_or(|(at, _)| *at != chunk) {
            *s = Some((chunk, super::referenced_starts(self.game, self.world, pos)));
        }
        s.as_ref()
            .is_some_and(|(_, starts)| super::structure_in(starts, want, pos))
    }

    /// Runs code with the biome at the block of the player, read like the location checks do.
    pub(crate) fn player_biome<R>(&self, f: impl FnOnce(Option<&str>) -> R) -> R {
        self.with_biome(floor(self.player_pos()), f)
    }
}

fn floor(pos: [f64; 3]) -> [i32; 3] {
    pos.map(|x| x.floor() as i32)
}

/// Tests a location predicate at a point of a world, for the loot rolls of plugins.
pub(crate) fn location_at(game: &Game, world: u8, p: &Value, at: [f64; 3]) -> bool {
    LocP::of(p).test(&Cx::of_roll(game, world, at), at)
}

/// Tests an entity predicate with distances measured from a point, for the loot rolls of plugins.
pub(crate) fn entity_from(
    game: &Game,
    world: u8,
    p: &Value,
    e: &GameEntity,
    from: [f64; 3],
) -> bool {
    EntP::of(p).test(&Cx::of_roll(game, world, from), &EntF::of(e))
}

#[derive(Clone, Copy, Default)]
struct Subject<'a> {
    this: Option<&'a EntF>,
    origin: Option<[f64; 3]>,
    state: Option<u32>,
    tool: Option<&'a ItemF>,
}

/// An id with the default namespace added when it has none.
pub(crate) fn norm(s: &str) -> String {
    if s.contains(':') {
        s.to_owned()
    } else {
        format!("minecraft:{s}")
    }
}

fn split_id(s: &str) -> (&str, &str) {
    s.split_once(':').unwrap_or(("minecraft", s))
}

// Same as comparing both normalized ids, without building strings.
fn same_id(a: &str, b: &str) -> bool {
    split_id(a) == split_id(b)
}

static AIR: LazyLock<ItemF> = LazyLock::new(|| ItemF {
    id: "minecraft:air".into(),
    ..Default::default()
});

/// An id, a tag or a list of them.
enum Ids {
    Id(String, String),
    Tag(String),
    Any(Vec<Ids>),
    Never,
}

impl Ids {
    fn of(v: &Value) -> Ids {
        match v {
            Value::String(s) => match s.strip_prefix('#') {
                Some(t) => Ids::Tag(t.to_owned()),
                None => {
                    let (ns, path) = split_id(s);
                    Ids::Id(ns.to_owned(), path.to_owned())
                }
            },
            Value::Array(a) => Ids::Any(a.iter().map(Ids::of).collect()),
            _ => Ids::Never,
        }
    }

    fn matches(&self, id: &str, kind: &str) -> bool {
        match self {
            Ids::Id(ns, path) => split_id(id) == (ns.as_str(), path.as_str()),
            Ids::Tag(t) => in_tag(kind, t, id),
            Ids::Any(list) => list.iter().any(|x| x.matches(id, kind)),
            Ids::Never => false,
        }
    }
}

/// A number or a bounded range of numbers.
#[derive(Clone, Copy)]
enum Range {
    Exact(f64),
    Between(Option<f64>, Option<f64>),
    Never,
}

impl Range {
    fn of(v: &Value) -> Range {
        match v {
            Value::Number(n) => n.as_f64().map_or(Range::Never, Range::Exact),
            Value::Object(o) => Range::Between(
                o.get("min").and_then(Value::as_f64),
                o.get("max").and_then(Value::as_f64),
            ),
            _ => Range::Never,
        }
    }

    fn has(self, x: f64) -> bool {
        match self {
            Range::Exact(n) => n == x,
            Range::Between(lo, hi) => lo.is_none_or(|m| x >= m) && hi.is_none_or(|m| x <= m),
            Range::Never => false,
        }
    }
}

fn opt_range(v: &Value, key: &str) -> Option<Range> {
    v.get(key).map(Range::of)
}

// Every part of the wanted value is in the actual one.
fn subset(want: &Value, have: &Value) -> bool {
    match (want, have) {
        (Value::Object(w), Value::Object(h)) => w
            .iter()
            .all(|(k, v)| h.get(k).is_some_and(|x| subset(v, x))),
        (Value::Array(w), Value::Array(h)) => {
            w.len() == h.len() && w.iter().zip(h).all(|(a, b)| subset(a, b))
        }
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::String(a), Value::String(b)) => same_id(a, b),
        (a, b) => a == b,
    }
}

// A predicate object, true for null and false for anything else that is not an object.
enum Checks<T> {
    Null,
    Never,
    All(Vec<T>),
}

impl<T> Checks<T> {
    fn of(v: &Value, f: impl Fn(&str, &Value) -> T) -> Checks<T> {
        match v {
            Value::Object(o) => Checks::All(o.iter().map(|(k, w)| f(k, w)).collect()),
            Value::Null => Checks::Null,
            _ => Checks::Never,
        }
    }

    fn all(&self, f: impl Fn(&T) -> bool) -> bool {
        match self {
            Checks::Null => true,
            Checks::Never => false,
            Checks::All(list) => list.iter().all(f),
        }
    }
}

// The entries of an object value, none when it is not an object, which always holds.
fn entries<T>(v: &Value, f: impl Fn(&str, &Value) -> T) -> Option<Vec<T>> {
    v.as_object()
        .map(|o| o.iter().map(|(k, w)| f(k, w)).collect())
}

fn all_of<T>(list: &Option<Vec<T>>, f: impl Fn(&T) -> bool) -> bool {
    list.as_ref().is_none_or(|l| l.iter().all(f))
}

enum EnchKind {
    Enchantments(String),
    Damage(Option<Range>),
    Never,
}

struct EnchWant {
    ids: Option<Ids>,
    levels: Option<Range>,
}

enum ItemCheck {
    Items(Ids),
    Count(Range),
    Components(Option<Vec<(String, Value)>>),
    Predicates(Option<Vec<(EnchKind, Option<Vec<EnchWant>>)>>),
    Never,
}

/// An item predicate.
struct ItemP(Checks<ItemCheck>);

impl ItemP {
    fn of(v: &Value) -> ItemP {
        ItemP(Checks::of(v, |k, w| match k {
            "items" => ItemCheck::Items(Ids::of(w)),
            "count" => ItemCheck::Count(Range::of(w)),
            "components" => ItemCheck::Components(entries(w, |ck, cv| (norm(ck), cv.clone()))),
            "predicates" => ItemCheck::Predicates(entries(w, |pk, pv| match pk {
                "minecraft:enchantments" | "minecraft:stored_enchantments" => (
                    EnchKind::Enchantments(pk.to_owned()),
                    pv.as_array().map(|a| {
                        a.iter()
                            .map(|p| EnchWant {
                                ids: p.get("enchantments").map(Ids::of),
                                levels: opt_range(p, "levels"),
                            })
                            .collect()
                    }),
                ),
                "minecraft:damage" => (EnchKind::Damage(opt_range(pv, "damage")), None),
                _ => (EnchKind::Never, None),
            })),
            _ => ItemCheck::Never,
        }))
    }

    fn test(&self, it: &ItemF) -> bool {
        self.0.all(|c| match c {
            ItemCheck::Items(ids) => ids.matches(&it.id, "item") && !it.is_empty(),
            ItemCheck::Count(r) => r.has(f64::from(it.count)),
            ItemCheck::Components(want) => {
                let Some(want) = want else {
                    return true;
                };
                let have = nbt_to_json(&magnetite_nbt::Tag::Compound(it.comps.clone()));
                want.iter()
                    .all(|(ck, cv)| have.get(ck).is_some_and(|x| subset(cv, x)))
            }
            ItemCheck::Predicates(list) => all_of(list, |(kind, wants)| match kind {
                EnchKind::Enchantments(key) => {
                    let have = enchant_levels(it, key);
                    all_of(wants, |w| {
                        have.iter().any(|(e, l)| {
                            w.ids
                                .as_ref()
                                .is_none_or(|ids| ids.matches(e, "enchantment"))
                                && w.levels.is_none_or(|r| r.has(*l as f64))
                        })
                    })
                }
                EnchKind::Damage(r) => {
                    let d = it
                        .comps
                        .get("minecraft:damage")
                        .and_then(magnetite_nbt::Tag::as_i64)
                        .unwrap_or(0);
                    r.is_none_or(|r| r.has(d as f64))
                }
                EnchKind::Never => false,
            }),
            ItemCheck::Never => false,
        })
    }
}

fn enchant_levels<'a>(it: &'a ItemF, key: &str) -> Vec<(&'a str, i64)> {
    match it.comps.get(key) {
        Some(magnetite_nbt::Tag::Compound(c)) => c
            .iter()
            .filter_map(|(k, v)| Some((k.as_str(), v.as_i64()?)))
            .collect(),
        _ => Vec::new(),
    }
}

enum PropWant {
    Str(String),
    Bool(bool),
    Num(Option<f64>, Option<f64>),
    Never,
}

/// A block predicate.
struct BlockP {
    blocks: Option<Ids>,
    state: Vec<(String, PropWant)>,
}

impl BlockP {
    fn of(v: &Value) -> BlockP {
        BlockP {
            blocks: v.get("blocks").map(Ids::of),
            state: match v.get("state") {
                Some(Value::Object(st)) => st
                    .iter()
                    .map(|(k, w)| {
                        let want = match w {
                            Value::String(s) => PropWant::Str(s.clone()),
                            Value::Bool(b) => PropWant::Bool(*b),
                            Value::Object(r) => PropWant::Num(
                                r.get("min").and_then(Value::as_f64),
                                r.get("max").and_then(Value::as_f64),
                            ),
                            _ => PropWant::Never,
                        };
                        (k.clone(), want)
                    })
                    .collect(),
                _ => Vec::new(),
            },
        }
    }

    fn test(&self, state: Option<u32>) -> bool {
        let Some(state) = state else {
            return false;
        };
        let name = magnetite_block::state::name(state);
        if let Some(b) = &self.blocks
            && !b.matches(name, "block")
        {
            return false;
        }
        self.state.iter().all(|(k, w)| {
            let have = magnetite_block::state::prop(state, k);
            match w {
                PropWant::Str(s) => have == Some(s.as_str()),
                PropWant::Bool(b) => have == Some(if *b { "true" } else { "false" }),
                PropWant::Num(lo, hi) => have
                    .and_then(|h| h.parse::<f64>().ok())
                    .is_some_and(|n| lo.is_none_or(|m| n >= m) && hi.is_none_or(|m| n <= m)),
                PropWant::Never => false,
            }
        })
    }
}

enum LocCheck {
    Biomes(Ids),
    Structures(Value),
    Dimension(Option<String>),
    Position([Option<Range>; 3]),
    Block(BlockP),
    Fluid(Option<Ids>),
    CanSeeSky(Option<bool>),
    Smokey(Option<bool>),
    Light,
    Never,
}

/// A location predicate.
struct LocP(Checks<LocCheck>);

fn block_at(cx: &Cx, pos: [f64; 3]) -> Option<u32> {
    super::block_in(cx.game, cx.world, floor(pos))
}

impl LocP {
    fn of(v: &Value) -> LocP {
        LocP(Checks::of(v, |k, w| match k {
            "biomes" => LocCheck::Biomes(Ids::of(w)),
            "structures" => LocCheck::Structures(w.clone()),
            "dimension" => LocCheck::Dimension(w.as_str().map(str::to_owned)),
            "position" => LocCheck::Position(["x", "y", "z"].map(|a| opt_range(w, a))),
            "block" => LocCheck::Block(BlockP::of(w)),
            "fluid" => LocCheck::Fluid(w.get("fluids").map(Ids::of)),
            "can_see_sky" => LocCheck::CanSeeSky(w.as_bool()),
            "smokey" => LocCheck::Smokey(w.as_bool()),
            "light" => LocCheck::Light,
            _ => LocCheck::Never,
        }))
    }

    fn test(&self, cx: &Cx, pos: [f64; 3]) -> bool {
        let ipos = [
            pos[0].floor() as i32,
            pos[1].floor() as i32,
            pos[2].floor() as i32,
        ];
        self.0.all(|c| match c {
            LocCheck::Biomes(ids) => cx.biome_is(ids, ipos),
            LocCheck::Structures(w) => cx.structure_is(w, ipos),
            LocCheck::Dimension(d) => d.as_deref().is_some_and(|d| same_id(d, cx.dim)),
            LocCheck::Position(axes) => axes
                .iter()
                .enumerate()
                .all(|(i, r)| r.is_none_or(|r| r.has(pos[i]))),
            LocCheck::Block(b) => b.test(block_at(cx, pos)),
            LocCheck::Fluid(ids) => {
                use magnetite_data::blocks::{Fluid, fluid};
                let f = block_at(cx, pos).map_or(Fluid::None, fluid);
                ids.as_ref().is_none_or(|x| {
                    let n = match f {
                        Fluid::Water => "minecraft:water",
                        Fluid::Lava => "minecraft:lava",
                        _ => "minecraft:empty",
                    };
                    x.matches(n, "fluid")
                })
            }
            LocCheck::CanSeeSky(want) => {
                let top = cx
                    .game
                    .cmd_height("motion_blocking", ipos[0], ipos[2])
                    .unwrap_or(0);
                *want == Some(ipos[1] >= top)
            }
            LocCheck::Smokey(want) => {
                let smoke = (1..=5).any(|d| {
                    block_at(cx, [pos[0], pos[1] - f64::from(d), pos[2]]).is_some_and(|s| {
                        magnetite_block::state::name(s) == "minecraft:campfire"
                            && magnetite_block::state::prop(s, "lit") == Some("true")
                    })
                });
                *want == Some(smoke)
            }
            LocCheck::Light => true,
            LocCheck::Never => false,
        })
    }
}

#[derive(Clone, Copy)]
enum Axis {
    Absolute,
    Horizontal,
    X,
    Y,
    Z,
    Never,
}

fn axis(k: &str) -> Axis {
    match k {
        "absolute" => Axis::Absolute,
        "horizontal" => Axis::Horizontal,
        "x" => Axis::X,
        "y" => Axis::Y,
        "z" => Axis::Z,
        _ => Axis::Never,
    }
}

/// A distance predicate between two points.
struct DistP(Option<Vec<(Axis, Range)>>);

impl DistP {
    fn of(v: &Value) -> DistP {
        DistP(entries(v, |k, r| (axis(k), Range::of(r))))
    }

    fn test(&self, a: [f64; 3], b: [f64; 3]) -> bool {
        let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        let horiz = (d[0] * d[0] + d[2] * d[2]).sqrt();
        let abs = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        all_of(&self.0, |(ax, r)| match ax {
            Axis::Absolute => r.has(abs),
            Axis::Horizontal => r.has(horiz),
            Axis::X => r.has(d[0].abs()),
            Axis::Y => r.has(d[1].abs()),
            Axis::Z => r.has(d[2].abs()),
            Axis::Never => false,
        })
    }
}

#[derive(Clone, Copy)]
enum Flag {
    Baby,
    OnFire,
    Sneaking,
    Sprinting,
    OnGround,
    Never,
}

struct EffectWant {
    id: String,
    amplifier: Option<Range>,
    duration: Option<Range>,
}

/// Effects an entity must have.
struct EffectsP(Option<Vec<EffectWant>>);

impl EffectsP {
    fn of(v: &Value) -> EffectsP {
        EffectsP(entries(v, |en, r| EffectWant {
            id: en.to_owned(),
            amplifier: opt_range(r, "amplifier"),
            duration: opt_range(r, "duration"),
        }))
    }

    fn test(&self, e: &EntF) -> bool {
        all_of(&self.0, |w| {
            e.effects.iter().any(|(n, amp, dur)| {
                same_id(n, &w.id)
                    && w.amplifier.is_none_or(|x| x.has(f64::from(*amp)))
                    && w.duration.is_none_or(|x| x.has(f64::from(*dur)))
            })
        })
    }
}

enum EntCheck {
    Type(Ids),
    Location(LocP),
    Flags(Option<Vec<(Flag, Option<bool>)>>),
    Equipment(Option<Vec<(String, ItemP)>>),
    Components(Option<Vec<(bool, Option<String>)>>),
    Vehicle(Box<EntP>),
    Passenger(Option<Ids>),
    Distance(DistP),
    SteppingOn(LocP),
    Effects(EffectsP),
    Never,
}

/// An entity predicate.
struct EntP(Checks<EntCheck>);

impl EntP {
    fn of(v: &Value) -> EntP {
        EntP(Checks::of(v, |k, w| {
            match k.strip_prefix("minecraft:").unwrap_or(k) {
                "entity_type" => EntCheck::Type(Ids::of(w)),
                "location" => EntCheck::Location(LocP::of(w)),
                "flags" => EntCheck::Flags(entries(w, |fk, fv| {
                    let flag = match fk {
                        "is_baby" => Flag::Baby,
                        "is_on_fire" => Flag::OnFire,
                        "is_sneaking" => Flag::Sneaking,
                        "is_sprinting" => Flag::Sprinting,
                        "is_on_ground" => Flag::OnGround,
                        _ => Flag::Never,
                    };
                    (flag, fv.as_bool())
                })),
                "equipment" => {
                    EntCheck::Equipment(entries(w, |slot, p| (slot.to_owned(), ItemP::of(p))))
                }
                "components" => EntCheck::Components(entries(w, |ck, cv| {
                    (ck.ends_with("/variant"), cv.as_str().map(str::to_owned))
                })),
                "vehicle" => EntCheck::Vehicle(Box::new(EntP::of(w))),
                "passenger" => EntCheck::Passenger(w.get("minecraft:entity_type").map(Ids::of)),
                "distance" => EntCheck::Distance(DistP::of(w)),
                "stepping_on" => EntCheck::SteppingOn(LocP::of(w)),
                "effects" => EntCheck::Effects(EffectsP::of(w)),
                _ => EntCheck::Never,
            }
        }))
    }

    fn test(&self, cx: &Cx, e: &EntF) -> bool {
        self.0.all(|c| match c {
            EntCheck::Type(ids) => ids.matches(&e.kind, "entity_type"),
            EntCheck::Location(l) => l.test(cx, e.pos),
            EntCheck::Flags(list) => all_of(list, |(flag, want)| {
                let have = match flag {
                    Flag::Baby => e.baby,
                    Flag::OnFire => e.on_fire,
                    Flag::Sneaking => e.sneaking,
                    Flag::Sprinting => e.sprinting,
                    Flag::OnGround => e.on_ground,
                    Flag::Never => false,
                };
                *want == Some(have)
            }),
            EntCheck::Equipment(list) => all_of(list, |(slot, p)| {
                p.test(e.equipment.get(slot.as_str()).unwrap_or(&AIR))
            }),
            EntCheck::Components(list) => all_of(list, |(variant, want)| {
                *variant
                    && e.nbt
                        .get("variant")
                        .and_then(magnetite_nbt::Tag::as_str)
                        .is_some_and(|have| want.as_deref().is_some_and(|c| same_id(c, have)))
            }),
            EntCheck::Vehicle(p) => e.vehicle.as_ref().is_some_and(|ve| p.test(cx, ve)),
            EntCheck::Passenger(ids) => e
                .passengers
                .iter()
                .any(|k| ids.as_ref().is_none_or(|t| t.matches(k, "entity_type"))),
            EntCheck::Distance(d) => d.test(e.pos, cx.player().pos),
            EntCheck::SteppingOn(l) => l.test(cx, [e.pos[0], (e.pos[1] - 0.2).floor(), e.pos[2]]),
            EntCheck::Effects(p) => p.test(e),
            EntCheck::Never => false,
        })
    }
}

/// A loot condition, a list of them or a predicate file reference.
enum Cond {
    True,
    Never,
    List(Vec<Cond>),
    EntityProps(bool, Option<EntP>),
    LocationCheck([f64; 3], Option<LocP>),
    MatchBlock(BlockP),
    MatchTool(Option<ItemP>),
    BlockState(Option<String>, Option<Vec<(String, Option<String>)>>),
    AllOf(Option<Vec<Cond>>),
    AnyOf(Option<Vec<Cond>>),
    Inverted(Option<Box<Cond>>),
    Chance(f64),
    Weather(Option<bool>, Option<bool>),
    Attribute(Value),
    Reference(String),
}

impl Cond {
    fn of(v: &Value) -> Cond {
        let o = match v {
            Value::Null => return Cond::True,
            Value::Array(a) => return Cond::List(a.iter().map(Cond::of).collect()),
            Value::Object(o) => o,
            _ => return Cond::Never,
        };
        let ty = o
            .get("condition")
            .or_else(|| o.get("type"))
            .and_then(Value::as_str)
            .map_or("", |t| t.strip_prefix("minecraft:").unwrap_or(t));
        let terms = |k: &str| {
            o.get(k)
                .and_then(Value::as_array)
                .map(|t| t.iter().map(Cond::of).collect())
        };
        match ty {
            "entity_properties" => {
                let who = o.get("entity").and_then(Value::as_str).unwrap_or("this");
                let this = matches!(who, "this" | "interacting_entity" | "target_entity");
                Cond::EntityProps(this, o.get("predicate").map(EntP::of))
            }
            "location_check" => {
                let off = |k: &str| o.get(k).and_then(Value::as_f64).unwrap_or(0.0);
                Cond::LocationCheck(
                    [off("offsetX"), off("offsetY"), off("offsetZ")],
                    o.get("predicate").map(LocP::of),
                )
            }
            "match_block" => Cond::MatchBlock(BlockP::of(v)),
            "match_tool" => Cond::MatchTool(o.get("predicate").map(ItemP::of)),
            "block_state_property" => Cond::BlockState(
                o.get("block").and_then(Value::as_str).map(norm),
                o.get("properties").and_then(Value::as_object).map(|m| {
                    m.iter()
                        .map(|(k, w)| (k.clone(), w.as_str().map(str::to_owned)))
                        .collect()
                }),
            ),
            "all_of" => Cond::AllOf(terms("terms")),
            "any_of" | "alternative" => Cond::AnyOf(terms("terms")),
            "inverted" => Cond::Inverted(o.get("term").map(|t| Box::new(Cond::of(t)))),
            "random_chance" => Cond::Chance(o.get("chance").and_then(Value::as_f64).unwrap_or(1.0)),
            "killed_by_player" => Cond::True,
            "weather_check" => Cond::Weather(
                o.get("raining").and_then(Value::as_bool),
                o.get("thundering").and_then(Value::as_bool),
            ),
            "environment_attribute_check" => Cond::Attribute(v.clone()),
            "reference" => {
                Cond::Reference(norm(o.get("name").and_then(Value::as_str).unwrap_or("")))
            }
            _ => Cond::Never,
        }
    }

    fn test(&self, cx: &Cx, s: &Subject) -> bool {
        match self {
            Cond::True => true,
            Cond::Never => false,
            Cond::List(list) => list.iter().all(|c| c.test(cx, s)),
            Cond::EntityProps(this, pred) => match (*this, s.this) {
                (true, Some(e)) => pred.as_ref().is_none_or(|p| p.test(cx, e)),
                _ => false,
            },
            Cond::LocationCheck(off, pred) => {
                let Some(origin) = s.origin else {
                    return false;
                };
                let at = [origin[0] + off[0], origin[1] + off[1], origin[2] + off[2]];
                pred.as_ref().is_none_or(|p| p.test(cx, at))
            }
            Cond::MatchBlock(b) => b.test(s.state),
            Cond::MatchTool(pred) => match pred {
                Some(p) => p.test(s.tool.unwrap_or(&AIR)),
                None => true,
            },
            Cond::BlockState(want, props) => {
                let st = s.state;
                let name_ok = match (want, st) {
                    (Some(b), Some(st)) => b == magnetite_block::state::name(st),
                    _ => false,
                };
                name_ok
                    && all_of(props, |(k, w)| {
                        st.and_then(|st| magnetite_block::state::prop(st, k)) == w.as_deref()
                    })
            }
            Cond::AllOf(terms) => all_of(terms, |c| c.test(cx, s)),
            Cond::AnyOf(terms) => terms
                .as_ref()
                .is_some_and(|t| t.iter().any(|c| c.test(cx, s))),
            Cond::Inverted(term) => term.as_ref().is_none_or(|t| !t.test(cx, s)),
            Cond::Chance(p) => magnetite_entity::entity_rng().next_double() < *p,
            Cond::Weather(rain, thunder) => {
                let w = cx.game.world.weather;
                let (raining, thundering) = (w.is_raining(), w.is_thundering());
                rain.is_none_or(|r| r == raining) && thunder.is_none_or(|r| r == thundering)
            }
            Cond::Attribute(check) => cx.game.attribute_check(cx.world, check, s.origin),
            Cond::Reference(id) => {
                // Predicate files can change with data packs, so they are read when judged.
                let p = cx
                    .game
                    .world
                    .cmd
                    .library
                    .json
                    .get("predicate")
                    .and_then(|m| m.get(id))
                    .cloned()
                    .or_else(|| {
                        magnetite_data::files::data_json(&format!(
                            "predicate/{}.json",
                            id.strip_prefix("minecraft:").unwrap_or(id)
                        ))
                    });
                p.is_some_and(|p| Cond::of(&p).test(cx, s))
            }
        }
    }

    fn test_entity(&self, cx: &Cx, e: &EntF) -> bool {
        self.test(
            cx,
            &Subject {
                this: Some(e),
                origin: Some(e.pos),
                ..Default::default()
            },
        )
    }
}

/// Conditions about an optional entity, an absent one only meets null.
struct EntOpt {
    null: bool,
    cond: Cond,
}

impl EntOpt {
    fn of(v: &Value) -> EntOpt {
        EntOpt {
            null: v.is_null(),
            cond: Cond::of(v),
        }
    }

    fn test(&self, cx: &Cx, e: Option<&EntF>) -> bool {
        match e {
            Some(e) => self.cond.test_entity(cx, e),
            None => self.null,
        }
    }
}

enum TypeCheck {
    Tags(Option<Vec<(String, bool)>>),
    Source(EntOpt),
    Direct(EntOpt),
    IsDirect(Option<bool>),
    Never,
}

enum DmgCheck {
    Dealt(Range),
    Taken(Range),
    Blocked(Option<bool>),
    Source(EntOpt),
    Type(Option<Vec<TypeCheck>>),
    Never,
}

/// A damage predicate.
struct DmgP(Checks<DmgCheck>);

fn type_checks(v: &Value) -> Option<Vec<TypeCheck>> {
    entries(v, |tk, tv| match tk {
        "tags" => TypeCheck::Tags(tv.as_array().map(|tags| {
            tags.iter()
                .map(|tag| {
                    (
                        tag.get("id")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned(),
                        tag.get("expected").and_then(Value::as_bool).unwrap_or(true),
                    )
                })
                .collect()
        })),
        "source_entity" => TypeCheck::Source(EntOpt::of(tv)),
        "direct_entity" => TypeCheck::Direct(EntOpt::of(tv)),
        "is_direct" => TypeCheck::IsDirect(tv.as_bool()),
        _ => TypeCheck::Never,
    })
}

impl DmgP {
    fn of(v: &Value) -> DmgP {
        DmgP(Checks::of(v, |k, w| match k {
            "dealt" => DmgCheck::Dealt(Range::of(w)),
            "taken" => DmgCheck::Taken(Range::of(w)),
            "blocked" => DmgCheck::Blocked(w.as_bool()),
            "source_entity" => DmgCheck::Source(EntOpt::of(w)),
            "type" => DmgCheck::Type(type_checks(w)),
            _ => DmgCheck::Never,
        }))
    }

    // The same as a predicate object that only holds the type part.
    fn of_type(v: &Value) -> DmgP {
        DmgP(Checks::All(vec![DmgCheck::Type(type_checks(v))]))
    }

    fn test(&self, cx: &Cx, d: &DmgF) -> bool {
        self.0.all(|c| match c {
            DmgCheck::Dealt(r) => r.has(d.dealt),
            DmgCheck::Taken(r) => r.has(d.taken),
            DmgCheck::Blocked(want) => *want == Some(d.blocked),
            DmgCheck::Source(p) => p.test(cx, d.source_f.as_ref()),
            DmgCheck::Type(list) => all_of(list, |t| match t {
                TypeCheck::Tags(tags) => all_of(tags, |(id, want)| {
                    in_tag("damage_type", id, &d.kind) == *want
                }),
                TypeCheck::Source(p) => p.test(cx, d.source_f.as_ref()),
                TypeCheck::Direct(p) => p.test(cx, d.direct_f.as_ref()),
                TypeCheck::IsDirect(want) => *want == Some(d.source == d.direct),
                TypeCheck::Never => false,
            }),
            DmgCheck::Never => false,
        })
    }
}

// Whether a sculk catalyst sits within eight blocks of a point.
fn catalyst_near(cx: &Cx, pos: [f64; 3]) -> bool {
    let c = [
        pos[0].floor() as i32,
        pos[1].floor() as i32,
        pos[2].floor() as i32,
    ];
    for x in c[0] - 8..=c[0] + 8 {
        for y in c[1] - 8..=c[1] + 8 {
            for z in c[2] - 8..=c[2] + 8 {
                let (dx, dy, dz) = (
                    f64::from(x) + 0.5 - pos[0],
                    f64::from(y) + 0.5 - pos[1],
                    f64::from(z) + 0.5 - pos[2],
                );
                if dx * dx + dy * dy + dz * dz <= 64.0
                    && super::block_in(cx.game, cx.world, [x, y, z]).is_some_and(|s| {
                        magnetite_block::state::name(s) == "minecraft:sculk_catalyst"
                    })
                {
                    return true;
                }
            }
        }
    }
    false
}

/// A condition on whatever value the event gives under the same name.
struct Generic {
    key: String,
    cond: Cond,
    item: ItemP,
    items: Result<Vec<ItemP>, ItemP>,
    range: Range,
    ids: Ids,
}

impl Generic {
    fn of(k: &str, v: &Value) -> Generic {
        Generic {
            key: k.to_owned(),
            cond: Cond::of(v),
            item: ItemP::of(v),
            items: match v {
                Value::Array(preds) => Ok(preds.iter().map(ItemP::of).collect()),
                other => Err(ItemP::of(other)),
            },
            range: Range::of(v),
            ids: Ids::of(v),
        }
    }

    fn test(&self, cx: &Cx, arg: Option<&Arg>) -> bool {
        match arg {
            Some(Arg::Entity(e)) => self.cond.test_entity(cx, e),
            Some(Arg::Loc(l)) => self.cond.test(
                cx,
                &Subject {
                    this: Some(cx.player()),
                    origin: Some([
                        f64::from(l.pos[0]) + 0.5,
                        f64::from(l.pos[1]) + 0.5,
                        f64::from(l.pos[2]) + 0.5,
                    ]),
                    state: Some(l.state),
                    tool: l.tool.as_ref(),
                },
            ),
            Some(Arg::Item(i)) => self.item.test(i),
            Some(Arg::Items(list)) => match &self.items {
                Ok(preds) => {
                    let mut left: Vec<&ItemP> = preds.iter().collect();
                    for it in list {
                        left.retain(|p| !p.test(it));
                    }
                    left.is_empty()
                }
                Err(one) => list.iter().any(|i| one.test(i)),
            },
            Some(Arg::Ents(list)) => match &self.cond {
                // Every predicate of the list needs an entity that satisfies it.
                Cond::List(preds) => preds
                    .iter()
                    .all(|p| list.iter().any(|e| p.test_entity(cx, e))),
                one => list.iter().any(|e| one.test_entity(cx, e)),
            },
            Some(Arg::Num(n)) => self.range.has(*n),
            Some(Arg::Str(s)) => {
                let kind = match self.key.as_str() {
                    "blocks" | "block" => "block",
                    "entity_type" => "entity_type",
                    _ => "",
                };
                self.ids.matches(s, kind)
            }
            Some(Arg::Pos(_) | Arg::Dmg(_) | Arg::EntId(_) | Arg::EntIds(_) | Arg::Player(_))
            | None => false,
        }
    }
}

enum TrigCheck {
    Player(Cond),
    Effects(EffectsP),
    State(BlockP),
    Distance(DistP, Generic),
    StartPosition(LocP),
    KillingBlow(DmgP),
    Damage(DmgP),
    Slots(Option<Vec<(String, Range)>>),
    Generic(Generic),
}

/// The compiled conditions of one criterion.
pub(crate) struct TriggerP {
    checks: Option<Vec<TrigCheck>>,
    // No random chance or predicate file, so judging it has no effect and it may be passed over.
    pure: bool,
}

/// Ids an event must bring for a criterion to hold, so the judge can pass over the others.
pub(crate) enum Need {
    /// The first value of a name and the ids it must have, or none if the kind is not narrowed.
    Arg {
        key: String,
        str_ids: Option<Vec<String>>,
        item_ids: Option<Vec<String>>,
        items_ids: Option<Vec<String>>,
    },
    /// The biome at the block of the player.
    Biome(Vec<String>),
}

// The ids a value must be one of, none for a tag. Names are in the normalized form.
fn ids_need(ids: &Ids) -> Option<Vec<String>> {
    match ids {
        Ids::Id(ns, path) => Some(vec![format!("{ns}:{path}")]),
        Ids::Any(list) => list
            .iter()
            .map(ids_need)
            .collect::<Option<Vec<_>>>()
            .map(|l| l.concat()),
        Ids::Tag(_) => None,
        Ids::Never => Some(Vec::new()),
    }
}

// The ids a non empty item must have to pass an item predicate.
fn item_need(p: &ItemP) -> Option<Vec<String>> {
    match &p.0 {
        Checks::Null => None,
        Checks::Never => Some(Vec::new()),
        Checks::All(list) => list.iter().find_map(|c| match c {
            ItemCheck::Items(ids) => ids_need(ids),
            _ => None,
        }),
    }
}

// The biomes a player condition needs the player to stand in.
fn biome_need(c: &Cond) -> Option<Vec<String>> {
    match c {
        Cond::List(list) | Cond::AllOf(Some(list)) => list.iter().find_map(biome_need),
        Cond::EntityProps(true, Some(EntP(Checks::All(list)))) => {
            list.iter().find_map(|c| match c {
                EntCheck::Location(LocP(Checks::All(l))) => l.iter().find_map(|c| match c {
                    LocCheck::Biomes(ids) => ids_need(ids),
                    _ => None,
                }),
                _ => None,
            })
        }
        _ => None,
    }
}

// Whether conditions name a random chance or a predicate file anywhere.
fn chancy(v: &Value) -> bool {
    match v {
        Value::String(s) => matches!(
            s.strip_prefix("minecraft:").unwrap_or(s),
            "random_chance" | "reference"
        ),
        Value::Array(a) => a.iter().any(chancy),
        Value::Object(o) => o.values().any(chancy),
        _ => false,
    }
}

impl TriggerP {
    /// What an event must bring for these conditions to hold, none when nothing narrows it.
    pub(crate) fn need(&self) -> Option<Need> {
        let checks = self.checks.as_ref().filter(|_| self.pure)?;
        let arg = checks.iter().find_map(|c| match c {
            TrigCheck::Generic(g) => {
                let items = match &g.items {
                    Ok(preds) => preds.iter().find_map(item_need),
                    Err(one) => item_need(one),
                };
                let n = (ids_need(&g.ids), item_need(&g.item), items);
                (n.0.is_some() || n.1.is_some() || n.2.is_some()).then(|| Need::Arg {
                    key: g.key.clone(),
                    str_ids: n.0,
                    item_ids: n.1,
                    items_ids: n.2,
                })
            }
            _ => None,
        });
        arg.or_else(|| {
            checks.iter().find_map(|c| match c {
                TrigCheck::Player(cond) => biome_need(cond).map(Need::Biome),
                _ => None,
            })
        })
    }

    /// Compiles the conditions object of a criterion.
    pub(crate) fn of(cond: &Value) -> TriggerP {
        let checks = entries(cond, |k, v| match k {
            "player" => TrigCheck::Player(Cond::of(v)),
            "effects" => TrigCheck::Effects(EffectsP::of(v)),
            "state" => TrigCheck::State(BlockP::of(&serde_json::json!({ "state": v }))),
            "distance" => TrigCheck::Distance(DistP::of(v), Generic::of(k, v)),
            "start_position" => TrigCheck::StartPosition(LocP::of(v)),
            "killing_blow" => TrigCheck::KillingBlow(DmgP::of_type(v)),
            "damage" => TrigCheck::Damage(DmgP::of(v)),
            "slots" => TrigCheck::Slots(entries(v, |sk, r| (format!("slots_{sk}"), Range::of(r)))),
            _ => TrigCheck::Generic(Generic::of(k, v)),
        });
        TriggerP {
            checks,
            pure: !chancy(cond),
        }
    }

    /// Whether the conditions hold for an event.
    pub(crate) fn matches(&self, cx: &Cx, ev: &Event) -> bool {
        let Some(checks) = &self.checks else {
            return true;
        };
        let arg = |k: &str| ev.args.iter().find(|(n, _)| *n == k).map(|(_, a)| a);
        if ev.trigger == "minecraft:kill_mob_near_sculk_catalyst"
            && !matches!(arg("entity"), Some(Arg::Entity(e)) if catalyst_near(cx, e.pos))
        {
            return false;
        }
        checks.iter().all(|c| match c {
            TrigCheck::Player(cond) => cond.test_entity(cx, cx.player()),
            TrigCheck::Effects(p) => p.test(cx.player()),
            TrigCheck::State(b) => match arg("block_state") {
                Some(Arg::Loc(l)) => b.test(Some(l.state)),
                _ => false,
            },
            TrigCheck::Distance(d, g) => match arg("distance") {
                None => match arg("start_position") {
                    Some(Arg::Pos(s)) => d.test(*s, cx.player().pos),
                    _ => false,
                },
                some => g.test(cx, some),
            },
            TrigCheck::StartPosition(l) => match arg("start_position") {
                Some(Arg::Pos(s)) => l.test(cx, *s),
                _ => false,
            },
            TrigCheck::KillingBlow(p) => match arg("killing_blow") {
                Some(Arg::Dmg(d)) => p.test(cx, d),
                _ => false,
            },
            TrigCheck::Damage(p) => match arg("damage") {
                Some(Arg::Dmg(d)) => p.test(cx, d),
                _ => false,
            },
            TrigCheck::Slots(list) => all_of(list, |(name, r)| match arg(name) {
                Some(Arg::Num(n)) => r.has(*n),
                _ => false,
            }),
            TrigCheck::Generic(g) => g.test(cx, arg(&g.key)),
        })
    }
}

#[cfg(test)]
#[path = "pred_tests.rs"]
mod tests;
