// Picking blocks and entities, placing entities from items and the sounds of a click.

use crate::entities::TileOut;
use crate::game::test_server::TestServer;
use crate::menu_asks::tests::{beside, held, hold, put, run, send, server};
use magnetite_block::items::stack::patched;
use magnetite_entity::{Effect, Ext, Vec3};
use magnetite_inventory::stack::{has, make};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::packets::play::{PickItemFromBlock, PickItemFromEntity, UseItemOn};
use magnetite_protocol::types::{BlockPos, ItemStack};

// A stack with components from their saved form.
fn stack(item: &str, parts: &[(&str, Tag)]) -> ItemStack {
    let mut all = Compound::new();
    for (name, tag) in parts {
        all.insert(format!("minecraft:{name}"), tag.clone());
    }
    let mut saved = Compound::new();
    saved.insert("id".into(), Tag::from(item));
    saved.insert("components".into(), Tag::Compound(all));
    magnetite_entity::item_from_nbt(&saved).expect("a stack")
}

fn pick(s: &mut TestServer, id: i32, [x, y, z]: [i32; 3], include_data: bool) -> ItemStack {
    hold(s, id, ItemStack::empty());
    let pos = BlockPos { x, y, z };
    let packet = PickItemFromBlock { pos, include_data };
    run(s, id, &|| {}, &|ctx| send(ctx, &packet));
    held(s, id)
}

fn click(s: &mut TestServer, id: i32, [x, y, z]: [i32; 3], face: i32) -> TileOut {
    let side = |axis: i32, low: i32, high: i32| match face {
        f if f == low => 0.0,
        f if f == high => 1.0,
        _ => [0.5, 0.5, 0.5][axis as usize],
    };
    let packet = UseItemOn {
        hand: 0,
        pos: BlockPos { x, y, z },
        face,
        click_x: side(0, 4, 5),
        click_y: side(1, 0, 1),
        click_z: side(2, 2, 3),
        inside: false,
        world_border: false,
        sequence: 1,
    };
    run(s, id, &|| {}, &|ctx| send(ctx, &packet)).1
}

fn placed(out: &TileOut) -> Vec<&magnetite_entity::fresh::Fresh> {
    let fresh = |e: &'_ Effect| matches!(e, Effect::Spawn(_));
    let all = out.effects.iter().filter(|e| fresh(e));
    all.filter_map(|e| match e {
        Effect::Spawn(e) => Some(&**e),
        _ => None,
    })
    .collect()
}

fn creative(name: &str) -> (TestServer, i32) {
    let (mut s, id) = server(name);
    s.game.run_console_capture("gamemode creative @a");
    s.tick();
    s.drain();
    (s, id)
}

#[test]
fn a_picked_hive_keeps_its_honey_only_with_data() {
    let (mut s, id) = creative("pick-hive");
    let at = beside(&mut s, id);
    let [x, y, z] = at;
    let line = format!("setblock {x} {y} {z} minecraft:beehive[honey_level=5]");
    s.game.run_console_capture(&line);
    let honey = |item: &ItemStack| patched(item, "minecraft:block_state").is_some();
    assert!(!honey(&pick(&mut s, id, at, false)));
    assert!(honey(&pick(&mut s, id, at, true)));
    put(&mut s, at, "minecraft:candle_cake", &[]);
    let cake = pick(&mut s, id, at, false);
    assert_eq!(cake.item, make("minecraft:cake", 1).item);
}

#[test]
fn only_some_entities_can_be_picked() {
    let (mut s, id) = creative("pick-entity");
    let [x, y, z] = beside(&mut s, id).map(f64::from);
    let mut picked = |kind: &str| {
        let target = s.game.summon(kind, [x + 0.5, y, z + 0.5]).expect(kind);
        hold(&mut s, id, ItemStack::empty());
        let packet = PickItemFromEntity {
            id: target,
            include_data: false,
        };
        run(&mut s, id, &|| {}, &|ctx| send(ctx, &packet));
        let item = held(&mut s, id);
        s.game.remove_entity(target, magnetite_entity::Gone::Quiet);
        (!item.is_empty()).then_some(item.item)
    };
    for (kind, want) in [
        ("minecraft:cow", "minecraft:cow_spawn_egg"),
        ("minecraft:spawner_minecart", "minecraft:minecart"),
        ("minecraft:oak_chest_boat", "minecraft:oak_chest_boat"),
        ("minecraft:armor_stand", "minecraft:armor_stand"),
    ] {
        assert_eq!(picked(kind), Some(make(want, 1).item), "{kind}");
    }
    assert_eq!(picked("minecraft:snowball"), None);
}

#[test]
fn placed_frames_take_the_name_of_their_item_and_make_a_sound() {
    let (mut s, id) = server("place-frame");
    let at = beside(&mut s, id);
    put(&mut s, at, "minecraft:stone", &[]);
    hold(
        &mut s,
        id,
        stack("minecraft:item_frame", &[("custom_name", Tag::from("Art"))]),
    );
    let out = click(&mut s, id, at, 1);
    let all = placed(&out);
    let [frame] = all[..] else {
        panic!("{} entities", all.len());
    };
    assert!(matches!(frame.ext(), Some(Ext::Frame(_))));
    let own = frame.own_item("item_frame").expect("an item");
    assert!(has(&own, "custom_name"));
    let count = |f: fn(&Effect) -> bool| out.effects.iter().filter(|e| f(e)).count();
    assert_eq!(count(|e| matches!(e, Effect::Sound { .. })), 1);
    assert_eq!(count(|e| matches!(e, Effect::GameEvent(_))), 1);
}

#[test]
fn a_painting_item_with_a_picture_hangs_only_that_one() {
    let (mut s, id) = server("place-painting");
    let at = beside(&mut s, id);
    put(&mut s, at, "minecraft:stone", &[]);
    let item = |name: &str| {
        let picture = Tag::from(format!("minecraft:{name}").as_str());
        stack("minecraft:painting", &[("painting/variant", picture)])
    };
    // This one needs a wall of four by four blocks.
    hold(&mut s, id, item("pointer"));
    let out = click(&mut s, id, at, 2);
    assert!(placed(&out).is_empty());
    assert_eq!(held(&mut s, id).count, 1);
    hold(&mut s, id, item("kebab"));
    let out = click(&mut s, id, at, 2);
    let all = placed(&out);
    assert_eq!(all.len(), 1);
    let saved = magnetite_entity::nbt::entity_to_nbt(all[0]).expect("a save");
    assert_eq!(saved.get("variant"), Some(&Tag::from("minecraft:kebab")));
}

#[test]
fn a_named_minecart_and_stand_keep_their_name() {
    let (mut s, id) = server("place-named");
    let at = beside(&mut s, id);
    let name = || [("custom_name", Tag::from("Bob"))];
    put(&mut s, at, "minecraft:rail", &[]);
    hold(&mut s, id, stack("minecraft:minecart", &name()));
    let out = click(&mut s, id, at, 1);
    let carts = placed(&out);
    assert!(has(
        &carts[0].own_item("minecart").expect("a cart"),
        "custom_name"
    ));
    let floor = [at[0] + 1, at[1] - 1, at[2]];
    hold(&mut s, id, stack("minecraft:armor_stand", &name()));
    let out = click(&mut s, id, floor, 1);
    let stands = placed(&out);
    let own = stands[0].own_item("armor_stand").expect("a stand");
    assert!(has(&own, "custom_name"));
    let middle = Vec3::new(
        f64::from(floor[0]) + 0.5,
        f64::from(at[1]),
        f64::from(at[2]) + 0.5,
    );
    assert_eq!(stands[0].pos, middle);
}

#[test]
fn players_hear_what_only_the_server_plays() {
    let (mut s, id) = server("click-sounds");
    let at = beside(&mut s, id);
    // Filling a cauldron sounds for everyone.
    put(&mut s, at, "minecraft:cauldron", &[]);
    hold(&mut s, id, make("minecraft:water_bucket", 1));
    let out = click(&mut s, id, at, 1);
    let names = |all: &[([f64; 3], String, f32, f32)]| -> Vec<String> {
        all.iter().map(|s| s.1.clone()).collect()
    };
    assert_eq!(names(&out.blocks.sounds), ["item.bucket.empty"]);
    // The client of the player plays the door on its own.
    put(&mut s, at, "minecraft:oak_trapdoor", &[]);
    hold(&mut s, id, ItemStack::empty());
    let out = click(&mut s, id, at, 1);
    assert!(out.blocks.sounds.is_empty());
    let [(_, sound, _, _, but)] = &out.blocks.sounds_except[..] else {
        panic!("{} sounds", out.blocks.sounds_except.len());
    };
    assert!(sound.contains("trapdoor"), "{sound}");
    assert_eq!(*but, id);
}
