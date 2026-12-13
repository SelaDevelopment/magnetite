// Component tests on saved stacks, exact values and the kinds of DataComponentPredicates.

use crate::item_fn::{json_to_nbt, members_into};
use crate::item_nbt::{component_from_nbt, tag_to_json};
use magnetite_nbt::{Compound, Tag};
use serde_json::Value;
use std::sync::OnceLock;

type SnbtParser = fn(&str) -> Option<Compound>;

// Reads snbt compounds, set by the game that has the parser.
static PARSER: OnceLock<SnbtParser> = OnceLock::new();

/// Sets the function that reads snbt compounds inside definitions.
pub fn set_snbt_parser(f: SnbtParser) {
    let _ = PARSER.set(f);
}

fn full(id: &str) -> String {
    if id.contains(':') {
        id.to_owned()
    } else {
        format!("minecraft:{id}")
    }
}

/// Custom data as a compound, where its codec also takes snbt text, like CustomData CODEC.
pub fn custom_data(t: &Tag) -> Tag {
    match t {
        Tag::String(s) => PARSER
            .get()
            .and_then(|f| f(s))
            .map_or_else(|| t.clone(), Tag::Compound),
        other => other.clone(),
    }
}

/// Partial compare, a pattern matches when all its entries are in the value, like compareNbt.
pub fn nbt_matches(pattern: &Tag, actual: Option<&Tag>) -> bool {
    let Some(actual) = actual else {
        return false;
    };
    if std::mem::discriminant(pattern) != std::mem::discriminant(actual) {
        return false;
    }
    match (pattern, actual) {
        (Tag::Compound(p), Tag::Compound(a)) => {
            a.len() >= p.len() && p.iter().all(|(k, v)| nbt_matches(v, a.get(k)))
        }
        (Tag::List(p), Tag::List(a)) => {
            if p.is_empty() {
                return a.is_empty();
            }
            a.len() >= p.len() && p.iter().all(|e| a.iter().any(|x| nbt_matches(e, Some(x))))
        }
        _ => pattern == actual,
    }
}

// Equal saved values where numbers compare by value, for components no codec here reads.
fn alike(a: &Tag, b: &Tag) -> bool {
    match (a, b) {
        (Tag::Compound(x), Tag::Compound(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| alike(v, w)))
        }
        (Tag::List(x), Tag::List(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(v, w)| alike(v, w))
        }
        _ => match (tag_num(a), tag_num(b)) {
            (Some(x), Some(y)) => x == y,
            _ => a == b,
        },
    }
}

/// Whether a stack has exactly this component value, read through the codec so forms and number types do not matter.
pub fn component_is(item: &Compound, id: &str, want: &Tag) -> bool {
    let id = full(id);
    let Some(have) = component(item, id.strip_prefix("minecraft:").unwrap_or(&id)) else {
        return false;
    };
    match (
        component_from_nbt(&id, &have),
        component_from_nbt(&id, want),
    ) {
        (Some(a), Some(b)) => a == b,
        _ => alike(&have, want),
    }
}

// Whether a number fits a range given as a number or a min and max object, like MinMaxBounds.
fn in_range(r: &Value, n: f64) -> bool {
    match r {
        Value::Object(o) => {
            o.get("min").and_then(Value::as_f64).is_none_or(|m| n >= m)
                && o.get("max").and_then(Value::as_f64).is_none_or(|m| n <= m)
        }
        other => other.as_f64() == Some(n),
    }
}

fn tag_num(t: &Tag) -> Option<f64> {
    match *t {
        Tag::Float(v) => Some(f64::from(v)),
        Tag::Double(v) => Some(v),
        _ => t.as_i64().map(|v| v as f64),
    }
}

// A saved flag, a byte that is not zero.
fn tag_flag(c: &Compound, key: &str, default: bool) -> bool {
    c.get(key).and_then(Tag::as_i64).map_or(default, |v| v != 0)
}

// Whether a wanted flag, when given, equals the saved one.
fn flag_is(want: Option<&Value>, have: bool) -> bool {
    want.is_none_or(|w| w.as_bool() == Some(have))
}

fn list(t: Option<&Tag>) -> &[Tag] {
    match t {
        Some(Tag::List(l)) => l,
        _ => &[],
    }
}

// Whether an id is in a holder set given as an id, a tag or a list of ids.
fn in_set(kind: &str, set: &Value, id: &str) -> bool {
    let mut names = Vec::new();
    members_into(kind, set, &mut names);
    names.contains(&full(id))
}

// A collection predicate with its contains, count and size parts, like CollectionPredicate.
fn collection<T>(p: &Value, values: &[T], test: impl Fn(&Value, &T) -> bool) -> bool {
    let contains = p
        .get("contains")
        .and_then(Value::as_array)
        .is_none_or(|tests| tests.iter().all(|t| values.iter().any(|v| test(t, v))));
    let counts = p
        .get("count")
        .and_then(Value::as_array)
        .is_none_or(|entries| {
            entries.iter().all(|e| {
                let n = values
                    .iter()
                    .filter(|v| e.get("test").is_some_and(|t| test(t, v)))
                    .count();
                e.get("count").is_some_and(|r| in_range(r, n as f64))
            })
        });
    let size = p
        .get("size")
        .is_none_or(|r| in_range(r, values.len() as f64));
    contains && counts && size
}

/// Saved form of a component by short name, explicit first then the item default, none when removed or absent.
pub fn component(item: &Compound, kind: &str) -> Option<Tag> {
    let id = format!("minecraft:{kind}");
    if let Some(Tag::Compound(c)) = item.get("components") {
        if let Some(t) = c.get(&id).or_else(|| c.get(kind)) {
            return Some(t.clone());
        }
        if c.contains_key(&format!("!{id}")) {
            return None;
        }
    }
    let stack = crate::item_nbt::item_from_nbt(item)?;
    crate::item_info::default_component(&stack, kind).map(json_to_nbt)
}

// One effect a potion gives, with what a predicate looks at.
struct Effect {
    id: String,
    amplifier: f64,
    duration: f64,
    ambient: bool,
    visible: bool,
}

// The potion and every effect of potion contents, the potion effects first like getAllEffects.
fn potion_effects(c: &Tag) -> (Option<String>, Vec<Effect>) {
    let (potion, custom) = match c {
        Tag::String(s) => (Some(full(s)), &[][..]),
        Tag::Compound(o) => (
            o.get("potion").and_then(Tag::as_str).map(full),
            list(o.get("custom_effects")),
        ),
        _ => (None, &[][..]),
    };
    let base = potion
        .iter()
        .flat_map(|p| crate::base_potion_effects(p))
        .filter_map(|s| {
            Some(Effect {
                id: full(magnetite_data::registries::MOB_EFFECT.name(s.effect as u32)?),
                amplifier: f64::from(s.amplifier),
                duration: f64::from(s.duration),
                ambient: s.ambient,
                visible: s.visible,
            })
        });
    let extra = custom.iter().filter_map(Tag::as_compound).filter_map(|e| {
        Some(Effect {
            id: full(e.get("id")?.as_str()?),
            amplifier: e.get("amplifier").and_then(tag_num).unwrap_or(0.0),
            duration: e.get("duration").and_then(tag_num).unwrap_or(0.0),
            ambient: tag_flag(e, "ambient", false),
            visible: tag_flag(e, "show_particles", true),
        })
    });
    let all = base.chain(extra).collect();
    (potion, all)
}

// A mob effects predicate on one effect, its own effect must be listed, like MobEffectsPredicate test.
fn effect_matches(p: &Value, e: &Effect) -> bool {
    let Some(map) = p.as_object() else {
        return false;
    };
    map.iter()
        .find(|(k, _)| full(k) == e.id)
        .is_some_and(|(_, w)| {
            w.get("amplifier").is_none_or(|r| in_range(r, e.amplifier))
                && w.get("duration").is_none_or(|r| in_range(r, e.duration))
                && flag_is(w.get("ambient"), e.ambient)
                && flag_is(w.get("visible"), e.visible)
        })
}

// A firework explosion predicate on a saved explosion, like FireworkPredicate.
fn explosion(p: &Value, e: &Compound) -> bool {
    p.get("shape")
        .and_then(Value::as_str)
        .is_none_or(|s| e.get("shape").and_then(Tag::as_str) == Some(s))
        && flag_is(p.get("has_twinkle"), tag_flag(e, "has_twinkle", false))
        && flag_is(p.get("has_trail"), tag_flag(e, "has_trail", false))
}

// An attribute modifier entry predicate on a saved entry, like EntryPredicate.
fn modifier(p: &Value, e: &Compound) -> bool {
    let s = |k: &str| e.get(k).and_then(Tag::as_str).unwrap_or("");
    let slot = e.get("slot").and_then(Tag::as_str).unwrap_or("any");
    p.get("attribute")
        .is_none_or(|set| in_set("attribute", set, s("type")))
        && p.get("id")
            .and_then(Value::as_str)
            .is_none_or(|id| full(id) == full(s("id")))
        && p.get("amount").is_none_or(|r| {
            e.get("amount")
                .and_then(tag_num)
                .is_some_and(|a| in_range(r, a))
        })
        && p.get("operation")
            .and_then(Value::as_str)
            .is_none_or(|op| op == s("operation"))
        && p.get("slot")
            .and_then(Value::as_str)
            .is_none_or(|want| want == slot)
}

// The raw text of a filterable string, saved bare or with raw and filtered.
fn raw_text(t: &Tag) -> Option<String> {
    match t {
        Tag::String(s) => Some(s.clone()),
        Tag::Compound(c) => c.get("raw").and_then(Tag::as_str).map(str::to_owned),
        _ => None,
    }
}

// A text component in one form, so a bare string equals a text object.
fn text_norm(v: &Value) -> Value {
    match v {
        Value::String(s) => serde_json::json!({ "text": s }),
        other => other.clone(),
    }
}

// The raw component of a written book page, saved bare or with raw and filtered.
fn raw_page(t: &Tag) -> Value {
    let raw = match t {
        Tag::Compound(c) if c.contains_key("raw") => c.get("raw").unwrap_or(t),
        other => other,
    };
    text_norm(&tag_to_json(raw))
}

fn items_of(tags: &[Tag]) -> Vec<&Compound> {
    tags.iter()
        .filter_map(Tag::as_compound)
        .filter(|i| !crate::slot_source::is_empty(i))
        .collect()
}

/// Whether a stack passes a component predicate, false when it lacks the component, like SingleComponentItemPredicate.
pub(crate) fn test(kind: &str, v: &Value, item: &Compound) -> bool {
    // Missing custom data reads as an empty compound, like NbtPredicate.
    if kind == "custom_data" {
        let have = component(item, kind).unwrap_or_else(|| Tag::Compound(Compound::new()));
        return nbt_matches(&custom_data(&json_to_nbt(v)), Some(&custom_data(&have)));
    }
    let Some(c) = component(item, kind) else {
        return false;
    };
    let o = c.as_compound();
    match kind {
        "damage" => {
            let damage = tag_num(&c).unwrap_or(0.0);
            let max = component(item, "max_damage")
                .as_ref()
                .and_then(tag_num)
                .unwrap_or(0.0);
            v.get("durability")
                .is_none_or(|r| in_range(r, max - damage))
                && v.get("damage").is_none_or(|r| in_range(r, damage))
        }
        "potion_contents" => {
            let (potion, effects) = potion_effects(&c);
            v.get("potions")
                .is_none_or(|s| potion.as_deref().is_some_and(|p| in_set("potion", s, p)))
                && v.get("effects")
                    .is_none_or(|p| collection(p, &effects, effect_matches))
        }
        "container" => {
            let slots: Vec<Tag> = list(Some(&c))
                .iter()
                .filter_map(|s| s.as_compound()?.get("item").cloned())
                .collect();
            let items = items_of(&slots);
            v.get("items").is_none_or(|p| {
                collection(p, &items, |t, i| crate::loot::item_predicate(t, Some(i)))
            })
        }
        "bundle_contents" => {
            let items = items_of(list(Some(&c)));
            v.get("items").is_none_or(|p| {
                collection(p, &items, |t, i| crate::loot::item_predicate(t, Some(i)))
            })
        }
        "firework_explosion" => o.is_some_and(|e| explosion(v, e)),
        "fireworks" => {
            let Some(f) = o else {
                return false;
            };
            let shots: Vec<&Compound> = list(f.get("explosions"))
                .iter()
                .filter_map(Tag::as_compound)
                .collect();
            let flight = f.get("flight_duration").and_then(tag_num).unwrap_or(0.0);
            v.get("explosions")
                .is_none_or(|p| collection(p, &shots, |t, e| explosion(t, e)))
                && v.get("flight_duration").is_none_or(|r| in_range(r, flight))
        }
        "jukebox_playable" => {
            let song = c
                .as_str()
                .or_else(|| o.and_then(|j| j.get("song")?.as_str()));
            v.get("song")
                .is_none_or(|s| song.is_some_and(|id| in_set("jukebox_song", s, id)))
        }
        "trim" => {
            let Some(t) = o else {
                return false;
            };
            let part = |key: &str, kind: &str| {
                v.get(key).is_none_or(|s| {
                    t.get(key)
                        .and_then(Tag::as_str)
                        .is_some_and(|id| in_set(kind, s, id))
                })
            };
            part("material", "trim_material") && part("pattern", "trim_pattern")
        }
        "villager/variant" => c.as_str().is_some_and(|id| in_set("villager_type", v, id)),
        "writable_book_content" => {
            let pages: Vec<String> = o
                .map(|b| list(b.get("pages")).iter().filter_map(raw_text).collect())
                .unwrap_or_default();
            v.get("pages")
                .is_none_or(|p| collection(p, &pages, |t, page| t.as_str() == Some(page.as_str())))
        }
        "written_book_content" => {
            let Some(b) = o else {
                return false;
            };
            let title = b.get("title").and_then(raw_text);
            let pages: Vec<Value> = list(b.get("pages")).iter().map(raw_page).collect();
            v.get("author").is_none_or(|a| {
                a.as_str()
                    .is_some_and(|a| b.get("author").and_then(Tag::as_str) == Some(a))
            }) && v
                .get("title")
                .is_none_or(|t| t.as_str().is_some_and(|t| title.as_deref() == Some(t)))
                && v.get("generation").is_none_or(|r| {
                    in_range(r, b.get("generation").and_then(tag_num).unwrap_or(0.0))
                })
                && flag_is(v.get("resolved"), tag_flag(b, "resolved", false))
                && v.get("pages")
                    .is_none_or(|p| collection(p, &pages, |t, page| text_norm(t) == *page))
        }
        "attribute_modifiers" => {
            let saved = match &c {
                Tag::Compound(m) => m.get("modifiers"),
                other => Some(other),
            };
            let entries: Vec<&Compound> = list(saved).iter().filter_map(Tag::as_compound).collect();
            v.get("modifiers")
                .is_none_or(|p| collection(p, &entries, |t, e| modifier(t, e)))
        }
        _ => false,
    }
}
