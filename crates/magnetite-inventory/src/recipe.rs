// Recipes loaded from the vanilla data files.

use crate::special::SHAPES;
use crate::stack::{self, item_id, make};
use magnetite_data::files;
use magnetite_protocol::types::{ComponentValue, ItemStack, StewEffect};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// A set of items that satisfy one recipe slot.
#[derive(Debug, Clone, Default)]
pub struct Ingredient {
    /// Sorted item ids.
    pub ids: Vec<i32>,
    /// Item ids in the order the recipe lists them.
    pub listed: Vec<i32>,
    /// Tag name when the ingredient is one tag.
    pub tag: Option<String>,
    /// Stacks of a plugin exact choice.
    pub exact: Vec<ItemStack>,
    /// Java id of a plugin predicate choice.
    pub predicate: Option<i32>,
}

/// Key of the JSON object that holds the exact stacks of a plugin ingredient.
pub const EXACT_KEY: &str = "magnetite:exact";
/// Key of the JSON object that holds the Java id of a plugin predicate choice.
pub const PREDICATE_KEY: &str = "magnetite:predicate";

/// Key of the id of a special recipe plugins add back.
pub const KNOWN_KEY: &str = "magnetite:known";

/// Tests a stack against a plugin predicate choice by its id.
pub type PredicateTest = fn(i32, &ItemStack) -> bool;

static PREDICATE_TEST: OnceLock<PredicateTest> = OnceLock::new();

/// Sets how predicate choices are tested.
pub fn set_predicate_test(test: PredicateTest) {
    let _ = PREDICATE_TEST.set(test);
}

impl Ingredient {
    /// True when the stack is one of the items or an exact stack apart from its count.
    pub fn test(&self, s: &ItemStack) -> bool {
        if s.is_empty() {
            return false;
        }
        if let Some(id) = self.predicate {
            return PREDICATE_TEST.get().is_some_and(|t| t(id, s));
        }
        if self.exact.is_empty() {
            return self.has_item(s.item);
        }
        self.exact.iter().any(|e| stack::same_stack(e, s))
    }

    /// True when the item type is in the set.
    pub fn has_item(&self, item: i32) -> bool {
        self.ids.binary_search(&item).is_ok()
    }

    /// Parses a string, a tag string, an array of them or a plugin exact stack list.
    pub fn parse(v: &Value) -> Ingredient {
        let mut ids = Vec::new();
        let mut tag = None;
        let mut exact = Vec::new();
        let mut predicate = None;
        let mut add = |s: &str| {
            if let Some(t) = s.strip_prefix('#') {
                ids.extend_from_slice(stack::tag_items(t));
                tag = Some(t.to_owned());
            } else {
                ids.push(item_id(s));
            }
        };
        match v {
            Value::String(s) => add(s),
            Value::Array(a) => a.iter().filter_map(Value::as_str).for_each(&mut add),
            Value::Object(o) => {
                predicate = o
                    .get(PREDICATE_KEY)
                    .and_then(Value::as_i64)
                    .and_then(|i| i32::try_from(i).ok());
                let list = o.get(EXACT_KEY).and_then(Value::as_array);
                for s in list.into_iter().flatten().filter_map(Value::as_str) {
                    if let Some(st) = decode_hex(s).filter(|st| !st.is_empty()) {
                        ids.push(st.item);
                        exact.push(st);
                    }
                }
            }
            _ => {}
        }
        if matches!(v, Value::Array(_)) {
            tag = None;
        }
        let listed = ids.clone();
        ids.sort_unstable();
        ids.dedup();
        Ingredient {
            ids,
            listed,
            tag,
            exact,
            predicate,
        }
    }
}

/// Decodes a stack from hex item codec bytes.
pub fn decode_hex(hex: &str) -> Option<ItemStack> {
    use magnetite_protocol::Decode;
    let bytes: Option<Vec<u8>> = (0..hex.len())
        .step_by(2)
        .map(|i| {
            hex.get(i..i + 2)
                .and_then(|b| u8::from_str_radix(b, 16).ok())
        })
        .collect();
    let bytes = bytes?;
    let mut r = bytes.as_slice();
    ItemStack::decode(&mut r).ok()
}

/// Crafting grid contents.
#[derive(Debug, Clone, Copy)]
pub struct Grid<'a> {
    /// Width.
    pub w: usize,
    /// Height.
    pub h: usize,
    /// Cells row by row.
    pub cells: &'a [ItemStack],
}

impl Grid<'_> {
    /// Number of filled cells.
    pub fn count(&self) -> usize {
        self.cells.iter().filter(|c| !c.is_empty()).count()
    }

    /// Filled cells in reading order.
    pub fn items(&self) -> Vec<&ItemStack> {
        self.cells.iter().filter(|c| !c.is_empty()).collect()
    }

    /// Bounds of the filled area.
    fn bounds(&self) -> Option<(usize, usize, usize, usize)> {
        let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
        for y in 0..self.h {
            for x in 0..self.w {
                if !self.cells[y * self.w + x].is_empty() {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x);
                    y1 = y1.max(y);
                }
            }
        }
        (x0 != usize::MAX).then(|| (x0, y0, x1 - x0 + 1, y1 - y0 + 1))
    }
}

/// Shaped pattern.
#[derive(Debug, Clone)]
pub struct Shaped {
    /// Width.
    pub w: usize,
    /// Height.
    pub h: usize,
    /// Ingredients row by row.
    pub cells: Vec<Option<Ingredient>>,
}

impl Shaped {
    fn matches_at(&self, g: &Grid, ox: usize, oy: usize, mirror: bool) -> bool {
        for y in 0..self.h {
            for x in 0..self.w {
                let px = if mirror { self.w - 1 - x } else { x };
                let want = &self.cells[y * self.w + px];
                let have = &g.cells[(oy + y) * g.w + ox + x];
                match want {
                    None => {
                        if !have.is_empty() {
                            return false;
                        }
                    }
                    Some(i) => {
                        if !i.test(have) {
                            return false;
                        }
                    }
                }
            }
        }
        true
    }

    fn matches(&self, g: &Grid) -> bool {
        let Some((x0, y0, w, h)) = g.bounds() else {
            return false;
        };
        if w != self.w || h != self.h {
            return false;
        }
        self.matches_at(g, x0, y0, false) || self.matches_at(g, x0, y0, true)
    }
}

/// Special crafting recipe kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Special {
    /// Dyes an armor piece.
    Dye,
    /// Copies a banner.
    BannerDuplicate,
    /// Copies a written book.
    BookCloning,
    FireworkRocket,
    FireworkStar,
    /// Fades a firework star.
    FireworkStarFade,
    /// Extends a map.
    MapExtending,
    /// Combines two damaged items.
    RepairItem,
    /// Puts a banner on a shield.
    ShieldDecoration,
    /// Tipped arrows.
    Imbue,
    DecoratedPot,
}

/// Cooking station of a cooking recipe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Cook {
    /// Furnace.
    Smelting,
    /// Blast furnace.
    Blasting,
    /// Smoker.
    Smoking,
    Campfire,
}

/// What a recipe does.
#[derive(Debug, Clone)]
pub enum Kind {
    /// Shaped crafting.
    Shaped(Shaped),
    /// Shapeless crafting.
    Shapeless(Vec<Ingredient>),
    /// Changes the item of one input.
    Transmute {
        /// The input that keeps its components.
        input: Ingredient,
        /// The second item.
        material: Ingredient,
    },
    /// Special crafting.
    Special(Special, Vec<(String, Ingredient)>),
    Cooking {
        station: Cook,
        /// Input.
        ingredient: Ingredient,
        /// Experience.
        xp: f32,
        /// Ticks.
        time: i32,
    },
    Stonecutting(Ingredient),
    /// Smithing transform.
    SmithTransform {
        template: Ingredient,
        base: Ingredient,
        addition: Ingredient,
    },
    /// Smithing trim.
    SmithTrim {
        template: Ingredient,
        base: Ingredient,
        addition: Ingredient,
        /// Pattern id.
        pattern: String,
    },
}

/// One recipe.
#[derive(Debug, Clone)]
pub struct Recipe {
    /// Recipe id such as minecraft:oak_planks.
    pub id: String,
    /// Display id used on the wire.
    pub display_id: i32,
    pub kind: Kind,
    pub result: ItemStack,
    /// Group name.
    pub group: String,
    /// Recipe book category name.
    pub category: String,
    /// Smithing keeps the components of the base.
    pub copy_components: bool,
    /// Unlocking it shows a notice.
    pub notifies: bool,
}

/// Key of the recipe JSON flag that turns off copying the smithing base components.
pub const COPY_KEY: &str = "magnetite:copy_components";

/// One brewing recipe.
#[derive(Debug, Clone)]
pub struct Brew {
    /// Recipe id.
    pub id: String,
    /// Items the bottle may be.
    pub input: Ingredient,
    /// Potion registry ids the bottle must hold.
    pub input_potions: Option<Vec<i32>>,
    pub reagent: Ingredient,
    /// The brewed stack.
    pub output: ItemStack,
    /// A plugin added it.
    pub plugin: bool,
}

/// Key of the flag rebuild puts on brewing recipes that come from plugins.
const PLUGIN_KEY: &str = "magnetite:plugin";

impl Brew {
    /// True when the bottle and the reagent fit.
    pub fn matches(&self, bottle: &ItemStack, reagent: &ItemStack) -> bool {
        self.input.test(bottle)
            && self
                .input_potions
                .as_ref()
                .is_none_or(|p| potion_of(bottle).is_some_and(|x| p.contains(&x)))
            && self.reagent.test(reagent)
    }

    /// The bottle side as one choice.
    pub fn input_choice(&self) -> Ingredient {
        let Some(potions) = &self.input_potions else {
            return self.input.clone();
        };
        let mut exact = Vec::new();
        for &item in &self.input.ids {
            for &p in potions {
                let mut s = ItemStack::new(item, 1);
                set_potion(&mut s, p);
                exact.push(s);
            }
        }
        Ingredient {
            ids: self.input.ids.clone(),
            listed: self.input.listed.clone(),
            tag: None,
            exact,
            predicate: None,
        }
    }
}

/// All recipes.
#[derive(Debug, Default)]
pub struct Recipes {
    /// Every recipe in load order.
    pub all: Vec<Recipe>,
    /// Brewing recipes.
    pub brewing: Vec<Brew>,
    /// Indexes of crafting recipes.
    pub crafting: Vec<usize>,
    /// Indexes of cooking recipes by station.
    pub cooking: HashMap<Cook, Vec<usize>>,
    /// Indexes of stonecutting recipes.
    pub stonecutting: Vec<usize>,
    /// Indexes of smithing recipes.
    pub smithing: Vec<usize>,
    by_id: HashMap<String, usize>,
    uses: HashMap<i32, Vec<usize>>,
    groups: Vec<String>,
}

/// Recipes with data pack recipes merged in.
static PACK: AtomicPtr<Recipes> = AtomicPtr::new(std::ptr::null_mut());
static GENERATION: AtomicU64 = AtomicU64::new(0);
// The recipes changed since the merged set was built.
static STALE: AtomicBool = AtomicBool::new(false);

/// The loaded recipes.
pub fn recipes() -> &'static Recipes {
    if STALE.load(Ordering::Acquire) {
        merge();
    }
    let p = PACK.load(Ordering::Acquire);
    if p.is_null() {
        return vanilla();
    }
    // Safe because the pointer comes from a leaked box that is never freed.
    unsafe { &*p }
}

fn vanilla() -> &'static Recipes {
    static R: OnceLock<Recipes> = OnceLock::new();
    R.get_or_init(|| build(vanilla_entries().iter()))
}

/// Recipes of the loaded data packs and of plugins.
struct Layers {
    pack: Vec<(String, Value)>,
    /// Plugin recipes by id.
    plugin: Vec<(String, Value)>,
    /// Plugins removed every recipe.
    cleared: bool,
}

static LAYERS: Mutex<Layers> = Mutex::new(Layers {
    pack: Vec::new(),
    plugin: Vec::new(),
    cleared: false,
});

/// Merges data pack recipes by id over vanilla ones. Old sets stay allocated.
pub fn set_pack_recipes(pack: Vec<(String, Value)>) {
    let mut layers = LAYERS.lock().unwrap_or_else(PoisonError::into_inner);
    layers.pack = pack;
    layers.cleared = false;
    changed(&layers);
}

/// One change plugins make to the recipes.
#[derive(Debug, Clone)]
pub enum PluginRecipe {
    /// Adds or replaces a recipe from its vanilla JSON.
    Set(String, Value),
    /// Removes the recipe with this id.
    Remove(String),
    /// Removes every recipe.
    Clear,
    /// Drops every plugin change.
    Reset,
}

/// Applies one plugin change and builds the recipe set again.
pub fn change_plugin_recipes(change: PluginRecipe) {
    let mut layers = LAYERS.lock().unwrap_or_else(PoisonError::into_inner);
    let (id, recipe) = match change {
        PluginRecipe::Set(id, v) if is_brewing(&v) => {
            let mut v = v;
            if let Some(o) = v.as_object_mut() {
                o.insert(PLUGIN_KEY.into(), Value::Bool(true));
            }
            (id, v)
        }
        PluginRecipe::Set(id, v) => {
            // A special recipe comes back by the id it had.
            let known = v.get(KNOWN_KEY).and_then(Value::as_str);
            let found = known.and_then(|known| {
                let vanilla = vanilla_entries();
                let mut all = layers.pack.iter().rev().chain(vanilla.iter());
                all.find(|(i, _)| i == known).map(|(_, v)| v.clone())
            });
            (id, found.unwrap_or(v))
        }
        PluginRecipe::Remove(id) => (id, Value::Null),
        PluginRecipe::Clear | PluginRecipe::Reset => {
            layers.plugin.clear();
            layers.cleared = matches!(change, PluginRecipe::Clear);
            changed(&layers);
            return;
        }
    };
    match layers.plugin.iter_mut().find(|(i, _)| *i == id) {
        Some(slot) => slot.1 = recipe,
        None => layers.plugin.push((id, recipe)),
    }
    changed(&layers);
}

/// True when a recipe of any kind has the id. It does not build a changed set.
pub fn recipe_exists(id: &str) -> bool {
    if !STALE.load(Ordering::Acquire) {
        return recipes().contains(id);
    }
    let layers = LAYERS.lock().unwrap_or_else(PoisonError::into_inner);
    let of = |layer: &[(String, Value)]| {
        let found = layer.iter().rev().find(|(i, _)| i == id);
        found.map(|(_, v)| !v.is_null())
    };
    match of(&layers.plugin) {
        Some(there) => there,
        None if layers.cleared => false,
        None => of(&layers.pack).unwrap_or_else(|| vanilla().contains(id)),
    }
}

fn is_brewing(v: &Value) -> bool {
    let ty = v.get("type").and_then(Value::as_str).unwrap_or("");
    ty.strip_prefix("minecraft:").unwrap_or(ty) == "brewing"
}

/// Drops every brewing change plugins made. Other recipes stay.
pub fn reset_plugin_brewing() {
    let mut layers = LAYERS.lock().unwrap_or_else(PoisonError::into_inner);
    if !layers
        .plugin
        .iter()
        .any(|(_, v)| v.is_null() || is_brewing(v))
    {
        return;
    }
    let base: HashSet<String> = vanilla_entries()
        .iter()
        .chain(&layers.pack)
        .filter(|(_, v)| is_brewing(v))
        .map(|(id, _)| id.clone())
        .collect();
    let before = layers.plugin.len();
    layers.plugin.retain(|(id, v)| {
        if v.is_null() {
            !base.contains(id)
        } else {
            !is_brewing(v)
        }
    });
    if layers.plugin.len() != before {
        changed(&layers);
    }
}

// Notes a change. The next reader merges all changes at once.
fn changed(layers: &Layers) {
    let plain = layers.pack.is_empty() && layers.plugin.is_empty() && !layers.cleared;
    if plain && PACK.load(Ordering::Acquire).is_null() && !STALE.load(Ordering::Acquire) {
        return;
    }
    STALE.store(true, Ordering::Release);
    GENERATION.fetch_add(1, Ordering::Relaxed);
}

// Builds the merged set when it is stale.
fn merge() {
    let layers = LAYERS.lock().unwrap_or_else(PoisonError::into_inner);
    if !STALE.load(Ordering::Acquire) {
        return;
    }
    let plain = layers.pack.is_empty() && layers.plugin.is_empty() && !layers.cleared;
    let p = if plain {
        std::ptr::null_mut()
    } else {
        let vanilla = if layers.cleared {
            Arc::default()
        } else {
            vanilla_entries()
        };
        let pack: &[_] = if layers.cleared { &[] } else { &layers.pack };
        let mut all: Vec<Option<&(String, Value)>> = vanilla.iter().map(Some).collect();
        let mut places: HashMap<&str, usize> = HashMap::with_capacity(all.len());
        for (at, (id, _)) in vanilla.iter().enumerate() {
            places.insert(id, at);
        }
        // Later layers replace and remove earlier recipes by id.
        for entry in pack.iter().chain(&layers.plugin) {
            let (id, v) = entry;
            match places.get(id.as_str()).copied() {
                Some(_) if v.is_null() => {
                    if let Some(at) = places.remove(id.as_str()) {
                        all[at] = None;
                    }
                }
                Some(at) => all[at] = Some(entry),
                None if !v.is_null() => {
                    places.insert(id, all.len());
                    all.push(Some(entry));
                }
                None => {}
            }
        }
        Box::into_raw(Box::new(build(all.into_iter().flatten())))
    };
    PACK.store(p, Ordering::Release);
    STALE.store(false, Ordering::Release);
}

/// What data packs and plugins changed in the recipes of the game.
pub struct ChangedRecipes {
    /// The generation that has these changes.
    pub generation: u64,
    /// True when no recipe of the game is left.
    pub cleared: bool,
    /// New recipes by id with null for a removed one.
    pub recipes: Vec<(String, Value)>,
}

/// Lists the changed recipes in the order they apply.
pub fn changed_recipes() -> ChangedRecipes {
    let layers = LAYERS.lock().unwrap_or_else(PoisonError::into_inner);
    let pack = layers.pack.iter().filter(|_| !layers.cleared);
    ChangedRecipes {
        generation: recipes_generation(),
        cleared: layers.cleared,
        recipes: pack.chain(&layers.plugin).cloned().collect(),
    }
}

/// Changes whenever the recipes were replaced.
pub fn recipes_generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

type Entries = Vec<(String, Value)>;

// The recipe files of the game while something needs them.
static ENTRIES: Mutex<Option<Arc<Entries>>> = Mutex::new(None);

fn vanilla_entries() -> Arc<Entries> {
    let mut entries = ENTRIES.lock().unwrap_or_else(PoisonError::into_inner);
    let read = || {
        let name = |path: &String| {
            let name = path.strip_prefix("recipe/")?.strip_suffix(".json")?;
            Some((format!("minecraft:{name}"), files::data_json(path)?))
        };
        Arc::new(files::list("recipe/").iter().filter_map(name).collect())
    };
    entries.get_or_insert_with(read).clone()
}

/// Frees the recipe files read for building the recipes.
pub fn forget_files() {
    *ENTRIES.lock().unwrap_or_else(PoisonError::into_inner) = None;
}

fn parse_result(v: Option<&Value>) -> ItemStack {
    let Some(v) = v else {
        return ItemStack::empty();
    };
    // Plugin results carry their exact stack as hex item codec bytes.
    if let Some(s) = v
        .get("magnetite:item")
        .and_then(Value::as_str)
        .and_then(decode_hex)
    {
        return s;
    }
    let id = v
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("minecraft:air");
    let count = v.get("count").and_then(Value::as_i64).unwrap_or(1) as i32;
    let mut s = make(id, count);
    if let Some(c) = v.get("components").and_then(Value::as_object)
        && let Some(list) = c
            .get("minecraft:suspicious_stew_effects")
            .and_then(Value::as_array)
    {
        let effects = list
            .iter()
            .filter_map(|e| {
                let name = e.get("id")?.as_str()?;
                let effect = magnetite_data::registries::MOB_EFFECT.id(name)? as i32;
                let duration = e.get("duration").and_then(Value::as_i64).unwrap_or(160) as i32;
                Some(StewEffect { effect, duration })
            })
            .collect();
        stack::set_component(
            &mut s,
            "suspicious_stew_effects",
            ComponentValue::StewEffects(effects),
        );
    }
    s
}

fn field(v: &Value, k: &str) -> Ingredient {
    v.get(k).map(Ingredient::parse).unwrap_or_default()
}

fn build<'a>(entries: impl Iterator<Item = &'a (String, Value)>) -> Recipes {
    let mut out = Recipes::default();
    for (id, v) in entries {
        let ty = v.get("type").and_then(Value::as_str).unwrap_or("");
        let ty = ty.strip_prefix("minecraft:").unwrap_or(ty);
        if ty == "brewing" {
            if let Some(b) = parse_brew(id, v) {
                out.brewing.push(b);
            }
            continue;
        }
        let group = v
            .get("group")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let category = v
            .get("category")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let result = parse_result(v.get("result"));
        let (kind, bucket) = match ty {
            "crafting_shaped" => (parse_shaped(v), 0),
            "crafting_shapeless" => (
                Some(Kind::Shapeless(
                    v.get("ingredients")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().map(Ingredient::parse).collect())
                        .unwrap_or_default(),
                )),
                0,
            ),
            "crafting_transmute" => (
                Some(Kind::Transmute {
                    input: field(v, "input"),
                    material: field(v, "material"),
                }),
                0,
            ),
            "smelting" | "blasting" | "smoking" | "campfire_cooking" => {
                let station = match ty {
                    "smelting" => Cook::Smelting,
                    "blasting" => Cook::Blasting,
                    "smoking" => Cook::Smoking,
                    _ => Cook::Campfire,
                };
                let default_time = match station {
                    Cook::Smelting => 200,
                    Cook::Blasting | Cook::Smoking => 100,
                    Cook::Campfire => 600,
                };
                (
                    Some(Kind::Cooking {
                        station,
                        ingredient: field(v, "ingredient"),
                        xp: v.get("experience").and_then(Value::as_f64).unwrap_or(0.0) as f32,
                        time: v
                            .get("cookingtime")
                            .and_then(Value::as_i64)
                            .unwrap_or(default_time) as i32,
                    }),
                    1,
                )
            }
            "stonecutting" => (Some(Kind::Stonecutting(field(v, "ingredient"))), 2),
            "smithing_transform" => (
                Some(Kind::SmithTransform {
                    template: field(v, "template"),
                    base: field(v, "base"),
                    addition: field(v, "addition"),
                }),
                3,
            ),
            "smithing_trim" => (
                Some(Kind::SmithTrim {
                    template: field(v, "template"),
                    base: field(v, "base"),
                    addition: field(v, "addition"),
                    pattern: v
                        .get("pattern")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                }),
                3,
            ),
            other => {
                let special = match other {
                    "crafting_dye" => Some((Special::Dye, vec!["dye", "target"])),
                    "crafting_special_bannerduplicate" => {
                        Some((Special::BannerDuplicate, vec!["banner"]))
                    }
                    "crafting_special_bookcloning" => {
                        Some((Special::BookCloning, vec!["material", "source"]))
                    }
                    "crafting_special_firework_rocket" => {
                        Some((Special::FireworkRocket, vec!["fuel", "shell", "star"]))
                    }
                    "crafting_special_firework_star" => Some((
                        Special::FireworkStar,
                        vec!["dye", "fuel", "trail", "twinkle"],
                    )),
                    "crafting_special_firework_star_fade" => {
                        Some((Special::FireworkStarFade, vec!["dye", "target"]))
                    }
                    "crafting_special_mapextending" => {
                        Some((Special::MapExtending, vec!["map", "material"]))
                    }
                    "crafting_special_repairitem" => Some((Special::RepairItem, vec![])),
                    "crafting_special_shielddecoration" => {
                        Some((Special::ShieldDecoration, vec!["banner", "target"]))
                    }
                    "crafting_imbue" => Some((Special::Imbue, vec!["material", "source"])),
                    "crafting_decorated_pot" => Some((
                        Special::DecoratedPot,
                        vec!["back", "front", "left", "right"],
                    )),
                    _ => None,
                };
                (
                    special.map(|(s, keys)| {
                        let shapes = v.get("shapes").and_then(Value::as_object);
                        let shapes = SHAPES
                            .iter()
                            .filter(|_| s == Special::FireworkStar)
                            .filter(|k| shapes.is_some_and(|s| s.contains_key(**k)))
                            .map(|k| ((*k).to_owned(), field(&v["shapes"], k)));
                        Kind::Special(
                            s,
                            keys.into_iter()
                                .map(|k| (k.to_owned(), field(v, k)))
                                .chain(shapes)
                                .collect(),
                        )
                    }),
                    0,
                )
            }
        };
        let Some(kind) = kind else {
            continue;
        };
        let idx = out.all.len();
        out.by_id.insert(id.clone(), idx);
        match (bucket, &kind) {
            (0, _) => out.crafting.push(idx),
            (1, Kind::Cooking { station, .. }) => {
                out.cooking.entry(*station).or_default().push(idx)
            }
            (2, _) => out.stonecutting.push(idx),
            _ => out.smithing.push(idx),
        }
        let shown = v.get("show_notification").and_then(Value::as_bool);
        let notifies = shown.unwrap_or(true) && !matches!(kind, Kind::Special(..));
        out.all.push(Recipe {
            id: id.clone(),
            display_id: idx as i32,
            kind,
            result,
            group,
            category,
            copy_components: v.get(COPY_KEY).and_then(Value::as_bool).unwrap_or(true),
            notifies,
        });
    }
    for (i, r) in out.all.iter().enumerate() {
        for ing in r.ingredients() {
            for &id in &ing.ids {
                let list = out.uses.entry(id).or_default();
                if list.last() != Some(&i) {
                    list.push(i);
                }
            }
        }
        if !matches!(r.kind, Kind::Special(..)) {
            let list = out.uses.entry(r.result.item).or_default();
            if list.last() != Some(&i) {
                list.push(i);
            }
        }
        if !r.group.is_empty() && !out.groups.contains(&r.group) {
            out.groups.push(r.group.clone());
        }
    }
    out
}

fn parse_shaped(v: &Value) -> Option<Kind> {
    let pattern = v.get("pattern")?.as_array()?;
    let key = v.get("key")?.as_object()?;
    let rows: Vec<Vec<char>> = pattern
        .iter()
        .map(|r| r.as_str().map(|r| r.chars().collect()))
        .collect::<Option<_>>()?;
    // Empty rows and columns around the pattern don't count.
    let used = |row: &Vec<char>| row.iter().any(|c| *c != ' ');
    let top = rows.iter().position(used)?;
    let bottom = rows.iter().rposition(used)?;
    let left = rows
        .iter()
        .filter_map(|r| r.iter().position(|c| *c != ' '))
        .min()?;
    let right = rows
        .iter()
        .filter_map(|r| r.iter().rposition(|c| *c != ' '))
        .max()?;
    let (w, h) = (right - left + 1, bottom - top + 1);
    let mut cells = vec![None; w * h];
    for (y, row) in rows[top..=bottom].iter().enumerate() {
        for (x, c) in row.iter().skip(left).take(w).enumerate() {
            if *c != ' ' {
                cells[y * w + x] = Some(Ingredient::parse(key.get(&c.to_string())?));
            }
        }
    }
    Some(Kind::Shaped(Shaped { w, h, cells }))
}

// A potion holder set.
fn potion_set(v: &Value) -> Option<Vec<i32>> {
    let reg = &magnetite_data::registries::POTION;
    let one = |s: &str| -> Vec<i32> {
        match s.strip_prefix('#') {
            Some(tag) => magnetite_data::network::tags()
                .get("minecraft:potion")
                .and_then(|t| t.get(tag))
                .cloned()
                .unwrap_or_default(),
            None => reg.id(s).map(|i| vec![i as i32]).unwrap_or_default(),
        }
    };
    match v {
        Value::String(s) => Some(one(s)),
        Value::Array(a) => Some(a.iter().filter_map(Value::as_str).flat_map(one).collect()),
        _ => None,
    }
}

// The output template.
fn brew_output(v: &Value) -> Option<ItemStack> {
    if let Some(s) = v
        .get("magnetite:item")
        .and_then(Value::as_str)
        .and_then(decode_hex)
    {
        return Some(s);
    }
    let id = item_id(v.get("id")?.as_str()?);
    if id == 0 {
        return None;
    }
    let count = v.get("count").and_then(Value::as_i64).unwrap_or(1) as i32;
    let mut s = ItemStack::new(id, count.max(1));
    if let Some(p) = v
        .pointer("/components/minecraft:potion_contents/potion")
        .and_then(Value::as_str)
        .and_then(|p| magnetite_data::registries::POTION.id(p))
    {
        set_potion(&mut s, p as i32);
    }
    Some(s)
}

fn parse_brew(id: &str, v: &Value) -> Option<Brew> {
    let input = v.get("input")?;
    let input_potions = match input.get("potion_contents") {
        Some(p) => Some(potion_set(p.get("potions")?)?),
        None => None,
    };
    let brew = Brew {
        id: id.to_owned(),
        input: Ingredient::parse(input.get("item")?),
        input_potions,
        reagent: Ingredient::parse(v.get("reagent")?.get("item")?),
        output: brew_output(v.get("output")?)?,
        plugin: v.get(PLUGIN_KEY).and_then(Value::as_bool).unwrap_or(false),
    };
    let none = |i: &Ingredient| i.ids.is_empty() && i.predicate.is_none();
    (!none(&brew.input) && !none(&brew.reagent)).then_some(brew)
}

fn shapeless_matches(ings: &[Ingredient], items: &[&ItemStack]) -> bool {
    if ings.len() != items.len() {
        return false;
    }
    fn go(ings: &[Ingredient], items: &[&ItemStack], used: &mut Vec<bool>, i: usize) -> bool {
        if i == ings.len() {
            return true;
        }
        for (j, it) in items.iter().enumerate() {
            if !used[j] && ings[i].test(it) {
                used[j] = true;
                if go(ings, items, used, i + 1) {
                    return true;
                }
                used[j] = false;
            }
        }
        false
    }
    go(ings, items, &mut vec![false; items.len()], 0)
}

/// The result item with the components of the input then the result.
pub fn keep_components(result: &ItemStack, input: &ItemStack) -> ItemStack {
    let mut out = input.clone();
    out.item = result.item;
    out.count = result.count;
    let patch = &mut out.components;
    for c in &result.components.added {
        patch.removed.retain(|k| *k != c.kind);
        match patch.added.iter_mut().find(|x| x.kind == c.kind) {
            Some(x) => *x = c.clone(),
            None => patch.added.push(c.clone()),
        }
    }
    for k in &result.components.removed {
        patch.added.retain(|x| x.kind != *k);
        if !patch.removed.contains(k) {
            patch.removed.push(*k);
        }
    }
    out
}

/// Crafting remainder of an item.
pub fn remainder_of(s: &ItemStack) -> ItemStack {
    let name = stack::item_name(s.item);
    match name {
        "minecraft:water_bucket" | "minecraft:lava_bucket" | "minecraft:milk_bucket" => {
            make("minecraft:bucket", 1)
        }
        "minecraft:dragon_breath" | "minecraft:honey_bottle" => make("minecraft:glass_bottle", 1),
        _ => ItemStack::empty(),
    }
}

impl Recipes {
    /// Recipe by its id.
    pub fn get(&self, id: &str) -> Option<&Recipe> {
        self.by_id.get(id).map(|&i| &self.all[i])
    }

    /// Indexes of recipes that use an item as an ingredient or make it.
    pub fn using(&self, item: i32) -> &[usize] {
        self.uses.get(&item).map_or(&[], |v| v.as_slice())
    }

    /// Group id of a group name.
    pub fn group_id(&self, g: &str) -> Option<i32> {
        self.groups.iter().position(|x| x == g).map(|i| i as i32)
    }

    /// Recipe by display id.
    pub fn by_display(&self, id: i32) -> Option<&Recipe> {
        self.all.get(usize::try_from(id).ok()?)
    }

    /// First crafting recipe that fits the grid.
    pub fn craft(&self, g: &Grid) -> Option<&Recipe> {
        let n = g.count();
        if n == 0 {
            return None;
        }
        self.crafting
            .iter()
            .map(|&i| &self.all[i])
            .find(|r| r.matches(g))
    }

    /// Cooking recipe for an input at a station.
    pub fn cook(&self, station: Cook, input: &ItemStack) -> Option<&Recipe> {
        self.cooking
            .get(&station)?
            .iter()
            .map(|&i| &self.all[i])
            .find(|r| matches!(&r.kind, Kind::Cooking { ingredient, .. } if ingredient.test(input)))
    }

    /// True when a cooking recipe of the station takes the item type.
    pub fn cook_input(&self, station: Cook, item: i32) -> bool {
        self.cooking.get(&station).is_some_and(|list| {
            list.iter().any(|&i| {
                matches!(&self.all[i].kind, Kind::Cooking { ingredient, .. } if ingredient.has_item(item))
            })
        })
    }

    /// Stonecutting recipes the client lists for an input.
    pub fn stonecut(&self, input: &ItemStack) -> Vec<&Recipe> {
        if input.is_empty() {
            return Vec::new();
        }
        self.stonecutting
            .iter()
            .map(|&i| &self.all[i])
            .filter(|r| matches!(&r.kind, Kind::Stonecutting(i) if i.has_item(input.item)))
            .collect()
    }

    /// Smithing recipe for template, base and addition.
    pub fn smith(&self, t: &ItemStack, b: &ItemStack, a: &ItemStack) -> Option<&Recipe> {
        self.smithing
            .iter()
            .map(|&i| &self.all[i])
            .find(|r| match &r.kind {
                Kind::SmithTransform {
                    template,
                    base,
                    addition,
                }
                | Kind::SmithTrim {
                    template,
                    base,
                    addition,
                    ..
                } => template.test(t) && base.test(b) && addition.test(a),
                _ => false,
            })
    }

    /// Brewing recipe of a bottle and a reagent.
    pub fn brew_recipe(&self, bottle: &ItemStack, reagent: &ItemStack) -> Option<&Brew> {
        if bottle.is_empty() || reagent.is_empty() {
            return None;
        }
        let fits = |b: &&Brew| b.matches(bottle, reagent);
        let mut plugin = self.brewing.iter().filter(|b| b.plugin);
        plugin
            .find(fits)
            .or_else(|| self.brewing.iter().filter(|b| !b.plugin).find(fits))
    }

    /// Brewing result of a bottle and a reagent.
    pub fn brew(&self, bottle: &ItemStack, reagent: &ItemStack) -> Option<ItemStack> {
        self.brew_recipe(bottle, reagent).map(|b| b.output.clone())
    }

    /// Brewing recipe by its id.
    pub fn brew_by_id(&self, id: &str) -> Option<&Brew> {
        self.brewing.iter().find(|b| b.id == id)
    }

    /// True when a recipe of any kind has the id.
    pub fn contains(&self, id: &str) -> bool {
        self.get(id).is_some() || self.brew_by_id(id).is_some()
    }

    /// True when the stack may go in the reagent slot. Plugin choices test the whole stack.
    pub fn accepts_reagent(&self, s: &ItemStack) -> bool {
        !s.is_empty()
            && self.brewing.iter().any(|b| {
                if b.plugin {
                    b.reagent.test(s)
                } else {
                    b.reagent.has_item(s.item)
                }
            })
    }

    /// True when the stack may go in a bottle slot.
    pub fn accepts_brew_input(&self, s: &ItemStack) -> bool {
        !s.is_empty()
            && (stack::in_tag(s.item, "minecraft:brewing_potion_inputs")
                || self.brewing.iter().any(|b| {
                    if b.plugin {
                        b.input.test(s)
                    } else {
                        b.input.has_item(s.item)
                    }
                }))
    }
}

/// Potion registry id of a potion item stack.
pub fn potion_of(s: &ItemStack) -> Option<i32> {
    match stack::component(s, "potion_contents") {
        Some(ComponentValue::PotionContents(p)) => p.potion.map(|v| v.0),
        _ => None,
    }
}

/// Sets the potion of a potion item stack.
pub fn set_potion(s: &mut ItemStack, potion: i32) {
    use magnetite_protocol::types::{PotionContents, VarInt};
    stack::set_component(
        s,
        "potion_contents",
        ComponentValue::PotionContents(PotionContents {
            potion: Some(VarInt(potion)),
            custom_color: None,
            custom_effects: Vec::new(),
            custom_name: None,
        }),
    );
}

impl Recipe {
    /// Ingredients the recipe book needs.
    pub fn ingredients(&self) -> Vec<&Ingredient> {
        match &self.kind {
            Kind::Shaped(s) => s.cells.iter().flatten().collect(),
            Kind::Shapeless(v) => v.iter().collect(),
            Kind::Transmute { input, material } => vec![input, material],
            Kind::Cooking { ingredient, .. } | Kind::Stonecutting(ingredient) => vec![ingredient],
            Kind::SmithTransform {
                template,
                base,
                addition,
            }
            | Kind::SmithTrim {
                template,
                base,
                addition,
                ..
            } => vec![template, base, addition],
            Kind::Special(..) => Vec::new(),
        }
    }

    /// True when the recipe accepts the grid.
    pub fn matches(&self, g: &Grid) -> bool {
        match &self.kind {
            Kind::Shaped(s) => s.matches(g),
            Kind::Shapeless(ings) => shapeless_matches(ings, &g.items()),
            Kind::Transmute { input, material } => {
                let items = g.items();
                items.len() == 2
                    && ((input.test(items[0]) && material.test(items[1]))
                        || (input.test(items[1]) && material.test(items[0])))
            }
            Kind::Special(s, parts) => crate::special::matches(*s, parts, g),
            _ => false,
        }
    }

    /// Result for the grid.
    pub fn assemble(&self, g: &Grid) -> ItemStack {
        match &self.kind {
            Kind::Transmute { input, .. } => {
                let src = g.items().into_iter().find(|s| input.test(s));
                match src {
                    Some(s) => keep_components(&self.result, s),
                    None => self.result.clone(),
                }
            }
            Kind::Special(s, parts) => crate::special::assemble(*s, parts, g, &self.result),
            _ => self.result.clone(),
        }
    }

    /// Items left in each grid cell after a craft.
    pub fn remaining(&self, g: &Grid) -> Vec<ItemStack> {
        let mut out: Vec<ItemStack> = g.cells.iter().map(remainder_of).collect();
        if let Kind::Special(s, _) = &self.kind {
            crate::special::remaining(*s, g, &mut out);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(cells: &[ItemStack], w: usize, h: usize) -> Grid<'_> {
        Grid { w, h, cells }
    }

    #[test]
    fn many_changes_merge_once() {
        let id = |i: i32| format!("magnetite_test:many_{i}");
        let before = recipes() as *const Recipes;
        for i in 0..300 {
            assert!(!recipe_exists(&id(i)));
            let json = serde_json::json!({
                "type": "minecraft:stonecutting",
                "ingredient": "minecraft:emerald",
                "result": { "id": "minecraft:diamond", "count": 1 },
            });
            change_plugin_recipes(PluginRecipe::Set(id(i), json));
            assert!(recipe_exists(&id(i)));
        }
        change_plugin_recipes(PluginRecipe::Remove(id(7)));
        assert!(!recipe_exists(&id(7)));
        assert!(recipe_exists("minecraft:stick"));
        let all = recipes();
        assert!(!std::ptr::eq(before, all));
        assert!(all.contains(&id(299)) && !all.contains(&id(7)));
        for i in 0..300 {
            change_plugin_recipes(PluginRecipe::Remove(id(i)));
        }
        assert!(!recipes().contains(&id(299)) && recipes().contains("minecraft:stick"));
    }

    fn built(entries: Vec<(String, Value)>) -> Recipes {
        build(entries.iter())
    }

    #[test]
    fn shapeless_planks() {
        let log = make("minecraft:oak_log", 1);
        let cells = vec![
            log,
            ItemStack::empty(),
            ItemStack::empty(),
            ItemStack::empty(),
        ];
        let r = recipes().craft(&grid(&cells, 2, 2)).expect("planks");
        assert_eq!(stack::item_name(r.result.item), "minecraft:oak_planks");
        assert_eq!(r.result.count, 4);
    }

    #[test]
    fn shaped_sticks_and_table() {
        let p = make("minecraft:oak_planks", 1);
        let e = ItemStack::empty();
        let cells = vec![p.clone(), e.clone(), p.clone(), e.clone()];
        let r = recipes().craft(&grid(&cells, 2, 2)).expect("sticks");
        assert_eq!(stack::item_name(r.result.item), "minecraft:stick");
        let table = vec![p.clone(), p.clone(), p.clone(), p];
        let r = recipes().craft(&grid(&table, 2, 2)).expect("table");
        assert_eq!(stack::item_name(r.result.item), "minecraft:crafting_table");
    }

    #[test]
    fn firework_stars_take_the_color_a_dye_carries() {
        let mut dye = make("minecraft:red_dye", 1);
        stack::set_component(&mut dye, "dye", ComponentValue::VarInt(5));
        let shape = make("minecraft:feather", 1);
        let cells = vec![
            make("minecraft:gunpowder", 1),
            dye.clone(),
            shape,
            ItemStack::empty(),
        ];
        let table = grid(&cells, 2, 2);
        let star = &recipes().craft(&table).expect("a star").assemble(&table);
        let Some(ComponentValue::FireworkExplosion(e)) =
            stack::component(star, "firework_explosion")
        else {
            panic!("{star:?}");
        };
        assert_eq!((e.shape, &e.colors), (4, &vec![stack::firework_color(5)]));
        // An item without a color is no dye.
        dye.components.added.clear();
        let part = magnetite_data::registries::DATA_COMPONENT_TYPE.id("minecraft:dye");
        dye.components.removed.push(part.unwrap() as i32);
        let cells = vec![make("minecraft:gunpowder", 1), dye];
        assert!(recipes().craft(&grid(&cells, 2, 1)).is_none());
    }

    #[test]
    fn every_recipe_of_the_game_can_be_crafted() {
        let first = |i: &Ingredient| ItemStack::new(i.ids[0], 1);
        for r in &recipes().all {
            let mut cells = vec![ItemStack::empty(); 9];
            match &r.kind {
                Kind::Shaped(s) => {
                    // The corner far from the start shows that the place doesn't matter.
                    for (i, cell) in s.cells.iter().enumerate() {
                        if let Some(want) = cell {
                            let (x, y) = (3 - s.w + i % s.w, 3 - s.h + i / s.w);
                            cells[y * 3 + x] = first(want);
                        }
                    }
                }
                Kind::Shapeless(list) => {
                    for (cell, want) in cells.iter_mut().zip(list) {
                        *cell = first(want);
                    }
                }
                _ => continue,
            }
            let made = recipes().craft(&grid(&cells, 3, 3));
            let made = made.map(|m| m.result.item);
            assert_eq!(made, Some(r.result.item), "{}", r.id);
        }
    }

    fn named(item: &str, count: i32, name: &str) -> ItemStack {
        let mut s = make(item, count);
        stack::set_component(
            &mut s,
            "custom_name",
            ComponentValue::Text(magnetite_text::Component::text(name)),
        );
        s
    }

    fn hex(s: &ItemStack) -> String {
        use magnetite_protocol::Encode;
        let mut b = Vec::new();
        s.encode(&mut b);
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    fn exact(stacks: &[&ItemStack]) -> Value {
        let list: Vec<Value> = stacks.iter().map(|s| Value::String(hex(s))).collect();
        serde_json::json!({ EXACT_KEY: list })
    }

    fn result(s: &ItemStack) -> Value {
        serde_json::json!({
            "id": stack::item_name(s.item),
            "count": s.count,
            "magnetite:item": hex(s),
        })
    }

    #[test]
    fn exact_choice_matches_components_but_not_count() {
        let key = named("minecraft:stick", 3, "Key");
        let ing = Ingredient::parse(&exact(&[&key]));
        assert_eq!(ing.ids, vec![item_id("minecraft:stick")]);
        assert!(ing.tag.is_none());
        assert!(ing.test(&named("minecraft:stick", 1, "Key")));
        assert!(ing.test(&named("minecraft:stick", 64, "Key")));
        assert!(!ing.test(&make("minecraft:stick", 1)));
        assert!(!ing.test(&named("minecraft:stick", 1, "Other")));
        assert!(!ing.test(&named("minecraft:blaze_rod", 1, "Key")));
        assert!(!ing.test(&ItemStack::empty()));
        assert!(ing.has_item(item_id("minecraft:stick")));
        // Several stacks match any of them.
        let either = Ingredient::parse(&exact(&[&key, &make("minecraft:blaze_rod", 1)]));
        assert!(either.test(&make("minecraft:blaze_rod", 2)));
        assert!(!either.test(&named("minecraft:blaze_rod", 1, "Key")));
        let plain = Ingredient::parse(&serde_json::json!(["minecraft:stick"]));
        assert!(plain.test(&key));
        let tag = Ingredient::parse(&serde_json::json!("#minecraft:planks"));
        assert_eq!(tag.tag.as_deref(), Some("minecraft:planks"));
        assert!(tag.test(&named("minecraft:oak_planks", 1, "Any")));
        assert!(
            Ingredient::parse(&serde_json::json!({ EXACT_KEY: ["zz"] }))
                .ids
                .is_empty()
        );
    }

    #[test]
    fn exact_choices_hold_in_every_recipe_kind() {
        let key = named("minecraft:stick", 1, "Key");
        let pail = named("minecraft:water_bucket", 1, "Pail");
        let gem = named("minecraft:diamond", 2, "Gem");
        let e = || ItemStack::empty();
        let cook = |ty: &str| serde_json::json!({ "type": ty, "ingredient": exact(&[&key]), "result": result(&gem) });
        let set = built(vec![
            (
                "t:shaped".into(),
                serde_json::json!({
                    "type": "minecraft:crafting_shaped",
                    "pattern": ["k", "s"],
                    "key": { "k": exact(&[&key]), "s": "minecraft:stick" },
                    "result": result(&gem),
                }),
            ),
            (
                "t:shapeless".into(),
                serde_json::json!({
                    "type": "minecraft:crafting_shapeless",
                    "ingredients": [exact(&[&pail]), "minecraft:dirt"],
                    "result": result(&gem),
                }),
            ),
            ("t:smelt".into(), cook("minecraft:smelting")),
            ("t:camp".into(), cook("minecraft:campfire_cooking")),
            ("t:cut".into(), cook("minecraft:stonecutting")),
            (
                "t:smith".into(),
                serde_json::json!({
                    "type": "minecraft:smithing_transform",
                    "template": "minecraft:netherite_upgrade_smithing_template",
                    "base": exact(&[&key]),
                    "addition": "minecraft:netherite_ingot",
                    "result": result(&gem),
                }),
            ),
        ]);
        let plain = make("minecraft:stick", 1);
        let shaped = [key.clone(), e(), plain.clone(), e()];
        let r = set
            .craft(&Grid {
                w: 2,
                h: 2,
                cells: &shaped,
            })
            .expect("shaped");
        assert_eq!(r.id, "t:shaped");
        assert!(stack::same_stack(
            &r.assemble(&Grid {
                w: 2,
                h: 2,
                cells: &shaped
            }),
            &gem
        ));
        let wrong = [plain.clone(), e(), plain.clone(), e()];
        assert!(
            set.craft(&Grid {
                w: 2,
                h: 2,
                cells: &wrong
            })
            .is_none()
        );
        let dirt = make("minecraft:dirt", 1);
        let shapeless = [dirt.clone(), pail.clone(), e(), e()];
        let g = Grid {
            w: 2,
            h: 2,
            cells: &shapeless,
        };
        let r = set.craft(&g).expect("shapeless");
        // The named bucket still leaves an empty bucket behind.
        let left = r.remaining(&g);
        assert_eq!(stack::item_name(left[1].item), "minecraft:bucket");
        assert!(left[0].is_empty());
        let unnamed = [dirt, make("minecraft:water_bucket", 1), e(), e()];
        assert!(
            set.craft(&Grid {
                w: 2,
                h: 2,
                cells: &unnamed
            })
            .is_none()
        );
        for station in [Cook::Smelting, Cook::Campfire] {
            assert!(
                set.cook(station, &named("minecraft:stick", 5, "Key"))
                    .is_some()
            );
            assert!(set.cook(station, &plain).is_none());
            // Slot rules go by item type.
            assert!(set.cook_input(station, plain.item));
        }
        assert!(!set.cook_input(Cook::Blasting, plain.item));
        let cut = set.stonecut(&plain);
        assert_eq!(cut.len(), 1, "listed by type so client buttons line up");
        assert!(matches!(&cut[0].kind, Kind::Stonecutting(i) if !i.test(&plain) && i.test(&key)));
        let t = make("minecraft:netherite_upgrade_smithing_template", 1);
        let a = make("minecraft:netherite_ingot", 1);
        let base = named("minecraft:stick", 1, "Key");
        let r = set.smith(&t, &base, &a).expect("smith");
        assert!(set.smith(&t, &plain, &a).is_none());
        // The result takes the base components.
        let out = keep_components(&r.result, &base);
        assert_eq!(out.item, gem.item);
        assert_eq!(out.count, 2);
        assert_eq!(
            stack::custom_name(&out).map(magnetite_text::Component::plain_text),
            Some("Gem".to_owned())
        );
        // The book shows the exact stack with its components.
        let shown = crate::display(set.get("t:smelt").expect("smelt")).expect("display");
        match shown.display {
            magnetite_protocol::types::recipe::RecipeDisplay::Furnace { ingredient, .. } => {
                assert!(matches!(
                    ingredient,
                    magnetite_protocol::types::recipe::SlotDisplay::Composite(ref v)
                        if matches!(&v[..], [magnetite_protocol::types::recipe::SlotDisplay::ItemStack(t)]
                            if t.item == key.item && t.components == key.components)
                ));
            }
            other => panic!("not a furnace display {other:?}"),
        }
    }

    #[test]
    fn plugin_exact_recipes_drive_furnaces_campfires_and_stonecutters() {
        use crate::furnace::{Campfire, Furnace};
        let key = named("minecraft:stick", 1, "Plugin Key");
        let gem = named("minecraft:diamond", 1, "Plugin Gem");
        for (id, ty) in [
            ("magnetite_test:exact_smelt", "minecraft:smelting"),
            ("magnetite_test:exact_camp", "minecraft:campfire_cooking"),
            ("magnetite_test:exact_cut", "minecraft:stonecutting"),
        ] {
            change_plugin_recipes(PluginRecipe::Set(
                id.into(),
                serde_json::json!({ "type": ty, "ingredient": exact(&[&key]), "result": result(&gem) }),
            ));
        }
        let plain = make("minecraft:stick", 1);
        let smelt = |input: ItemStack| {
            let mut f = Furnace {
                items: vec![input, make("minecraft:coal", 1), ItemStack::empty()],
                ..Default::default()
            };
            f.input_changed(0);
            for _ in 0..205 {
                f.tick(0);
            }
            f.items[2].clone()
        };
        assert!(stack::same_stack(
            &smelt(named("minecraft:stick", 4, "Plugin Key")),
            &gem
        ));
        assert!(smelt(plain.clone()).is_empty());
        let mut fire = Campfire {
            items: vec![ItemStack::empty(); 4],
            ..Default::default()
        };
        assert_eq!(fire.place(&plain), None);
        assert!(fire.place(&key).is_some());
        let mut m = crate::new_menu(1, crate::menu::Kind::Stonecutter, Default::default());
        m.own[0] = plain;
        crate::workstations::stonecutter_changed(&mut m);
        assert!(crate::workstations::stonecutter_button(&mut m, 0));
        assert!(m.own[1].is_empty(), "a plain stick makes nothing");
        m.own[0] = key;
        crate::workstations::stonecutter_changed(&mut m);
        assert!(crate::workstations::stonecutter_button(&mut m, 0));
        assert!(stack::same_stack(&m.own[1], &gem));
    }

    // Recipes that come and go while a stonecutter is open do not change what it offers.
    #[test]
    fn an_open_stonecutter_keeps_its_recipes() {
        let set = |id: &str, from: &str, to: &str| {
            let json = serde_json::json!({
                "type": "minecraft:stonecutting",
                "ingredient": from,
                "result": { "id": to, "count": 1 },
            });
            change_plugin_recipes(PluginRecipe::Set(id.into(), json));
        };
        set(
            "magnetite_test:cut_a",
            "minecraft:lapis_block",
            "minecraft:dirt",
        );
        set(
            "magnetite_test:cut_b",
            "minecraft:bee_nest",
            "minecraft:honeycomb",
        );
        let mut m = crate::new_menu(1, crate::menu::Kind::Stonecutter, Default::default());
        m.own[0] = make("minecraft:bee_nest", 2);
        crate::workstations::stonecutter_changed(&mut m);
        change_plugin_recipes(PluginRecipe::Remove("magnetite_test:cut_a".into()));
        assert!(crate::workstations::stonecutter_button(&mut m, 0));
        assert!(stack::same_stack(
            &m.own[1],
            &make("minecraft:honeycomb", 1)
        ));
        // The pick stays while the input offers the same recipes.
        set(
            "magnetite_test:cut_a",
            "minecraft:lapis_block",
            "minecraft:dirt",
        );
        crate::workstations::stonecutter_changed(&mut m);
        assert!(stack::same_stack(
            &m.own[1],
            &make("minecraft:honeycomb", 1)
        ));
    }

    // Plugin predicate seven takes any stack with a custom name.
    fn named_only(id: i32, s: &ItemStack) -> bool {
        id == 7 && stack::custom_name(s).is_some()
    }

    #[test]
    fn predicate_choices_ask_the_plugin_and_show_the_example() {
        set_predicate_test(named_only);
        let example = named("minecraft:stick", 1, "Example");
        let gem = named("minecraft:diamond", 1, "Gem");
        let choice = serde_json::json!({ PREDICATE_KEY: 7, EXACT_KEY: [hex(&example)] });
        let ing = Ingredient::parse(&choice);
        assert_eq!(ing.predicate, Some(7));
        assert_eq!(
            ing.ids,
            vec![example.item],
            "slot rules use the example type"
        );
        // The predicate decides alone.
        assert!(ing.test(&named("minecraft:blaze_rod", 1, "Any")));
        assert!(!ing.test(&make("minecraft:stick", 1)));
        assert!(!ing.test(&ItemStack::empty()));
        let unknown = serde_json::json!({ PREDICATE_KEY: 8, EXACT_KEY: [hex(&example)] });
        assert!(!Ingredient::parse(&unknown).test(&example));
        let set = built(vec![(
            "t:pred".into(),
            serde_json::json!({ "type": "minecraft:smelting", "ingredient": choice, "result": result(&gem) }),
        )]);
        assert!(
            set.cook(Cook::Smelting, &named("minecraft:dirt", 1, "Fuel"))
                .is_some()
        );
        assert!(
            set.cook(Cook::Smelting, &make("minecraft:dirt", 1))
                .is_none()
        );
    }

    #[test]
    fn smithing_without_component_copy_makes_the_plain_result() {
        let base = named("minecraft:golden_sword", 1, "Old Sword");
        let gem = named("minecraft:netherite_sword", 1, "New Sword");
        let recipe = |copy: bool| {
            serde_json::json!({
                "type": "minecraft:smithing_transform",
                "template": "minecraft:netherite_upgrade_smithing_template",
                "base": exact(&[&base]),
                "addition": "minecraft:netherite_ingot",
                "result": result(&gem),
                COPY_KEY: copy,
            })
        };
        let set = built(vec![
            ("t:copy".into(), recipe(true)),
            ("t:plain".into(), recipe(false)),
        ]);
        assert!(set.get("t:copy").expect("copy").copy_components);
        assert!(!set.get("t:plain").expect("plain").copy_components);
        let vanilla = recipes()
            .get("minecraft:netherite_sword_smithing")
            .expect("vanilla");
        assert!(
            vanilla.copy_components,
            "data pack recipes copy like vanilla"
        );
        change_plugin_recipes(PluginRecipe::Set(
            "magnetite_test:plain_smith".into(),
            recipe(false),
        ));
        let mut m = crate::new_menu(1, crate::menu::Kind::Smithing, Default::default());
        m.own[0] = make("minecraft:netherite_upgrade_smithing_template", 1);
        m.own[1] = base.clone();
        m.own[2] = make("minecraft:netherite_ingot", 1);
        crate::workstations::smithing_changed(&mut m);
        assert!(
            stack::same_stack(&m.own[3], &gem),
            "only the result components"
        );
        change_plugin_recipes(PluginRecipe::Remove("magnetite_test:plain_smith".into()));
    }

    #[test]
    fn choices_keep_the_order_they_were_listed_in() {
        let list = serde_json::json!(["minecraft:stick", "minecraft:apple", "minecraft:bone"]);
        let choice = Ingredient::parse(&list);
        let names =
            |ids: &[i32]| -> Vec<&str> { ids.iter().map(|&i| stack::item_name(i)).collect() };
        assert_eq!(
            names(&choice.listed),
            ["minecraft:stick", "minecraft:apple", "minecraft:bone"]
        );
        assert!(choice.ids.is_sorted());
        let planks = Ingredient::parse(&Value::from("#minecraft:planks"));
        assert_eq!(names(&planks.listed)[0], "minecraft:oak_planks");
        assert_eq!(planks.tag.as_deref(), Some("minecraft:planks"));
    }

    #[test]
    fn a_special_recipe_comes_back_by_its_id() {
        let id = "minecraft:repair_item";
        assert!(recipes().contains(id));
        change_plugin_recipes(PluginRecipe::Remove(id.into()));
        assert!(!recipes().contains(id));
        let known = serde_json::json!({ KNOWN_KEY: id });
        change_plugin_recipes(PluginRecipe::Set(id.into(), known));
        let back = recipes().get(id).expect("recipe");
        assert!(matches!(back.kind, Kind::Special(..)));
    }

    #[test]
    fn plugin_brews_go_before_vanilla_ones() {
        let mut bottle = make("minecraft:lingering_potion", 1);
        let awkward = magnetite_data::registries::POTION
            .id("minecraft:awkward")
            .unwrap() as i32;
        set_potion(&mut bottle, awkward);
        let tear = make("minecraft:ghast_tear", 1);
        let vanilla = recipes().brew(&bottle, &tear).expect("vanilla brew");
        assert!(stack::is(&vanilla, "minecraft:lingering_potion"));
        let json = serde_json::json!({
            "type": "minecraft:brewing",
            "input": {
                "item": "minecraft:lingering_potion",
                "potion_contents": {"potions": ["minecraft:awkward"]}
            },
            "reagent": {"item": "minecraft:ghast_tear"},
            "output": {"id": "minecraft:diamond", "count": 3},
        });
        change_plugin_recipes(PluginRecipe::Set("magnetite_test:tear_brew".into(), json));
        let out = recipes().brew(&bottle, &tear).expect("plugin brew");
        assert!(stack::is(&out, "minecraft:diamond") && out.count == 3);
        assert!(
            recipes()
                .brew_by_id("magnetite_test:tear_brew")
                .unwrap()
                .plugin
        );
        change_plugin_recipes(PluginRecipe::Remove("magnetite_test:tear_brew".into()));
        assert!(!recipes().contains("magnetite_test:tear_brew"));
        let back = recipes().brew(&bottle, &tear).expect("vanilla again");
        assert!(stack::is(&back, "minecraft:lingering_potion"));
    }

    #[test]
    fn smelting_and_brewing_load() {
        let iron = make("minecraft:raw_iron", 1);
        let r = recipes().cook(Cook::Smelting, &iron).expect("smelt");
        assert_eq!(stack::item_name(r.result.item), "minecraft:iron_ingot");
        assert!(!recipes().brewing.is_empty());
        assert!(recipes().all.len() > 1000);
    }
}
