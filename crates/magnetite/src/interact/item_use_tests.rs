// What bottles, books, weapons and totems do for the player who uses them.

use crate::game::test_server::TestServer;
use crate::menu_asks::tests::{got, held, hold, run, send, server};
use crate::stats::{Kind, value_id};
use magnetite_block::items::stack::{damage, set_damage};
use magnetite_entity::enchant_fx::enchanted_stack;
use magnetite_entity::{Effect, Ext, Pickup, ThingKind, Vec3, item_info};
use magnetite_inventory::stack::make;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::packets::play::{
    EntityHand, PlayerAction, Sound, SystemChat, UseItem, player_action_kind,
};
use magnetite_protocol::types::{BlockPos, Holder, ItemStack, MetaValue};

fn click(s: &mut TestServer, id: i32, pitch: f32) {
    let packet = UseItem {
        hand: EntityHand::Main,
        sequence: 1,
        yaw: 0.0,
        pitch,
    };
    let (_, out) = run(s, id, &|| (), &|ctx| send(ctx, &packet));
    s.game.apply_effects(out.effects);
}

// Lets go of the item in use after some ticks.
fn release(s: &mut TestServer, id: i32, after: u64) {
    s.game.tick += after;
    let packet = PlayerAction {
        action: player_action_kind::RELEASE_USE_ITEM,
        pos: BlockPos { x: 0, y: 0, z: 0 },
        face: 0,
        sequence: 0,
    };
    let (_, out) = run(s, id, &|| (), &|ctx| send(ctx, &packet));
    s.game.apply_effects(out.effects);
}

fn using(s: &TestServer, id: i32) -> bool {
    let p = s.game.ent(id).and_then(|e| e.player()).expect("player");
    p.actions.using.is_some()
}

fn uses(s: &TestServer, id: i32, item: &str) -> i32 {
    let p = s.game.ent(id).and_then(|e| e.player()).expect("player");
    let item = value_id(Kind::Used, &format!("minecraft:{item}")).expect("an item");
    p.stats.get(Kind::Used, item)
}

fn put_slot(s: &mut TestServer, id: i32, slot: usize, item: ItemStack) {
    let e = s.game.entities.get_mut(id).expect("player");
    e.player_mut().expect("player").inventory.slots[slot] = item;
}

fn slot(s: &TestServer, id: i32, slot: usize) -> ItemStack {
    let p = s.game.ent(id).and_then(|e| e.player()).expect("player");
    p.inventory.slots[slot].clone()
}

fn pickups(s: &TestServer) -> Vec<Pickup> {
    let all = s.game.entities.ids().into_iter();
    let pickup = |id| match &s.game.ent(id)?.thing()?.kind {
        ThingKind::Arrow { pickup, .. } => Some(*pickup),
        _ => None,
    };
    all.filter_map(pickup).collect()
}

fn heard(s: &mut TestServer) -> Vec<String> {
    s.tick();
    let name = |p: Sound| match p.sound {
        Holder::Reference(id) => {
            let name = magnetite_data::registries::SOUND_EVENT.name(id as u32)?;
            Some(name.trim_start_matches("minecraft:").to_owned())
        }
        _ => None,
    };
    got::<Sound>(s).into_iter().filter_map(name).collect()
}

#[test]
fn a_bow_with_infinity_keeps_its_arrow_and_nobody_gets_the_shot_one() {
    for (enchants, left, pickup) in [
        (&[("infinity", 1)][..], 3, Pickup::CreativeOnly),
        (&[][..], 2, Pickup::Yes),
    ] {
        let (mut s, id) = server(&format!("item-bow-{left}"));
        hold(&mut s, id, enchanted_stack("bow", enchants));
        put_slot(&mut s, id, 9, make("arrow", 3));
        click(&mut s, id, 0.0);
        release(&mut s, id, 20);
        assert_eq!(slot(&s, id, 9).count, left);
        assert_eq!(pickups(&s), [pickup]);
        assert_eq!(damage(&held(&mut s, id)), 1);
    }
}

#[test]
fn a_bow_shoots_as_many_arrows_as_its_enchantments_say() {
    let (mut s, id) = server("item-bow-many");
    hold(&mut s, id, enchanted_stack("bow", &[("multishot", 1)]));
    put_slot(&mut s, id, 9, make("arrow", 3));
    click(&mut s, id, 0.0);
    release(&mut s, id, 20);
    assert_eq!(slot(&s, id, 9).count, 2);
    let mut all = pickups(&s);
    all.sort_by_key(|p| *p != Pickup::Yes);
    let spare = Pickup::CreativeOnly;
    assert_eq!(all, [Pickup::Yes, spare, spare]);
    assert_eq!(damage(&held(&mut s, id)), 3);
}

#[test]
fn a_riptide_trident_rests_on_dry_land_and_flies_nowhere() {
    let (mut s, id) = server("item-riptide");
    let trident = enchanted_stack("trident", &[("riptide", 1)]);
    hold(&mut s, id, trident.clone());
    click(&mut s, id, 0.0);
    assert!(!using(&s, id), "dry");
    s.game.entities.get_mut(id).expect("player").in_water = true;
    click(&mut s, id, 0.0);
    assert!(using(&s, id), "wet");
    s.game.entities.get_mut(id).expect("player").in_water = true;
    release(&mut s, id, 20);
    let tridents = crate::mob_world::tests::of_kind(&mut s, "minecraft:trident");
    assert!(tridents.is_empty());
    assert_eq!(damage(&held(&mut s, id)), 1);

    // Multishot does not multiply a thrown trident.
    let many = enchanted_stack("trident", &[("multishot", 1)]);
    hold(&mut s, id, many);
    click(&mut s, id, 0.0);
    release(&mut s, id, 20);
    let tridents = crate::mob_world::tests::of_kind(&mut s, "minecraft:trident");
    assert_eq!(tridents.len(), 1);
    assert!(held(&mut s, id).is_empty());
}

#[test]
fn mending_turns_each_point_into_two_wear() {
    let (mut s, id) = server("item-mending");
    for (name, left, wear) in [("mending", 0, 80), ("unbreaking", 10, 100)] {
        let mut pick = enchanted_stack("iron_pickaxe", &[(name, 1)]);
        set_damage(&mut pick, 100);
        hold(&mut s, id, pick);
        let e = s.game.entities.get_mut(id).expect("player");
        let rest = crate::survival::xp::repair_with_xp(e, 10, (0, [0.0; 3]));
        assert_eq!(rest, left, "{name}");
        assert_eq!(damage(&held(&mut s, id)), wear, "{name}");
    }
}

fn recipes(names: &[&str]) -> ItemStack {
    let list = names.iter().map(|n| Tag::from(*n)).collect();
    let mut parts = Compound::new();
    parts.insert("minecraft:recipes".into(), Tag::List(list));
    let mut saved = Compound::new();
    saved.insert("id".into(), Tag::from("minecraft:knowledge_book"));
    saved.insert("components".into(), Tag::Compound(parts));
    magnetite_entity::item_from_nbt(&saved).expect("a book")
}

#[test]
fn a_knowledge_book_teaches_its_recipes_and_is_gone() {
    let (mut s, id) = server("item-knowledge");
    let knows = |s: &TestServer, name: &str| {
        let p = s.game.ent(id).and_then(|e| e.player()).expect("player");
        let all = magnetite_inventory::recipe::recipes();
        let recipe = all.get(&format!("minecraft:{name}")).expect("a recipe");
        p.menus.knows(recipe.display_id)
    };
    for (names, count) in [
        (&[][..], 0),
        (&["minecraft:ladder", "minecraft:nothing"][..], 0),
        (&["minecraft:ladder", "minecraft:torch"][..], 1),
    ] {
        assert!(!knows(&s, "ladder"));
        hold(&mut s, id, recipes(names));
        click(&mut s, id, 0.0);
        assert!(held(&mut s, id).is_empty());
        assert_eq!(uses(&s, id, "knowledge_book"), count);
    }
    assert!(knows(&s, "ladder") && knows(&s, "torch"));
}

#[test]
fn a_bottle_takes_water_from_a_source_the_player_looks_at() {
    let (mut s, id) = server("item-water");
    hold(&mut s, id, make("glass_bottle", 2));
    click(&mut s, id, 90.0);
    assert_eq!(held(&mut s, id).count, 2, "the ground is dry");
    let [x, y, z] = s.game.ent(id).expect("player").pos.to_array();
    let [x, y, z] = [x, y - 1.0, z].map(|v| v.floor() as i32);
    let line = format!("setblock {x} {y} {z} minecraft:water");
    s.game.run_console_capture(&line);
    click(&mut s, id, 90.0);
    assert_eq!(held(&mut s, id).count, 1);
    click(&mut s, id, 90.0);
    let bottle = held(&mut s, id);
    assert!(magnetite_block::blocks::is_water_potion(&bottle));
    assert_eq!(uses(&s, id, "glass_bottle"), 2);
}

#[test]
fn a_bottle_takes_breath_only_from_the_cloud_of_a_dragon() {
    let (mut s, id) = server("item-breath");
    let at = s.game.ent(id).expect("player").pos;
    let far = (at + Vec3::new(0.0, 60.0, 0.0)).to_array();
    let dragon = s
        .game
        .summon("minecraft:ender_dragon", far)
        .expect("dragon");
    let kind = "minecraft:area_effect_cloud";
    let cloud = s.game.summon(kind, at.to_array()).expect("cloud");
    let set = |s: &mut TestServer, owner| {
        let e = s.game.entities.get_mut(cloud).expect("cloud");
        if let Some(Ext::Cloud(c)) = e.ext_mut() {
            (c.owner, c.radius) = (owner, 3.0);
        }
    };
    s.tick();
    for (owner, filled) in [(None, false), (Some(id), false), (Some(dragon), true)] {
        set(&mut s, owner);
        s.drain();
        hold(&mut s, id, make("glass_bottle", 1));
        click(&mut s, id, -60.0);
        let item = held(&mut s, id).item;
        assert_eq!(item_info::item_name(item) == "dragon_breath", filled);
        let sound = "item.bottle.fill_dragonbreath".to_owned();
        assert_eq!(heard(&mut s).contains(&sound), filled);
    }
    let e = s.game.ent(cloud).expect("cloud");
    assert!(matches!(e.ext(), Some(Ext::Cloud(c)) if c.radius == 2.5));
    assert_eq!(e.meta.get(8), Some(&MetaValue::Float(2.5)));
}

#[test]
fn a_spyglass_sounds_for_others_when_it_goes_up_and_down() {
    let (mut s, id) = server("item-spyglass");
    hold(&mut s, id, make("spyglass", 1));
    let names = |fx: &[Effect]| {
        let except = fx.iter().filter_map(|e| match e {
            Effect::SoundExcept { packet, player, .. } => Some((packet.clone(), *player)),
            _ => None,
        });
        except.collect::<Vec<_>>()
    };
    let packet = UseItem {
        hand: EntityHand::Main,
        sequence: 1,
        yaw: 0.0,
        pitch: 0.0,
    };
    let (_, out) = run(&mut s, id, &|| (), &|ctx| {
        send(ctx, &packet);
        super::plugin_use_stop(ctx);
        send(ctx, &packet);
        let stop = PlayerAction {
            action: player_action_kind::RELEASE_USE_ITEM,
            pos: BlockPos { x: 0, y: 0, z: 0 },
            face: 0,
            sequence: 0,
        };
        send(ctx, &stop);
    });
    let all = names(&out.effects);
    let players: Vec<i32> = all.iter().map(|(_, p)| *p).collect();
    assert_eq!(players, [id; 3]);
    let sound = |name: &str| magnetite_entity::sound_id(name).expect("a sound");
    let is = |packet: &[u8], name: &str| {
        let mut r = packet;
        magnetite_protocol::read_varint(&mut r).expect("packet id");
        let p = <Sound as magnetite_protocol::Decode>::decode(&mut r).expect("a sound");
        p.sound == Holder::Reference(sound(name))
    };
    let up = all
        .iter()
        .filter(|(p, _)| is(p, "minecraft:item.spyglass.use"));
    assert_eq!(up.count(), 2);
    let (last, _) = all.last().expect("a sound");
    assert!(is(last, "minecraft:item.spyglass.stop_using"));
}

#[test]
fn a_totem_counts_as_used_when_it_saves() {
    let (mut s, id) = server("item-totem");
    hold(&mut s, id, make("totem_of_undying", 1));
    let name = s.game.ent(id).expect("player").uuid;
    s.game
        .run_console_capture(&format!("damage {name} 100 minecraft:generic"));
    s.tick();
    assert!(!crate::survival::is_dead(s.game.ent(id).expect("player")));
    assert_eq!(uses(&s, id, "totem_of_undying"), 1);
}

#[test]
fn a_rocket_boost_lets_go_of_the_leads_in_the_hand() {
    let (mut s, id) = server("item-boost");
    let at = s.game.ent(id).expect("player").pos;
    let near = (at + Vec3::new(2.0, 0.0, 0.0)).to_array();
    let cow = s.game.summon("minecraft:cow", near).expect("a cow");
    s.tick();
    let e = s.game.entities.get_mut(cow).expect("a cow");
    e.leash_to(id, &mut Vec::new());
    let e = s.game.entities.get_mut(id).expect("player");
    e.meta.set(0, MetaValue::Byte(0x80_u8 as i8));
    s.drain();
    hold(&mut s, id, make("firework_rocket", 2));
    click(&mut s, id, 0.0);
    assert_eq!(held(&mut s, id).count, 1);
    assert_eq!(s.game.ent(cow).expect("a cow").leash, None);
    assert!(heard(&mut s).contains(&"item.lead.break".to_owned()));
}

#[test]
fn a_left_click_with_a_debug_stick_only_picks_a_property() {
    let (mut s, id) = server("item-stick");
    s.game.run_console_capture("gamemode creative @a");
    let at = crate::menu_asks::tests::beside(&mut s, id);
    let [x, y, z] = at;
    let line = format!("setblock {x} {y} {z} minecraft:oak_stairs");
    s.game.run_console_capture(&line);
    let block = s.game.bs(at);
    for master in [false, true] {
        if master {
            s.game.run_console_capture("op p0");
        }
        s.drain();
        hold(&mut s, id, make("debug_stick", 1));
        run(&mut s, id, &|| (), &|ctx| {
            assert!(!super::plugin_break(ctx, at));
        });
        assert_eq!(s.game.bs(at), block);
        let shown = got::<SystemChat>(&mut s);
        assert_eq!(shown.iter().any(|m| m.overlay), master);
    }
}

#[test]
fn a_rod_has_one_bobber_and_one_catch() {
    let (mut s, id) = server("rod-once");
    hold(&mut s, id, make("minecraft:fishing_rod", 1));
    let clicks = |s: &mut TestServer| {
        let packet = UseItem {
            hand: EntityHand::Main,
            sequence: 1,
            yaw: 0.0,
            pitch: -80.0,
        };
        let work = |ctx: &mut crate::packets::PlayerCtx<'_, '_, '_>| {
            (0..5).for_each(|_| send(ctx, &packet));
        };
        run(s, id, &|| (), &work).1.effects
    };
    let bobbers = |s: &TestServer| -> Vec<i32> {
        let ours = |e: &crate::game::GameEntity| {
            matches!(e.thing().map(|t| &t.kind), Some(ThingKind::Bobber(_))) && !e.removed
        };
        let ids = s.game.entities.ids().into_iter();
        ids.filter(|&i| s.game.ent(i).is_some_and(ours)).collect()
    };
    let fx = clicks(&mut s);
    s.game.apply_effects(fx);
    let cast = bobbers(&s);
    assert_eq!(cast.len(), 1);
    // A cow on the hook is pulled once.
    let at = s.game.ent(id).expect("a player").pos + Vec3::new(3.0, 0.0, 0.0);
    let cow = s
        .game
        .summon("minecraft:cow", at.to_array())
        .expect("a cow");
    let e = s.game.entities.get_mut(cast[0]).expect("a bobber");
    let data = e.bobber_data_mut().expect("a bobber");
    data.hooked = Some(magnetite_entity::Hooked {
        id: cow,
        item: false,
    });
    s.game.tick += 1;
    let fx = clicks(&mut s);
    let pulls = fx.iter().filter(|f| matches!(f, Effect::Push { .. }));
    assert_eq!(pulls.count(), 1);
    assert_eq!(damage(&held(&mut s, id)), 5);
    s.game.apply_effects(fx);
    let next = bobbers(&s);
    assert!(next.len() == 1 && next != cast);
}
