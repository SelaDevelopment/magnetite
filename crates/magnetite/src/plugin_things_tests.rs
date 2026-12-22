// In process checks of the thing state and thing items host calls.

use super::{CART_BLOCK, CART_FUEL, CLOUD_RADIUS, NEVER, NO_AGE, Prop};
use crate::game::test_server::TestServer;
use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_entity::{Body, Ext, Missile, Pickup, ThingKind, Vec3};
use magnetite_jvm::Host as _;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_protocol::types::{ItemStack, MetaValue, VarInt};
use magnetite_world::ChunkPos;

// A server with the chunks around the origin loaded.
fn server(name: &str) -> TestServer {
    let mut s = TestServer::new(name);
    for x in -2..=2 {
        for z in -2..=2 {
            s.game.ensure_chunk(ChunkPos::new(x, z));
        }
    }
    s
}

// Runs plugin code in the main window.
fn main_window<R>(s: &TestServer, f: impl FnOnce() -> R) -> R {
    crate::world_access::open(&s.game.chunks);
    crate::world_access::bind(&s.game);
    let r = f();
    crate::world_access::unbind();
    r
}

// One thing state call.
fn call(s: &TestServer, id: i32, key: &str, write: bool, v: Prop) -> Result<Prop, i32> {
    let mut w = WireWriter::new();
    w.int(id).str(key).int(i32::from(write));
    v.write(&mut w);
    let bytes = w.finish();
    let mut out = WireWriter::new();
    s.game
        .host
        .thing_state(&mut WireReader::new(&bytes), &mut out)?;
    let out = out.finish();
    Prop::read(&mut WireReader::new(&out)).ok_or(-9)
}

fn get(s: &TestServer, id: i32, key: &str) -> Result<Prop, i32> {
    main_window(s, || call(s, id, key, false, Prop::None))
}

fn get_with(s: &TestServer, id: i32, key: &str, arg: Prop) -> Result<Prop, i32> {
    main_window(s, || call(s, id, key, false, arg))
}

fn set(s: &TestServer, id: i32, key: &str, v: Prop) -> Result<Prop, i32> {
    main_window(s, || call(s, id, key, true, v))
}

fn long(p: Result<Prop, i32>) -> i64 {
    p.expect("answer").long().expect("a number")
}

fn double(p: Result<Prop, i32>) -> f64 {
    p.expect("answer").double().expect("a number")
}

fn text(p: Result<Prop, i32>) -> String {
    p.expect("answer").text().expect("a text").to_owned()
}

fn named(name: &str, count: i32) -> ItemStack {
    let id = magnetite_data::registries::ITEM.id(name).expect("item") as i32;
    ItemStack::new(id, count)
}

fn state(name: &str) -> i64 {
    i64::from(magnetite_data::blocks::default_state(name).expect("block"))
}

fn summon(s: &mut TestServer, kind: &str, at: [f64; 3]) -> i32 {
    s.game
        .summon(kind, at)
        .unwrap_or_else(|| panic!("summon {kind}"))
}

// The slots of a container entity through op 130.
fn slots(s: &TestServer, id: i32) -> Result<Vec<ItemStack>, i32> {
    let mut w = WireWriter::new();
    w.int(id).int(0);
    let bytes = w.finish();
    let mut out = WireWriter::new();
    main_window(s, || {
        s.game
            .host
            .thing_items(&mut WireReader::new(&bytes), &mut out)
    })?;
    let out = out.finish();
    let mut r = WireReader::new(&out);
    let n = r.int().ok_or(-9)?;
    (0..n)
        .map(|_| r.bytes().map(crate::plugin_events::parse_item).ok_or(-9))
        .collect()
}

fn put_slot(s: &TestServer, id: i32, slot: i32, stack: &ItemStack) -> Result<(), i32> {
    let mut w = WireWriter::new();
    w.int(id).int(1).int(slot);
    crate::plugin_events::item(&mut w, stack);
    let bytes = w.finish();
    let mut out = WireWriter::new();
    main_window(s, || {
        s.game
            .host
            .thing_items(&mut WireReader::new(&bytes), &mut out)
    })
}

fn arrow_kind(s: &TestServer, id: i32) -> ThingKind {
    s.game
        .ent(id)
        .and_then(|e| e.thing())
        .map(|t| t.kind.clone())
        .expect("arrow")
}

#[test]
fn arrows_answer_and_keep_plugin_state() {
    let mut s = server("things-arrow");
    let arrow = summon(&mut s, "minecraft:arrow", [0.5, 70.0, 0.5]);
    let cow = summon(&mut s, "minecraft:cow", [3.5, 70.0, 0.5]);
    assert_eq!(double(get(&s, arrow, "damage")), 2.0);
    assert_eq!(
        long(get(&s, arrow, "pickup")),
        0,
        "an arrow with no owner stays, like vanilla"
    );
    set(&s, arrow, "damage", Prop::Double(4.5)).expect("damage");
    // The pierce level stays in a byte.
    set(&s, arrow, "pierce", Prop::Long(300)).expect("pierce");
    set(&s, arrow, "crit", Prop::Long(1)).expect("crit");
    set(&s, arrow, "pickup", Prop::Long(2)).expect("pickup");
    assert_eq!(double(get(&s, arrow, "damage")), 4.5);
    assert_eq!(long(get(&s, arrow, "pierce")), 127);
    assert_eq!(long(get(&s, arrow, "crit")), 1);
    match arrow_kind(&s, arrow) {
        ThingKind::Arrow {
            base_damage,
            pierce,
            crit,
            pickup,
            ..
        } => {
            assert_eq!((base_damage, pierce, crit), (4.5, 127, true));
            assert_eq!(pickup, Pickup::CreativeOnly);
        }
        other => panic!("not an arrow {other:?}"),
    }
    let e = s.game.ent(arrow).expect("arrow");
    assert_eq!(
        e.meta
            .get(magnetite_data::entity_data::abstract_arrow::ID_FLAGS.index),
        Some(&MetaValue::Byte(1)),
        "the critical flag shows to clients"
    );
    // Tipped arrows keep the potion and effects in the item they give back.
    set(
        &s,
        arrow,
        "arrow_effects",
        Prop::Text("minecraft:speed,1,100,1,1,1".into()),
    )
    .expect("effects");
    set(
        &s,
        arrow,
        "arrow_potion",
        Prop::Text("minecraft:swiftness".into()),
    )
    .expect("potion");
    assert_eq!(
        text(get(&s, arrow, "arrow_effects")),
        "minecraft:speed,1,100,1,1,1"
    );
    assert_eq!(text(get(&s, arrow, "arrow_potion")), "minecraft:swiftness");
    assert_ne!(
        long(get(&s, arrow, "arrow_color")),
        -1,
        "a potion colors the arrow"
    );
    assert_eq!(
        set(
            &s,
            arrow,
            "arrow_potion",
            Prop::Text("minecraft:nope".into())
        )
        .err(),
        Some(-1),
        "an unknown potion is refused"
    );
    // An unowned arrow may hit the cow.
    assert_eq!(
        long(get_with(&s, arrow, "can_hit", Prop::Long(i64::from(cow)))),
        1
    );
    assert_eq!(long(get_with(&s, arrow, "can_hit", Prop::Long(-5))), 0);
    set(&s, arrow, "owner", Prop::Long(i64::from(cow))).expect("owner");
    assert_eq!(long(get(&s, arrow, "owner_id")), i64::from(cow));
    let cow_uuid = s.game.ent(cow).expect("cow").uuid.to_string();
    assert_eq!(text(get(&s, arrow, "owner_uuid")), cow_uuid);
}

#[test]
fn writes_outside_the_main_window_wait_for_it() {
    let mut s = server("things-queue");
    let arrow = summon(&mut s, "minecraft:arrow", [0.5, 70.0, 0.5]);
    // Plugin threads read nothing and their writes queue for the main window.
    assert_eq!(call(&s, arrow, "damage", false, Prop::None).err(), Some(-2));
    let answer = call(&s, arrow, "damage", true, Prop::Double(7.0)).expect("queued");
    assert!(matches!(answer, Prop::None));
    assert_eq!(double(get(&s, arrow, "damage")), 2.0, "nothing landed yet");
    s.game.apply_host_ops();
    assert_eq!(double(get(&s, arrow, "damage")), 7.0);
}

// Spawns an entity through the plugin spawn call.
fn plugin_spawn(s: &TestServer, kind: &str, at: [f64; 3]) -> i32 {
    let mut w = WireWriter::new();
    w.str(kind);
    for v in at {
        w.double(v);
    }
    let bytes = w.finish();
    let mut out = WireWriter::new();
    s.game
        .host
        .mob_spawn(0, &mut WireReader::new(&bytes), &mut out)
        .expect("spawn");
    let out = out.finish();
    WireReader::new(&out).int().expect("id")
}

#[test]
fn a_thing_spawned_this_tick_takes_writes_at_once() {
    let mut s = server("things-spawned");
    let id = plugin_spawn(&s, "minecraft:arrow", [0.5, 70.0, 0.5]);
    let cart = plugin_spawn(&s, "minecraft:chest_minecart", [2.5, 70.0, 0.5]);
    assert_eq!(slots(&s, cart).expect("slots").len(), 27);
    put_slot(&s, cart, 3, &named("diamond", 4)).expect("slot");
    assert_eq!(slots(&s, cart).expect("slots")[3].count, 4);
    // Writes that need the world also reach a frame in the queue.
    let frame = plugin_spawn(&s, "minecraft:item_frame", [4.5, 70.5, 0.5]);
    set(
        &s,
        frame,
        "frame_item_sound",
        Prop::Item(named("compass", 1)),
    )
    .expect("item");
    assert_eq!(long(set(&s, frame, "facing", Prop::Text("2,1".into()))), 1);
    assert_eq!(long(get(&s, frame, "facing")), 2);
    assert!(
        s.game.ent(id).is_none(),
        "the arrow still waits in the queue"
    );
    set(&s, id, "damage", Prop::Double(9.0)).expect("damage");
    assert_eq!(double(get(&s, id, "damage")), 9.0);
    s.game.apply_host_ops();
    match arrow_kind(&s, id) {
        ThingKind::Arrow { base_damage, .. } => assert_eq!(base_damage, 9.0),
        other => panic!("not an arrow {other:?}"),
    }
    match s.game.ent(cart).and_then(|e| e.ext()) {
        Some(Ext::Cart(c)) => assert_eq!(c.items[3].count, 4),
        other => panic!("not a cart {other:?}"),
    }
    match s.game.ent(frame).and_then(|e| e.ext()) {
        Some(Ext::Frame(f)) => assert_eq!((f.item.item, f.dir), (named("compass", 1).item, 2)),
        other => panic!("not a frame {other:?}"),
    }
}

#[test]
fn items_orbs_and_falling_blocks_keep_plugin_state() {
    let mut s = server("things-items");
    let id = s.game.entities.reserve_id();
    let drop = magnetite_entity::new_item(
        id,
        Vec3::new(0.5, 70.0, 0.5),
        named("diamond", 5),
        Some(Vec3::ZERO),
        10,
        magnetite_entity::entity_rng(),
    );
    let item = s.game.add_entity(magnetite_entity::spawned(drop));
    let stack = get(&s, item, "stack").expect("stack").item().expect("item");
    assert_eq!((stack.item, stack.count), (named("diamond", 1).item, 5));
    assert_eq!(long(get(&s, item, "pickup_delay")), 10);
    set(&s, item, "pickup_delay", Prop::Long(40_000)).expect("delay");
    set(&s, item, "will_age", Prop::Long(0)).expect("age");
    set(&s, item, "stack", Prop::Item(named("emerald", 3))).expect("stack");
    let owner = uuid::Uuid::from_u128(7).to_string();
    set(&s, item, "item_owner", Prop::Text(owner.clone())).expect("owner");
    let data = s.game.ent(item).and_then(|e| e.item()).expect("item");
    assert_eq!(data.pickup_delay, NEVER);
    assert_eq!(data.age, NO_AGE);
    assert_eq!(data.stack.item, named("emerald", 1).item);
    assert_eq!(long(get(&s, item, "unlimited")), 1);
    assert_eq!(text(get(&s, item, "item_owner")), owner);
    assert_eq!(
        set(&s, item, "item_owner", Prop::Text("not a uuid".into())).err(),
        Some(-1)
    );
    // An item hurt down to nothing goes away.
    set(&s, item, "item_health", Prop::Long(0)).expect("health");
    assert!(s.game.ent(item).is_none_or(|e| e.removed));

    let orb = summon(&mut s, "minecraft:experience_orb", [2.5, 70.0, 0.5]);
    set(&s, orb, "xp", Prop::Long(7)).expect("xp");
    set(&s, orb, "count", Prop::Long(0)).expect("count");
    assert_eq!(long(get(&s, orb, "xp")), 7);
    assert_eq!(long(get(&s, orb, "count")), 1, "an orb counts at least one");
    let e = s.game.ent(orb).expect("orb");
    assert_eq!(
        e.meta
            .get(magnetite_data::entity_data::experience_orb::DATA_VALUE.index),
        Some(&MetaValue::Int(7))
    );

    let falling = summon(&mut s, "minecraft:falling_block", [4.5, 70.0, 0.5]);
    set(&s, falling, "block_state", Prop::Long(state("stone"))).expect("state");
    assert_eq!(long(get(&s, falling, "block_state")), state("stone"));
    assert_eq!(
        set(&s, falling, "block_state", Prop::Long(i64::from(u32::MAX))).err(),
        Some(-1),
        "an unknown state is refused"
    );
    set(&s, falling, "damage_per_block", Prop::Double(2.0)).expect("damage");
    set(&s, falling, "drop_item", Prop::Long(0)).expect("drop");
    let Some(Body::Falling(f)) = s.game.ent(falling).map(|e| &e.body) else {
        panic!("not a falling block");
    };
    assert!(
        f.hurt_entities,
        "damage makes it hurt, like setHurtEntities"
    );
    assert!(!f.drop_item);
    assert_eq!(f.damage_per_distance, 2.0);
}

#[test]
fn vehicles_keep_their_rules_and_slots() {
    let mut s = server("things-vehicles");
    let cart = summon(&mut s, "minecraft:chest_minecart", [0.5, 70.0, 0.5]);
    let all = slots(&s, cart).expect("slots");
    assert_eq!(all.len(), 27);
    assert!(all.iter().all(ItemStack::is_empty));
    put_slot(&s, cart, 4, &named("diamond", 2)).expect("slot");
    assert_eq!(put_slot(&s, cart, 99, &named("diamond", 1)), Err(-1));
    let all = slots(&s, cart).expect("slots");
    assert_eq!((all[4].item, all[4].count), (named("diamond", 1).item, 2));
    set(&s, cart, "max_speed", Prop::Double(-1.0)).expect("speed");
    assert_eq!(double(get(&s, cart, "max_speed")), 0.0);
    set(&s, cart, "derailed", Prop::Text("0.25,0.5,0.25".into())).expect("derailed");
    assert_eq!(text(get(&s, cart, "derailed")), "0.25,0.5,0.25");
    assert_eq!(long(get(&s, cart, "display_custom")), 0);
    set(&s, cart, "display_block", Prop::Long(state("stone"))).expect("block");
    assert_eq!(long(get(&s, cart, "display_block")), state("stone"));
    assert_eq!(long(get(&s, cart, "display_custom")), 1);
    let e = s.game.ent(cart).expect("cart");
    assert_eq!(
        e.meta.get(CART_BLOCK),
        Some(&MetaValue::OptionalBlockState(state("stone") as i32))
    );
    // Loot tables of a container cart live with its saved fields.
    set(
        &s,
        cart,
        "loot_table",
        Prop::Text("minecraft:chests/abandoned_mineshaft".into()),
    )
    .expect("loot");
    set(&s, cart, "loot_seed", Prop::Long(42)).expect("seed");
    assert_eq!(
        text(get(&s, cart, "loot_table")),
        "minecraft:chests/abandoned_mineshaft"
    );
    assert_eq!(long(get(&s, cart, "loot_seed")), 42);

    let furnace = summon(&mut s, "minecraft:furnace_minecart", [2.5, 70.0, 0.5]);
    set(&s, furnace, "fuel", Prop::Long(-5)).expect("fuel");
    assert_eq!(long(get(&s, furnace, "fuel")), 0);
    set(&s, furnace, "fuel", Prop::Long(200)).expect("fuel");
    let e = s.game.ent(furnace).expect("furnace");
    assert_eq!(e.meta.get(CART_FUEL), Some(&MetaValue::Boolean(true)));
    assert_eq!(
        get(&s, cart, "fuel").err(),
        Some(-1),
        "only furnace carts burn"
    );
    let tnt = summon(&mut s, "minecraft:tnt_minecart", [4.5, 70.0, 0.5]);
    assert_eq!(long(get(&s, tnt, "cart_fuse")), -1);
    set(&s, tnt, "cart_power", Prop::Double(500.0)).expect("power");
    assert_eq!(double(get(&s, tnt, "cart_power")), 128.0);

    let boat = summon(&mut s, "minecraft:oak_chest_boat", [0.5, 70.0, 4.5]);
    assert_eq!(slots(&s, boat).expect("slots").len(), 27);
    put_slot(&s, boat, 0, &named("stick", 9)).expect("slot");
    set(&s, boat, "boat_max_speed", Prop::Double(0.8)).expect("speed");
    set(&s, boat, "vehicle_damage", Prop::Double(12.0)).expect("damage");
    let e = s.game.ent(boat).expect("boat");
    let Some(Ext::Boat(b)) = e.ext() else {
        panic!("not a boat");
    };
    assert_eq!(b.items[0].count, 9);
    assert_eq!(b.api.max_speed, 0.8);
    assert_eq!(b.damage, 12.0);
    let plain = summon(&mut s, "minecraft:oak_boat", [4.5, 70.0, 4.5]);
    assert_eq!(
        slots(&s, plain).err(),
        Some(-1),
        "a plain boat has no slots"
    );
}

#[test]
fn frames_displays_tnt_clouds_and_cushions_keep_plugin_state() {
    let mut s = server("things-fixtures");
    let frame = summon(&mut s, "minecraft:item_frame", [0.5, 70.0, 0.5]);
    set(&s, frame, "frame_rotation", Prop::Long(5)).expect("rotation");
    set(&s, frame, "frame_item", Prop::Item(named("compass", 1))).expect("item");
    set(&s, frame, "drop_chance", Prop::Double(2.0)).expect("chance");
    assert_eq!(long(get(&s, frame, "frame_rotation")), 5);
    assert_eq!(double(get(&s, frame, "drop_chance")), 1.0);
    let Some(Ext::Frame(f)) = s.game.ent(frame).and_then(|e| e.ext()) else {
        panic!("not a frame");
    };
    assert_eq!(f.item.item, named("compass", 1).item);

    let text_display = summon(&mut s, "minecraft:text_display", [2.5, 70.0, 0.5]);
    set(&s, text_display, "text_flags", Prop::Long(17)).expect("flags");
    set(
        &s,
        text_display,
        "text",
        Prop::Text(r#"{"text":"hi"}"#.into()),
    )
    .expect("text");
    set(&s, text_display, "teleport_duration", Prop::Long(70)).expect("duration");
    let t = "1,2,3,0,0,0,1,2,2,2,0,0,0,1";
    set(&s, text_display, "transformation", Prop::Text(t.into())).expect("transformation");
    assert_eq!(long(get(&s, text_display, "text_flags")), 17);
    assert!(text(get(&s, text_display, "text")).contains("hi"));
    assert_eq!(long(get(&s, text_display, "teleport_duration")), 59);
    assert_eq!(text(get(&s, text_display, "transformation")), t);
    let block_display = summon(&mut s, "minecraft:block_display", [4.5, 70.0, 0.5]);
    set(
        &s,
        block_display,
        "display_block",
        Prop::Long(state("stone")),
    )
    .expect("block");
    assert_eq!(
        long(get(&s, block_display, "display_block")),
        state("stone")
    );
    assert_eq!(
        get(&s, block_display, "text").err(),
        Some(-1),
        "a block shows no text"
    );

    let tnt = summon(&mut s, "minecraft:tnt", [0.5, 70.0, 2.5]);
    assert_eq!(long(get(&s, tnt, "fuse")), 80);
    set(&s, tnt, "fuse", Prop::Long(40)).expect("fuse");
    set(&s, tnt, "power", Prop::Double(6.0)).expect("power");
    assert_eq!(long(get(&s, tnt, "fuse")), 40);
    assert_eq!(double(get(&s, tnt, "power")), 6.0);
    let e = s.game.ent(tnt).expect("tnt");
    assert_eq!(
        e.meta
            .get(magnetite_data::entity_data::primed_tnt::DATA_FUSE_ID.index),
        Some(&MetaValue::Int(40))
    );

    let cloud = summon(&mut s, "minecraft:area_effect_cloud", [2.5, 70.0, 2.5]);
    set(&s, cloud, "radius", Prop::Double(5.0)).expect("radius");
    set(
        &s,
        cloud,
        "base_potion",
        Prop::Text("minecraft:swiftness".into()),
    )
    .expect("potion");
    set(
        &s,
        cloud,
        "effects",
        Prop::Text("minecraft:regeneration,0,60,0,1,1".into()),
    )
    .expect("effects");
    set(&s, cloud, "color", Prop::Long(0xff12_3456)).expect("color");
    assert_eq!(double(get(&s, cloud, "radius")), 5.0);
    assert_eq!(text(get(&s, cloud, "base_potion")), "minecraft:swiftness");
    assert_eq!(
        text(get(&s, cloud, "effects")),
        "minecraft:regeneration,0,60,0,1,1",
        "only the custom effects"
    );
    let e = s.game.ent(cloud).expect("cloud");
    assert_eq!(e.meta.get(CLOUD_RADIUS), Some(&MetaValue::Float(5.0)));
    let Some(Ext::Cloud(c)) = e.ext() else {
        panic!("not a cloud");
    };
    assert!(c.effects.len() >= 2, "the potion and the custom effect");
    assert_eq!(c.potion.as_deref(), Some("minecraft:swiftness"));
    set(
        &s,
        cloud,
        "particle",
        Prop::Text("minecraft:dust,020000000000ff000000c03f".into()),
    )
    .expect("particle");
    assert_eq!(text(get(&s, cloud, "particle")), "minecraft:dust");
    assert_eq!(
        set(&s, cloud, "particle", Prop::Text("minecraft:nope".into())).err(),
        Some(-1)
    );

    let cushion = summon(&mut s, "minecraft:cushion", [4.5, 70.0, 2.5]);
    assert_eq!(long(get(&s, cushion, "cushion_color")), 0);
    set(&s, cushion, "cushion_color", Prop::Long(5)).expect("color");
    assert_eq!(long(get(&s, cushion, "cushion_color")), 5);
    let e = s.game.ent(cushion).expect("cushion");
    assert!(matches!(
        e.ext(),
        Some(Ext::Missile(m)) if matches!(**m, Missile::Cushion(5))
    ));
    assert_eq!(
        e.meta
            .get(magnetite_data::entity_data::cushion::DATA_COLOR.index),
        Some(&MetaValue::DyeColor(5))
    );
}

#[test]
fn unknown_keys_and_entities_answer_minus_one() {
    let mut s = server("things-unknown");
    let arrow = summon(&mut s, "minecraft:arrow", [0.5, 70.0, 0.5]);
    let cow = summon(&mut s, "minecraft:cow", [2.5, 70.0, 0.5]);
    assert_eq!(get(&s, arrow, "no_such_key").err(), Some(-1));
    assert_eq!(set(&s, arrow, "no_such_key", Prop::Long(1)).err(), Some(-1));
    assert_eq!(get(&s, 987_654, "damage").err(), Some(-1));
    assert_eq!(get(&s, cow, "damage").err(), Some(-1), "a mob is no thing");
    assert_eq!(
        set(&s, arrow, "damage", Prop::Text("high".into())).err(),
        Some(-1),
        "a value of the wrong kind is refused"
    );
}

// Runs plugin code that no game code waits for.
fn plugin<R>(s: &mut TestServer, f: impl FnOnce(&crate::host::GameHost) -> R) -> R {
    let host = s.game.host.clone();
    crate::world_access::open(&s.game.chunks);
    let r = crate::world_access::plugin_code(&s.game, || f(&host));
    s.game.send_gathered();
    r
}

fn hit(h: &crate::host::GameHost, id: i32, v: Prop) -> Result<Vec<u8>, i32> {
    let mut w = WireWriter::new();
    w.int(id).str("hit").int(1);
    v.write(&mut w);
    h.call(crate::host_ops::op::THING_STATE, 0, &w.finish())
}

fn target(id: i32) -> Prop {
    Prop::Long(i64::from(id))
}

fn health(s: &TestServer, id: i32) -> f32 {
    let of = |e: &crate::game::GameEntity| e.mob().map(|m| m.health);
    s.game.ent(id).and_then(of).expect("a mob")
}

fn hits_told(id: i32) -> usize {
    let told = fake::fired().into_iter();
    let mine = told.filter(|(k, p)| *k == ids::PROJECTILE_HIT && fake::read(p).int() == Some(id));
    mine.count()
}

#[test]
fn every_projectile_a_plugin_makes_hit_hits_at_once() {
    let mut s = server("things-hits");
    // Kind, whether it hurts a cow and whether it is gone after the hit.
    let all = [
        ("arrow", true, true),
        ("spectral_arrow", true, true),
        ("trident", true, false),
        ("snowball", false, true),
        ("egg", false, true),
        ("ender_pearl", false, true),
        ("experience_bottle", false, true),
        ("splash_potion", false, true),
        ("lingering_potion", false, true),
        ("fireball", true, true),
        ("small_fireball", true, true),
        ("wither_skull", true, true),
        ("dragon_fireball", false, true),
        ("wind_charge", true, true),
        ("breeze_wind_charge", true, true),
        ("shulker_bullet", true, true),
        ("llama_spit", true, false),
        ("firework_rocket", false, true),
    ];
    let shooter = summon(&mut s, "minecraft:pig", [-20.5, 90.0, 20.5]);
    for (kind, hurts, gone) in all {
        let cow = summon(&mut s, "minecraft:cow", [20.5, 90.0, 20.5]);
        let id = summon(&mut s, &format!("minecraft:{kind}"), [0.5, 90.0, 0.5]);
        let e = s.game.entities.get_mut(id).expect("a projectile");
        e.vel = Vec3::new(1.0, 0.0, 0.0);
        e.thing_mut().expect("a projectile").owner = Some(shooter);
        fake::listen();
        fake::fired();
        plugin(&mut s, |h| hit(h, id, target(cow))).unwrap_or_else(|e| panic!("{kind} {e}"));
        assert_eq!(hits_told(id), 1, "{kind}");
        assert_eq!(health(&s, cow) < 10.0, hurts, "{kind}");
        assert_eq!(s.game.ent(id).is_none(), gone, "{kind}");
        // A cancelled hit changes nothing.
        let id = summon(&mut s, &format!("minecraft:{kind}"), [0.5, 90.0, 0.5]);
        let before = health(&s, cow);
        fake::answer(ids::PROJECTILE_HIT, vec![CANCELLED]);
        plugin(&mut s, |h| hit(h, id, target(cow))).expect("a hit");
        fake::clear_answers();
        assert_eq!(health(&s, cow), before, "{kind}");
        assert!(s.game.ent(id).is_some(), "{kind}");
        for id in [id, cow] {
            s.game.remove_entity(id, magnetite_entity::Gone::Plugin);
        }
    }
}

#[test]
fn a_bobber_hooks_what_a_plugin_makes_it_hit() {
    let mut s = server("things-hit-bobber");
    let cow = summon(&mut s, "minecraft:cow", [3.5, 90.0, 0.5]);
    let id = s.game.entities.reserve_id();
    let at = Vec3::new(0.5, 90.0, 0.5);
    let bobber = magnetite_entity::new_bobber(id, cow, at, 0.0, 0.0, 0, 0);
    s.game
        .apply_effects(vec![magnetite_entity::Effect::Spawn(Box::new(bobber))]);
    plugin(&mut s, |h| hit(h, id, target(cow))).expect("a hit");
    let bobber = s.game.ent(id).and_then(|e| e.bobber_data());
    let hooked = bobber.and_then(|b| b.hooked).map(|h| h.id);
    assert_eq!(hooked, Some(cow));
}

#[test]
fn a_hit_during_an_event_follows_it() {
    let mut s = server("things-hit-later");
    let cow = summon(&mut s, "minecraft:cow", [3.5, 90.0, 0.5]);
    let arrow = |s: &mut TestServer| {
        let id = summon(s, "minecraft:arrow", [0.5, 90.0, 0.5]);
        s.game.entities.get_mut(id).expect("an arrow").vel = Vec3::new(1.0, 0.0, 0.0);
        id
    };
    let first = arrow(&mut s);
    plugin(&mut s, |h| {
        crate::world_access::game_mut(|g| {
            hit(h, first, target(cow)).expect("a queued hit");
            assert!(g.ent(first).is_some(), "game code still works on it");
        });
        h.settle();
    });
    assert!(s.game.ent(first).is_none());
    let after = health(&s, cow);
    assert!(after < 10.0);
    // Without a main window it waits for the next one.
    let second = arrow(&mut s);
    let calf = summon(&mut s, "minecraft:cow", [3.5, 90.0, 4.5]);
    hit(&s.game.host.clone(), second, target(calf)).expect("a queued hit");
    assert!(s.game.ent(second).is_some());
    s.game.apply_host_ops();
    assert!(s.game.ent(second).is_none());
    assert!(health(&s, calf) < 10.0);
}

#[test]
fn only_projectiles_hit_and_only_entities_that_exist() {
    let mut s = server("things-hit-refused");
    let cow = summon(&mut s, "minecraft:cow", [3.5, 90.0, 0.5]);
    let boat = summon(&mut s, "minecraft:oak_boat", [0.5, 90.0, 0.5]);
    let arrow = summon(&mut s, "minecraft:arrow", [0.5, 90.0, 0.5]);
    plugin(&mut s, |h| {
        assert_eq!(hit(h, cow, target(arrow)), Err(-1));
        assert_eq!(hit(h, boat, target(cow)), Err(-1));
        assert_eq!(hit(h, arrow, target(987_654)), Err(-1));
    });
    assert!(s.game.ent(arrow).is_some());
}

#[test]
fn a_potion_breaks_where_a_plugin_says_it_hit() {
    let mut s = server("things-hit-place");
    let cow = summon(&mut s, "minecraft:cow", [3.5, 90.0, 0.5]);
    let near = summon(&mut s, "minecraft:cow", [20.5, 90.0, 20.5]);
    let id = summon(&mut s, "minecraft:splash_potion", [0.5, 100.0, 0.5]);
    let Some(Ext::Potion(p)) = s.game.entities.get_mut(id).and_then(|e| e.ext_mut()) else {
        panic!("not a potion");
    };
    let mut contents = magnetite_entity::item_info::potion_contents(&p.item);
    contents.potion = magnetite_data::registries::POTION
        .id("minecraft:swiftness")
        .map(|p| VarInt(p as i32));
    magnetite_entity::item_info::set_potion_contents(&mut p.item, contents);
    let place = format!("{cow},20.5,90,20.5");
    plugin(&mut s, |h| hit(h, id, Prop::Text(place))).expect("a hit");
    let effects = |id| s.game.ent(id).map(|e| e.mob_effects.len());
    assert_eq!((effects(cow), effects(near)), (Some(0), Some(1)));
}

#[test]
fn a_projectile_that_waits_hits_too() {
    let mut s = server("things-hit-waiting");
    let cow = summon(&mut s, "minecraft:cow", [3.5, 90.0, 0.5]);
    let id = plugin(&mut s, |h| {
        let mut w = WireWriter::new();
        w.str("minecraft:arrow")
            .double(0.5)
            .double(90.0)
            .double(0.5);
        w.bytes(&[])
            .str("DEFAULT")
            .int(crate::plugin_spawn::flag::KEPT);
        let out = h.call(crate::host_ops::op::MOB_SPAWN, 0, &w.finish());
        let id = WireReader::new(&out.expect("an arrow")).int().expect("id");
        h.change_queued(id, |_, e| e.vel = Vec3::new(1.0, 0.0, 0.0));
        hit(h, id, target(cow)).expect("a hit");
        id
    });
    assert!(health(&s, cow) < 10.0);
    assert!(s.game.ent(id).is_none());
    let ops = s.game.host.ops.lock();
    assert!(ops.kept.is_empty() && ops.pending.is_empty());
}
