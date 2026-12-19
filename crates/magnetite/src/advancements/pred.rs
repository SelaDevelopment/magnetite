// Trigger conditions and loot conditions.

use super::checks::{
    BlockP, DistP, DmgP, EffectsP, EntCheck, EntP, Ids, ItemP, LocCheck, LocP, Range, SourceP,
    StateP, unknown,
};
use super::facts::{Arg, DmgF, EntF, Event, ItemF};
use crate::game::{Game, GameEntity};
use magnetite_command::cond::predicate;
use magnetite_entity::item_sub;
use magnetite_nbt::{Compound, Tag};
use magnetite_world::Chunk;
use serde_json::Value;
use std::cell::{Cell, OnceCell, RefCell};

// Predicate files inside each other that are still followed.
const MAX_DEPTH: u32 = 32;

/// What conditions can look at.
pub(crate) struct Cx<'a> {
    pub game: &'a Game,
    pub dim: &'a str,
    // The world the player is in.
    world: u8,
    entity: Option<&'a GameEntity>,
    // Facts of the player.
    player: OnceCell<EntF>,
    // The last biome lookup.
    biome: RefCell<Option<([i32; 3], Option<String>)>>,
    // Structure starts of the last chunk a structure check looked at.
    starts: RefCell<Option<([i32; 2], Starts)>>,
    // Predicate files being read.
    depth: Cell<u32>,
    // A block as it was when the event happened.
    past: Cell<Option<([i32; 3], u32)>>,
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
            depth: Cell::new(0),
            past: Cell::new(None),
        }
    }

    // Context of a loot roll.
    fn of_roll(game: &'a Game, world: u8) -> Self {
        Self {
            game,
            dim: crate::dimension::name(world),
            world,
            entity: None,
            player: OnceCell::new(),
            biome: RefCell::new(None),
            starts: RefCell::new(None),
            depth: Cell::new(0),
            past: Cell::new(None),
        }
    }

    fn player(&self) -> &EntF {
        self.player
            .get_or_init(|| self.entity.map(EntF::of).unwrap_or_default())
    }

    /// Where the player is.
    pub(super) fn player_pos(&self) -> [f64; 3] {
        self.entity.map_or([0.0; 3], |e| e.pos.to_array())
    }

    /// Facts of an entity by its id.
    pub(super) fn entity(&self, id: i32) -> Option<EntF> {
        self.game.adv_peek(id).map(EntF::of)
    }

    /// The loaded chunk of a block.
    pub(super) fn chunk(&self, at: [i32; 3]) -> Option<&Chunk> {
        super::chunk_in(self.game, self.world, at)
    }

    /// Block state at a position of a loaded chunk.
    pub(super) fn block(&self, at: [i32; 3]) -> Option<u32> {
        match self.past.get() {
            Some((pos, state)) if pos == at => Some(state),
            _ => super::block_in(self.game, self.world, at),
        }
    }

    /// Sky and block light at a position of a loaded chunk.
    pub(super) fn light(&self, at: [i32; 3]) -> Option<[i32; 2]> {
        let light = &self.chunk(at)?.light;
        let (x, z) = ((at[0] & 15) as usize, (at[2] & 15) as usize);
        Some([light.sky_at(x, at[1], z), light.block_at(x, at[1], z)].map(i32::from))
    }

    /// Light the sky loses to the night and the weather.
    pub(super) fn sky_darken(&self) -> i32 {
        let (_, weather) = self.game.world.sky_of(self.dim);
        let time = self.game.day_time_of(self.world);
        let [rain, thunder] = if crate::dimension::has_weather(self.world) {
            [weather.rain_level, weather.thunder_level]
        } else {
            [0.0; 2]
        };
        crate::environment::sky_darken(self.world, time, rain, thunder)
    }

    fn with_biome<R>(&self, pos: [i32; 3], f: impl FnOnce(Option<&str>) -> R) -> R {
        let mut b = self.biome.borrow_mut();
        if b.as_ref().is_none_or(|(at, _)| *at != pos) {
            *b = Some((pos, super::biome_in(self.game, self.world, pos)));
        }
        f(b.as_ref().and_then(|(_, name)| name.as_deref()))
    }

    /// Whether the biome at a position is one of some.
    pub(super) fn biome_is(&self, ids: &Ids, pos: [i32; 3]) -> bool {
        self.with_biome(pos, |name| {
            name.is_some_and(|name| ids.matches(name, "worldgen/biome"))
        })
    }

    /// Whether a position is in a structure.
    pub(super) fn structure_is(&self, want: &Value, pos: [i32; 3]) -> bool {
        let mut s = self.starts.borrow_mut();
        let chunk = [pos[0] >> 4, pos[2] >> 4];
        if s.as_ref().is_none_or(|(at, _)| *at != chunk) {
            *s = Some((chunk, super::referenced_starts(self.game, self.world, pos)));
        }
        s.as_ref()
            .is_some_and(|(_, starts)| super::structure_in(starts, want, pos))
    }

    /// Runs code with the biome at the block of the player.
    pub(crate) fn player_biome<R>(&self, f: impl FnOnce(Option<&str>) -> R) -> R {
        self.with_biome(self.player_pos().map(|x| x.floor() as i32), f)
    }
}

/// Tests a location predicate at a point of a world.
pub(crate) fn location_at(game: &Game, world: u8, p: &Value, at: [f64; 3]) -> bool {
    LocP::of(p).test(&Cx::of_roll(game, world), at)
}

/// Tests an entity predicate with distances measured from a point.
pub(crate) fn entity_from(
    game: &Game,
    world: u8,
    p: &Value,
    e: &EntF,
    from: Option<[f64; 3]>,
) -> bool {
    EntP::of(p).test(&Cx::of_roll(game, world), e, from)
}

// What one condition is tested on.
#[derive(Clone, Copy, Default)]
struct Subject<'a> {
    this: Option<&'a EntF>,
    origin: Option<[f64; 3]>,
    block: Option<([i32; 3], u32)>,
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

/// Whether two ids are the same with the default namespace added.
pub(super) fn same_id(a: &str, b: &str) -> bool {
    let split = |s| str::split_once(s, ':').unwrap_or(("minecraft", s));
    split(a) == split(b)
}

/// A loot condition, a list of them or a predicate file.
enum Cond {
    Never,
    AllOf(Vec<Cond>),
    AnyOf(Vec<Cond>),
    Inverted(Box<Cond>),
    // Whether the entity is the subject and what it must be.
    EntityProps(bool, Option<EntP>),
    LocationCheck([f64; 3], Option<LocP>),
    MatchBlock(BlockP),
    MatchTool(Option<ItemP>),
    Chance(f64),
    Weather(Option<bool>, Option<bool>),
    Attribute(Value),
    Reference(String),
    // A condition the loot rules test.
    Other(Value),
}

impl Cond {
    fn of(v: &Value) -> Cond {
        let o = match v {
            Value::String(id) => return Cond::Reference(norm(id)),
            Value::Array(a) => return Cond::AllOf(a.iter().map(Cond::of).collect()),
            Value::Object(o) => o,
            _ => {
                unknown("condition");
                return Cond::Never;
            }
        };
        let text = |k: &str| o.get(k).and_then(Value::as_str);
        let flag = |k: &str| o.get(k).and_then(Value::as_bool);
        let terms = || {
            let terms = o.get("terms").and_then(Value::as_array);
            terms.into_iter().flatten().map(Cond::of).collect()
        };
        let ty = text("type").or_else(|| text("condition")).unwrap_or("");
        match ty.strip_prefix("minecraft:").unwrap_or(ty) {
            "all_of" => Cond::AllOf(terms()),
            "any_of" => Cond::AnyOf(terms()),
            "inverted" => Cond::Inverted(Box::new(o.get("term").map_or(Cond::Never, Cond::of))),
            "entity_properties" => Cond::EntityProps(
                text("entity") == Some("this"),
                o.get("predicate").map(EntP::of),
            ),
            "location_check" => {
                let off = |k: &str| o.get(k).and_then(Value::as_f64).unwrap_or(0.0);
                Cond::LocationCheck(
                    ["offsetX", "offsetY", "offsetZ"].map(off),
                    o.get("predicate").map(LocP::of),
                )
            }
            "match_block" => Cond::MatchBlock(BlockP::of(v)),
            "match_tool" => Cond::MatchTool(o.get("predicate").map(ItemP::of)),
            "random_chance" if o.get("chance").is_some_and(Value::is_number) => {
                Cond::Chance(o.get("chance").and_then(Value::as_f64).unwrap_or(0.0))
            }
            "weather_check" => Cond::Weather(flag("raining"), flag("thundering")),
            "environment_attribute_check" => Cond::Attribute(v.clone()),
            "reference" => Cond::Reference(norm(text("name").unwrap_or(""))),
            // No player hurt the subject of a trigger.
            "killed_by_player" => Cond::Never,
            _ => Cond::Other(v.clone()),
        }
    }

    fn test(&self, cx: &Cx, s: &Subject) -> bool {
        match self {
            Cond::Never => false,
            Cond::AllOf(terms) => terms.iter().all(|c| c.test(cx, s)),
            Cond::AnyOf(terms) => terms.iter().any(|c| c.test(cx, s)),
            Cond::Inverted(term) => !term.test(cx, s),
            Cond::EntityProps(this, pred) => pred.as_ref().is_none_or(|p| {
                let e = s.this.filter(|_| *this);
                e.is_some_and(|e| p.test(cx, e, s.origin))
            }),
            Cond::LocationCheck(off, pred) => s.origin.is_some_and(|o| {
                let at = [0, 1, 2].map(|i| o[i] + off[i]);
                pred.as_ref().is_none_or(|p| p.test(cx, at))
            }),
            Cond::MatchBlock(b) => s.block.is_some_and(|(at, state)| b.test(cx, at, state)),
            Cond::MatchTool(pred) => s
                .tool
                .is_some_and(|t| pred.as_ref().is_none_or(|p| p.test(t))),
            Cond::Chance(p) => magnetite_entity::entity_rng().next_double() < *p,
            Cond::Weather(rain, thunder) => {
                let [raining, thundering] = cx.game.storms_in(cx.world);
                rain.is_none_or(|r| r == raining) && thunder.is_none_or(|r| r == thundering)
            }
            Cond::Attribute(check) => cx.game.attribute_check(cx.world, check, s.origin),
            Cond::Reference(id) => {
                if cx.depth.get() >= MAX_DEPTH {
                    return false;
                }
                // Predicate files can change with data packs.
                let Some(p) = predicate(&cx.game.world.cmd, id) else {
                    return false;
                };
                cx.depth.set(cx.depth.get() + 1);
                let holds = Cond::of(&p).test(cx, s);
                cx.depth.set(cx.depth.get() - 1);
                holds
            }
            Cond::Other(v) => {
                let this = s.this.map(|e| e.seen.id);
                let at = s.origin.unwrap_or_else(|| cx.player_pos());
                cx.game.command_condition(cx.world, v, this, at)
            }
        }
    }

    // Distances count from the player.
    fn test_entity(&self, cx: &Cx, e: &EntF) -> bool {
        self.test(
            cx,
            &Subject {
                this: Some(e),
                origin: Some(cx.player_pos()),
                ..Default::default()
            },
        )
    }
}

// Whether a sculk catalyst sits within eight blocks of a point.
fn catalyst_near(cx: &Cx, pos: [f64; 3]) -> bool {
    let c = pos.map(|v| v.floor() as i32);
    for x in c[0] - 8..=c[0] + 8 {
        for y in c[1] - 8..=c[1] + 8 {
            for z in c[2] - 8..=c[2] + 8 {
                let [dx, dy, dz] = [0, 1, 2].map(|i| f64::from([x, y, z][i]) + 0.5 - pos[i]);
                if dx * dx + dy * dy + dz * dz <= 64.0
                    && cx.block([x, y, z]).is_some_and(|s| {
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

enum TrigCheck {
    Player(Cond),
    /// Effects of the player.
    Effects(EffectsP),
    /// The state of a block.
    State(StateP),
    /// The way from the start to the player.
    Travel(DistP),
    Start(LocP),
    KillingBlow(SourceP),
    Damage(DmgP),
    /// Full, empty and occupied slots.
    Slots([Option<Range>; 3]),
    /// A value of the event and the registry of its ids.
    Ids(&'static str, Ids, &'static str),
    Num(&'static str, Range),
    /// One item or any of several.
    Item(&'static str, ItemP),
    /// The changed item or the whole inventory.
    Inventory(Vec<ItemP>),
    /// Used items that each count for one predicate.
    Ingredients(Vec<ItemP>),
    /// An entity or any of several.
    Entity(&'static str, Cond),
    /// Both parents of a child in any order.
    Parents(Option<Cond>, Option<Cond>),
    /// Victims that may each count for only one predicate.
    Victims(Vec<Cond>, bool),
    /// The block of the event with the tool used on it.
    Place(Cond),
    Potion(Value),
    Never,
}

/// The compiled conditions of one criterion.
pub(crate) struct TriggerP(Vec<TrigCheck>);

/// Ids an event must bring for a criterion to hold.
pub(crate) enum Need {
    /// The value of a name and the ids it must have.
    Arg(&'static str, Vec<String>),
    /// The biome at the block of the player.
    Biome(Vec<String>),
}

// The biomes a player condition needs the player to stand in.
fn biome_need(c: &Cond) -> Option<Vec<String>> {
    match c {
        Cond::AllOf(list) => list.iter().find_map(biome_need),
        Cond::EntityProps(true, Some(EntP(list))) => list.iter().find_map(|c| match c {
            EntCheck::Location(LocP(list)) => list.iter().find_map(|c| match c {
                LocCheck::Biomes(ids) => ids.need(),
                _ => None,
            }),
            _ => None,
        }),
        _ => None,
    }
}

const NUMBERS: [&str; 9] = [
    "num_bees_inside",
    "level",
    "levels",
    "duration",
    "durability",
    "delta",
    "unique_entity_types",
    "signal_strength",
    "count",
];
const ITEMS: [&str; 3] = ["item", "rod", "fired_from_weapon"];
const ENTITIES: [&str; 9] = [
    "entity",
    "child",
    "cause",
    "source",
    "lightning",
    "bystander",
    "projectile",
    "zombie",
    "villager",
];

fn named(list: &[&'static str], key: &str) -> Option<&'static str> {
    list.iter().copied().find(|k| *k == key)
}

impl TrigCheck {
    fn of(trigger: &str, key: &str, v: &Value) -> TrigCheck {
        let items = || {
            let list = v.as_array().into_iter().flatten();
            list.map(ItemP::of).collect()
        };
        match key {
            "player" => TrigCheck::Player(Cond::of(v)),
            "effects" => TrigCheck::Effects(EffectsP::of(v)),
            "state" => TrigCheck::State(StateP::of(v)),
            "distance" if trigger == "minecraft:used_ender_eye" => {
                TrigCheck::Num("distance", Range::of(v))
            }
            "distance" => TrigCheck::Travel(DistP::of(v)),
            "start_position" => TrigCheck::Start(LocP::of(v)),
            "killing_blow" => TrigCheck::KillingBlow(SourceP::of(v)),
            "damage" => TrigCheck::Damage(DmgP::of(v)),
            "slots" => {
                TrigCheck::Slots(["full", "empty", "occupied"].map(|k| v.get(k).map(Range::of)))
            }
            "blocks" => TrigCheck::Ids("blocks", Ids::of(v), "block"),
            "recipes" => TrigCheck::Ids("recipes", Ids::of(v), "recipe"),
            "loot_tables" => TrigCheck::Ids("loot_tables", Ids::of(v), "loot_table"),
            "from" => TrigCheck::Ids("from", Ids::of(v), "dimension"),
            "to" => TrigCheck::Ids("to", Ids::of(v), "dimension"),
            "items" => TrigCheck::Inventory(items()),
            "ingredients" => TrigCheck::Ingredients(items()),
            "victims" => {
                let list = v.as_array().into_iter().flatten();
                let own = trigger == "minecraft:killed_by_arrow";
                TrigCheck::Victims(list.map(Cond::of).collect(), own)
            }
            "location" => TrigCheck::Place(Cond::of(v)),
            "potion" => TrigCheck::Potion(v.clone()),
            _ => {
                if let Some(k) = named(&NUMBERS, key) {
                    TrigCheck::Num(k, Range::of(v))
                } else if let Some(k) = named(&ITEMS, key) {
                    TrigCheck::Item(k, ItemP::of(v))
                } else if let Some(k) = named(&ENTITIES, key) {
                    TrigCheck::Entity(k, Cond::of(v))
                } else {
                    unknown(key);
                    TrigCheck::Never
                }
            }
        }
    }

    fn need(&self) -> Option<Need> {
        match self {
            TrigCheck::Ids(key, ids, _) => ids.need().map(|n| Need::Arg(key, n)),
            TrigCheck::Item(key, p) => p.need().map(|n| Need::Arg(key, n)),
            TrigCheck::Inventory(list) => match list.as_slice() {
                [one] => one.need().map(|n| Need::Arg("item", n)),
                list => needed("items", list),
            },
            TrigCheck::Ingredients(list) => needed("ingredients", list),
            _ => None,
        }
    }

    fn holds(&self, cx: &Cx, ev: &Event) -> bool {
        let arg = |k: &str| ev.args.iter().find(|(n, _)| *n == k).map(|(_, a)| a);
        let items = |k: &str| match arg(k) {
            Some(Arg::Items(list)) => list.as_slice(),
            _ => &[],
        };
        let damage = |k: &str, f: &dyn Fn(&DmgF) -> bool| match arg(k) {
            Some(Arg::Dmg(d)) => f(d),
            _ => false,
        };
        match self {
            TrigCheck::Player(c) => c.test_entity(cx, cx.player()),
            TrigCheck::Effects(p) => p.test(cx.player()),
            TrigCheck::State(p) => {
                matches!(arg("state"), Some(Arg::Loc(l)) if p.test(l.state))
            }
            TrigCheck::Travel(d) => {
                matches!(arg("start_position"), Some(Arg::Pos(s)) if d.test(*s, cx.player_pos()))
            }
            TrigCheck::Start(p) => {
                matches!(arg("start_position"), Some(Arg::Pos(s)) if p.test(cx, *s))
            }
            TrigCheck::KillingBlow(p) => damage("killing_blow", &|d| p.test(cx, d)),
            TrigCheck::Damage(p) => damage("damage", &|d| p.test(cx, d)),
            TrigCheck::Slots(want) => {
                let names = ["slots_full", "slots_empty", "slots_occupied"];
                want.iter().zip(names).all(|(r, name)| {
                    r.is_none_or(|r| matches!(arg(name), Some(Arg::Num(n)) if r.has(*n)))
                })
            }
            TrigCheck::Ids(key, ids, kind) => {
                matches!(arg(key), Some(Arg::Str(s)) if ids.matches(s, kind))
            }
            TrigCheck::Num(key, r) => matches!(arg(key), Some(Arg::Num(n)) if r.has(*n)),
            TrigCheck::Item(key, p) => match arg(key) {
                Some(Arg::Item(i)) => p.test(i),
                Some(Arg::Items(list)) => list.iter().any(|i| p.test(i)),
                _ => false,
            },
            TrigCheck::Inventory(list) => match list.as_slice() {
                [one] => matches!(arg("item"), Some(Arg::Item(i)) if !i.is_empty() && one.test(i)),
                list => list
                    .iter()
                    .all(|p| items("items").iter().any(|i| !i.is_empty() && p.test(i))),
            },
            TrigCheck::Ingredients(list) => each_own(list, items("ingredients"), ItemP::test),
            TrigCheck::Entity(key, c) => match arg(key) {
                Some(Arg::Entity(e)) => c.test_entity(cx, e),
                Some(Arg::Ents(list)) => list.iter().any(|e| c.test_entity(cx, e)),
                _ => false,
            },
            TrigCheck::Parents(a, b) => {
                let (Some(Arg::Entity(x)), Some(Arg::Entity(y))) = (arg("parent"), arg("partner"))
                else {
                    return false;
                };
                let is = |c: &Option<Cond>, e| c.as_ref().is_none_or(|c| c.test_entity(cx, e));
                is(a, x) && is(b, y) || is(a, y) && is(b, x)
            }
            TrigCheck::Victims(list, own) => {
                let Some(Arg::Ents(victims)) = arg("victims") else {
                    return list.is_empty();
                };
                let is = |c: &Cond, e: &EntF| c.test_entity(cx, e);
                if *own {
                    each_own(list, victims, is)
                } else {
                    list.iter().all(|c| victims.iter().any(|e| is(c, e)))
                }
            }
            TrigCheck::Place(c) => {
                let Some(Arg::Loc(l)) = arg("location") else {
                    return false;
                };
                let place = Subject {
                    this: Some(cx.player()),
                    origin: Some(l.pos.map(|v| f64::from(v) + 0.5)),
                    block: Some((l.pos, l.state)),
                    tool: l.tool.as_ref(),
                };
                cx.past.set(place.block);
                let holds = c.test(cx, &place);
                cx.past.set(None);
                holds
            }
            TrigCheck::Potion(want) => {
                matches!(arg("potion"), Some(Arg::Str(s)) if potion_holds(want, s))
            }
            TrigCheck::Never => false,
        }
    }
}

// The need of the first item predicate that names its items.
fn needed(key: &'static str, list: &[ItemP]) -> Option<Need> {
    let ids = list.iter().find_map(ItemP::need);
    ids.map(|ids| Need::Arg(key, ids))
}

// Whether every predicate finds a value no other one used.
fn each_own<P, T>(list: &[P], values: &[T], holds: impl Fn(&P, &T) -> bool) -> bool {
    let mut left: Vec<&T> = values.iter().collect();
    list.iter().all(|p| {
        let found = left.iter().position(|v| holds(p, v));
        found.map(|at| left.remove(at)).is_some()
    })
}

// Whether a plain potion of a type passes a potion predicate.
fn potion_holds(want: &Value, potion: &str) -> bool {
    let one = |k: &str, t: Tag| Compound::from_iter([(k.to_owned(), t)]);
    let held = one("potion", Tag::String(potion.to_owned()));
    let held = one("minecraft:potion_contents", Tag::Compound(held));
    let held = one("components", Tag::Compound(held));
    item_sub::test("potion_contents", want, &held)
}

impl TriggerP {
    /// What an event must bring for these conditions to hold.
    pub(crate) fn need(&self) -> Option<Need> {
        let arg = self.0.iter().find_map(TrigCheck::need);
        arg.or_else(|| {
            self.0.iter().find_map(|c| match c {
                TrigCheck::Player(cond) => biome_need(cond).map(Need::Biome),
                _ => None,
            })
        })
    }

    /// Compiles the conditions object of a criterion.
    pub(crate) fn of(trigger: &str, conditions: &Value) -> TriggerP {
        let mut parents = [None, None];
        let mut checks = Vec::new();
        for (k, v) in conditions.as_object().into_iter().flatten() {
            match k.as_str() {
                "parent" => parents[0] = Some(Cond::of(v)),
                "partner" => parents[1] = Some(Cond::of(v)),
                k => checks.push(TrigCheck::of(trigger, k, v)),
            }
        }
        let [parent, partner] = parents;
        if parent.is_some() || partner.is_some() {
            checks.push(TrigCheck::Parents(parent, partner));
        }
        TriggerP(checks)
    }

    /// Whether the conditions hold for an event.
    pub(crate) fn matches(&self, cx: &Cx, ev: &Event) -> bool {
        let dead = ev.args.iter().find(|(n, _)| *n == "entity");
        if ev.trigger == "minecraft:kill_mob_near_sculk_catalyst"
            && !matches!(dead, Some((_, Arg::Entity(e))) if catalyst_near(cx, e.pos))
        {
            return false;
        }
        self.0.iter().all(|c| c.holds(cx, ev))
    }
}

#[cfg(test)]
#[path = "pred_tests.rs"]
mod tests;
