// The loot context of a plugin as a roll environment, every context key with the facts it gives.

use crate::game::Game;
use magnetite_entity::item_fn::json_to_nbt;
use magnetite_entity::loot::{LootEntity, LootEnv, LootSlots, block_matches, item_predicate};
use magnetite_entity::slot_source::{SlotOwner, SlotStore};
use magnetite_entity::{item_from_nbt, item_to_nbt};
use magnetite_jvm::wire::WireReader;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::ItemStack;
use magnetite_world::BlockEntity;
use serde_json::{Value, json};

/// An entity of a plugin context, its id and type.
#[derive(Debug, Clone, Default)]
pub(crate) struct Who {
    pub id: i32,
    pub kind: String,
}

/// The damage source of a plugin context, its type with the causing and the direct entity.
pub(crate) struct Damage {
    pub kind: String,
    pub causing: Option<Who>,
    pub direct: Option<Who>,
}

/// The values a plugin put in its loot context, none for each key it left out.
#[derive(Default)]
pub(crate) struct Facts {
    pub origin: Option<[f64; 3]>,
    pub this: Option<Who>,
    pub attacker: Option<Who>,
    pub direct_attacker: Option<Who>,
    pub last_player: Option<Who>,
    pub target: Option<Who>,
    pub interacting: Option<Who>,
    pub damage: Option<Damage>,
    pub luck: f32,
    pub tool: Option<ItemStack>,
    pub state: Option<u32>,
    pub block_entity: Option<(BlockEntity, [i32; 3])>,
    pub explosion_radius: Option<f32>,
    pub enchantment_level: Option<i32>,
    pub enchantment_active: Option<bool>,
    pub additional_cost: bool,
}

fn flag(r: &mut WireReader) -> Option<bool> {
    r.int().map(|v| v != 0)
}

fn who(r: &mut WireReader) -> Option<Option<Who>> {
    let id = r.int()?;
    if id < 0 {
        return Some(None);
    }
    let kind = r.str()?.to_owned();
    Some(Some(Who { id, kind }))
}

impl Facts {
    /// Reads the context part of a loot request.
    pub(crate) fn read(r: &mut WireReader) -> Option<Facts> {
        let mut f = Facts::default();
        if flag(r)? {
            f.origin = Some([r.double()?, r.double()?, r.double()?]);
        }
        f.this = who(r)?;
        f.attacker = who(r)?;
        f.direct_attacker = who(r)?;
        f.last_player = who(r)?;
        f.target = who(r)?;
        f.interacting = who(r)?;
        if flag(r)? {
            f.damage = Some(Damage {
                kind: r.str()?.to_owned(),
                causing: who(r)?,
                direct: who(r)?,
            });
        }
        f.luck = r.double()? as f32;
        if flag(r)? {
            f.tool = Some(crate::plugin_events::parse_item(r.bytes()?));
        }
        f.state = u32::try_from(r.int()?).ok();
        if flag(r)? {
            let mut be = BlockEntity::new(r.str()?);
            be.data = crate::host_templates::compound(r).ok()?;
            f.block_entity = Some((be, [r.int()?, r.int()?, r.int()?]));
        }
        if flag(r)? {
            f.explosion_radius = Some(r.double()? as f32);
        }
        if flag(r)? {
            f.enchantment_level = Some(r.int()?);
        }
        f.enchantment_active = match r.int()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        };
        f.additional_cost = flag(r)?;
        Some(f)
    }
}

/// A plugin random, drawn through the Java stub a request names.
#[derive(Clone, Copy)]
pub(crate) struct JavaRandom(usize);

/// Kinds of draws both sides know.
pub(crate) mod kind {
    /// Int below the bound.
    pub const BOUNDED: i32 = 0;
    /// Float from zero up to one, as its bits.
    pub const FLOAT: i32 = 1;
    /// Fair coin.
    pub const BOOL: i32 = 2;
    /// Any int.
    pub const INT: i32 = 3;
    /// Any long.
    pub const LONG: i32 = 4;
    /// Double from zero up to one, as its bits.
    pub const DOUBLE: i32 = 5;
    /// Normal distribution, as the bits of a double.
    pub const GAUSSIAN: i32 = 6;
    /// Starts the random again from a seed.
    pub const SEED: i32 = 7;
}

type DrawFn = extern "C" fn(i32, i32) -> i64;

impl JavaRandom {
    /// The random behind a stub address, none for zero.
    pub(crate) fn at(address: i64) -> Option<Self> {
        usize::try_from(address)
            .ok()
            .filter(|a| *a != 0)
            .map(JavaRandom)
    }

    fn draw(self, kind: i32, bound: i32) -> i64 {
        // Safe because the bridge sends the address of a global stub with exactly this signature.
        let f = unsafe { std::mem::transmute::<usize, DrawFn>(self.0) };
        f(kind, bound)
    }

    pub(crate) fn next_int(self, bound: i32) -> i32 {
        // Kept below the bound, so no plugin random can reach past a list.
        (self.draw(kind::BOUNDED, bound) as i32).clamp(0, (bound - 1).max(0))
    }

    pub(crate) fn next_float(self) -> f32 {
        f32::from_bits(self.draw(kind::FLOAT, 0) as u32)
    }

    pub(crate) fn next_bool(self) -> bool {
        self.draw(kind::BOOL, 0) != 0
    }
}

impl magnetite_entity::loot::SlotDraws for JavaRandom {
    fn next_int(&mut self, bound: i32) -> i32 {
        JavaRandom::next_int(*self, bound)
    }

    fn next_bool(&mut self) -> bool {
        JavaRandom::next_bool(*self)
    }
}

/// Reads biomes of a world in every place plugin code may run.
pub(crate) struct Biomes(pub u8);

impl magnetite_entity::loot::LootWorld for Biomes {
    fn biome(&self, pos: [i32; 3]) -> Option<String> {
        crate::world_access::read_level(self.0, |l| l.biome(pos))
    }

    fn attribute_check(&self, check: &Value, at: Option<[f64; 3]>) -> Option<bool> {
        Some(crate::loot_world::check_in(self.0, check, at))
    }
}

/// The entities of a context by their target name, with the facts conditions read.
pub(crate) struct People(Vec<(&'static str, LootEntity)>);

impl People {
    /// Takes the facts of every entity, only id and type while no game can be read.
    pub(crate) fn of(f: &Facts, g: Option<&Game>) -> People {
        let named = [
            ("this", &f.this),
            ("attacker", &f.attacker),
            ("direct_attacker", &f.direct_attacker),
            ("attacking_player", &f.last_player),
            ("target_entity", &f.target),
            ("interacting_entity", &f.interacting),
        ];
        People(
            named
                .into_iter()
                .filter_map(|(n, w)| Some((n, facts_of(w.as_ref()?, g))))
                .collect(),
        )
    }

    pub(crate) fn get(&self, name: &str) -> Option<&LootEntity> {
        self.0.iter().find(|(n, _)| *n == name).map(|(_, e)| e)
    }
}

/// The facts of one entity of a context.
pub(crate) fn facts_of(w: &Who, g: Option<&Game>) -> LootEntity {
    match g.and_then(|g| g.ent(w.id)) {
        Some(e) => crate::combat::loot_of(e),
        None => LootEntity {
            id: w.id,
            kind: w.kind.clone(),
            ..Default::default()
        },
    }
}

/// The environment of a plugin roll, the mob environment with every other context key on top.
pub(crate) struct PluginEnv<'a> {
    /// Entity, damage and location facts, and the draws without a plugin random.
    pub mob: &'a mut dyn LootEnv,
    pub facts: &'a Facts,
    pub people: &'a People,
    pub game: Option<&'a Game>,
    pub dim: u8,
    pub random: Option<JavaRandom>,
    /// Player a fill player head function names.
    pub head: Option<String>,
}

fn short(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

fn text<'v>(v: &'v Value, key: &str) -> Option<&'v str> {
    v.get(key).and_then(Value::as_str)
}

impl PluginEnv<'_> {
    // Saved data of an entity target, like getEntityTagToCompare.
    fn entity_nbt(&self, target: &str) -> Option<Compound> {
        self.game?.command_nbt(self.people.get(target)?.id)
    }

    // An entity predicate, the parts about the world are read live.
    fn entity_matches(&self, e: &LootEntity, p: &Value) -> bool {
        let Some(parts) = p.as_object() else {
            return true;
        };
        let (live, own): (serde_json::Map<_, _>, serde_json::Map<_, _>) =
            parts.clone().into_iter().partition(|(k, _)| {
                matches!(
                    short(k),
                    "location" | "distance" | "stepping_on" | "effects" | "passenger"
                )
            });
        if !e.matches(&Value::Object(own)) {
            return false;
        }
        if live.is_empty() {
            return true;
        }
        let Some((g, who)) = self.game.and_then(|g| Some((g, g.ent(e.id)?))) else {
            return false;
        };
        let measured = live.keys().any(|k| short(k) == "distance");
        let from = self.facts.origin;
        if measured && from.is_none() {
            return false;
        }
        crate::advancements::entity_from(
            g,
            self.dim,
            &Value::Object(live),
            who,
            from.unwrap_or_default(),
        )
    }

    // The block condition on the state and the block entity, like MatchBlock.
    fn match_block(&self, c: &Value) -> bool {
        let Some(state) = self.facts.state else {
            return false;
        };
        let mut p = c.clone();
        let nbt = p.as_object_mut().and_then(|o| o.remove("nbt"));
        let components = p.as_object_mut().and_then(|o| o.remove("components"));
        if !block_matches(&p, state) {
            return false;
        }
        let be = self.facts.block_entity.as_ref();
        if let Some(want) = nbt {
            let want = want
                .as_str()
                .and_then(|s| magnetite_command::snbt::parse(s).ok());
            let have = be.map(|(b, at)| Tag::Compound(full_data(b, *at)));
            let same = want.is_some_and(|w| {
                have.is_some() && magnetite_entity::item_sub::nbt_matches(&w, have.as_ref())
            });
            if !same {
                return false;
            }
        }
        components
            .and_then(|c| c.as_object().cloned())
            .is_none_or(|want| {
                be.is_some_and(|(b, _)| {
                    want.iter()
                        .all(|(k, v)| block_component(b, k) == Some(json_to_nbt(v)))
                })
            })
    }

    // Scores of an entity inside the wanted ranges, like EntityHasScoreCondition.
    fn scores_match(&mut self, c: &Value) -> bool {
        let who = text(c, "entity").and_then(|t| self.people.get(t));
        let (Some(g), Some(e)) = (self.game, who) else {
            return false;
        };
        let Some(t) = g.command_target(e.id) else {
            return false;
        };
        let holder = magnetite_command::util::holder_name(&t);
        let Some(wanted) = c.get("scores").and_then(Value::as_object) else {
            return true;
        };
        wanted.iter().all(|(objective, range)| {
            let score = g.world.cmd.scoreboard.get(&holder, objective);
            score
                .map(|s| s.value)
                .is_some_and(|v| self.in_range(range, v))
        })
    }

    // An int range whose bounds may be number providers.
    fn in_range(&mut self, range: &Value, v: i32) -> bool {
        let check = json!({"condition": "int_value_check", "value": v, "test": range});
        magnetite_entity::loot::test(self, &check, 0)
    }

    fn copy_name(&self, f: &Value, s: &mut ItemStack) {
        let source = text(f, "source").unwrap_or("");
        let name = if source == "block_entity" {
            let Some((be, _)) = &self.facts.block_entity else {
                return;
            };
            be.data.get("CustomName").cloned()
        } else {
            if self.people.get(source).is_none() {
                return;
            }
            self.entity_nbt(source)
                .and_then(|n| n.get("CustomName").cloned())
        };
        edit_components(s, |c| put(c, "minecraft:custom_name", name));
    }

    fn copy_state(&self, f: &Value, s: &mut ItemStack) {
        let Some(state) = self.facts.state else {
            return;
        };
        let wanted = f.get("properties").and_then(Value::as_array);
        let values: Vec<(&str, &str)> = wanted
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|p| Some((p, magnetite_block::state::prop(state, p)?)))
            .collect();
        if values.is_empty() {
            return;
        }
        edit_components(s, |c| {
            let mut all = match c.shift_remove("minecraft:block_state") {
                Some(Tag::Compound(old)) => old,
                _ => Compound::new(),
            };
            for (k, v) in values {
                all.insert(k.to_owned(), Tag::String(v.to_owned()));
            }
            c.insert("minecraft:block_state".into(), Tag::Compound(all));
        });
    }

    // Every component a source holds, like CopyComponentsFunction, with its include and exclude lists.
    fn copy_components(&self, f: &Value, s: &mut ItemStack) {
        let held = match text(f, "source").unwrap_or("") {
            "block_entity" => match &self.facts.block_entity {
                Some((be, _)) => block_components(be),
                None => return,
            },
            "tool" => match &self.facts.tool {
                Some(t) => item_components(t),
                None => return,
            },
            target => match self.people.get(target) {
                Some(e) => self.entity_components(target, e),
                None => return,
            },
        };
        let names = |key: &str| {
            f.get(key).and_then(Value::as_array).map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(|n| short(n).to_owned())
                    .collect::<Vec<_>>()
            })
        };
        let (include, exclude) = (names("include"), names("exclude").unwrap_or_default());
        let mut picked = Compound::new();
        for (k, v) in held {
            let n = short(&k).to_owned();
            if include.as_ref().is_none_or(|i| i.contains(&n)) && !exclude.contains(&n) {
                picked.insert(k, v);
            }
        }
        if !picked.is_empty() {
            magnetite_block::loot::apply_components(s, picked);
        }
    }

    // Components an entity gives, its name, its custom data and its variants.
    fn entity_components(&self, target: &str, e: &LootEntity) -> Compound {
        let mut out = Compound::new();
        if let Some(nbt) = self.entity_nbt(target) {
            if let Some(t) = nbt.get("CustomName") {
                out.insert("minecraft:custom_name".into(), t.clone());
            }
            if let Some(Tag::Compound(d)) = nbt.get("data")
                && !d.is_empty()
            {
                out.insert("minecraft:custom_data".into(), Tag::Compound(d.clone()));
            }
        }
        for (id, value) in &e.components {
            out.insert(id.clone(), Tag::String(value.clone()));
        }
        out
    }

    // Copies paths of entity, block entity or storage data into the custom data, like CopyCustomDataFunction.
    fn copy_custom_data(&self, f: &Value, s: &mut ItemStack) {
        use magnetite_command::nbtpath::NbtPath;
        let source = f.get("source").unwrap_or(&Value::Null);
        let storage = text(source, "type").map(short) == Some("storage");
        let target = source.as_str().or_else(|| text(source, "target"));
        let data = if storage {
            let id = text(source, "source").unwrap_or("");
            self.game.map(|g| g.world.cmd.storage_get(id))
        } else if target == Some("block_entity") {
            let be = self.facts.block_entity.as_ref();
            be.map(|(b, at)| full_data(b, *at))
        } else {
            target.and_then(|t| self.entity_nbt(t))
        };
        let Some(data) = data.map(Tag::Compound) else {
            return;
        };
        edit_components(s, |c| {
            let before = match c.get("minecraft:custom_data") {
                Some(Tag::Compound(d)) => d.clone(),
                _ => Compound::new(),
            };
            let mut into = Tag::Compound(before);
            let mut touched = false;
            for op in f.get("ops").and_then(Value::as_array).into_iter().flatten() {
                let path = |key: &str| NbtPath::parse(text(op, key).unwrap_or("")).ok();
                let (Some(from), Some(to)) = (path("source"), path("target")) else {
                    continue;
                };
                let Ok(found) = from.get(&data) else {
                    continue;
                };
                let Some(last) = found.last() else {
                    continue;
                };
                touched = true;
                // A path that does not fit the data is skipped, like the caught syntax error.
                let _ = match text(op, "op").unwrap_or("") {
                    "append" => to.insert(-1, &mut into, &found),
                    "merge" => found.iter().try_fold(0, |n, t| match t {
                        Tag::Compound(t) => to.merge_into(&mut into, t).map(|m| n + m),
                        _ => Ok(n),
                    }),
                    _ => to.set(&mut into, last),
                };
            }
            if let (true, Tag::Compound(into)) = (touched, into) {
                let data = (!into.is_empty()).then_some(Tag::Compound(into));
                put(c, "minecraft:custom_data", data);
            }
        });
    }
}

// Sets or removes a component.
fn put(c: &mut Compound, key: &str, value: Option<Tag>) {
    match value {
        Some(v) => {
            c.insert(key.to_owned(), v);
        }
        None => {
            c.shift_remove(key);
        }
    }
}

// Changes the saved components of a stack and keeps its count.
fn edit_components(s: &mut ItemStack, f: impl FnOnce(&mut Compound)) {
    if s.item == 0 {
        return;
    }
    let count = s.count;
    let mut saved = item_to_nbt(s);
    // Counts at or below zero still carry their item through later functions.
    saved.insert("count".into(), Tag::Int(1));
    let mut comps = match saved.shift_remove("components") {
        Some(Tag::Compound(c)) => c,
        _ => Compound::new(),
    };
    f(&mut comps);
    if !comps.is_empty() {
        saved.insert("components".into(), Tag::Compound(comps));
    }
    if let Some(back) = item_from_nbt(&saved) {
        *s = back;
        s.count = count;
    }
}

// Saved data of a block entity with its type and place, like saveWithFullMetadata.
fn full_data(be: &BlockEntity, at: [i32; 3]) -> Compound {
    let mut out = be.data.clone();
    out.insert("id".into(), Tag::String(be.kind.clone()));
    for (k, v) in ["x", "y", "z"].into_iter().zip(at) {
        out.insert(k.into(), Tag::Int(v));
    }
    out
}

// Components block entities keep in their own data fields.
const IMPLICIT: [&str; 9] = [
    "custom_name",
    "lock",
    "container",
    "container_loot",
    "bees",
    "banner_patterns",
    "pot_decorations",
    "profile",
    "note_block_sound",
];

// One component of a block entity, from its data fields or its stored components.
fn block_component(be: &BlockEntity, name: &str) -> Option<Tag> {
    magnetite_block::loot::saved_component(be, name).or_else(|| match be.data.get("components") {
        Some(Tag::Compound(c)) => c.get(&format!("minecraft:{}", short(name))).cloned(),
        _ => None,
    })
}

// Every component of a block entity, like collectComponents.
fn block_components(be: &BlockEntity) -> Compound {
    let mut out = match be.data.get("components") {
        Some(Tag::Compound(c)) => c.clone(),
        _ => Compound::new(),
    };
    for name in IMPLICIT {
        if let Some(t) = magnetite_block::loot::saved_component(be, name) {
            out.insert(format!("minecraft:{name}"), t);
        }
    }
    out
}

// Every component of a stack, the defaults of its item with its own changes on top.
fn item_components(s: &ItemStack) -> Compound {
    let mut out = Compound::new();
    let defaults = magnetite_entity::item_info::defaults(s.item);
    for (k, v) in defaults.as_object().into_iter().flatten() {
        out.insert(k.clone(), json_to_nbt(v));
    }
    if let Some(Tag::Compound(own)) = item_to_nbt(s).shift_remove("components") {
        for (k, v) in own {
            match k.strip_prefix('!') {
                Some(gone) => out.shift_remove(gone),
                None => out.insert(k, v),
            };
        }
    }
    out
}

// The entities and the block entity of a context as slot owners.
struct Slots<'a> {
    facts: &'a Facts,
    people: &'a People,
    game: Option<&'a Game>,
}

impl SlotStore for Slots<'_> {
    fn get(&self, owner: SlotOwner, slot: i32) -> Option<Compound> {
        match owner {
            SlotOwner::Entity(_) => crate::item_slots::GameSlots(self.game?).slot(owner, slot),
            SlotOwner::Block(_) => {
                let (be, _) = self.facts.block_entity.as_ref()?;
                let slot = usize::try_from(slot).ok()?;
                let s = magnetite_block::blocks::container_slot(be, slot)?;
                Some(if s.is_empty() {
                    Compound::new()
                } else {
                    item_to_nbt(&s)
                })
            }
        }
    }

    fn set(&mut self, _owner: SlotOwner, _slot: i32, _item: &Compound) -> bool {
        false
    }

    fn owner(&self, source: &str) -> Option<SlotOwner> {
        if source == "block_entity" {
            let (_, at) = self.facts.block_entity.as_ref()?;
            return Some(SlotOwner::Block(*at));
        }
        self.people.get(source).map(|e| SlotOwner::Entity(e.id))
    }

    fn named(&self, id: &str) -> Option<Value> {
        magnetite_entity::slot_source::pack_source(id)
    }
}

impl LootEnv for PluginEnv<'_> {
    fn next_int(&mut self, bound: i32) -> i32 {
        match self.random {
            Some(r) => r.next_int(bound),
            None => self.mob.next_int(bound),
        }
    }

    fn next_float(&mut self) -> f32 {
        match self.random {
            Some(r) => r.next_float(),
            None => self.mob.next_float(),
        }
    }

    fn luck(&self) -> f32 {
        self.facts.luck
    }

    fn tool_enchant(&self, ench: &str) -> Option<i32> {
        let t = self.facts.tool.as_ref()?;
        Some(magnetite_block::items::stack::enchant_level(t, ench))
    }

    fn attacker_enchant(&self, ench: &str) -> i32 {
        self.mob.attacker_enchant(ench)
    }

    fn explosion_radius(&self) -> Option<f32> {
        self.facts.explosion_radius
    }

    fn enchantment_level(&self) -> Option<i32> {
        self.facts.enchantment_level
    }

    fn context_condition(&mut self, kind: &str, c: &Value) -> Option<bool> {
        Some(match kind {
            "entity_properties" => {
                let who = text(c, "entity").and_then(|t| self.people.get(t));
                // No predicate holds for anyone, a predicate needs the entity, like vanilla.
                c.get("predicate")
                    .is_none_or(|p| who.is_some_and(|e| self.entity_matches(e, p)))
            }
            // Vanilla needs the source and the origin for this one.
            "damage_source_properties" => {
                self.facts.damage.is_some()
                    && self.facts.origin.is_some()
                    && self.mob.context_condition(kind, c).unwrap_or(false)
            }
            "location_check" => match (self.game, self.facts.origin) {
                (Some(g), Some(o)) => {
                    let off = |k: &str| c.get(k).and_then(Value::as_f64).unwrap_or(0.0);
                    let at = [
                        o[0] + off("offsetX"),
                        o[1] + off("offsetY"),
                        o[2] + off("offsetZ"),
                    ];
                    c.get("predicate")
                        .is_none_or(|p| crate::advancements::location_at(g, self.dim, p, at))
                }
                _ => return self.mob.context_condition(kind, c),
            },
            "match_tool" => self.facts.tool.as_ref().is_some_and(|t| {
                let saved = (!t.is_empty()).then(|| item_to_nbt(t));
                c.get("predicate")
                    .is_none_or(|p| item_predicate(p, saved.as_ref()))
            }),
            "match_block" => self.match_block(c),
            "block_state_property" => self.facts.state.is_some_and(|s| {
                let mut p = json!({"blocks": c.get("block")});
                if let Some(props) = c.get("properties") {
                    p["state"] = props.clone();
                }
                block_matches(&p, s)
            }),
            "enchantment_active_check" => {
                let want = c.get("active").and_then(Value::as_bool);
                want.is_some() && want == self.facts.enchantment_active
            }
            "entity_scores" => self.scores_match(c),
            "time_check" => {
                let Some(g) = self.game else {
                    return Some(false);
                };
                let time = match c.get("period").and_then(Value::as_i64) {
                    Some(p) if p != 0 => g.world.day_time % p,
                    _ => g.world.day_time,
                };
                let range = c.get("value").cloned().unwrap_or(Value::Null);
                self.in_range(&range, time as i32)
            }
            "weather_check" => {
                let Some(g) = self.game else {
                    return Some(false);
                };
                let w = g.world.weather;
                let here = crate::dimension::has_weather(self.dim);
                let want = |k: &str| c.get(k).and_then(Value::as_bool);
                want("raining").is_none_or(|r| r == (here && w.is_raining()))
                    && want("thundering").is_none_or(|t| t == (here && w.is_thundering()))
            }
            _ => return self.mob.context_condition(kind, c),
        })
    }

    fn context_function(&mut self, kind: &str, f: &Value, s: &mut ItemStack) -> bool {
        match kind {
            "copy_name" => self.copy_name(f, s),
            "copy_state" | "copy_block_state" => self.copy_state(f, s),
            "copy_components" => self.copy_components(f, s),
            "copy_custom_data" => self.copy_custom_data(f, s),
            "fill_player_head" => {
                let who = text(f, "entity").and_then(|t| self.people.get(t));
                let head = self.game.zip(who).and_then(|(g, e)| {
                    let t = g.command_target(e.id)?;
                    t.is_player().then_some(t.name)
                });
                self.head = head;
                // Without a player the head stays plain.
                return self.head.is_none();
            }
            _ => return self.mob.context_function(kind, f, s),
        }
        true
    }

    fn dynamic(&mut self, name: &str, out: &mut Vec<ItemStack>) {
        if let Some((be, _)) = &self.facts.block_entity {
            magnetite_block::loot::dynamic_items(be, name, out);
        }
    }

    fn slots(&mut self, source: &Value, out: &mut Vec<ItemStack>) {
        let store = Slots {
            facts: self.facts,
            people: self.people,
            game: self.game,
        };
        magnetite_entity::loot::slot_items(&store, source, out);
    }

    fn player_name(&self) -> Option<String> {
        self.head.clone()
    }

    fn additional_cost(&self) -> bool {
        self.facts.additional_cost
    }
}
