// Item predicate arguments with component tests, like ItemPredicateArgument.

use crate::dispatch::CommandError;
use crate::lang::text;
use crate::util::{definition_field, failed};
use magnetite_nbt::{Compound, Tag};
use serde_json::Value;

// What the part before the brackets matches.
#[derive(Debug, Clone, PartialEq)]
enum Base {
    Any,
    Item(String),
    Tag(String),
}

// One test inside the brackets.
#[derive(Debug, Clone, PartialEq)]
enum Test {
    Has(String),
    Equals(String, Tag),
    Count(Value),
    Sub(String, Value),
}

/// A parsed item predicate, every group must hold and one test of a group is enough.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemPred {
    base: Base,
    groups: Vec<Vec<(bool, Test)>>,
}

// Sub predicate kinds of the data component predicate registry.
const SUB: [&str; 15] = [
    "attribute_modifiers",
    "bundle_contents",
    "container",
    "custom_data",
    "damage",
    "enchantments",
    "firework_explosion",
    "fireworks",
    "jukebox_playable",
    "potion_contents",
    "stored_enchantments",
    "trim",
    "villager/variant",
    "writable_book_content",
    "written_book_content",
];

fn full(id: &str) -> String {
    crate::state::normalize(id)
}

fn is_component(id: &str) -> bool {
    magnetite_data::registries::DATA_COMPONENT_TYPE
        .id(id)
        .is_some()
}

// Splits at a separator outside quotes and brackets.
fn split(s: &str, sep: char) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut quote, mut start, mut esc) = (0i32, None::<char>, 0usize, false);
    for (i, ch) in s.char_indices() {
        if let Some(q) = quote {
            if esc {
                esc = false;
            } else if ch == '\u{5c}' {
                esc = true;
            } else if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            '[' | '{' | '(' => depth += 1,
            ']' | '}' | ')' => depth -= 1,
            c if c == sep && depth == 0 => {
                out.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out
}

// The value after an equals or tilde sign.
fn value(raw: &str, key: &str, id: &str) -> Result<Tag, CommandError> {
    crate::snbt::parse(raw.trim())
        .map_err(|e| crate::lang::tr(key, vec![text(id), text(&e)]).into())
}

fn test(raw: &str) -> Result<Test, CommandError> {
    let raw = raw.trim();
    let cut = raw.find(['=', '~']);
    let (id, op, rest) = match cut {
        Some(i) => (&raw[..i], &raw[i..=i], &raw[i + 1..]),
        None => (raw, "", ""),
    };
    let id = full(id.trim());
    match op {
        "~" => {
            let v = definition_field(
                &id,
                &value(rest, "arguments.item.predicate.malformed", &id)?,
            );
            if id == "minecraft:count" {
                return Ok(Test::Count(v));
            }
            let short = id.strip_prefix("minecraft:").unwrap_or(&id);
            if SUB.contains(&short) {
                return Ok(Test::Sub(short.to_owned(), v));
            }
            if is_component(&id) {
                return Ok(Test::Has(id));
            }
            Err(failed("arguments.item.predicate.unknown", text(&id)))
        }
        "=" => {
            let v = value(rest, "arguments.item.component.malformed", &id)?;
            if id == "minecraft:count" {
                return Ok(Test::Count(definition_field(&id, &v)));
            }
            if !is_component(&id) {
                return Err(failed("arguments.item.component.unknown", text(&id)));
            }
            Ok(Test::Equals(id, v))
        }
        _ => {
            if id == "minecraft:count" {
                return Ok(Test::Count(Value::Null));
            }
            if !is_component(&id) {
                return Err(failed("arguments.item.component.unknown", text(&id)));
            }
            Ok(Test::Has(id))
        }
    }
}

/// Reads an item predicate argument.
pub fn parse(raw: &str) -> Result<ItemPred, CommandError> {
    let head_end = raw.find('[').unwrap_or(raw.len());
    let head = &raw[..head_end];
    let base = if head == "*" {
        Base::Any
    } else if let Some(tag) = head.strip_prefix('#') {
        let tag = full(tag);
        if !crate::cond::tag_known("item", &tag) {
            return Err(failed("arguments.item.tag.unknown", text(&tag)));
        }
        Base::Tag(tag)
    } else {
        let id = full(head);
        if magnetite_data::registries::ITEM.id(&id).is_none() {
            return Err(failed("argument.item.id.invalid", text(&id)));
        }
        Base::Item(id)
    };
    let mut groups = Vec::new();
    if let Some(inner) = raw[head_end..]
        .strip_prefix('[')
        .and_then(|r| r.strip_suffix(']'))
        .filter(|r| !r.trim().is_empty())
    {
        for group in split(inner, ',') {
            let mut alts = Vec::new();
            for alt in split(group, '|') {
                let alt = alt.trim();
                let (neg, body) = match alt.strip_prefix('!') {
                    Some(b) => (true, b),
                    None => (false, alt),
                };
                alts.push((neg, test(body)?));
            }
            groups.push(alts);
        }
    }
    Ok(ItemPred { base, groups })
}

fn count(item: &Compound) -> i64 {
    item.get("count").and_then(Tag::as_i64).unwrap_or(1)
}

// Whether a number fits a range given as a number or a min and max object.
fn in_range(r: &Value, n: i64) -> bool {
    match r {
        Value::Number(x) => x.as_i64() == Some(n),
        Value::Object(o) => {
            o.get("min").and_then(Value::as_i64).is_none_or(|m| n >= m)
                && o.get("max").and_then(Value::as_i64).is_none_or(|m| n <= m)
        }
        _ => true,
    }
}

// One kind of component predicate, shared with the item predicates of loot tables.
fn sub(kind: &str, v: &Value, item: &Compound) -> bool {
    let preds = serde_json::json!({ "predicates": { kind: v } });
    magnetite_entity::loot::item_predicate(&preds, Some(item))
}

fn holds(t: &Test, item: &Compound) -> bool {
    match t {
        Test::Count(Value::Null) => true,
        Test::Count(r) => in_range(r, count(item)),
        Test::Has(id) => {
            let short = id.strip_prefix("minecraft:").unwrap_or(id);
            magnetite_entity::item_sub::component(item, short).is_some()
        }
        Test::Equals(id, v) => magnetite_entity::item_sub::component_is(item, id, v),
        Test::Sub(kind, v) => sub(kind, v, item),
    }
}

impl ItemPred {
    /// Whether a saved stack passes, an empty slot never does.
    pub fn test(&self, item: &Compound) -> bool {
        let id = item
            .get("id")
            .and_then(Tag::as_str)
            .unwrap_or("minecraft:air");
        if magnetite_entity::slot_source::is_empty(item) {
            return false;
        }
        let base = match &self.base {
            Base::Any => true,
            Base::Item(i) => full(id) == *i,
            Base::Tag(t) => crate::cond::in_tag("item", t, id),
        };
        base && self
            .groups
            .iter()
            .all(|g| g.iter().any(|(neg, t)| holds(t, item) != *neg))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack(snbt: &str) -> Compound {
        crate::snbt::parse_compound(snbt).unwrap()
    }

    #[test]
    fn bases_counts_and_components_match_like_vanilla() {
        let sword =
            stack("{id:\"minecraft:iron_sword\",count:1,components:{\"minecraft:damage\":5}}");
        let dirt = stack("{id:\"minecraft:dirt\",count:12}");
        let t = |p: &str, s: &Compound| parse(p).unwrap().test(s);
        assert!(t("*", &dirt));
        assert!(t("minecraft:dirt[count~{min:10}]", &dirt));
        assert!(!t("dirt[count~{max:5}]", &dirt));
        assert!(t("#minecraft:swords", &sword));
        assert!(t("*[damage=5]", &sword));
        assert!(t("*[damage~{damage:{min:3},durability:{min:200}}]", &sword));
        assert!(
            t("*[!damage|count=12]", &dirt),
            "alternatives join with a bar"
        );
        assert!(!t("*[damage]", &dirt), "dirt has no damage component");
        assert!(t("*[max_stack_size=64]", &dirt), "default components count");
        assert!(!t("*", &Compound::new()), "an empty slot never matches");
    }

    #[test]
    fn potions_containers_and_bundles_are_looked_into() {
        let t = |p: &str, s: &Compound| parse(p).unwrap().test(s);
        let potion = stack(
            "{id:\"minecraft:potion\",count:1,components:{\"minecraft:potion_contents\":{custom_effects:[{id:\"minecraft:speed\",amplifier:1b,duration:600}]}}}",
        );
        assert!(t(
            "*[potion_contents~{effects:{contains:[{speed:{amplifier:1}}]}}]",
            &potion
        ));
        assert!(!t(
            "*[potion_contents~{effects:{contains:[{speed:{amplifier:2}}]}}]",
            &potion
        ));
        assert!(
            !t(
                "*[potion_contents~{potions:\"minecraft:swiftness\"}]",
                &potion
            ),
            "custom effects alone have no potion"
        );
        let shulker = stack(
            "{id:\"minecraft:shulker_box\",count:1,components:{\"minecraft:container\":[{slot:0,item:{id:\"minecraft:diamond\",count:3}},{slot:4,item:{id:\"minecraft:dirt\",count:1}}]}}",
        );
        assert!(t(
            "*[container~{items:{contains:[{items:\"minecraft:diamond\",count:3}],size:2}}]",
            &shulker
        ));
        assert!(!t(
            "*[container~{items:{count:[{test:{items:\"minecraft:dirt\"},count:2}]}}]",
            &shulker
        ));
        let bundle = stack(
            "{id:\"minecraft:bundle\",count:1,components:{\"minecraft:bundle_contents\":[{id:\"minecraft:apple\",count:5}]}}",
        );
        assert!(t(
            "*[bundle_contents~{items:{contains:[{items:\"minecraft:apple\",count:{min:4}}]}}]",
            &bundle
        ));
        assert!(
            !t("*[bundle_contents~{}]", &shulker),
            "a missing component fails"
        );
    }

    #[test]
    fn fireworks_trims_books_and_variants_match_their_fields() {
        let t = |p: &str, s: &Compound| parse(p).unwrap().test(s);
        let rocket = stack(
            "{id:\"minecraft:firework_rocket\",count:1,components:{\"minecraft:fireworks\":{flight_duration:2b,explosions:[{shape:\"star\",has_trail:1b}]}}}",
        );
        assert!(t(
            "*[fireworks~{flight_duration:2,explosions:{contains:[{shape:\"star\",has_trail:true}]}}]",
            &rocket
        ));
        assert!(!t("*[fireworks~{flight_duration:{min:3}}]", &rocket));
        let star = stack(
            "{id:\"minecraft:firework_star\",count:1,components:{\"minecraft:firework_explosion\":{shape:\"creeper\",has_twinkle:1b}}}",
        );
        assert!(t(
            "*[firework_explosion~{shape:\"creeper\",has_twinkle:true}]",
            &star
        ));
        assert!(!t("*[firework_explosion~{has_trail:true}]", &star));
        let chest = stack(
            "{id:\"minecraft:iron_chestplate\",count:1,components:{\"minecraft:trim\":{material:\"minecraft:gold\",pattern:\"minecraft:coast\"}}}",
        );
        assert!(t("*[trim~{material:\"minecraft:gold\"}]", &chest));
        assert!(!t("*[trim~{pattern:[\"minecraft:dune\"]}]", &chest));
        let draft = stack(
            "{id:\"minecraft:writable_book\",count:1,components:{\"minecraft:writable_book_content\":{pages:[\"hi\",{raw:\"there\"}]}}}",
        );
        assert!(t(
            "*[writable_book_content~{pages:{contains:[\"there\"],size:2}}]",
            &draft
        ));
        let book = stack(
            "{id:\"minecraft:written_book\",count:1,components:{\"minecraft:written_book_content\":{title:\"T\",author:\"A\",generation:1,pages:[\"one\"]}}}",
        );
        assert!(t(
            "*[written_book_content~{author:\"A\",title:\"T\",generation:{min:1},pages:{contains:[{text:\"one\"}]}}]",
            &book
        ));
        assert!(!t("*[written_book_content~{resolved:true}]", &book));
        let egg = stack(
            "{id:\"minecraft:villager_spawn_egg\",count:1,components:{\"minecraft:villager/variant\":\"minecraft:desert\"}}",
        );
        assert!(t("*[villager/variant~\"minecraft:desert\"]", &egg));
        assert!(!t("*[villager/variant~[\"minecraft:plains\"]]", &egg));
        let sword = stack("{id:\"minecraft:diamond_sword\",count:1}");
        assert!(t(
            "*[attribute_modifiers~{modifiers:{contains:[{attribute:\"minecraft:attack_damage\",amount:{min:5.5},slot:\"mainhand\"}]}}]",
            &sword
        ));
        assert!(t(
            "*[jukebox_playable~{song:\"minecraft:cat\"}]",
            &stack("{id:\"minecraft:music_disc_cat\",count:1}")
        ));
    }

    #[test]
    fn bytes_read_as_numbers_and_keep_their_type_in_custom_data() {
        let t = |p: &str, s: &Compound| parse(p).unwrap().test(s);
        let rocket = stack(
            "{id:\"minecraft:firework_rocket\",count:4,components:{\"minecraft:fireworks\":{flight_duration:2b}}}",
        );
        assert!(t("*[fireworks~{flight_duration:2b}]", &rocket));
        assert!(t("*[fireworks~{flight_duration:{min:2b,max:3b}}]", &rocket));
        assert!(!t("*[fireworks~{flight_duration:1b}]", &rocket));
        assert!(
            t("*[fireworks={flight_duration:2}]", &rocket),
            "the codec reads an int the same"
        );
        assert!(t("*[count=4b]", &rocket));
        let coal = stack(
            "{id:\"minecraft:coal\",count:1,components:{\"minecraft:custom_data\":{a:1b,b:3}}}",
        );
        assert!(t("*[custom_data~{a:1b}]", &coal));
        assert!(
            !t("*[custom_data~{a:1}]", &coal),
            "custom data keeps its types"
        );
        assert!(t("*[custom_data={a:1b,b:3}]", &coal));
        assert!(!t("*[custom_data={a:1b}]", &coal));
        assert!(t("*[custom_data~{}]", &rocket), "no custom data is empty");
        assert!(t("*[!custom_data]", &rocket));
    }

    #[test]
    fn unknown_names_fail_to_parse() {
        assert!(parse("minecraft:nope").is_err());
        assert!(parse("#minecraft:nope").is_err());
        assert!(parse("*[nope=1]").is_err());
        assert!(parse("*[nope~{}]").is_err());
    }
}
