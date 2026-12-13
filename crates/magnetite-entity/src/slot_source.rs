// Slot sources, slot collections and item providers like the vanilla world item slot package.

use magnetite_nbt::{Compound, Tag};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

const MAX_DEPTH: u32 = 32;
const CONTAINER_MAX: usize = 256;
const PROJECTILES_MAX: usize = 1024;

fn pack() -> &'static RwLock<Arc<HashMap<String, Value>>> {
    static P: std::sync::OnceLock<RwLock<Arc<HashMap<String, Value>>>> = std::sync::OnceLock::new();
    P.get_or_init(|| RwLock::new(Arc::new(HashMap::new())))
}

/// Puts the slot sources of the loaded data packs in use, by full id.
pub fn set_pack_sources(sources: HashMap<String, Value>) {
    *pack().write().unwrap_or_else(|e| e.into_inner()) = Arc::new(sources);
}

/// Definition of a slot source a data pack registers under an id.
pub fn pack_source(id: &str) -> Option<Value> {
    pack()
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .get(&full(id))
        .cloned()
}

/// Numbers of the slots behind a slot range name, like SlotRanges.
pub fn slot_range(name: &str) -> Option<Vec<i32>> {
    let range = |prefix: &str, offset: i32, size: i32| -> Option<Vec<i32>> {
        let rest = name.strip_prefix(prefix)?;
        if rest == "*" {
            return Some((offset..offset + size).collect());
        }
        // Only plain decimal numbers name a slot, like the names SlotRanges lists.
        if rest.is_empty() || (rest.len() > 1 && rest.starts_with('0')) {
            return None;
        }
        let n: i32 = rest.parse().ok().filter(|n| (0..size).contains(n))?;
        Some(vec![offset + n])
    };
    let fixed = match name {
        "contents" => Some(vec![0]),
        "weapon" | "weapon.mainhand" => Some(vec![98]),
        "weapon.offhand" => Some(vec![99]),
        "weapon.*" => Some(vec![98, 99]),
        "armor.head" => Some(vec![103]),
        "armor.chest" => Some(vec![102]),
        "armor.legs" => Some(vec![101]),
        "armor.feet" => Some(vec![100]),
        "armor.body" => Some(vec![105]),
        "armor.*" => Some(vec![103, 102, 101, 100, 105]),
        "saddle" => Some(vec![106]),
        "horse.chest" | "player.cursor" => Some(vec![499]),
        _ => None,
    };
    fixed
        .or_else(|| range("container.", 0, 54))
        .or_else(|| range("hotbar.", 0, 9))
        .or_else(|| range("inventory.", 9, 27))
        .or_else(|| range("enderchest.", 200, 27))
        .or_else(|| range("mob.inventory.", 300, 8))
        .or_else(|| range("horse.", 500, 15))
        .or_else(|| range("player.crafting.", 500, 4))
}

/// Every slot range name in vanilla order, like SlotRanges allNames.
pub fn slot_range_names() -> Vec<String> {
    let mut v = vec!["contents".to_owned()];
    let range = |v: &mut Vec<String>, prefix: &str, size: usize| {
        v.extend((0..size).map(|i| format!("{prefix}{i}")));
        v.push(format!("{prefix}*"));
    };
    range(&mut v, "container.", 54);
    range(&mut v, "hotbar.", 9);
    range(&mut v, "inventory.", 27);
    range(&mut v, "enderchest.", 27);
    range(&mut v, "mob.inventory.", 8);
    range(&mut v, "horse.", 15);
    v.extend(
        [
            "weapon",
            "weapon.mainhand",
            "weapon.offhand",
            "weapon.*",
            "armor.head",
            "armor.chest",
            "armor.legs",
            "armor.feet",
            "armor.body",
            "armor.*",
            "saddle",
            "horse.chest",
            "player.cursor",
        ]
        .map(String::from),
    );
    range(&mut v, "player.crafting.", 4);
    v
}

/// Who owns numbered slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SlotOwner {
    /// An entity by network id.
    Entity(i32),
    /// A container block.
    Block([i32; 3]),
}

/// Live slots a slot source reads and writes.
pub trait SlotStore {
    /// Stack in a numbered slot in saved form, none when the owner has no such slot, like getSlot.
    fn get(&self, owner: SlotOwner, slot: i32) -> Option<Compound>;
    /// Puts a stack into a numbered slot, false when the slot refuses it, like SlotAccess set.
    fn set(&mut self, owner: SlotOwner, slot: i32, item: &Compound) -> bool;
    /// The owner a slot range source names, such as this or container.
    fn owner(&self, source: &str) -> Option<SlotOwner>;
    /// Definition of a slot source registered under an id.
    fn named(&self, id: &str) -> Option<Value>;
    /// Rolls loot an owner still holds back before its slots are read, nothing by default.
    fn open(&mut self, _owner: SlotOwner) {}
    /// Changes a stack copy before it goes back into a slot, nothing by default.
    fn transform(&mut self, _item: &mut Compound) {}
    /// Writes back a stack whose contents changed where it lies, a plain set by default.
    fn put(&mut self, owner: SlotOwner, slot: i32, item: &Compound) {
        self.set(owner, slot, item);
    }
}

/// Item component a contents source reaches into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Contents {
    /// Shulker box and other container items.
    Container,
    /// Bundles.
    Bundle,
    /// Loaded crossbows.
    Projectiles,
}

impl Contents {
    fn key(self) -> &'static str {
        match self {
            Contents::Container => "minecraft:container",
            Contents::Bundle => "minecraft:bundle_contents",
            Contents::Projectiles => "minecraft:charged_projectiles",
        }
    }
}

/// A slot source definition, like the vanilla SlotSource types.
#[derive(Debug, Clone, PartialEq)]
pub enum SlotSource {
    /// Slots of every term in turn, like group.
    Group(Vec<SlotSource>),
    /// Slots whose item passes an item predicate, like filtered.
    Filtered(Box<SlotSource>, Value),
    /// The first slots only, like limit_slots.
    Limit(Box<SlotSource>, usize),
    /// Numbered slots of an entity or container, like slot_range.
    Range {
        /// Context parameter that owns the slots.
        source: String,
        /// Slot range name.
        name: String,
        /// Slot numbers.
        slots: Vec<i32>,
    },
    /// Items inside the container component of each item, like contents.
    Contents(Box<SlotSource>, Contents),
    /// No slots, like empty.
    Empty,
    /// A slot source registered under an id.
    Named(String),
}

fn full(id: &str) -> String {
    if id.contains(':') {
        id.to_owned()
    } else {
        format!("minecraft:{id}")
    }
}

// Context parameters a slot range may read, like the source codec of RangeSlotSource.
const SOURCES: [&str; 8] = [
    "this",
    "attacker",
    "direct_attacker",
    "attacking_player",
    "target_entity",
    "interacting_entity",
    "block_entity",
    "container",
];

impl SlotSource {
    /// Decodes a slot source, a typed object or an inline list of terms, like SlotSources DIRECT_CODEC.
    pub fn parse(v: &Value) -> Result<SlotSource, String> {
        match v {
            Value::Array(list) => Ok(SlotSource::Group(Self::terms(list)?)),
            Value::Object(o) => Self::typed(o),
            _ => Err("Not a slot source".into()),
        }
    }

    /// A registered id or a direct definition, like SlotSources CODEC.
    pub fn holder(v: &Value) -> Result<SlotSource, String> {
        match v {
            Value::String(id) => Ok(SlotSource::Named(full(id))),
            _ => Self::parse(v),
        }
    }

    // A holder set of typed sources, like SlotSources LIST_CODEC.
    fn terms(list: &[Value]) -> Result<Vec<SlotSource>, String> {
        list.iter()
            .map(|t| match t {
                Value::String(id) if !id.starts_with('#') => Ok(SlotSource::Named(full(id))),
                Value::Object(o) => Self::typed(o),
                _ => Err("Not a slot source term".to_owned()),
            })
            .collect()
    }

    fn typed(o: &serde_json::Map<String, Value>) -> Result<SlotSource, String> {
        let kind = o
            .get("type")
            .and_then(Value::as_str)
            .ok_or("Missing slot source type")?;
        let inner = || {
            o.get("slot_source")
                .ok_or_else(|| "Missing slot_source".to_owned())
                .and_then(Self::holder)
                .map(Box::new)
        };
        match full(kind).as_str() {
            "minecraft:group" => match o.get("terms") {
                Some(Value::Array(list)) => Ok(SlotSource::Group(Self::terms(list)?)),
                Some(Value::String(id)) if !id.starts_with('#') => {
                    Ok(SlotSource::Group(vec![SlotSource::Named(full(id))]))
                }
                _ => Err("Missing terms".into()),
            },
            "minecraft:filtered" => {
                let filter = o.get("item_filter").ok_or("Missing item_filter")?.clone();
                Ok(SlotSource::Filtered(inner()?, filter))
            }
            "minecraft:limit_slots" => {
                let limit = o
                    .get("limit")
                    .and_then(Value::as_i64)
                    .filter(|n| *n > 0)
                    .ok_or("Value must be positive")?;
                Ok(SlotSource::Limit(inner()?, limit as usize))
            }
            "minecraft:slot_range" => {
                let name = o
                    .get("slots")
                    .and_then(Value::as_str)
                    .ok_or("Missing slots")?;
                let slots = slot_range(name).ok_or_else(|| format!("Unknown slot {name}"))?;
                let source = o
                    .get("source")
                    .and_then(Value::as_str)
                    .unwrap_or("container");
                if !SOURCES.contains(&source) {
                    return Err(format!("Unknown source {source}"));
                }
                Ok(SlotSource::Range {
                    source: source.to_owned(),
                    name: name.to_owned(),
                    slots,
                })
            }
            "minecraft:contents" => {
                let component = o
                    .get("component")
                    .and_then(Value::as_str)
                    .map(full)
                    .ok_or("Missing component")?;
                let kind = match component.as_str() {
                    "minecraft:container" => Contents::Container,
                    "minecraft:bundle_contents" => Contents::Bundle,
                    "minecraft:charged_projectiles" => Contents::Projectiles,
                    _ => return Err("No items in component".into()),
                };
                Ok(SlotSource::Contents(inner()?, kind))
            }
            "minecraft:empty" => Ok(SlotSource::Empty),
            _ => Err(format!("Unknown slot source type {kind}")),
        }
    }

    /// Context parameters the source reads, registered sources resolved through a lookup.
    pub fn params(&self, named: &dyn Fn(&str) -> Option<Value>, out: &mut Vec<String>) {
        self.params_at(named, out, 0);
    }

    fn params_at(&self, named: &dyn Fn(&str) -> Option<Value>, out: &mut Vec<String>, depth: u32) {
        if depth > MAX_DEPTH {
            return;
        }
        match self {
            SlotSource::Group(t) => t.iter().for_each(|s| s.params_at(named, out, depth + 1)),
            SlotSource::Filtered(s, _) | SlotSource::Limit(s, _) | SlotSource::Contents(s, _) => {
                s.params_at(named, out, depth + 1);
            }
            SlotSource::Range { source, .. } => {
                if !out.contains(source) {
                    out.push(source.clone());
                }
            }
            SlotSource::Empty => {}
            SlotSource::Named(id) => {
                if let Some(s) = named(id).and_then(|v| SlotSource::parse(&v).ok()) {
                    s.params_at(named, out, depth + 1);
                }
            }
        }
    }

    /// The slots the source reaches right now, like SlotSource provide.
    pub fn provide(&self, store: &dyn SlotStore) -> Coll {
        self.provide_at(store, 0)
    }

    fn provide_at(&self, store: &dyn SlotStore, depth: u32) -> Coll {
        if depth > MAX_DEPTH {
            return Coll::Empty;
        }
        match self {
            SlotSource::Group(t) => {
                Coll::Concat(t.iter().map(|s| s.provide_at(store, depth + 1)).collect())
            }
            SlotSource::Filtered(s, p) => {
                Coll::Filtered(Box::new(s.provide_at(store, depth + 1)), p.clone())
            }
            SlotSource::Limit(s, n) => Coll::Limited(Box::new(s.provide_at(store, depth + 1)), *n),
            SlotSource::Range { source, slots, .. } => match store.owner(source) {
                Some(o) => Coll::Slots(
                    slots
                        .iter()
                        .filter(|&&s| store.get(o, s).is_some())
                        .map(|&s| (o, s))
                        .collect(),
                ),
                None => Coll::Empty,
            },
            SlotSource::Contents(s, k) => {
                Coll::FlatMapped(Box::new(s.provide_at(store, depth + 1)), *k)
            }
            SlotSource::Empty => Coll::Empty,
            SlotSource::Named(id) => store
                .named(id)
                .and_then(|v| SlotSource::parse(&v).ok())
                .map_or(Coll::Empty, |s| s.provide_at(store, depth + 1)),
        }
    }
}

/// Slots a source reached, like SlotCollection.
#[derive(Debug, Clone, PartialEq)]
pub enum Coll {
    /// No slots.
    Empty,
    /// Numbered slots of their owners.
    Slots(Vec<(SlotOwner, i32)>),
    /// Collections one after another.
    Concat(Vec<Coll>),
    /// Slots whose item passes a predicate.
    Filtered(Box<Coll>, Value),
    /// The first slots.
    Limited(Box<Coll>, usize),
    /// Slots inside a component of every item.
    FlatMapped(Box<Coll>, Contents),
}

/// True for an empty stack in saved form.
pub fn is_empty(c: &Compound) -> bool {
    let id = c.get("id").and_then(Tag::as_str).unwrap_or("minecraft:air");
    id == "minecraft:air" || c.get("count").and_then(Tag::as_i64).is_some_and(|n| n <= 0)
}

fn matches(pred: &Value, item: &Compound) -> bool {
    crate::loot::item_predicate(pred, Some(item))
}

impl Coll {
    /// Opens the owners whose items a copy reads, or the ones a count looks into.
    pub fn open(&self, store: &mut dyn SlotStore, count: bool) {
        let mut all = usize::MAX;
        self.open_first(store, count, &mut all);
    }

    // Opens owners until enough slots were read, plain slots count without a look inside.
    fn open_first(&self, store: &mut dyn SlotStore, count: bool, left: &mut usize) {
        match self {
            Coll::Empty => {}
            Coll::Slots(_) if count => {}
            Coll::Slots(list) => {
                list.iter()
                    .take(*left)
                    .for_each(|&(owner, _)| store.open(owner));
                *left = left.saturating_sub(list.len());
            }
            Coll::Concat(v) => v.iter().for_each(|c| c.open_first(store, count, left)),
            Coll::Limited(c, _) if count => c.open_first(store, count, left),
            Coll::Limited(c, limit) => {
                let most = (*limit).min(*left);
                let mut rest = most;
                c.open_first(store, count, &mut rest);
                *left -= most - rest;
            }
            Coll::Filtered(c, _) | Coll::FlatMapped(c, _) if *left > 0 => c.open(store, false),
            Coll::Filtered(..) | Coll::FlatMapped(..) => {}
        }
    }

    /// Copies of the items in the slots, like itemCopies.
    pub fn copies(&self, store: &dyn SlotStore) -> Vec<Compound> {
        match self {
            Coll::Empty => Vec::new(),
            Coll::Slots(list) => list
                .iter()
                .map(|&(o, s)| store.get(o, s).unwrap_or_default())
                .collect(),
            Coll::Concat(v) => v.iter().flat_map(|c| c.copies(store)).collect(),
            Coll::Filtered(c, p) => c
                .copies(store)
                .into_iter()
                .filter(|i| matches(p, i))
                .collect(),
            Coll::Limited(c, n) => c.copies(store).into_iter().take(*n).collect(),
            Coll::FlatMapped(c, k) => c
                .copies(store)
                .iter()
                .flat_map(|s| Mutable::read(s, *k).map_or_else(Vec::new, |m| m.items))
                .collect(),
        }
    }

    /// Number of slots, like size.
    pub fn size(&self, store: &dyn SlotStore) -> usize {
        match self {
            Coll::Empty => 0,
            Coll::Slots(list) => list.len(),
            Coll::Concat(v) => v.iter().map(|c| c.size(store)).sum(),
            Coll::Filtered(..) => self.copies(store).len(),
            Coll::Limited(c, n) => c.size(store).min(*n),
            Coll::FlatMapped(c, k) => c
                .copies(store)
                .iter()
                .map(|s| Mutable::read(s, *k).map_or(0, |m| m.items.len()))
                .sum(),
        }
    }

    /// Puts provided items into the slots and counts the changed ones, like replaceSlotItems.
    pub fn replace(&self, store: &mut dyn SlotStore, items: &mut Provider, sel: &mut Sel) -> i32 {
        match self {
            Coll::Empty => 0,
            Coll::Slots(list) => {
                let mut done = 0;
                for &(o, s) in list {
                    if !items.has_next() {
                        break;
                    }
                    store.open(o);
                    let cur = store.get(o, s).unwrap_or_default();
                    if sel.select(&cur) && store.set(o, s, &items.take()) {
                        done += 1;
                    }
                }
                done
            }
            Coll::Concat(v) => v.iter().map(|c| c.replace(store, items, sel)).sum(),
            Coll::Filtered(c, p) => {
                sel.layers.push(Layer::Filter(p.clone()));
                let n = c.replace(store, items, sel);
                sel.layers.pop();
                n
            }
            Coll::Limited(c, limit) => {
                sel.layers.push(Layer::Limit(*limit, 0));
                let n = c.replace(store, items, sel);
                sel.layers.pop();
                n
            }
            Coll::FlatMapped(c, k) => {
                let mut done = 0;
                c.modify(store, &mut Sel::default(), &mut |slot| {
                    let mut stack = slot.get();
                    if let Some(mut m) = Mutable::read(&stack, *k) {
                        done += m.replace(items, sel);
                        m.write(&mut stack);
                        slot.put_back(stack);
                    }
                });
                done
            }
        }
    }

    /// Hands every selected slot to a consumer, like modifySlots.
    pub fn modify(
        &self,
        store: &mut dyn SlotStore,
        sel: &mut Sel,
        f: &mut dyn FnMut(&mut dyn SlotAccess),
    ) {
        match self {
            Coll::Empty => {}
            Coll::Slots(list) => {
                for &(owner, slot) in list {
                    store.open(owner);
                    let cur = store.get(owner, slot).unwrap_or_default();
                    if sel.select(&cur) {
                        f(&mut RootAccess {
                            store: &mut *store,
                            owner,
                            slot,
                        });
                    }
                }
            }
            Coll::Concat(v) => {
                for c in v {
                    c.modify(store, sel, f);
                }
            }
            Coll::Filtered(c, p) => {
                sel.layers.push(Layer::Filter(p.clone()));
                c.modify(store, sel, f);
                sel.layers.pop();
            }
            Coll::Limited(c, limit) => {
                sel.layers.push(Layer::Limit(*limit, 0));
                c.modify(store, sel, f);
                sel.layers.pop();
            }
            Coll::FlatMapped(c, k) => {
                c.modify(store, &mut Sel::default(), &mut |slot| {
                    let mut stack = slot.get();
                    if let Some(mut m) = Mutable::read(&stack, *k) {
                        m.modify(&mut *slot, sel, f);
                        m.write(&mut stack);
                        slot.put_back(stack);
                    }
                });
            }
        }
    }
}

/// One slot handed to a consumer, like SlotAccess.
pub trait SlotAccess {
    /// The stack in the slot.
    fn get(&self) -> Compound;
    /// Puts a stack in, false when the slot refuses it.
    fn set(&mut self, item: Compound) -> bool;
    /// Writes back a stack changed in place, without the checks of a set.
    fn put_back(&mut self, item: Compound);
    /// Runs the change the store applies to stacks, such as the item modifier of a command.
    fn transform(&mut self, _item: &mut Compound) {}
}

struct RootAccess<'a> {
    store: &'a mut dyn SlotStore,
    owner: SlotOwner,
    slot: i32,
}

impl SlotAccess for RootAccess<'_> {
    fn get(&self) -> Compound {
        self.store.get(self.owner, self.slot).unwrap_or_default()
    }

    fn set(&mut self, item: Compound) -> bool {
        self.store.set(self.owner, self.slot, &item)
    }

    fn put_back(&mut self, item: Compound) {
        self.store.put(self.owner, self.slot, &item);
    }

    fn transform(&mut self, item: &mut Compound) {
        self.store.transform(item);
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Layer {
    Filter(Value),
    Limit(usize, usize),
}

/// Slot selection with filters and limits, counting what got through, like TrackingSlotSelector.
#[derive(Debug, Default)]
pub struct Sel {
    layers: Vec<Layer>,
    /// Slots selected so far.
    pub selected: usize,
}

impl Sel {
    fn select(&mut self, item: &Compound) -> bool {
        for layer in self.layers.iter_mut().rev() {
            match layer {
                Layer::Filter(p) => {
                    if !matches(p, item) {
                        return false;
                    }
                }
                Layer::Limit(limit, seen) => {
                    if *seen >= *limit {
                        return false;
                    }
                    *seen += 1;
                }
            }
        }
        self.selected += 1;
        true
    }
}

/// Items handed out to slots, like ItemProvider.
#[derive(Debug, Clone)]
pub struct Provider {
    items: Vec<Compound>,
    pos: usize,
    cycle: bool,
    fallback: Option<bool>,
}

impl Provider {
    /// Each item once, like ItemProvider of.
    pub fn of(items: Vec<Compound>) -> Self {
        Provider {
            items,
            pos: 0,
            cycle: false,
            fallback: None,
        }
    }

    /// The items over and over, like ItemProvider cycle.
    pub fn cycle(items: Vec<Compound>) -> Self {
        Provider {
            cycle: true,
            ..Self::of(items)
        }
    }

    /// Each item once and then empty stacks forever, like orElseProvide with an empty stack.
    pub fn or_empty(items: Vec<Compound>) -> Self {
        Provider {
            fallback: Some(false),
            ..Self::of(items)
        }
    }

    fn inner_has_next(&self) -> bool {
        if self.cycle {
            !self.items.is_empty()
        } else {
            self.pos < self.items.len()
        }
    }

    /// True while items remain.
    pub fn has_next(&self) -> bool {
        self.fallback.is_some() || self.inner_has_next()
    }

    /// Starts over, like restart.
    pub fn restart(&mut self) {
        self.pos = 0;
        if self.fallback.is_some() {
            self.fallback = Some(false);
        }
    }

    fn inner_at(&self) -> Compound {
        let i = if self.cycle {
            self.pos % self.items.len()
        } else {
            self.pos
        };
        self.items[i].clone()
    }

    fn using_fallback(&mut self) -> bool {
        match self.fallback {
            Some(true) => true,
            Some(false) if !self.inner_has_next() => {
                self.fallback = Some(true);
                true
            }
            _ => false,
        }
    }

    /// The next item, like next.
    pub fn take(&mut self) -> Compound {
        if self.using_fallback() {
            return Compound::new();
        }
        let out = self.inner_at();
        self.pos += 1;
        out
    }

    fn peek(&mut self) -> Compound {
        if self.using_fallback() {
            return Compound::new();
        }
        self.inner_at()
    }

    // Moves to the next non empty item, like findNextNonEmpty.
    fn find_non_empty(&mut self) -> bool {
        if self.fallback == Some(true) {
            return false;
        }
        let len = self.items.len();
        let found = if self.cycle {
            (0..len)
                .find(|o| !is_empty(&self.items[(self.pos + o) % len]))
                .map(|o| self.pos + o)
        } else {
            (self.pos..len).find(|&i| !is_empty(&self.items[i]))
        };
        match found {
            Some(p) => {
                self.pos = p;
                true
            }
            None => false,
        }
    }
}

/// Max stack size of a stack in saved form, its component first.
pub fn max_stack(c: &Compound) -> i32 {
    if let Some(Tag::Compound(comps)) = c.get("components")
        && let Some(n) = comps.get("minecraft:max_stack_size").and_then(Tag::as_i64)
    {
        return n as i32;
    }
    let id = c.get("id").and_then(Tag::as_str).unwrap_or("minecraft:air");
    magnetite_data::registries::ITEM
        .id(id)
        .map_or(64, |i| magnetite_data::items::max_stack_size(i as i32))
        .max(1)
}

fn count(c: &Compound) -> i64 {
    c.get("count").and_then(Tag::as_i64).unwrap_or(1)
}

fn component<'a>(c: &'a Compound, key: &str) -> Option<&'a Tag> {
    match c.get("components") {
        Some(Tag::Compound(comps)) => comps.get(key),
        _ => None,
    }
}

// A fraction kept in lowest terms, like the bundle weights.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Frac(i64, i64);

fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 {
        a.abs().max(1)
    } else {
        gcd(b, a % b)
    }
}

impl Frac {
    const ZERO: Frac = Frac(0, 1);
    const ONE: Frac = Frac(1, 1);

    fn new(n: i64, d: i64) -> Frac {
        let g = gcd(n, d);
        Frac(n / g, d / g)
    }

    fn add(self, o: Frac) -> Frac {
        Frac::new(self.0 * o.1 + o.0 * self.1, self.1 * o.1)
    }

    fn sub(self, o: Frac) -> Frac {
        Frac::new(self.0 * o.1 - o.0 * self.1, self.1 * o.1)
    }

    fn times(self, n: i64) -> Frac {
        Frac::new(self.0 * n, self.1)
    }

    fn le(self, o: Frac) -> bool {
        self.0 * o.1 <= o.0 * self.1
    }

    fn lt(self, o: Frac) -> bool {
        self.0 * o.1 < o.0 * self.1
    }
}

// Weight of one item in a bundle, like BundleContents getWeight.
fn bundle_weight(c: &Compound) -> Frac {
    if let Some(Tag::List(inner)) = component(c, "minecraft:bundle_contents") {
        let nested = inner
            .iter()
            .filter_map(Tag::as_compound)
            .fold(Frac::ZERO, |w, s| w.add(bundle_weight(s).times(count(s))));
        return nested.add(Frac::new(1, 16));
    }
    if let Some(Tag::List(bees)) = component(c, "minecraft:bees")
        && !bees.is_empty()
    {
        return Frac::ONE;
    }
    Frac::new(1, i64::from(max_stack(c)))
}

// Shulker boxes stay out of bundles, like canItemBeInBundle.
fn fits_in_bundle(c: &Compound) -> bool {
    !is_empty(c)
        && !c
            .get("id")
            .and_then(Tag::as_str)
            .is_some_and(|id| id.ends_with("shulker_box"))
}

fn same_item(a: &Compound, b: &Compound) -> bool {
    a.get("id") == b.get("id") && a.get("components") == b.get("components")
}

/// The items of a container component as a changeable list, like ContainerComponent Mutable.
struct Mutable {
    kind: Contents,
    items: Vec<Compound>,
    weight: Frac,
    flatten: bool,
}

impl Mutable {
    // The component of a stack, an empty one when missing, none for an empty stack.
    fn read(stack: &Compound, kind: Contents) -> Option<Mutable> {
        if is_empty(stack) {
            return None;
        }
        let list = match component(stack, kind.key()) {
            Some(Tag::List(l)) => l.as_slice(),
            _ => &[],
        };
        let items: Vec<Compound> = match kind {
            Contents::Container => {
                let slots: Vec<(usize, Compound)> = list
                    .iter()
                    .filter_map(Tag::as_compound)
                    .filter_map(|e| {
                        let i = e.get("slot").and_then(Tag::as_i64)?;
                        let item = e.get("item").and_then(Tag::as_compound)?;
                        Some((i as usize, item.clone()))
                    })
                    .collect();
                let size = slots.iter().map(|(i, _)| i + 1).max().unwrap_or(0);
                let mut v = vec![Compound::new(); size];
                for (i, item) in slots {
                    v[i] = item;
                }
                v
            }
            _ => list.iter().filter_map(Tag::as_compound).cloned().collect(),
        };
        let weight = if kind == Contents::Bundle {
            items
                .iter()
                .fold(Frac::ZERO, |w, s| w.add(bundle_weight(s).times(count(s))))
        } else {
            Frac::ZERO
        };
        Some(Mutable {
            kind,
            items,
            weight,
            flatten: false,
        })
    }

    // Writes the component back into the stack, like toImmutable and set.
    fn write(mut self, stack: &mut Compound) {
        self.merge();
        let list: Vec<Tag> = match self.kind {
            Contents::Container => self
                .items
                .iter()
                .enumerate()
                .filter(|(_, s)| !is_empty(s))
                .map(|(i, s)| {
                    let mut e = Compound::new();
                    e.insert("slot".into(), Tag::Int(i as i32));
                    e.insert("item".into(), Tag::Compound(s.clone()));
                    Tag::Compound(e)
                })
                .collect(),
            _ => self
                .items
                .iter()
                .filter(|s| !is_empty(s))
                .map(|s| Tag::Compound(s.clone()))
                .collect(),
        };
        let comps = match stack.get_mut("components") {
            Some(Tag::Compound(c)) => c,
            _ => {
                stack.insert("components".into(), Tag::Compound(Compound::new()));
                match stack.get_mut("components") {
                    Some(Tag::Compound(c)) => c,
                    _ => return,
                }
            }
        };
        comps.insert(self.kind.key().into(), Tag::List(list));
    }

    // Joins equal stacks after bundle changes, like mergeIdenticalStacks.
    fn merge(&mut self) {
        if self.kind != Contents::Bundle || !self.flatten {
            return;
        }
        let mut i = 0;
        while i < self.items.len() {
            if is_empty(&self.items[i]) {
                self.items.remove(i);
                continue;
            }
            let stackable = max_stack(&self.items[i]) > 1;
            let at = (i + 1..self.items.len())
                .find(|&j| stackable && same_item(&self.items[j], &self.items[i]));
            if let Some(j) = at {
                let total = count(&self.items[i]) + count(&self.items[j]);
                self.items[j].insert("count".into(), Tag::Int(total as i32));
                self.items.remove(i);
                continue;
            }
            i += 1;
        }
        self.flatten = false;
    }

    // Bundle weight with a stack added, none when it does not fit.
    fn weight_with(&self, base: Frac, s: &Compound) -> Option<Frac> {
        if !fits_in_bundle(s) {
            return None;
        }
        let w = base.add(bundle_weight(s).times(count(s)));
        w.le(Frac::ONE).then_some(w)
    }

    fn set_item(&mut self, i: usize, s: Compound) -> bool {
        if self.kind == Contents::Bundle {
            let cur = &self.items[i];
            let base = if is_empty(cur) {
                self.weight
            } else {
                self.weight.sub(bundle_weight(cur).times(count(cur)))
            };
            let w = if is_empty(&s) {
                Some(base)
            } else {
                self.weight_with(base, &s)
            };
            let Some(w) = w else {
                return false;
            };
            self.weight = w;
            self.flatten = true;
        }
        self.items[i] = s;
        true
    }

    fn can_insert(&self) -> bool {
        match self.kind {
            Contents::Container => self.items.len() < CONTAINER_MAX,
            Contents::Bundle => self.weight.lt(Frac::ONE),
            Contents::Projectiles => self.items.len() < PROJECTILES_MAX,
        }
    }

    fn add_slot(&mut self, items: &mut Provider) -> bool {
        match self.kind {
            Contents::Container => {
                let s = items.take();
                self.items.push(s);
                true
            }
            Contents::Projectiles => {
                if !items.find_non_empty() {
                    return false;
                }
                let s = items.take();
                self.items.push(s);
                true
            }
            Contents::Bundle => {
                if !items.find_non_empty() {
                    return false;
                }
                let Some(w) = self.weight_with(self.weight, &items.peek()) else {
                    return false;
                };
                let s = items.take();
                self.items.push(s);
                self.weight = w;
                self.flatten = true;
                true
            }
        }
    }

    // Replaces items and grows the list, like GrowableMutableContainer replaceSlotItems.
    fn replace(&mut self, items: &mut Provider, sel: &mut Sel) -> i32 {
        self.merge();
        let mut done = 0;
        let mut i = 0;
        while i < self.items.len() && items.has_next() {
            let cur = self.items[i].clone();
            if sel.select(&cur) && self.set_item(i, items.take()) {
                done += 1;
            }
            i += 1;
        }
        while items.has_next()
            && self.can_insert()
            && sel.select(&Compound::new())
            && self.add_slot(items)
        {
            done += 1;
        }
        done
    }

    fn modify(
        &mut self,
        parent: &mut dyn SlotAccess,
        sel: &mut Sel,
        f: &mut dyn FnMut(&mut dyn SlotAccess),
    ) {
        self.merge();
        for i in 0..self.items.len() {
            let cur = self.items[i].clone();
            if sel.select(&cur) {
                f(&mut ElemAccess {
                    m: &mut *self,
                    i,
                    parent: &mut *parent,
                });
            }
        }
    }
}

struct ElemAccess<'a> {
    m: &'a mut Mutable,
    i: usize,
    parent: &'a mut dyn SlotAccess,
}

impl SlotAccess for ElemAccess<'_> {
    fn transform(&mut self, item: &mut Compound) {
        self.parent.transform(item);
    }

    fn get(&self) -> Compound {
        self.m.items[self.i].clone()
    }

    fn set(&mut self, item: Compound) -> bool {
        self.m.set_item(self.i, item)
    }

    fn put_back(&mut self, item: Compound) {
        self.m.items[self.i] = item;
    }
}

#[cfg(test)]
#[path = "slot_source_tests.rs"]
mod tests;
