// Item stacks in the vanilla saved format.

use magnetite_data::registries::{
    ATTRIBUTE, DATA_COMPONENT_TYPE, ENTITY_TYPE, ITEM, MOB_EFFECT, POTION,
};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{
    ArmorTrim, AttributeDisplay, AttributeEntry, BannerLayer, BeeOccupant, BlockPos,
    ComponentPatch, ComponentValue as V, CustomModelData, EffectDetails, EnchantmentLevel,
    Filterable, FireworkExplosion, Fireworks, FoodProperties, GlobalPos, Holder, ItemStack,
    ItemStackTemplate, LodestoneTracker, PotDecorations, PotionContents, StatusEffectInstance,
    StewEffect, TooltipDisplay, TypedComponent, TypedEntityData, UseCooldown, WrittenBookContent,
};
use magnetite_protocol::{Decode, Encode};
use magnetite_text::Component;
use std::sync::OnceLock;

/// Dye colors by number.
pub(crate) const DYES: &[&str] = &crate::item_info::DYES;
const RARITY: &[&str] = &["common", "uncommon", "rare", "epic"];
const SHAPES: &[&str] = &["small_ball", "large_ball", "star", "creeper", "burst"];
const OPERATIONS: &[&str] = &["add_value", "add_multiplied_base", "add_multiplied_total"];
const SLOTS: &[&str] = &[
    "any", "mainhand", "offhand", "hand", "feet", "legs", "chest", "head", "armor", "body",
    "saddle",
];

/// Components that hold a plain integer in both forms.
const INTS: &[&str] = &[
    "max_stack_size",
    "max_damage",
    "damage",
    "repair_cost",
    "additional_trade_cost",
    "map_id",
];
/// Components that are an empty compound when saved.
const UNITS: &[&str] = &["unbreakable", "glider", "waxed"];
/// Components kept as raw tags.
const RAW: &[&str] = &[
    "custom_data",
    "intangible_projectile",
    "map_decorations",
    "debug_stick_state",
    "recipes",
    "lock",
    "container_loot",
    "bucket_entity_data",
    "dispense_behavior",
];
const DYE_COMPONENTS: &[&str] = &[
    "dye",
    "base_color",
    "wolf/collar",
    "tropical_fish/base_color",
    "tropical_fish/pattern_color",
    "cat/collar",
    "sheep/color",
    "shulker/color",
    "cushion/color",
];
/// Variant components stored as an entry of a synchronized registry.
const REGISTRY_VARIANTS: &[(&str, &str)] = &[
    ("wolf/variant", "minecraft:wolf_variant"),
    ("wolf/sound_variant", "minecraft:wolf_sound_variant"),
    ("pig/variant", "minecraft:pig_variant"),
    ("pig/sound_variant", "minecraft:pig_sound_variant"),
    ("cow/variant", "minecraft:cow_variant"),
    ("cow/sound_variant", "minecraft:cow_sound_variant"),
    ("chicken/variant", "minecraft:chicken_variant"),
    ("chicken/sound_variant", "minecraft:chicken_sound_variant"),
    ("cat/variant", "minecraft:cat_variant"),
    ("cat/sound_variant", "minecraft:cat_sound_variant"),
    ("frog/variant", "minecraft:frog_variant"),
    (
        "zombie_nautilus/variant",
        "minecraft:zombie_nautilus_variant",
    ),
];
/// Variant components stored as an enum name by ordinal.
const ENUM_VARIANTS: &[(&str, &[&str])] = &[
    ("fox/variant", &["red", "snow"]),
    ("salmon/size", &["small", "medium", "large"]),
    (
        "parrot/variant",
        &["red_blue", "blue", "green", "yellow_blue", "gray"],
    ),
    ("mooshroom/variant", &["red", "brown"]),
    ("llama/variant", &["creamy", "white", "brown", "gray"]),
    ("axolotl/variant", &["lucy", "wild", "gold", "cyan", "blue"]),
    (
        "horse/variant",
        &[
            "white",
            "creamy",
            "chestnut",
            "brown",
            "black",
            "gray",
            "dark_brown",
        ],
    ),
];

/// Saved form of a stack with id, count and components.
pub fn item_to_nbt(stack: &ItemStack) -> Compound {
    let mut tag = Compound::new();
    let id = ITEM.name(stack.item as u32).unwrap_or("minecraft:air");
    tag.insert("id".into(), Tag::String(id.into()));
    tag.insert("count".into(), Tag::Int(stack.count));
    if let Some(c) = patch_to_nbt(&stack.components) {
        tag.insert("components".into(), Tag::Compound(c));
    }
    tag
}

/// Stack from its saved form.
pub fn item_from_nbt(tag: &Compound) -> Option<ItemStack> {
    let id = tag.get("id")?.as_str()?;
    let item = ITEM.id(id)? as i32;
    let count = tag.get("count").and_then(Tag::as_i64).unwrap_or(1) as i32;
    if item == 0 || count <= 0 {
        return None;
    }
    let mut components = tag
        .get("components")
        .and_then(Tag::as_compound)
        .map(patch_from_nbt)
        .unwrap_or_default();
    drop_repeated(item, &mut components);
    Some(ItemStack {
        count,
        item,
        components,
    })
}

/// The stack without parts that no registry knows. None for an unknown item.
pub fn known_item(stack: &ItemStack) -> Option<ItemStack> {
    let patch = &stack.components;
    if patch.added.is_empty() && patch.removed.is_empty() {
        ITEM.name(u32::try_from(stack.item).ok()?)?;
        return Some(stack.clone());
    }
    item_from_nbt(&item_to_nbt(stack))
}

type Defaults = Vec<(i32, V)>;

/// Default components of an item with their type ids.
pub fn default_components(item: i32) -> &'static [(i32, V)] {
    static ITEMS: OnceLock<Vec<OnceLock<Defaults>>> = OnceLock::new();
    let items = ITEMS.get_or_init(|| (0..ITEM.len()).map(|_| OnceLock::new()).collect());
    let Some(slot) = usize::try_from(item).ok().and_then(|i| items.get(i)) else {
        return &[];
    };
    slot.get_or_init(|| {
        let name = ITEM.name(item as u32).unwrap_or_default();
        let all = magnetite_data::item_components::of(name).and_then(|v| v.as_object());
        all.into_iter()
            .flatten()
            .filter_map(|(k, v)| {
                let id = DATA_COMPONENT_TYPE.id(k)? as i32;
                Some((id, component_from_nbt(k, &crate::item_fn::json_to_nbt(v))?))
            })
            .collect()
    })
}

/// Sets a component of a stack and forgets a change the item has anyway.
pub fn put_component(stack: &mut ItemStack, kind: i32, value: V) {
    let patch = &mut stack.components;
    patch.removed.retain(|&r| r != kind);
    let defaults = default_components(stack.item);
    if defaults.iter().any(|(k, v)| *k == kind && *v == value) {
        patch.added.retain(|c| c.kind != kind);
        return;
    }
    match patch.added.iter_mut().find(|c| c.kind == kind) {
        Some(c) => c.value = value,
        None => patch.added.push(TypedComponent { kind, value }),
    }
}

// Drops changes that only repeat what the item has anyway.
fn drop_repeated(item: i32, p: &mut ComponentPatch) {
    if p.added.is_empty() && p.removed.is_empty() {
        return;
    }
    let defaults = default_components(item);
    let has = |kind: i32| defaults.iter().find(|(k, _)| *k == kind);
    p.added
        .retain(|c| has(c.kind).is_none_or(|(_, value)| *value != c.value));
    p.removed.retain(|&kind| has(kind).is_some());
}

fn template_to_nbt(t: &ItemStackTemplate) -> Compound {
    let mut tag = Compound::new();
    let id = ITEM.name(t.item as u32).unwrap_or("minecraft:air");
    tag.insert("id".into(), Tag::String(id.into()));
    if t.count != 1 {
        tag.insert("count".into(), Tag::Int(t.count));
    }
    if let Some(c) = patch_to_nbt(&t.components) {
        tag.insert("components".into(), Tag::Compound(c));
    }
    tag
}

fn template_from_nbt(tag: &Tag) -> Option<ItemStackTemplate> {
    if let Tag::String(id) = tag {
        return Some(ItemStackTemplate::new(ITEM.id(id)? as i32, 1));
    }
    let s = item_from_nbt(tag.as_compound()?)?;
    Some(ItemStackTemplate {
        item: s.item,
        count: s.count,
        components: s.components,
    })
}

fn patch_to_nbt(p: &ComponentPatch) -> Option<Compound> {
    let mut c = Compound::new();
    for t in &p.added {
        let Some(name) = DATA_COMPONENT_TYPE.name(t.kind as u32) else {
            continue;
        };
        if let Some(v) = component_to_nbt(name, &t.value) {
            c.insert(name.to_owned(), v);
        }
    }
    for &k in &p.removed {
        if let Some(name) = DATA_COMPONENT_TYPE.name(k as u32) {
            c.insert(format!("!{name}"), Tag::Compound(Compound::new()));
        }
    }
    (!c.is_empty()).then_some(c)
}

fn patch_from_nbt(c: &Compound) -> ComponentPatch {
    let mut p = ComponentPatch::default();
    for (k, v) in c {
        if let Some(name) = k.strip_prefix('!') {
            if let Some(id) = DATA_COMPONENT_TYPE.id(name) {
                p.removed.push(id as i32);
            }
            continue;
        }
        let Some(id) = DATA_COMPONENT_TYPE.id(k) else {
            continue;
        };
        if let Some(value) = component_from_nbt(k, v) {
            p.added.push(TypedComponent {
                kind: id as i32,
                value,
            });
        }
    }
    p
}

/// Takes out the fields that hold their default value.
pub(crate) fn drop_defaults(c: &mut Compound, defaults: &[(&str, Tag)]) {
    c.retain(|k, v| {
        !defaults
            .iter()
            .any(|(key, default)| key == k && default == v)
    });
}

fn short(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

pub fn text_from_tag(t: &Tag) -> Component {
    Component::from_nbt(t)
}

/// Saved data as JSON.
pub fn tag_to_json(t: &Tag) -> serde_json::Value {
    use serde_json::Value;
    match t {
        Tag::String(s) => Value::String(s.clone()),
        Tag::Compound(c) => Value::Object(
            c.iter()
                .map(|(k, v)| {
                    let j = match v {
                        Tag::Byte(b) => Value::Bool(*b != 0),
                        other => tag_to_json(other),
                    };
                    (k.clone(), j)
                })
                .collect(),
        ),
        Tag::List(l) => Value::Array(l.iter().map(tag_to_json).collect()),
        Tag::Byte(v) => Value::from(*v),
        Tag::Short(v) => Value::from(*v),
        Tag::Int(v) => Value::from(*v),
        Tag::Long(v) => Value::from(*v),
        Tag::Float(v) => Value::from(*v),
        Tag::Double(v) => Value::from(*v),
        _ => Value::Null,
    }
}

fn list_of(items: impl Iterator<Item = Tag>) -> Tag {
    Tag::List(items.collect())
}

fn as_list(t: &Tag) -> Option<&[Tag]> {
    match t {
        Tag::List(l) => Some(l),
        _ => None,
    }
}

fn reg_name(key: &str, id: i32) -> Option<String> {
    let r = magnetite_data::network::registry(key)?;
    Some(r.entries.get(usize::try_from(id).ok()?)?.id.clone())
}

fn reg_id(key: &str, name: &str) -> Option<i32> {
    let full = if name.contains(':') {
        name.to_owned()
    } else {
        format!("minecraft:{name}")
    };
    magnetite_data::network::registry(key)?
        .id_of(&full)
        .map(|v| v as i32)
}

fn name_of(table: &[&str], i: i32) -> Option<Tag> {
    table.get(usize::try_from(i).ok()?).map(|s| Tag::from(*s))
}

fn index_of(table: &[&str], t: &Tag) -> Option<i32> {
    let s = t.as_str()?;
    table.iter().position(|n| *n == s).map(|i| i as i32)
}

fn color_list(v: &[i32]) -> Tag {
    Tag::List(v.iter().map(|&c| Tag::Int(c)).collect())
}

fn colors_from(t: Option<&Tag>) -> Vec<i32> {
    t.and_then(as_list)
        .map(|l| {
            l.iter()
                .filter_map(|c| c.as_i64().map(|v| v as i32))
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn effect_to_nbt(e: &StatusEffectInstance) -> Option<Tag> {
    let mut c = Compound::new();
    c.insert(
        "id".into(),
        Tag::String(MOB_EFFECT.name(e.effect as u32)?.into()),
    );
    details_to_nbt(&e.details, &mut c);
    Some(Tag::Compound(c))
}

fn details_to_nbt(d: &EffectDetails, c: &mut Compound) {
    c.insert("amplifier".into(), Tag::Byte(d.amplifier as i8));
    c.insert("duration".into(), Tag::Int(d.duration));
    c.insert("ambient".into(), Tag::from(d.ambient));
    c.insert("show_particles".into(), Tag::from(d.show_particles));
    c.insert("show_icon".into(), Tag::from(d.show_icon));
    drop_defaults(
        c,
        &[
            ("amplifier", Tag::Byte(0)),
            ("duration", Tag::Int(0)),
            ("ambient", Tag::from(false)),
            ("show_particles", Tag::from(true)),
        ],
    );
    if let Some(h) = &d.hidden {
        let mut hc = Compound::new();
        details_to_nbt(h, &mut hc);
        c.insert("hidden_effect".into(), Tag::Compound(hc));
    }
}

fn details_from_nbt(c: &Compound) -> EffectDetails {
    let flag = |k: &str, d: bool| c.get(k).and_then(Tag::as_i64).map_or(d, |v| v != 0);
    let show_particles = flag("show_particles", true);
    EffectDetails {
        amplifier: c.get("amplifier").and_then(Tag::as_i64).unwrap_or(0) as i32,
        duration: c.get("duration").and_then(Tag::as_i64).unwrap_or(0) as i32,
        ambient: flag("ambient", false),
        show_particles,
        show_icon: flag("show_icon", show_particles),
        hidden: c
            .get("hidden_effect")
            .and_then(Tag::as_compound)
            .map(|h| Box::new(details_from_nbt(h))),
    }
}

pub(crate) fn effect_from_nbt(t: &Tag) -> Option<StatusEffectInstance> {
    let c = t.as_compound()?;
    Some(StatusEffectInstance {
        effect: MOB_EFFECT.id(c.get("id")?.as_str()?)? as i32,
        details: details_from_nbt(c),
    })
}

fn explosion_to_nbt(e: &FireworkExplosion) -> Option<Tag> {
    let mut c = Compound::new();
    c.insert("shape".into(), name_of(SHAPES, e.shape)?);
    if !e.colors.is_empty() {
        c.insert("colors".into(), color_list(&e.colors));
    }
    if !e.fade_colors.is_empty() {
        c.insert("fade_colors".into(), color_list(&e.fade_colors));
    }
    if e.has_trail {
        c.insert("has_trail".into(), Tag::from(true));
    }
    if e.has_twinkle {
        c.insert("has_twinkle".into(), Tag::from(true));
    }
    Some(Tag::Compound(c))
}

fn explosion_from_nbt(t: &Tag) -> Option<FireworkExplosion> {
    let c = t.as_compound()?;
    let flag = |k: &str| c.get(k).and_then(Tag::as_i64).is_some_and(|v| v != 0);
    Some(FireworkExplosion {
        shape: index_of(SHAPES, c.get("shape")?)?,
        colors: colors_from(c.get("colors")),
        fade_colors: colors_from(c.get("fade_colors")),
        has_trail: flag("has_trail"),
        has_twinkle: flag("has_twinkle"),
    })
}

fn entity_data_to_nbt(d: &TypedEntityData, registry_is_entity: bool) -> Option<Tag> {
    let Tag::Compound(inner) = &d.tag else {
        return None;
    };
    let id = if registry_is_entity {
        ENTITY_TYPE.name(d.kind as u32)?
    } else {
        magnetite_data::registries::BLOCK_ENTITY_TYPE.name(d.kind as u32)?
    };
    let mut c = Compound::new();
    c.insert("id".into(), Tag::String(id.into()));
    for (k, v) in inner {
        if k != "id" {
            c.insert(k.clone(), v.clone());
        }
    }
    Some(Tag::Compound(c))
}

fn entity_data_from_nbt(t: &Tag, registry_is_entity: bool) -> Option<TypedEntityData> {
    let c = t.as_compound()?;
    let id = c.get("id")?.as_str()?;
    let kind = if registry_is_entity {
        ENTITY_TYPE.id(id)?
    } else {
        magnetite_data::registries::BLOCK_ENTITY_TYPE.id(id)?
    } as i32;
    let mut rest = c.clone();
    rest.shift_remove("id");
    Some(TypedEntityData {
        kind,
        tag: Tag::Compound(rest),
    })
}

fn global_pos_to_nbt(g: &GlobalPos) -> Tag {
    Tag::Compound(
        [
            ("dimension".to_owned(), Tag::String(g.dimension.clone())),
            (
                "pos".to_owned(),
                Tag::IntArray(vec![g.pos.x, g.pos.y, g.pos.z]),
            ),
        ]
        .into_iter()
        .collect(),
    )
}

fn global_pos_from_nbt(t: &Tag) -> Option<GlobalPos> {
    let c = t.as_compound()?;
    let Tag::IntArray(p) = c.get("pos")? else {
        return None;
    };
    Some(GlobalPos {
        dimension: c.get("dimension")?.as_str()?.to_owned(),
        pos: BlockPos {
            x: *p.first()?,
            y: *p.get(1)?,
            z: *p.get(2)?,
        },
    })
}

fn filterable_to_nbt<T: Encode + Decode>(f: &Filterable<T>, enc: impl Fn(&T) -> Tag) -> Tag {
    let mut c = Compound::new();
    c.insert("raw".into(), enc(&f.raw));
    if let Some(filtered) = &f.filtered {
        c.insert("filtered".into(), enc(filtered));
    }
    Tag::Compound(c)
}

fn filterable_from_nbt<T: Encode + Decode>(t: &Tag, dec: impl Fn(&Tag) -> T) -> Filterable<T> {
    if let Tag::Compound(c) = t
        && let Some(raw) = c.get("raw")
    {
        return Filterable {
            raw: dec(raw),
            filtered: c.get("filtered").map(&dec),
        };
    }
    Filterable {
        raw: dec(t),
        filtered: None,
    }
}

fn str_of(t: &Tag) -> String {
    t.as_str().unwrap_or_default().to_owned()
}

/// Saved NBT of one component value.
pub fn component_to_nbt(full: &str, v: &V) -> Option<Tag> {
    let n = short(full);
    let compound = |pairs: Vec<(&str, Tag)>| {
        Tag::Compound(pairs.into_iter().map(|(k, t)| (k.to_owned(), t)).collect())
    };
    Some(match v {
        V::Unit if UNITS.contains(&n) => Tag::Compound(Compound::new()),
        V::Unit => return None,
        V::VarInt(i) => {
            if INTS.contains(&n) {
                Tag::Int(*i)
            } else if n == "enchantable" {
                compound(vec![("value", Tag::Int(*i))])
            } else if n == "ominous_bottle_amplifier" {
                Tag::Int(*i)
            } else if n == "rarity" {
                name_of(RARITY, *i)?
            } else if DYE_COMPONENTS.contains(&n) {
                name_of(DYES, *i)?
            } else if n == "villager/variant" {
                Tag::String(
                    magnetite_data::registries::VILLAGER_TYPE
                        .name(*i as u32)?
                        .into(),
                )
            } else if let Some((_, key)) = REGISTRY_VARIANTS.iter().find(|(c, _)| *c == n) {
                Tag::String(reg_name(key, *i)?)
            } else if let Some((_, table)) = ENUM_VARIANTS.iter().find(|(c, _)| *c == n) {
                name_of(table, *i)?
            } else {
                return crate::item_components::int_to_nbt(n, *i);
            }
        }
        V::Int(i) => Tag::Int(*i),
        V::Float(f) => Tag::Float(*f),
        V::Bool(b) => Tag::from(*b),
        V::Text(t) => t.to_nbt(),
        V::Ident(s) => Tag::String(s.clone()),
        V::Nbt(t) if RAW.contains(&n) => t.clone(),
        V::Nbt(_) => return None,
        V::AdventurePredicate(list) => crate::block_predicate::to_nbt(list)?,
        V::Lore(l) => list_of(l.iter().map(Component::to_nbt)),
        V::Enchantments(es) => {
            let mut c = Compound::new();
            for e in es {
                let id = reg_name("minecraft:enchantment", e.enchantment)?;
                c.insert(id, Tag::Int(e.level));
            }
            Tag::Compound(c)
        }
        V::AttributeModifiers(list) => {
            let mut out = Vec::new();
            for a in list {
                let mut c = Compound::new();
                c.insert(
                    "type".into(),
                    Tag::String(ATTRIBUTE.name(a.attribute as u32)?.into()),
                );
                c.insert("id".into(), Tag::String(a.id.clone()));
                c.insert("amount".into(), Tag::Double(a.amount));
                c.insert("operation".into(), name_of(OPERATIONS, a.operation)?);
                if a.slot != 0 {
                    c.insert("slot".into(), name_of(SLOTS, a.slot)?);
                }
                match &a.display {
                    AttributeDisplay::Default => {}
                    AttributeDisplay::Hidden => {
                        c.insert(
                            "display".into(),
                            compound(vec![("type", Tag::from("hidden"))]),
                        );
                    }
                    AttributeDisplay::Override(t) => {
                        c.insert(
                            "display".into(),
                            compound(vec![("type", Tag::from("override")), ("value", t.to_nbt())]),
                        );
                    }
                }
                out.push(Tag::Compound(c));
            }
            Tag::List(out)
        }
        V::CustomModelData(m) => {
            let mut c = Compound::new();
            if !m.floats.is_empty() {
                c.insert(
                    "floats".into(),
                    list_of(m.floats.iter().map(|&f| Tag::Float(f))),
                );
            }
            if !m.flags.is_empty() {
                c.insert(
                    "flags".into(),
                    list_of(m.flags.iter().map(|&f| Tag::from(f))),
                );
            }
            if !m.strings.is_empty() {
                c.insert(
                    "strings".into(),
                    list_of(m.strings.iter().map(|s| Tag::from(s.as_str()))),
                );
            }
            if !m.colors.is_empty() {
                c.insert("colors".into(), color_list(&m.colors));
            }
            Tag::Compound(c)
        }
        V::TooltipDisplay(t) => {
            let mut c = Compound::new();
            if !t.split_lines {
                c.insert("split_lines".into(), Tag::from(false));
            }
            if t.hide_tooltip {
                c.insert("hide_tooltip".into(), Tag::from(true));
            }
            if !t.hidden.is_empty() {
                c.insert(
                    "hidden_components".into(),
                    list_of(
                        t.hidden
                            .iter()
                            .filter_map(|id| DATA_COMPONENT_TYPE.name(id.0 as u32).map(Tag::from)),
                    ),
                );
            }
            Tag::Compound(c)
        }
        V::Food(f) => {
            let mut c = Compound::new();
            c.insert("nutrition".into(), Tag::Int(f.nutrition));
            c.insert("saturation".into(), Tag::Float(f.saturation));
            if f.can_always_eat {
                c.insert("can_always_eat".into(), Tag::from(true));
            }
            Tag::Compound(c)
        }
        V::ItemTemplate(t) => Tag::Compound(template_to_nbt(t)),
        V::UseCooldown(u) => {
            let mut c = Compound::new();
            c.insert("seconds".into(), Tag::Float(u.seconds));
            if let Some(g) = &u.group {
                c.insert("cooldown_group".into(), Tag::String(g.clone()));
            }
            Tag::Compound(c)
        }
        V::TemplateList(l) => list_of(l.iter().map(|t| Tag::Compound(template_to_nbt(t)))),
        V::PotionContents(p) => {
            let mut c = Compound::new();
            if let Some(id) = &p.potion {
                c.insert(
                    "potion".into(),
                    Tag::String(POTION.name(id.0 as u32)?.into()),
                );
            }
            if let Some(col) = p.custom_color {
                c.insert("custom_color".into(), Tag::Int(col));
            }
            if !p.custom_effects.is_empty() {
                c.insert(
                    "custom_effects".into(),
                    list_of(p.custom_effects.iter().filter_map(effect_to_nbt)),
                );
            }
            if let Some(n) = &p.custom_name {
                c.insert("custom_name".into(), Tag::String(n.clone()));
            }
            Tag::Compound(c)
        }
        V::StewEffects(l) => list_of(l.iter().filter_map(|e| {
            let mut c = Compound::new();
            c.insert(
                "id".into(),
                Tag::String(MOB_EFFECT.name(e.effect as u32)?.into()),
            );
            c.insert("duration".into(), Tag::Int(e.duration));
            drop_defaults(&mut c, &[("duration", Tag::Int(160))]);
            Some(Tag::Compound(c))
        })),
        V::WritableBook(pages) => {
            let mut c = Compound::new();
            if !pages.is_empty() {
                c.insert(
                    "pages".into(),
                    list_of(
                        pages
                            .iter()
                            .map(|p| filterable_to_nbt(p, |s| Tag::String(s.clone()))),
                    ),
                );
            }
            Tag::Compound(c)
        }
        V::WrittenBook(b) => {
            let mut c = Compound::new();
            c.insert(
                "title".into(),
                filterable_to_nbt(&b.title, |s| Tag::String(s.clone())),
            );
            c.insert("author".into(), Tag::String(b.author.clone()));
            if b.generation != 0 {
                c.insert("generation".into(), Tag::Int(b.generation));
            }
            if !b.pages.is_empty() {
                c.insert(
                    "pages".into(),
                    list_of(
                        b.pages
                            .iter()
                            .map(|p| filterable_to_nbt(p, Component::to_nbt)),
                    ),
                );
            }
            if b.resolved {
                c.insert("resolved".into(), Tag::from(true));
            }
            Tag::Compound(c)
        }
        V::Trim(t) => compound(vec![
            (
                "material",
                match &t.material {
                    Holder::Reference(i) => Tag::String(reg_name("minecraft:trim_material", *i)?),
                    Holder::Direct(d) => crate::item_components::material_to_nbt(d),
                },
            ),
            (
                "pattern",
                match &t.pattern {
                    Holder::Reference(i) => Tag::String(reg_name("minecraft:trim_pattern", *i)?),
                    Holder::Direct(d) => crate::item_components::pattern_to_nbt(d),
                },
            ),
        ]),
        V::TrimMaterial(h) => match h {
            Holder::Reference(i) => Tag::String(reg_name("minecraft:trim_material", *i)?),
            Holder::Direct(d) => crate::item_components::material_to_nbt(d),
        },
        V::TypedData(d) => entity_data_to_nbt(d, n == "entity_data")?,
        V::Instrument(h) => match h {
            Holder::Reference(i) => Tag::String(reg_name("minecraft:instrument", *i)?),
            Holder::Direct(d) => crate::item_components::instrument_to_nbt(d)?,
        },
        V::Jukebox(h) => match h {
            Holder::Reference(i) => Tag::String(reg_name("minecraft:jukebox_song", *i)?),
            Holder::Direct(d) => crate::item_components::song_to_nbt(d)?,
        },
        V::Lodestone(l) => {
            let mut c = Compound::new();
            if let Some(t) = &l.target {
                c.insert("target".into(), global_pos_to_nbt(t));
            }
            if !l.tracked {
                c.insert("tracked".into(), Tag::from(false));
            }
            Tag::Compound(c)
        }
        V::FireworkExplosion(e) => explosion_to_nbt(e)?,
        V::Fireworks(f) => {
            let mut c = Compound::new();
            c.insert("flight_duration".into(), Tag::Byte(f.flight_duration as i8));
            c.insert(
                "explosions".into(),
                list_of(f.explosions.iter().filter_map(explosion_to_nbt)),
            );
            drop_defaults(
                &mut c,
                &[
                    ("flight_duration", Tag::Byte(0)),
                    ("explosions", Tag::List(Vec::new())),
                ],
            );
            Tag::Compound(c)
        }
        V::Profile(p) => {
            use magnetite_protocol::types::ProfileData;
            let mut c = Compound::new();
            match &p.profile {
                ProfileData::Full(g) => {
                    c.insert("name".into(), Tag::String(g.name.clone()));
                    c.insert("id".into(), uuid_tag(&g.id));
                    c.insert("properties".into(), props_to_nbt(&g.properties));
                }
                ProfileData::Partial(g) => {
                    if let Some(name) = &g.name {
                        c.insert("name".into(), Tag::String(name.clone()));
                    }
                    if let Some(id) = &g.id {
                        c.insert("id".into(), uuid_tag(id));
                    }
                    if !g.properties.is_empty() {
                        c.insert("properties".into(), props_to_nbt(&g.properties));
                    }
                }
            }
            if let Some(s) = &p.skin.body {
                c.insert("texture".into(), Tag::String(s.clone()));
            }
            if let Some(s) = &p.skin.cape {
                c.insert("cape".into(), Tag::String(s.clone()));
            }
            if let Some(s) = &p.skin.elytra {
                c.insert("elytra".into(), Tag::String(s.clone()));
            }
            if let Some(s) = p.skin.slim {
                c.insert("model".into(), Tag::from(if s { "slim" } else { "wide" }));
            }
            Tag::Compound(c)
        }
        V::BannerLayers(l) => list_of(l.iter().filter_map(|b| {
            Some(compound(vec![
                (
                    "pattern",
                    match &b.pattern {
                        Holder::Reference(i) => {
                            Tag::String(reg_name("minecraft:banner_pattern", *i)?)
                        }
                        Holder::Direct(d) => crate::item_components::banner_to_nbt(d),
                    },
                ),
                ("color", name_of(DYES, b.color)?),
            ]))
        })),
        V::PotDecorations(p) => {
            let mut c = Compound::new();
            for (k, v) in [
                ("back", &p.back),
                ("left", &p.left),
                ("right", &p.right),
                ("front", &p.front),
            ] {
                if let Some(t) = v {
                    c.insert(k.into(), Tag::Compound(template_to_nbt(t)));
                }
            }
            Tag::Compound(c)
        }
        V::Container(slots) => list_of(slots.iter().enumerate().filter_map(|(i, s)| {
            Some(compound(vec![
                ("slot", Tag::Int(i as i32)),
                ("item", Tag::Compound(template_to_nbt(s.as_ref()?))),
            ]))
        })),
        V::BlockState(props) => Tag::Compound(
            props
                .iter()
                .map(|(k, v)| (k.clone(), Tag::String(v.clone())))
                .collect(),
        ),
        V::Bees(bees) => list_of(bees.iter().filter_map(|b| {
            Some(compound(vec![
                ("entity_data", entity_data_to_nbt(&b.entity, true)?),
                ("ticks_in_hive", Tag::Int(b.ticks_in_hive)),
                ("min_ticks_in_hive", Tag::Int(b.min_ticks_in_hive)),
            ]))
        })),
        _ => return crate::item_components::to_nbt(n, v),
    })
}

pub(crate) fn uuid_tag(id: &uuid::Uuid) -> Tag {
    let b = id.as_u128();
    Tag::IntArray(vec![
        (b >> 96) as i32,
        (b >> 64) as i32,
        (b >> 32) as i32,
        b as i32,
    ])
}

/// Reads a uuid from its four numbers.
pub fn uuid_from_tag(t: &Tag) -> Option<uuid::Uuid> {
    let Tag::IntArray(a) = t else { return None };
    if a.len() != 4 {
        return None;
    }
    let v = a
        .iter()
        .fold(0u128, |acc, &x| (acc << 32) | x as u32 as u128);
    Some(uuid::Uuid::from_u128(v))
}

fn props_to_nbt(props: &[magnetite_protocol::types::Property]) -> Tag {
    list_of(props.iter().map(|p| {
        let mut c = Compound::new();
        c.insert("name".into(), Tag::String(p.name.clone()));
        c.insert("value".into(), Tag::String(p.value.clone()));
        if let Some(s) = &p.signature {
            c.insert("signature".into(), Tag::String(s.clone()));
        }
        Tag::Compound(c)
    }))
}

fn props_from_nbt(t: Option<&Tag>) -> Vec<magnetite_protocol::types::Property> {
    t.and_then(as_list)
        .map(|l| {
            l.iter()
                .filter_map(|p| {
                    let c = p.as_compound()?;
                    Some(magnetite_protocol::types::Property {
                        name: c.get("name")?.as_str()?.to_owned(),
                        value: c.get("value")?.as_str()?.to_owned(),
                        signature: c.get("signature").and_then(Tag::as_str).map(str::to_owned),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn int_of(c: &Compound, k: &str) -> Option<i32> {
    c.get(k).and_then(Tag::as_i64).map(|v| v as i32)
}

fn flag_of(c: &Compound, k: &str) -> bool {
    c.get(k).and_then(Tag::as_i64).is_some_and(|v| v != 0)
}

/// Component value from its saved NBT.
pub fn component_from_nbt(full: &str, t: &Tag) -> Option<V> {
    let n = short(full);
    if UNITS.contains(&n) {
        return Some(V::Unit);
    }
    if matches!(n, "custom_data" | "bucket_entity_data") {
        return Some(V::Nbt(crate::item_sub::custom_data(t)));
    }
    if RAW.contains(&n) {
        return Some(V::Nbt(t.clone()));
    }
    if INTS.contains(&n) || n == "ominous_bottle_amplifier" {
        return Some(V::VarInt(t.as_i64()? as i32));
    }
    if DYE_COMPONENTS.contains(&n) {
        return Some(V::VarInt(index_of(DYES, t)?));
    }
    if let Some((_, key)) = REGISTRY_VARIANTS.iter().find(|(c, _)| *c == n) {
        return Some(V::VarInt(reg_id(key, t.as_str()?)?));
    }
    if let Some((_, table)) = ENUM_VARIANTS.iter().find(|(c, _)| *c == n) {
        return Some(V::VarInt(index_of(table, t)?));
    }
    let c = t.as_compound();
    Some(match n {
        "enchantable" => V::VarInt(int_of(c?, "value")?),
        "rarity" => V::VarInt(index_of(RARITY, t)?),
        "villager/variant" => {
            V::VarInt(magnetite_data::registries::VILLAGER_TYPE.id(t.as_str()?)? as i32)
        }
        "dyed_color" => V::Int(t.as_i64()? as i32),
        "minimum_attack_charge" | "potion_duration_scale" => V::Float(match *t {
            Tag::Float(f) => f,
            Tag::Double(d) => d as f32,
            _ => t.as_i64()? as f32,
        }),
        "enchantment_glint_override" => V::Bool(t.as_i64()? != 0),
        "custom_name" | "item_name" => V::Text(text_from_tag(t)),
        "item_model" | "tooltip_style" | "note_block_sound" => V::Ident(t.as_str()?.to_owned()),
        "can_break" | "can_place_on" => V::AdventurePredicate(crate::block_predicate::from_nbt(t)?),
        "lore" => V::Lore(as_list(t)?.iter().map(text_from_tag).collect()),
        "enchantments" | "stored_enchantments" => V::Enchantments(
            c?.iter()
                .filter_map(|(k, v)| {
                    Some(EnchantmentLevel {
                        enchantment: reg_id("minecraft:enchantment", k)?,
                        level: v.as_i64()? as i32,
                    })
                })
                .collect(),
        ),
        "attribute_modifiers" => V::AttributeModifiers(
            as_list(t)?
                .iter()
                .filter_map(|e| {
                    let c = e.as_compound()?;
                    let display = match c.get("display").and_then(Tag::as_compound) {
                        Some(d) => match d.get("type").and_then(Tag::as_str) {
                            Some("hidden") => AttributeDisplay::Hidden,
                            Some("override") => {
                                AttributeDisplay::Override(text_from_tag(d.get("value")?))
                            }
                            _ => AttributeDisplay::Default,
                        },
                        None => AttributeDisplay::Default,
                    };
                    Some(AttributeEntry {
                        attribute: ATTRIBUTE.id(c.get("type")?.as_str()?)? as i32,
                        id: c.get("id")?.as_str()?.to_owned(),
                        amount: match c.get("amount")? {
                            Tag::Double(d) => *d,
                            Tag::Float(f) => *f as f64,
                            o => o.as_i64()? as f64,
                        },
                        operation: index_of(OPERATIONS, c.get("operation")?)?,
                        slot: c.get("slot").map_or(Some(0), |s| index_of(SLOTS, s))?,
                        display,
                    })
                })
                .collect(),
        ),
        "custom_model_data" => {
            let c = c?;
            V::CustomModelData(CustomModelData {
                floats: c
                    .get("floats")
                    .and_then(as_list)
                    .map(|l| {
                        l.iter()
                            .filter_map(|f| match f {
                                Tag::Float(f) => Some(*f),
                                Tag::Double(d) => Some(*d as f32),
                                o => o.as_i64().map(|v| v as f32),
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                flags: c
                    .get("flags")
                    .and_then(as_list)
                    .map(|l| {
                        l.iter()
                            .filter_map(|f| f.as_i64().map(|v| v != 0))
                            .collect()
                    })
                    .unwrap_or_default(),
                strings: c
                    .get("strings")
                    .and_then(as_list)
                    .map(|l| {
                        l.iter()
                            .filter_map(|s| s.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default(),
                colors: colors_from(c.get("colors")),
            })
        }
        "tooltip_display" => {
            let c = c?;
            V::TooltipDisplay(TooltipDisplay {
                split_lines: c
                    .get("split_lines")
                    .and_then(Tag::as_i64)
                    .is_none_or(|v| v != 0),
                hide_tooltip: flag_of(c, "hide_tooltip"),
                hidden: c
                    .get("hidden_components")
                    .and_then(as_list)
                    .map(|l| {
                        l.iter()
                            .filter_map(|s| DATA_COMPONENT_TYPE.id(s.as_str()?))
                            .map(|i| magnetite_protocol::types::VarInt(i as i32))
                            .collect()
                    })
                    .unwrap_or_default(),
            })
        }
        "food" => {
            let c = c?;
            V::Food(FoodProperties {
                nutrition: int_of(c, "nutrition")?,
                saturation: match c.get("saturation")? {
                    Tag::Float(f) => *f,
                    Tag::Double(d) => *d as f32,
                    o => o.as_i64()? as f32,
                },
                can_always_eat: flag_of(c, "can_always_eat"),
            })
        }
        "use_remainder" | "sulfur_cube_content" => V::ItemTemplate(template_from_nbt(t)?),
        "use_cooldown" => {
            let c = c?;
            V::UseCooldown(UseCooldown {
                seconds: match c.get("seconds")? {
                    Tag::Float(f) => *f,
                    Tag::Double(d) => *d as f32,
                    o => o.as_i64()? as f32,
                },
                group: c
                    .get("cooldown_group")
                    .and_then(Tag::as_str)
                    .map(str::to_owned),
            })
        }
        "charged_projectiles" | "bundle_contents" => {
            V::TemplateList(as_list(t)?.iter().filter_map(template_from_nbt).collect())
        }
        "potion_contents" => {
            if let Tag::String(s) = t {
                return Some(V::PotionContents(PotionContents {
                    potion: Some(magnetite_protocol::types::VarInt(POTION.id(s)? as i32)),
                    custom_color: None,
                    custom_effects: Vec::new(),
                    custom_name: None,
                }));
            }
            let c = c?;
            V::PotionContents(PotionContents {
                potion: c
                    .get("potion")
                    .and_then(Tag::as_str)
                    .and_then(|s| POTION.id(s))
                    .map(|i| magnetite_protocol::types::VarInt(i as i32)),
                custom_color: int_of(c, "custom_color"),
                custom_effects: c
                    .get("custom_effects")
                    .and_then(as_list)
                    .map(|l| l.iter().filter_map(effect_from_nbt).collect())
                    .unwrap_or_default(),
                custom_name: c
                    .get("custom_name")
                    .and_then(Tag::as_str)
                    .map(str::to_owned),
            })
        }
        "suspicious_stew_effects" => V::StewEffects(
            as_list(t)?
                .iter()
                .filter_map(|e| {
                    let c = e.as_compound()?;
                    Some(StewEffect {
                        effect: MOB_EFFECT.id(c.get("id")?.as_str()?)? as i32,
                        duration: int_of(c, "duration").unwrap_or(160),
                    })
                })
                .collect(),
        ),
        "writable_book_content" => V::WritableBook(
            c?.get("pages")
                .and_then(as_list)
                .map(|l| l.iter().map(|p| filterable_from_nbt(p, str_of)).collect())
                .unwrap_or_default(),
        ),
        "written_book_content" => {
            let c = c?;
            V::WrittenBook(WrittenBookContent {
                title: filterable_from_nbt(c.get("title")?, str_of),
                author: c.get("author").map(str_of).unwrap_or_default(),
                generation: int_of(c, "generation").unwrap_or(0),
                pages: c
                    .get("pages")
                    .and_then(as_list)
                    .map(|l| {
                        l.iter()
                            .map(|p| filterable_from_nbt(p, text_from_tag))
                            .collect()
                    })
                    .unwrap_or_default(),
                resolved: flag_of(c, "resolved"),
            })
        }
        "trim" => {
            let c = c?;
            V::Trim(Box::new(ArmorTrim {
                material: holder_or_direct("minecraft:trim_material", c.get("material")?, |d| {
                    crate::item_components::material_from_nbt(d)
                })?,
                pattern: holder_or_direct("minecraft:trim_pattern", c.get("pattern")?, |d| {
                    crate::item_components::pattern_from_nbt(d)
                })?,
            }))
        }
        "provides_trim_material" => V::TrimMaterial(holder_or_direct(
            "minecraft:trim_material",
            t,
            crate::item_components::material_from_nbt,
        )?),
        "entity_data" => V::TypedData(entity_data_from_nbt(t, true)?),
        "block_entity_data" => V::TypedData(entity_data_from_nbt(t, false)?),
        "instrument" => V::Instrument(holder_or_direct(
            "minecraft:instrument",
            t,
            crate::item_components::instrument_from_nbt,
        )?),
        "jukebox_playable" => V::Jukebox(holder_or_direct(
            "minecraft:jukebox_song",
            t,
            crate::item_components::song_from_nbt,
        )?),
        "lodestone_tracker" => {
            let c = c?;
            V::Lodestone(LodestoneTracker {
                target: c.get("target").and_then(global_pos_from_nbt),
                tracked: c.get("tracked").is_none_or(|v| v.as_i64() != Some(0)),
            })
        }
        "firework_explosion" => V::FireworkExplosion(explosion_from_nbt(t)?),
        "fireworks" => {
            let c = c?;
            V::Fireworks(Fireworks {
                flight_duration: int_of(c, "flight_duration").unwrap_or(0),
                explosions: c
                    .get("explosions")
                    .and_then(as_list)
                    .map(|l| l.iter().filter_map(explosion_from_nbt).collect())
                    .unwrap_or_default(),
            })
        }
        "profile" => V::Profile(profile_from_nbt(t)?),
        "banner_patterns" => V::BannerLayers(
            as_list(t)?
                .iter()
                .filter_map(|l| {
                    let c = l.as_compound()?;
                    Some(BannerLayer {
                        pattern: holder_or_direct(
                            "minecraft:banner_pattern",
                            c.get("pattern")?,
                            crate::item_components::banner_from_nbt,
                        )?,
                        color: index_of(DYES, c.get("color")?)?,
                    })
                })
                .collect(),
        ),
        "pot_decorations" => {
            let c = c?;
            V::PotDecorations(PotDecorations {
                back: c.get("back").and_then(template_from_nbt),
                left: c.get("left").and_then(template_from_nbt),
                right: c.get("right").and_then(template_from_nbt),
                front: c.get("front").and_then(template_from_nbt),
            })
        }
        "container" => {
            let mut slots: Vec<Option<ItemStackTemplate>> = Vec::new();
            for e in as_list(t)? {
                let c = e.as_compound()?;
                let i = int_of(c, "slot")?.clamp(0, 255) as usize;
                let item = template_from_nbt(c.get("item")?)?;
                if slots.len() <= i {
                    slots.resize(i + 1, None);
                }
                slots[i] = Some(item);
            }
            V::Container(slots)
        }
        "block_state" => V::BlockState(
            c?.iter()
                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
                .collect(),
        ),
        "bees" => V::Bees(
            as_list(t)?
                .iter()
                .filter_map(|b| {
                    let c = b.as_compound()?;
                    Some(BeeOccupant {
                        entity: entity_data_from_nbt(c.get("entity_data")?, true)?,
                        ticks_in_hive: int_of(c, "ticks_in_hive")?,
                        min_ticks_in_hive: int_of(c, "min_ticks_in_hive")?,
                    })
                })
                .collect(),
        ),
        _ => return crate::item_components::from_nbt(n, t),
    })
}

// A registry name.
fn holder_or_direct<T>(
    key: &str,
    t: &Tag,
    direct: impl Fn(&Compound) -> Option<T>,
) -> Option<Holder<T>> {
    match t {
        Tag::String(s) => reg_id(key, s).map(Holder::Reference),
        Tag::Compound(c) => direct(c).map(Holder::Direct),
        _ => None,
    }
}

/// The saved form of a profile.
pub fn profile_to_nbt(p: &magnetite_protocol::types::ResolvableProfile) -> Option<Tag> {
    component_to_nbt("minecraft:profile", &V::Profile(p.clone()))
}

pub(crate) fn profile_from_nbt(t: &Tag) -> Option<magnetite_protocol::types::ResolvableProfile> {
    use magnetite_protocol::types::{
        GameProfile, PartialProfile, ProfileData, ResolvableProfile, SkinPatch,
    };
    if let Tag::String(name) = t {
        return Some(ResolvableProfile {
            profile: ProfileData::Partial(PartialProfile {
                name: Some(name.clone()),
                id: None,
                properties: Vec::new(),
            }),
            skin: SkinPatch::default(),
        });
    }
    let c = t.as_compound()?;
    let name = c.get("name").and_then(Tag::as_str).map(str::to_owned);
    let id = c.get("id").and_then(uuid_from_tag);
    let properties = props_from_nbt(c.get("properties"));
    let profile = match (&name, id) {
        (Some(n), Some(id)) if !properties.is_empty() => ProfileData::Full(GameProfile {
            id,
            name: n.clone(),
            properties,
        }),
        _ => ProfileData::Partial(PartialProfile {
            name,
            id,
            properties,
        }),
    };
    let s = |k: &str| c.get(k).and_then(Tag::as_str).map(str::to_owned);
    Some(ResolvableProfile {
        profile,
        skin: SkinPatch {
            body: s("texture"),
            cape: s("cape"),
            elytra: s("elytra"),
            slim: c.get("model").and_then(Tag::as_str).map(|m| m == "slim"),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(n: &str, v: V) -> TypedComponent {
        TypedComponent::named(n, v)
    }

    // Whether a file around the item can be read again.
    fn stays_readable(stack: &ItemStack) -> bool {
        let around = (0..60).fold(item_to_nbt(stack), |inner, _| {
            Compound::from_iter([("a".to_owned(), Tag::Compound(inner))])
        });
        let mut file = Vec::new();
        magnetite_nbt::write_named(&mut file, "", &around);
        magnetite_nbt::read_named(&mut file.as_slice()).is_ok()
    }

    #[test]
    fn the_deepest_items_of_clients_stay_readable_in_files() {
        use magnetite_protocol::types::UntrustedItemStack;
        let read = |bytes: &[u8]| magnetite_protocol::decode_exact::<UntrustedItemStack>(bytes);
        // Lists of texts get deeper once they are saved.
        let text = |levels: usize| {
            let plain = || Tag::List(vec![Tag::String("a".into())]);
            let tag = (1..levels).fold(plain(), |inner, _| Tag::List(vec![plain(), inner]));
            let mut bytes = vec![1, 1, 1, 0];
            let kind = DATA_COMPONENT_TYPE.id("minecraft:custom_name").unwrap();
            magnetite_protocol::write_varint(&mut bytes, kind as i32);
            let mut body = Vec::new();
            magnetite_nbt::write_network(&mut body, Some(&tag));
            magnetite_protocol::write_varint(&mut bytes, body.len() as i32);
            bytes.extend(body);
            read(&bytes)
        };
        let deepest = (1..600).rev().find_map(|n| text(n).ok()).unwrap();
        assert!(stays_readable(&deepest.0));

        let boxed = |boxes: usize, levels: usize| {
            let deep = (1..levels).fold(Tag::Compound(Compound::new()), |inner, _| {
                Tag::Compound(Compound::from_iter([("a".to_owned(), inner)]))
            });
            let mut stack = ItemStack::new(1, 1);
            stack.components.added = vec![named("custom_data", V::Nbt(deep))];
            for _ in 0..boxes {
                let inner = ItemStackTemplate {
                    item: stack.item,
                    count: stack.count,
                    components: stack.components,
                };
                stack = ItemStack::new(1, 1);
                stack.components.added = vec![named("container", V::Container(vec![Some(inner)]))];
            }
            let mut bytes = Vec::new();
            UntrustedItemStack(stack).encode(&mut bytes);
            read(&bytes)
        };
        let boxes = (0..100).rev().find(|&n| boxed(n, 1).is_ok()).unwrap();
        let levels = (1..600).rev().find(|&n| boxed(0, n).is_ok()).unwrap();
        assert!(boxes > 1 && levels > 100);
        assert!(stays_readable(&boxed(boxes, levels).unwrap().0));
    }

    #[test]
    fn plain_stack_roundtrip() {
        let s = ItemStack::new(ITEM.id("minecraft:stone").unwrap() as i32, 7);
        let back = item_from_nbt(&item_to_nbt(&s)).unwrap();
        assert_eq!(back, s);
    }

    #[test]
    fn changes_that_repeat_the_item_are_dropped() {
        let read = |components: Compound| {
            let mut tag = Compound::new();
            tag.insert("id".into(), Tag::from("minecraft:stone"));
            tag.insert("components".into(), Tag::Compound(components));
            item_from_nbt(&tag).unwrap().components
        };
        let mut same = Compound::new();
        same.insert("minecraft:max_stack_size".into(), Tag::Int(64));
        same.insert("!minecraft:food".into(), Tag::Compound(Compound::new()));
        assert_eq!(read(same), ComponentPatch::default());
        let mut other = Compound::new();
        other.insert("minecraft:max_stack_size".into(), Tag::Int(16));
        other.insert("!minecraft:rarity".into(), Tag::Compound(Compound::new()));
        let kept = read(other);
        assert_eq!((kept.added.len(), kept.removed.len()), (1, 1));
    }

    #[test]
    fn components_roundtrip() {
        let sharp = reg_id("minecraft:enchantment", "minecraft:sharpness").unwrap();
        let mut s = ItemStack::new(ITEM.id("minecraft:diamond_sword").unwrap() as i32, 1);
        s.components.added = vec![
            named("minecraft:damage", V::VarInt(12)),
            named("minecraft:custom_name", V::Text(Component::text("Blade"))),
            named(
                "minecraft:enchantments",
                V::Enchantments(vec![EnchantmentLevel {
                    enchantment: sharp,
                    level: 5,
                }]),
            ),
            named("minecraft:unbreakable", V::Unit),
            named("minecraft:dyed_color", V::Int(0xff00ff)),
            named("minecraft:rarity", V::VarInt(3)),
            named(
                "minecraft:lore",
                V::Lore(vec![Component::text("a"), Component::text("b")]),
            ),
        ];
        s.components.removed = vec![DATA_COMPONENT_TYPE.id("minecraft:max_damage").unwrap() as i32];
        assert_eq!(known_item(&s), Some(s.clone()));
        let tag = item_to_nbt(&s);
        let comps = tag.get("components").unwrap().as_compound().unwrap();
        assert_eq!(comps.get("minecraft:damage"), Some(&Tag::Int(12)));
        assert!(comps.contains_key("!minecraft:max_damage"));
        let back = item_from_nbt(&tag).unwrap();
        assert_eq!(back, s);
    }

    #[test]
    fn container_roundtrip() {
        let chest = ITEM.id("minecraft:shulker_box").unwrap() as i32;
        let apple = ITEM.id("minecraft:apple").unwrap() as i32;
        let mut s = ItemStack::new(chest, 1);
        s.components.added = vec![named(
            "minecraft:container",
            V::Container(vec![None, Some(ItemStackTemplate::new(apple, 3))]),
        )];
        assert_eq!(item_from_nbt(&item_to_nbt(&s)).unwrap(), s);
    }

    #[test]
    fn parts_no_registry_knows_are_left_out() {
        const UNKNOWN: i32 = 1_000_000;
        let id = |name: &str| ITEM.id(name).unwrap() as i32;
        let (stone, apple) = (id("minecraft:stone"), id("minecraft:apple"));
        let plain = ItemStack::new(stone, 1);
        assert_eq!(known_item(&plain), Some(plain.clone()));
        for item in [UNKNOWN, -1] {
            assert_eq!(known_item(&ItemStack::new(item, 1)), None);
        }
        let with = |added: Vec<TypedComponent>| {
            let mut stack = plain.clone();
            stack.components.added = added;
            stack
        };
        let of_unknown = |value: i32| {
            V::Enchantments(vec![EnchantmentLevel {
                enchantment: value,
                level: 1,
            }])
        };
        let mut inner = ItemStackTemplate::new(apple, 1);
        let bad = named("minecraft:enchantments", of_unknown(UNKNOWN));
        inner.components.added = vec![bad.clone()];
        for stack in [
            with(vec![bad]),
            with(vec![TypedComponent {
                kind: UNKNOWN,
                value: V::Unit,
            }]),
            with(vec![named(
                "minecraft:instrument",
                V::Instrument(Holder::Reference(UNKNOWN)),
            )]),
        ] {
            assert_eq!(known_item(&stack), Some(plain.clone()), "{stack:?}");
        }
        let items = |list: Vec<ItemStackTemplate>| {
            with(vec![named(
                "minecraft:bundle_contents",
                V::TemplateList(list),
            )])
        };
        assert_eq!(
            known_item(&items(vec![inner])),
            Some(items(vec![ItemStackTemplate::new(apple, 1)]))
        );
        let mut removed = plain.clone();
        removed.components.removed = vec![UNKNOWN];
        assert_eq!(known_item(&removed), Some(plain));
    }

    #[test]
    fn dispense_behavior_roundtrip() {
        let stick = ITEM.id("minecraft:stick").unwrap() as i32;
        let mut drop = Compound::new();
        drop.insert("type".into(), Tag::String("minecraft:drop_item".into()));
        for value in [
            Tag::String("minecraft:boat".into()),
            Tag::List(vec![Tag::Compound(drop)]),
        ] {
            let mut s = ItemStack::new(stick, 1);
            s.components.added = vec![named("minecraft:dispense_behavior", V::Nbt(value.clone()))];
            let tag = item_to_nbt(&s);
            let comps = tag.get("components").and_then(Tag::as_compound).unwrap();
            assert_eq!(comps.get("minecraft:dispense_behavior"), Some(&value));
            assert_eq!(item_from_nbt(&tag).unwrap(), s);
        }
    }

    #[test]
    fn remaining_components_roundtrip() {
        use magnetite_protocol::types::*;
        let sound = |n: &str| {
            Holder::Reference(magnetite_data::registries::SOUND_EVENT.id(n).unwrap() as i32)
        };
        let eff = magnetite_data::registries::MOB_EFFECT
            .id("minecraft:speed")
            .unwrap() as i32;
        let stone = magnetite_data::registries::BLOCK
            .id("minecraft:stone")
            .unwrap() as i32;
        let cow = magnetite_data::registries::ENTITY_TYPE
            .id("minecraft:cow")
            .unwrap() as i32;
        let mut s = ItemStack::new(ITEM.id("minecraft:diamond_pickaxe").unwrap() as i32, 1);
        s.components.added = vec![
            named(
                "minecraft:tool",
                V::Tool(Tool {
                    rules: vec![
                        ToolRule {
                            blocks: HolderIdSet::Tag("minecraft:mineable/pickaxe".into()),
                            speed: Some(8.0),
                            correct_for_drops: Some(true),
                        },
                        ToolRule {
                            blocks: HolderIdSet::Ids(vec![stone]),
                            speed: None,
                            correct_for_drops: None,
                        },
                    ],
                    default_mining_speed: 1.0,
                    damage_per_block: 2,
                    can_destroy_blocks_in_creative: false,
                }),
            ),
            named(
                "minecraft:weapon",
                V::Weapon(Weapon {
                    item_damage_per_attack: 2,
                    disable_blocking_for_seconds: 5.0,
                }),
            ),
            named(
                "minecraft:attack_range",
                V::AttackRange(AttackRange {
                    min_reach: 1.0,
                    max_reach: 4.0,
                    min_creative_reach: 0.5,
                    max_creative_reach: 6.0,
                    hitbox_margin: 0.25,
                    mob_factor: 1.5,
                }),
            ),
            named(
                "minecraft:equippable",
                V::Equippable(Equippable {
                    slot: 4,
                    equip_sound: Some(sound("minecraft:item.armor.equip_iron")),
                    asset_id: Some("minecraft:iron".into()),
                    camera_overlay: None,
                    allowed_entities: Some(HolderIdSet::Ids(vec![cow])),
                    dispensable: true,
                    swappable: false,
                    damage_on_hurt: true,
                    equip_on_interact: true,
                    can_be_sheared: false,
                    shearing_sound: Some(sound("minecraft:item.shears.snip")),
                }),
            ),
            named(
                "minecraft:consumable",
                V::Consumable(Consumable {
                    consume_seconds: 2.0,
                    animation: 2,
                    sound: Some(Holder::Direct(SoundDef {
                        id: "custom:gulp".into(),
                        fixed_range: Some(8.0),
                    })),
                    has_consume_particles: false,
                    effects: vec![
                        ConsumeEffect::ApplyEffects {
                            effects: vec![StatusEffectInstance {
                                effect: eff,
                                details: EffectDetails {
                                    amplifier: 1,
                                    duration: 100,
                                    ambient: false,
                                    show_particles: true,
                                    show_icon: true,
                                    hidden: None,
                                },
                            }],
                            probability: 0.5,
                        },
                        ConsumeEffect::RemoveEffects(HolderIdSet::Ids(vec![eff])),
                        ConsumeEffect::ClearAllEffects,
                        ConsumeEffect::TeleportRandomly {
                            diameter: 8.0,
                            directional_particles: false,
                        },
                        ConsumeEffect::PlaySound(sound("minecraft:entity.generic.eat")),
                    ],
                }),
            ),
            named(
                "minecraft:death_protection",
                V::DeathProtection(vec![ConsumeEffect::ClearAllEffects]),
            ),
            named(
                "minecraft:blocks_attacks",
                V::BlocksAttacks(BlocksAttacks {
                    block_delay_seconds: 0.25,
                    disable_cooldown_scale: 2.0,
                    damage_reductions: vec![DamageReduction {
                        horizontal_blocking_angle: 60.0,
                        damage_types: Some(HolderIdSet::Tag("minecraft:is_projectile".into())),
                        base: 1.0,
                        factor: 0.5,
                    }],
                    item_damage: ItemDamageFunction {
                        threshold: 3.0,
                        base: 1.0,
                        factor: 1.0,
                    },
                    bypassed_by: Some(HolderIdSet::Tag("minecraft:bypasses_shield".into())),
                    block_sound: Some(sound("minecraft:item.shield.block")),
                    disable_sound: None,
                }),
            ),
            named(
                "minecraft:piercing_weapon",
                V::PiercingWeapon(PiercingWeapon {
                    deals_knockback: false,
                    dismounts: true,
                    sound: None,
                    hit_sound: Some(sound("minecraft:entity.generic.eat")),
                }),
            ),
            named(
                "minecraft:kinetic_weapon",
                V::KineticWeapon(KineticWeapon {
                    contact_cooldown_ticks: 10,
                    delay_ticks: 5,
                    dismount_conditions: Some(KineticCondition {
                        max_duration_ticks: 100,
                        min_speed: 1.0,
                        min_relative_speed: 2.0,
                    }),
                    knockback_conditions: None,
                    damage_conditions: None,
                    forward_movement: 0.5,
                    damage_multiplier: 1.5,
                    sound: None,
                    hit_sound: None,
                }),
            ),
            named(
                "minecraft:use_effects",
                V::UseEffects(UseEffects {
                    can_sprint: true,
                    interact_vibrations: false,
                    speed_multiplier: 0.5,
                }),
            ),
            named(
                "minecraft:attack_animation",
                V::Swing(SwingAnimation {
                    kind: 2,
                    duration: 12,
                }),
            ),
            named(
                "minecraft:mob_visibility",
                V::MobVisibility(MobVisibility {
                    entity_types: HolderIdSet::Ids(vec![cow, cow + 1]),
                    visibility: 0.5,
                }),
            ),
            named(
                "minecraft:cooking_fuel",
                V::Fuel(FuelProperties {
                    amount: ResolvableInt::Constant(200),
                    speed_multiplier: ResolvableFloat::Constant(2.0),
                }),
            ),
            named(
                "minecraft:compostable",
                V::ResolvableInt(ResolvableInt::Reference("minecraft:x".into())),
            ),
            named(
                "minecraft:damage_resistant",
                V::HolderSet(HolderIdSet::Tag("minecraft:is_fire".into())),
            ),
            named(
                "minecraft:repairable",
                V::HolderSet(HolderIdSet::Ids(vec![
                    ITEM.id("minecraft:diamond").unwrap() as i32,
                ])),
            ),
            named(
                "minecraft:break_sound",
                V::Sound(sound("minecraft:item.shield.break")),
            ),
            named("minecraft:rabbit/variant", V::VarInt(99)),
            named("minecraft:tropical_fish/pattern", V::VarInt(1 | (3 << 8))),
            named(
                "minecraft:instrument",
                V::Instrument(Holder::Direct(InstrumentDef {
                    sound: sound("minecraft:entity.generic.eat"),
                    use_duration: 7.0,
                    range: 64.0,
                    durability_damage: 1,
                    description: Component::text("Horn"),
                })),
            ),
            named(
                "minecraft:jukebox_playable",
                V::Jukebox(Holder::Direct(JukeboxSongDef {
                    sound: sound("minecraft:entity.generic.eat"),
                    description: Component::text("Tune"),
                    length_in_seconds: 2.5,
                    comparator_output: 11,
                })),
            ),
            named(
                "minecraft:provides_trim_material",
                V::TrimMaterial(Holder::Direct(TrimMaterialDef {
                    palette: "minecraft:quartz".into(),
                    description: Component::text("Q"),
                })),
            ),
        ];
        let tag = item_to_nbt(&s);
        let back = item_from_nbt(&tag).unwrap();
        assert_eq!(
            back.components.added.len(),
            s.components.added.len(),
            "nothing dropped"
        );
        assert_eq!(back, s);
    }
}
