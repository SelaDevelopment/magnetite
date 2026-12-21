// Tests for bowls and flowers on mooshrooms and the sound of milking.

use super::{STEW, tag};
use crate::entities::TileOut;
use crate::game::test_server::TestServer;
use crate::menu_asks::tests::{hold, run, server};
use magnetite_data::entity_data::{goat, mushroom_cow};
use magnetite_entity::{Effect, sound_id};
use magnetite_inventory::stack::{item_id, make};
use magnetite_protocol::Decode;
use magnetite_protocol::packets::play::Sound;
use magnetite_protocol::types::{ComponentValue, Holder, MetaValue};

// A mob right next to the player.
fn near(s: &mut TestServer, id: i32, kind: &str) -> i32 {
    s.game.run_console_capture("gamerule spawn_mobs false");
    let p = s.game.entities.get(id).expect("a player").pos;
    let mob = s.game.summon(kind, [p.x + 1.0, p.y, p.z]).expect("a mob");
    s.tick();
    mob
}

// Uses a held stack on a mob.
fn click(s: &mut TestServer, id: i32, mob: i32, item: &str, count: i32) -> TileOut {
    hold(s, id, make(item, count));
    let work = run(s, id, &|| (), &|ctx| {
        let fx = &mut ctx.out.effects;
        crate::mobs::interact(ctx.lease, ctx.shared, ctx.player, mob, fx);
    });
    work.1
}

// How many of an item the player has.
fn has(s: &mut TestServer, id: i32, name: &str) -> i32 {
    let p = s.game.entities.get(id).and_then(|e| e.player());
    let slots = &p.expect("a player").inventory.slots;
    let same = slots.iter().filter(|i| i.item == item_id(name));
    same.map(|i| i.count).sum()
}

fn full(s: &mut TestServer, cow: i32) -> bool {
    tag(s.game.entities.get(cow).expect("a mooshroom"), STEW).is_some()
}

#[test]
fn bowls_and_flowers_go_to_mooshrooms() {
    let (mut s, id) = server("stews");
    let cow = near(&mut s, id, "minecraft:mooshroom");
    let (bowl, stew) = ("minecraft:bowl", "minecraft:mushroom_stew");
    click(&mut s, id, cow, bowl, 1);
    assert_eq!((has(&mut s, id, bowl), has(&mut s, id, stew)), (0, 1));
    // Only brown ones eat flowers and only one at a time.
    let flower = "minecraft:allium";
    click(&mut s, id, cow, flower, 3);
    assert_eq!(has(&mut s, id, flower), 3);
    let e = s.game.entities.get_mut(cow).expect("a mooshroom");
    e.meta
        .set(mushroom_cow::DATA_TYPE.index, MetaValue::Int(super::BROWN));
    for _ in 0..2 {
        let left = has(&mut s, id, flower).min(3);
        click(&mut s, id, cow, flower, left);
        assert_eq!(has(&mut s, id, flower), 2);
        assert!(full(&mut s, cow));
    }
    click(&mut s, id, cow, bowl, 2);
    assert!(!full(&mut s, cow));
    assert_eq!(has(&mut s, id, bowl), 1);
    let p = s.game.entities.get(id).and_then(|e| e.player());
    let slots = &p.expect("a player").inventory.slots;
    let odd = item_id("minecraft:suspicious_stew");
    let odd = slots.iter().find(|i| i.item == odd).expect("a stew");
    let effects = |v: &ComponentValue| match v {
        ComponentValue::StewEffects(list) => list.first().map(|e| e.duration),
        _ => None,
    };
    let found = odd.components.added.iter().find_map(|c| effects(&c.value));
    assert_eq!(found, Some(60));
}

#[test]
fn creative_players_keep_the_bowl() {
    let (mut s, id) = server("stews-creative");
    let cow = near(&mut s, id, "minecraft:mooshroom");
    let p = s.game.entities.get_mut(id).and_then(|e| e.player_mut());
    p.expect("a player").creative = true;
    let (bowl, stew) = ("minecraft:bowl", "minecraft:mushroom_stew");
    for stews in 1..3 {
        click(&mut s, id, cow, bowl, 1);
        assert_eq!((has(&mut s, id, bowl), has(&mut s, id, stew)), (1, stews));
    }
    let e = s.game.entities.get_mut(cow).expect("a mooshroom");
    e.apply_age(-24_000);
    click(&mut s, id, cow, bowl, 1);
    assert_eq!(has(&mut s, id, stew), 2, "a calf gives no stew");
}

#[test]
fn everyone_but_the_milker_hears_goats_and_cows() {
    let (mut s, id) = server("stews-milk");
    for (kind, screams, name) in [
        ("minecraft:cow", false, "minecraft:entity.cow.milk"),
        ("minecraft:goat", false, "minecraft:entity.goat.milk"),
        (
            "minecraft:goat",
            true,
            "minecraft:entity.goat.screaming.milk",
        ),
    ] {
        let mob = near(&mut s, id, kind);
        let e = s.game.entities.get_mut(mob).expect("a mob");
        e.apply_age(0);
        if kind == "minecraft:goat" {
            let slot = goat::DATA_IS_SCREAMING_GOAT.index;
            e.meta.set(slot, MetaValue::Boolean(screams));
        }
        let out = click(&mut s, id, mob, "minecraft:bucket", 1);
        let heard = out.effects.iter().find_map(|f| match f {
            Effect::SoundExcept { packet, player, .. } if *player == id => {
                Sound::decode(&mut &packet[1..]).ok().map(|s| s.sound)
            }
            _ => None,
        });
        let wanted = sound_id(name).map(Holder::Reference);
        assert_eq!(heard, wanted, "{name}");
        assert_eq!(has(&mut s, id, "minecraft:milk_bucket"), 1);
        s.game.remove_entity(mob, magnetite_entity::Gone::Quiet);
    }
}
