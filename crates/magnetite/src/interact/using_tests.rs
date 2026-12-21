// In process checks of horns and food.

use crate::game::test_server::TestServer;
use crate::menu_asks::tests::run;
use crate::stats::{Kind, value_id};
use magnetite_block::Level;
use magnetite_block::items::stack::{self, damage};
use magnetite_entity::mob::crossbow::{charged, pickup_of};
use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_entity::{Effect, Pickup, Vec3, item_info};
use magnetite_nbt::Tag;
use magnetite_protocol::packets::play::{self, Inbound, Sound};
use magnetite_protocol::types::{BlockPos, Holder, ItemStack};
use magnetite_protocol::{Decode, Packet};

// Two players next to each other with an item in the hand of the first.
fn world(name: &str, item: &str) -> (TestServer, i32) {
    let mut s = TestServer::new(&format!("using-{name}"));
    s.join(0, 2, false);
    for _ in 0..3 {
        s.tick();
    }
    let ids: Vec<i32> = s.game.views.keys().copied().collect();
    for &id in &ids {
        let e = s.game.entities.get_mut(id).expect("player");
        if let Some(p) = e.player_mut() {
            p.awaiting_teleport = None;
        }
    }
    s.game.run_console_capture("gamemode survival @a");
    s.game.run_console_capture(&format!(
        "item replace entity @a weapon.mainhand with minecraft:{item}"
    ));
    s.tick();
    s.drain();
    let uuid = magnetite_net::offline_uuid("p0");
    let mut users = ids.into_iter();
    let first = users.find(|&id| s.game.entities.get(id).is_some_and(|e| e.uuid == uuid));
    (s, first.expect("the first player"))
}

fn use_item(s: &mut TestServer, id: i32) {
    let bytes = play::UseItem {
        hand: play::EntityHand::Main,
        sequence: 1,
        yaw: 0.0,
        pitch: 0.0,
    }
    .to_bytes();
    let mut r = bytes.as_slice();
    let packet = magnetite_protocol::read_varint(&mut r).expect("packet id");
    let inbound = &s.game.views[&id].link.inbound;
    inbound.push(Inbound::Other(packet, r.to_vec()));
    s.tick();
}

// Names of the sounds a client got with their volume and source.
fn sounds(s: &mut TestServer, index: usize) -> Vec<(String, f32, i32)> {
    s.packets(index)
        .into_iter()
        .filter_map(|p| {
            let mut r = p.as_slice();
            let id = magnetite_protocol::read_varint(&mut r).ok()?;
            (id == Sound::ID).then_some(())?;
            let p = Sound::decode(&mut r).ok()?;
            let Holder::Reference(id) = p.sound else {
                return None;
            };
            let name = magnetite_data::registries::SOUND_EVENT.name(id as u32)?;
            Some((
                name.trim_start_matches("minecraft:").to_owned(),
                p.volume,
                p.source,
            ))
        })
        .collect()
}

fn using(s: &mut TestServer, id: i32) -> bool {
    let e = s.game.entities.get_mut(id).expect("player");
    e.player().expect("player").actions.using.is_some()
}

#[test]
fn a_horn_plays_its_own_call_far_away_and_rests_as_long() {
    let horn = "goat_horn[minecraft:instrument=\"minecraft:seek_goat_horn\"]";
    let (mut s, id) = world("horn", horn);
    use_item(&mut s, id);
    assert!(using(&mut s, id));
    let call = ("item.goat_horn.sound.2".to_owned(), 16.0, 2);
    assert!(sounds(&mut s, 1).contains(&call));
    assert!(sounds(&mut s, 0).is_empty(), "its own client plays it");
    for _ in 0..130 {
        s.tick();
    }
    assert!(using(&mut s, id), "seven seconds are not over");
    use_item(&mut s, id);
    assert!(!sounds(&mut s, 1).contains(&call), "it rests");
    for _ in 0..12 {
        s.tick();
    }
    assert!(!using(&mut s, id));
    use_item(&mut s, id);
    assert!(sounds(&mut s, 1).contains(&call));
}

#[test]
fn only_others_hear_a_player_eat() {
    let (mut s, id) = world("eat", "golden_apple");
    use_item(&mut s, id);
    for _ in 0..6 {
        s.tick();
    }
    assert!(sounds(&mut s, 1).is_empty(), "the first bites are quiet");
    for _ in 0..30 {
        s.tick();
    }
    assert!(!using(&mut s, id));
    let heard = sounds(&mut s, 1);
    let count = |name: &str| heard.iter().filter(|h| h.0 == name).count();
    assert!((6..=9).contains(&count("entity.generic.eat")), "{heard:?}");
    assert_eq!(count("entity.player.burp"), 1);
    let own = sounds(&mut s, 0);
    assert!(
        own.iter()
            .all(|h| !h.0.contains("eat") && !h.0.contains("burp"))
    );
}

fn slot(s: &mut TestServer, id: i32, at: usize) -> ItemStack {
    let e = s.game.entities.get(id).expect("player");
    e.player().expect("player").inventory.slots[at].clone()
}

fn flying(s: &mut TestServer, kind: &str) -> usize {
    let all = s.game.entities.ids();
    let named = |id: &i32| s.game.ent(*id).is_some_and(|e| e.kind.name == kind);
    all.iter().filter(|id| named(id)).count()
}

// Holds the string of a crossbow until it is tight and returns what others hear.
fn pull(s: &mut TestServer, id: i32) -> Vec<String> {
    s.drain();
    use_item(s, id);
    for _ in 0..26 {
        s.tick();
    }
    let heard = sounds(s, 1).into_iter().map(|(name, ..)| name);
    heard.filter(|n| n.starts_with("item.crossbow")).collect()
}

#[test]
fn a_held_string_loads_three_arrows_for_the_price_of_one() {
    let bow = "crossbow[enchantments={multishot:1}]";
    let (mut s, id) = world("multishot", bow);
    s.game
        .run_console_capture("item replace entity @a inventory.0 with arrow 5");
    let heard = pull(&mut s, id);
    let steps = ["loading_start", "loading_middle", "loading_end"];
    assert_eq!(heard, steps.map(|n| format!("item.crossbow.{n}")));
    assert!(using(&mut s, id), "the string stays in the hand");
    let loads = charged(&slot(&mut s, id, 0));
    let spare: Vec<bool> = loads
        .iter()
        .map(|l| pickup_of(l, Pickup::Yes) == Pickup::CreativeOnly)
        .collect();
    assert_eq!(spare, [false, true, true]);
    assert_eq!(slot(&mut s, id, 9).count, 4);
    stop(&mut s, id);
    use_item(&mut s, id);
    assert_eq!(flying(&mut s, "minecraft:arrow"), 3);
    let empty = slot(&mut s, id, 0);
    assert!(charged(&empty).is_empty());
    assert_eq!(damage(&empty), 3);
}

#[test]
fn every_loaded_rocket_flies() {
    let bow = "crossbow[enchantments={multishot:1,quick_charge:3}]";
    let (mut s, id) = world("rockets", bow);
    s.game
        .run_console_capture("item replace entity @a weapon.offhand with firework_rocket 2");
    let heard = pull(&mut s, id);
    let steps = ["quick_charge_3", "loading_end"];
    assert_eq!(heard, steps.map(|n| format!("item.crossbow.{n}")));
    stop(&mut s, id);
    use_item(&mut s, id);
    assert_eq!(flying(&mut s, "minecraft:firework_rocket"), 3);
    assert_eq!(damage(&slot(&mut s, id, 0)), 9);
}

#[test]
fn a_creative_player_shoots_arrows_nobody_gets() {
    let (mut s, id) = world("creative-bolt", "crossbow");
    s.game.run_console_capture("gamemode creative @a");
    pull(&mut s, id);
    let loads = charged(&slot(&mut s, id, 0));
    assert_eq!(loads.len(), 1);
    assert_eq!(pickup_of(&loads[0], Pickup::Yes), Pickup::CreativeOnly);
}

fn uses(s: &mut TestServer, id: i32, item: &str) -> i32 {
    let e = s.game.entities.get(id).expect("player");
    let item = value_id(Kind::Used, item).expect("an item");
    e.player().expect("player").stats.get(Kind::Used, item)
}

#[test]
fn an_item_counts_as_used_when_its_use_is_over() {
    let (mut s, id) = world("used", "bow");
    s.game
        .run_console_capture("item replace entity @a inventory.0 with arrow 5");
    use_item(&mut s, id);
    assert_eq!(uses(&mut s, id, "minecraft:bow"), 0, "the string is pulled");
    s.game
        .run_console_capture("item replace entity @a weapon.mainhand with golden_apple");
    use_item(&mut s, id);
    use_item(&mut s, id);
    assert_eq!(
        uses(&mut s, id, "minecraft:golden_apple"),
        0,
        "not eaten yet"
    );
    for _ in 0..40 {
        s.tick();
    }
    assert_eq!(uses(&mut s, id, "minecraft:golden_apple"), 1);
    s.game
        .run_console_capture("item replace entity @a weapon.mainhand with iron_helmet");
    use_item(&mut s, id);
    assert_eq!(uses(&mut s, id, "minecraft:iron_helmet"), 1);
}

fn stop(s: &mut TestServer, id: i32) {
    let e = s.game.entities.get_mut(id).expect("player");
    e.player_mut().expect("player").actions.using = None;
}

#[test]
fn custom_wear_settings_decide_a_right_click() {
    const HEAD: usize = 39;
    let hat = |more: &str| format!("paper[equippable={{slot:head{more}}}]");
    let sound = ",equip_sound:\"item.armor.equip_gold\"";
    let (mut s, id) = world("hat", &hat(sound));
    use_item(&mut s, id);
    assert!(!slot(&mut s, id, HEAD).is_empty());
    let heard = sounds(&mut s, 0);
    assert!(
        heard.iter().any(|h| h.0 == "item.armor.equip_gold"),
        "{heard:?}"
    );
    for (name, more) in [
        ("hat-cow", ",allowed_entities:cow"),
        ("hat-still", ",swappable:false"),
    ] {
        let (mut s, id) = world(name, &hat(more));
        use_item(&mut s, id);
        assert!(slot(&mut s, id, HEAD).is_empty(), "{name}");
    }
}

#[test]
fn a_custom_cooldown_covers_its_group() {
    let settings = "[use_cooldown={seconds:5,cooldown_group:\"pack:wand\"}]";
    let (mut s, id) = world("cooldown", &format!("snowball{settings} 8"));
    use_item(&mut s, id);
    use_item(&mut s, id);
    let hand = |s: &mut TestServer| {
        let e = s.game.ent(id).expect("a player");
        let at = e.player().expect("a player").inventory.selected;
        slot(s, id, at)
    };
    assert_eq!(hand(&mut s).count, 7, "the second throw had to wait");
    let left = |s: &TestServer, group: &str| {
        let e = s.game.ent(id).expect("a player");
        let p = e.player().expect("a player");
        p.actions.cooldown_left(group, s.game.tick)
    };
    assert!(left(&s, "pack:wand") > 90);
    assert_eq!(left(&s, "minecraft:snowball"), 0);
    for (item, count) in [(format!("egg{settings} 8"), 8), ("egg 8".to_owned(), 7)] {
        s.game.run_console_capture(&format!(
            "item replace entity p0 weapon.mainhand with {item}"
        ));
        use_item(&mut s, id);
        assert_eq!(hand(&mut s).count, count, "{item}");
    }
}

#[test]
fn a_custom_totem_saves_with_its_own_effects() {
    let effects = "{type:play_sound,sound:\"entity.cow.ambient\"},\
        {type:apply_effects,effects:[{id:speed,duration:200}]}";
    let totem = format!("stick[death_protection={{death_effects:[{effects}]}}]");
    let (mut s, id) = world("totem", &totem);
    s.game
        .run_console_capture("damage p0 100 minecraft:generic");
    s.tick();
    let e = s.game.ent(id).expect("a player");
    assert!(!crate::survival::is_dead(e), "the stick saved the player");
    assert!(crate::survival::effects::has_effect(e, "speed"));
    let heard = sounds(&mut s, 0);
    assert!(
        heard.iter().any(|h| h.0 == "entity.cow.ambient"),
        "{heard:?}"
    );
}

#[test]
fn plugins_may_dress_a_mob_without_a_sound() {
    use crate::host_mobs::{MobWrite, Put};
    const HEAD: usize = 5;
    let (mut s, id) = world("dress", "stick");
    let at = s.game.ent(id).expect("a player").pos.to_array();
    // The sun would wear the helmet of a zombie.
    let cow = s.game.summon("minecraft:husk", at).expect("a husk");
    s.tick();
    s.tick();
    s.drain();
    for (put, helmet, heard) in [
        (Put::Silent, "minecraft:golden_helmet", false),
        (Put::Heard, "minecraft:iron_helmet", true),
        (Put::Heard, "minecraft:iron_helmet", false),
    ] {
        let stack = magnetite_inventory::stack::make(helmet, 1);
        s.game
            .apply_mob_write(cow, MobWrite::Equip(HEAD, stack, put));
        s.tick();
        let equip = |h: &(String, f32, i32)| h.0.starts_with("item.armor.equip");
        assert_eq!(sounds(&mut s, 0).iter().any(equip), heard, "{helmet}");
    }
}

// How many of an item a player carries.
fn carried(s: &TestServer, id: i32, name: &str) -> i32 {
    let p = s.game.ent(id).and_then(|e| e.player()).expect("player");
    let slots = p.inventory.slots.iter();
    let same = slots.filter(|i| !i.is_empty() && item_info::item_name(i.item) == name);
    same.map(|i| i.count).sum()
}

#[test]
fn a_thrown_item_leaves_its_remainder_and_rests() {
    let ball = "snowball[use_remainder={id:\"minecraft:stick\"},use_cooldown={seconds:2}] 2";
    let (mut s, id) = world("remainder", ball);
    let has = |s: &TestServer| (carried(s, id, "snowball"), carried(s, id, "stick"));
    use_item(&mut s, id);
    assert_eq!(has(&s), (1, 1));
    use_item(&mut s, id);
    assert_eq!(has(&s), (1, 1), "it rests");
    for _ in 0..40 {
        s.tick();
    }
    use_item(&mut s, id);
    assert_eq!(has(&s), (0, 2));
}

#[test]
fn a_placed_block_leaves_its_remainder() {
    let stone = "stone[use_remainder={id:\"minecraft:stick\"}]";
    let (mut s, id) = world("remainder-block", stone);
    let at = s.game.ent(id).expect("player").pos;
    let [x, y, z] = at.to_array().map(|v| v.floor() as i32);
    let click = play::UseItemOn {
        hand: 0,
        pos: BlockPos {
            x: x + 2,
            y: y - 1,
            z,
        },
        face: 1,
        click_x: 0.5,
        click_y: 1.0,
        click_z: 0.5,
        inside: false,
        world_border: false,
        sequence: 1,
    };
    let bytes = click.to_bytes();
    let mut r = bytes.as_slice();
    let packet = magnetite_protocol::read_varint(&mut r).expect("packet id");
    let inbound = &s.game.views[&id].link.inbound;
    inbound.push(Inbound::Other(packet, r.to_vec()));
    s.tick();
    let there = s.game.bs([x + 2, y, z]);
    assert_eq!(magnetite_block::state::name(there), "minecraft:stone");
    assert_eq!(carried(&s, id, "stone"), 0);
    assert_eq!(carried(&s, id, "stick"), 1);
}

// The velocity of something a moving player just threw or shot.
fn thrown(s: &mut TestServer, id: i32, kind: &str, on_ground: bool) -> Vec3 {
    let e = s.game.entities.get_mut(id).expect("player");
    (e.yaw, e.pitch, e.on_ground) = (0.0, 0.0, on_ground);
    let p = e.player_mut().expect("player");
    p.survival.melee.known_movement = Vec3::new(0.5, 0.4, 0.0);
    use_item(s, id);
    let all = crate::mob_world::tests::of_kind(s, kind);
    s.game
        .ent(*all.last().expect("thrown"))
        .expect("thrown")
        .vel
}

#[test]
fn a_throw_takes_the_movement_of_the_player_along() {
    let cases = [
        ("snowball", "snowball", 1.5),
        ("wind_charge", "wind_charge", 1.5),
        ("splash_potion", "splash_potion", 0.5),
    ];
    for (item, kind, power) in cases {
        let (mut s, id) = world(&format!("carry-{item}"), item);
        let v = thrown(&mut s, id, &format!("minecraft:{kind}"), true);
        assert!((v.x - 0.5).abs() < 0.06 * power, "{item} {v:?}");
        assert!(v.y < 0.4, "{item} {v:?}");
    }
    let (mut s, id) = world("carry-air", "snowball");
    let v = thrown(&mut s, id, "minecraft:snowball", false);
    assert!((v.y - 0.4).abs() < 0.2, "{v:?}");
}

fn select(s: &TestServer, id: i32, slot: i16) {
    let to = play::SetCarriedItem { slot };
    s.game.views[&id]
        .link
        .inbound
        .push(Inbound::SetCarriedItem(to));
}

#[test]
fn an_item_used_before_a_switch_is_the_old_one() {
    let (mut s, id) = world("switch-order", "snowball 4");
    let packet = play::UseItem {
        hand: play::EntityHand::Main,
        sequence: 1,
        yaw: 0.0,
        pitch: 0.0,
    };
    let bytes = packet.to_bytes();
    let mut r = bytes.as_slice();
    let kind = magnetite_protocol::read_varint(&mut r).expect("packet id");
    let used = Inbound::Other(kind, r.to_vec());
    s.game.views[&id].link.inbound.push(used);
    select(&s, id, 3);
    s.tick();
    let e = s.game.ent(id).expect("player");
    let bag = &e.player().expect("player").inventory;
    assert_eq!((bag.selected, bag.slots[0].count), (3, 3));
}

#[test]
fn another_slot_stops_the_item_in_use() {
    let (mut s, id) = world("switch-stop", "golden_apple");
    use_item(&mut s, id);
    assert!(using(&mut s, id));
    select(&s, id, 0);
    s.tick();
    assert!(using(&mut s, id), "it is the same slot");
    select(&s, id, 5);
    s.tick();
    assert!(!using(&mut s, id));
}

#[test]
fn a_mob_in_the_way_stops_a_brush() {
    let (mut s, id) = world("brush", "brush");
    let at = s.game.entities.get(id).expect("player").pos;
    let click = |s: &mut TestServer| {
        s.game.entities.get_mut(id).expect("player").pitch = 90.0;
        let packet = play::UseItemOn {
            hand: 0,
            pos: BlockPos {
                x: at.x.floor() as i32,
                y: at.y.floor() as i32 - 1,
                z: at.z.floor() as i32,
            },
            face: 1,
            click_x: 0.5,
            click_y: 1.0,
            click_z: 0.5,
            inside: false,
            world_border: false,
            sequence: 1,
        };
        let bytes = packet.to_bytes();
        let mut r = bytes.as_slice();
        let packet = magnetite_protocol::read_varint(&mut r).expect("packet id");
        let inbound = &s.game.views[&id].link.inbound;
        inbound.push(Inbound::Other(packet, r.to_vec()));
        s.tick();
    };
    click(&mut s);
    assert!(using(&mut s, id));
    s.tick();
    assert!(using(&mut s, id));
    let pig = s
        .game
        .summon("minecraft:pig", at.to_array())
        .expect("a pig");
    s.tick();
    assert!(!using(&mut s, id), "the pig is in the way");
    click(&mut s);
    assert!(!using(&mut s, id));
    s.game.remove_entity(pig, magnetite_entity::Gone::Quiet);
    click(&mut s);
    assert!(using(&mut s, id));
}

#[test]
fn plugins_hear_of_the_item_a_brush_finds() {
    let (mut s, id) = world("brush-find", "brush");
    let p = s.game.entities.get(id).expect("player").pos;
    let at = [
        p.x.floor() as i32,
        p.y.floor() as i32 - 1,
        p.z.floor() as i32,
    ];
    let sand = magnetite_data::blocks::default_state("minecraft:suspicious_sand").expect("sand");
    let mut find = |cancel: bool| {
        s.game
            .with_level(|l| magnetite_block::set_block(l, at, sand, 3));
        s.game.with_level(|l| {
            let mut be = magnetite_world::BlockEntity::new("minecraft:brushable_block");
            let gem = magnetite_entity::item_to_nbt(&stack::stack_of("minecraft:emerald", 1));
            be.data.insert("item".into(), Tag::Compound(gem));
            be.data.insert("brush_count".into(), Tag::Long(9));
            l.set_block_entity(at, be);
        });
        let (fired, out) = run(&mut s, id, &|| (), &|ctx| {
            ctx.player.pitch = 90.0;
            let m = super::me(ctx.player).expect("facts");
            let held = stack::stack_of("minecraft:brush", 1);
            super::start_brush(ctx, &m, 0, held.clone());
            let using = ctx.player.player().and_then(|p| p.actions.using.clone());
            // The found item gets the next id.
            let last = ctx.shared.entities.reserve_id();
            let gem = stack::stack_of("minecraft:emerald", 2);
            if cancel {
                fake::answer(ids::BLOCK_DROPS, vec![CANCELLED]);
            } else {
                fake::answer_with(ids::BLOCK_DROPS, 0, |p| {
                    p.int(1).int(last + 1).item(&gem);
                });
            }
            super::brush_tick(ctx, &m, &using.expect("brushing"), 4, held);
            super::stop(ctx.player, &mut ctx.out.effects);
        });
        let told = fired.iter().filter(|f| f.0 == ids::BLOCK_DROPS).count();
        let born: Vec<_> = out
            .effects
            .iter()
            .filter_map(|f| match f {
                Effect::Spawn(e) => e.item(),
                _ => None,
            })
            .map(|i| (stack::item_name(i.stack.item), i.stack.count))
            .collect();
        (told, born)
    };
    assert_eq!(find(false), (1, vec![("minecraft:emerald", 2)]));
    assert_eq!(find(true), (1, vec![]));
}
