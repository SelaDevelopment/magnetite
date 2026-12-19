// Item predicate arguments with component tests.

use crate::dispatch::CommandError;
use crate::item_cmd::is_component;
use crate::reader::{ReadResult, Reader, ident_char};
use crate::util::definition_field;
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

/// A parsed item predicate.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemPred {
    base: Base,
    groups: Vec<Vec<(bool, Test)>>,
}

// Sub predicate kinds of the data component predicate registry.
pub(crate) const SUB: [&str; 15] = [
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

/// What could stand at a place of an item predicate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Offer {
    Items,
    Tags,
    Sign(&'static str),
    Tests,
    Components,
}

/// What could stand at the furthest place that was reached.
#[derive(Debug, Default)]
pub(crate) struct Offers {
    /// Byte offset of the place.
    pub at: usize,
    /// What fits there.
    pub list: Vec<Offer>,
}

impl Offers {
    fn reach(&mut self, at: usize) {
        if at > self.at {
            self.at = at;
            self.list.clear();
        }
    }

    fn offer(&mut self, at: usize, what: &[Offer]) {
        self.reach(at);
        if at == self.at {
            self.list.extend_from_slice(what);
        }
    }

    // Takes a sign or notes that it could stand here.
    fn sign(&mut self, r: &mut Reader, sign: &'static str) -> bool {
        r.skip_ws();
        let found = r.eat(sign.chars().next().unwrap_or_default());
        if !found {
            self.offer(r.pos, &[Offer::Sign(sign)]);
        }
        found
    }
}

fn full(id: &str) -> String {
    crate::state::normalize(id)
}

// Reads one test with the value behind its sign.
fn test(r: &mut Reader, offers: &mut Offers) -> ReadResult<Test> {
    r.skip_ws();
    offers.offer(r.pos, &[Offer::Tests, Offer::Components]);
    let id = named(r)?;
    let short = id.strip_prefix("minecraft:").unwrap_or(&id);
    let counts = id == "minecraft:count";
    let component = counts || is_component(&id);
    let end = r.pos;
    if (component || SUB.contains(&short)) && offers.sign(r, "~") {
        r.skip_ws();
        offers.reach(r.pos);
        let v = definition_field(&id, &crate::snbt_grammar::read(r)?);
        return Ok(if counts {
            Test::Count(v)
        } else if SUB.contains(&short) {
            Test::Sub(short.to_owned(), v)
        } else {
            Test::Has(id)
        });
    }
    if !component {
        r.pos = end;
        return Err(r.error_with("arguments.item.component.unknown", &id));
    }
    if !offers.sign(r, "=") {
        r.pos = end;
        return Ok(if counts {
            Test::Count(Value::Null)
        } else {
            Test::Has(id)
        });
    }
    r.skip_ws();
    offers.reach(r.pos);
    let v = crate::snbt_grammar::read(r)?;
    Ok(if counts {
        Test::Count(definition_field(&id, &v))
    } else {
        Test::Equals(id, v)
    })
}

// Reads an id that can't be empty.
fn named(r: &mut Reader) -> ReadResult<String> {
    if !r.peek().is_some_and(ident_char) {
        return Err(r.error("argument.id.invalid"));
    }
    r.identifier()
}

/// Reads an item predicate and leaves the cursor behind it.
pub fn read(r: &mut Reader) -> ReadResult<ItemPred> {
    read_steps(r, &mut Offers::default())
}

/// Reads an item predicate and notes what could stand where reading stopped.
pub(crate) fn read_steps(r: &mut Reader, offers: &mut Offers) -> ReadResult<ItemPred> {
    r.skip_ws();
    let base = if r.eat('*') {
        Base::Any
    } else if r.eat('#') {
        r.skip_ws();
        offers.offer(r.pos, &[Offer::Tags]);
        let tag = named(r)?;
        if !crate::cond::tag_known("item", &tag) {
            return Err(r.error_with("arguments.item.tag.unknown", &tag));
        }
        Base::Tag(tag)
    } else {
        let start = [Offer::Items, Offer::Sign("#"), Offer::Sign("*")];
        offers.offer(r.pos, &start);
        let id = named(r)?;
        if magnetite_data::registries::ITEM.id(&id).is_none() {
            return Err(r.error_with("argument.item.id.invalid", &id));
        }
        Base::Item(id)
    };
    let mut groups = Vec::new();
    let end = r.pos;
    if !offers.sign(r, "[") {
        r.pos = end;
        return Ok(ItemPred { base, groups });
    }
    r.skip_ws();
    if r.peek() != Some(']') {
        offers.offer(r.pos, &[Offer::Sign("]")]);
        loop {
            groups.push(alternatives(r, offers)?);
            if !offers.sign(r, ",") {
                break;
            }
        }
    }
    if !offers.sign(r, "]") {
        return Err(r.error_with("argument.literal.incorrect", "]"));
    }
    offers.reach(r.pos);
    Ok(ItemPred { base, groups })
}

// Reads tests of which one has to hold.
fn alternatives(r: &mut Reader, offers: &mut Offers) -> ReadResult<Vec<(bool, Test)>> {
    let mut out = Vec::new();
    loop {
        let not = offers.sign(r, "!");
        out.push((not, test(r, offers)?));
        if !offers.sign(r, "|") {
            return Ok(out);
        }
    }
}

/// Reads an item predicate argument.
pub fn parse(raw: &str) -> Result<ItemPred, CommandError> {
    let mut r = Reader::new(raw, 0);
    let found = read(&mut r)?;
    if r.can_read() {
        return Err(r.error("command.expected.separator").into());
    }
    Ok(found)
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

// One kind of component predicate.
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
    /// Whether a saved stack passes.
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
