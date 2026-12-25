use super::*;
use serde_json::json;
use std::collections::HashMap;

// Six slots of entity one and a registry of named sources.
#[derive(Default)]
struct Store {
    slots: HashMap<(SlotOwner, i32), Compound>,
    named: HashMap<String, Value>,
    opened: Vec<SlotOwner>,
}

const ME: SlotOwner = SlotOwner::Entity(1);

impl Store {
    fn new() -> Self {
        let mut s = Store::default();
        for i in 0..6 {
            s.slots.insert((ME, i), Compound::new());
        }
        s
    }

    fn put(&mut self, slot: i32, item: Compound) {
        self.slots.insert((ME, slot), item);
    }

    fn at(&self, slot: i32) -> &Compound {
        &self.slots[&(ME, slot)]
    }
}

impl SlotStore for Store {
    fn get(&self, owner: SlotOwner, slot: i32) -> Option<Compound> {
        self.slots.get(&(owner, slot)).cloned()
    }

    fn set(&mut self, owner: SlotOwner, slot: i32, item: &Compound) -> bool {
        match self.slots.get_mut(&(owner, slot)) {
            Some(s) => {
                *s = item.clone();
                true
            }
            None => false,
        }
    }

    fn owner(&self, source: &str) -> Option<SlotOwner> {
        (source == "container").then_some(ME)
    }

    fn named(&self, id: &str) -> Option<Value> {
        self.named.get(id).cloned()
    }

    fn open(&mut self, owner: SlotOwner) {
        if !self.opened.contains(&owner) {
            self.opened.push(owner);
        }
    }
}

fn item(id: &str, count: i32) -> Compound {
    let mut c = Compound::new();
    c.insert("id".into(), Tag::String(format!("minecraft:{id}")));
    c.insert("count".into(), Tag::Int(count));
    c
}

fn id(c: &Compound) -> &str {
    c.get("id").and_then(Tag::as_str).unwrap_or("minecraft:air")
}

fn source(v: Value) -> SlotSource {
    SlotSource::parse(&v).expect("slot source")
}

fn range(slots: &str) -> Value {
    json!({"type": "slot_range", "slots": slots})
}

#[test]
fn slot_ranges_number_like_vanilla() {
    assert_eq!(slot_range("container.5"), Some(vec![5]));
    assert_eq!(slot_range("container.05"), None);
    assert_eq!(slot_range("container.54"), None);
    assert_eq!(slot_range("hotbar.*"), Some((0..9).collect()));
    assert_eq!(slot_range("inventory.0"), Some(vec![9]));
    assert_eq!(slot_range("enderchest.26"), Some(vec![226]));
    assert_eq!(slot_range("horse.chest"), Some(vec![499]));
    assert_eq!(slot_range("player.crafting.3"), Some(vec![503]));
    assert_eq!(slot_range("armor.*"), Some(vec![103, 102, 101, 100, 105]));
    let names = slot_range_names();
    assert_eq!(names.len(), 165);
    assert!(
        names.iter().all(|n| slot_range(n).is_some()),
        "every listed name reads"
    );
}

#[test]
fn definitions_decode_and_reject_bad_ones() {
    let list = source(json!([range("container.0"), "test:other"]));
    assert!(matches!(&list, SlotSource::Group(t) if t.len() == 2));
    let bad = SlotSource::parse(
        &json!({"type": "limit_slots", "limit": 0, "slot_source": range("contents")}),
    );
    assert!(bad.is_err());
    let bad = SlotSource::parse(
        &json!({"type": "contents", "component": "minecraft:damage", "slot_source": range("contents")}),
    );
    assert_eq!(bad, Err("No items in component".into()));
    let mut params = Vec::new();
    source(json!({"type": "slot_range", "source": "attacker", "slots": "weapon"}))
        .params(&|_| None, &mut params);
    assert_eq!(params, vec!["attacker".to_owned()]);
}

#[test]
fn replace_fill_and_override_hand_out_items_like_item_providers() {
    let mut store = Store::new();
    let all = source(range("container.*"));
    let coll = all.provide(&store);
    assert_eq!(coll.size(&store), 6, "only slots the owner has");
    let mut sel = Sel::default();
    let n = coll.replace(
        &mut store,
        &mut Provider::of(vec![item("stone", 1), item("dirt", 2)]),
        &mut sel,
    );
    assert_eq!((n, sel.selected), (2, 2));
    assert_eq!(id(store.at(1)), "minecraft:dirt");
    let n = coll.replace(
        &mut store,
        &mut Provider::cycle(vec![item("apple", 1)]),
        &mut Sel::default(),
    );
    assert_eq!(n, 6);
    let n = coll.replace(
        &mut store,
        &mut Provider::or_empty(vec![item("stone", 1)]),
        &mut Sel::default(),
    );
    assert_eq!(n, 6);
    assert_eq!(id(store.at(0)), "minecraft:stone");
    assert!(is_empty(store.at(5)));
}

#[test]
fn filters_and_limits_select_slots_in_order() {
    let mut store = Store::new();
    for i in [1, 3, 4] {
        store.put(i, item("stone", 1));
    }
    let src = source(json!({
        "type": "limit_slots",
        "limit": 2,
        "slot_source": {"type": "filtered", "item_filter": {"items": "minecraft:stone"}, "slot_source": range("container.*")}
    }));
    let coll = src.provide(&store);
    assert_eq!(coll.copies(&store).len(), 2);
    let mut sel = Sel::default();
    let n = coll.replace(
        &mut store,
        &mut Provider::cycle(vec![item("dirt", 1)]),
        &mut sel,
    );
    assert_eq!((n, sel.selected), (2, 2));
    assert_eq!(id(store.at(1)), "minecraft:dirt");
    assert_eq!(id(store.at(3)), "minecraft:dirt");
    assert_eq!(id(store.at(4)), "minecraft:stone");
}

#[test]
fn named_sources_come_from_the_registry() {
    let mut store = Store::new();
    store.named.insert("test:two".into(), range("container.2"));
    store.put(2, item("stone", 7));
    let src = source(json!({"type": "group", "terms": ["test:two", "test:missing"]}));
    let copies = src.provide(&store).copies(&store);
    assert_eq!(copies.len(), 1);
    assert_eq!(count(&copies[0]), 7);
}

#[test]
fn bundles_fill_by_weight_and_merge_equal_stacks() {
    let mut store = Store::new();
    store.put(0, item("bundle", 1));
    let inside = source(
        json!({"type": "contents", "component": "bundle_contents", "slot_source": range("container.0")}),
    );
    let coll = inside.provide(&store);
    let n = coll.replace(
        &mut store,
        &mut Provider::cycle(vec![item("stone", 16)]),
        &mut Sel::default(),
    );
    assert_eq!(n, 4);
    let copies = inside.provide(&store).copies(&store);
    assert_eq!(copies.len(), 1, "equal stacks merge");
    assert_eq!(count(&copies[0]), 64);
    let n = coll.replace(
        &mut store,
        &mut Provider::of(vec![item("shulker_box", 1)]),
        &mut Sel::default(),
    );
    assert_eq!(n, 0, "a full bundle takes nothing");
    store.put(0, item("bundle", 1));
    let n = coll.replace(
        &mut store,
        &mut Provider::of(vec![item("shulker_box", 1)]),
        &mut Sel::default(),
    );
    assert_eq!(n, 0, "shulker boxes stay out");
    let n = coll.replace(
        &mut store,
        &mut Provider::of(vec![item("ender_pearl", 8), item("ender_pearl", 9)]),
        &mut Sel::default(),
    );
    assert_eq!(n, 1, "the second stack would pass the weight");
}

#[test]
fn containers_grow_and_modify_reaches_their_items() {
    let mut store = Store::new();
    store.put(3, item("shulker_box", 1));
    let inside = source(
        json!({"type": "contents", "component": "container", "slot_source": range("container.3")}),
    );
    let coll = inside.provide(&store);
    let n = coll.replace(
        &mut store,
        &mut Provider::of(vec![item("stone", 1), Compound::new(), item("dirt", 5)]),
        &mut Sel::default(),
    );
    assert_eq!(n, 3);
    let mut seen = Vec::new();
    inside
        .provide(&store)
        .modify(&mut store, &mut Sel::default(), &mut |s| {
            let mut it = s.get();
            seen.push(id(&it).to_owned());
            if !is_empty(&it) {
                it.insert("count".into(), Tag::Int(2));
            }
            s.set(it);
        });
    assert_eq!(seen, ["minecraft:stone", "minecraft:air", "minecraft:dirt"]);
    let copies = inside.provide(&store).copies(&store);
    let counts: Vec<i64> = copies
        .iter()
        .map(|c| if is_empty(c) { 0 } else { count(c) })
        .collect();
    assert_eq!(counts, [2, 0, 2]);
}

#[test]
fn owners_open_only_when_an_item_is_read() {
    const BOX: SlotOwner = SlotOwner::Block([0, 64, 0]);
    let plain = || {
        Coll::Concat(vec![
            Coll::Slots(vec![(ME, 0)]),
            Coll::Slots(vec![(BOX, 0)]),
        ])
    };
    let limit = |n| Coll::Limited(Box::new(plain()), n);
    let filter = |c| Coll::Filtered(Box::new(c), json!({}));
    let opened = |c: &Coll, count| {
        let mut store = Store::new();
        c.open(&mut store, count);
        store.opened
    };
    // A copy reads every slot up to the limit.
    assert_eq!(opened(&plain(), false), [ME, BOX]);
    assert_eq!(opened(&plain(), true), []);
    assert_eq!(opened(&limit(1), false), [ME]);
    assert_eq!(opened(&limit(2), false), [ME, BOX]);
    assert_eq!(opened(&limit(2), true), []);
    assert_eq!(opened(&filter(limit(1)), true), [ME]);
    assert_eq!(opened(&filter(plain()), true), [ME, BOX]);
    // A replace opens the owners it reaches before its items run out.
    let mut store = Store::new();
    store.slots.insert((BOX, 0), Compound::new());
    let mut one = Provider::of(vec![item("stone", 1)]);
    plain().replace(&mut store, &mut one, &mut Sel::default());
    assert_eq!(store.opened, [ME]);
    plain().modify(&mut store, &mut Sel::default(), &mut |_| {});
    assert_eq!(store.opened, [ME, BOX]);
}

#[test]
fn a_source_skips_the_sources_that_are_already_open() {
    let mut store = Store::new();
    let own = json!([range("container.0"), "test:own", "test:other", "test:other"]);
    store.named.insert("test:own".into(), own);
    let other = json!([range("container.1"), "test:own", "test:other"]);
    store.named.insert("test:other".into(), other);
    let all = SlotSource::Named("test:own".into());
    assert_eq!(all.provide(&store).size(&store), 3);
    let mut params = Vec::new();
    all.params(&|id| store.named.get(id).cloned(), &mut params);
    assert_eq!(params, vec!["container".to_owned()]);
}
