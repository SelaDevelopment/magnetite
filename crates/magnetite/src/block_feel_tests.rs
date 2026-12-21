// Plants, honey, snow and fire act on what touches them.

use crate::game::test_server::TestServer;
use crate::mob_world::tests::world;
use magnetite_block::state::default_of;
use magnetite_entity::Vec3;
use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};

// Puts a block near the player and a still entity into it.
fn touching(name: &str, block: &str, kind: &str) -> (TestServer, i32, [i32; 3]) {
    let (mut s, _, y) = world(name);
    let at = [4, y, 4];
    s.game.with_level(|l| {
        magnetite_block::set_block(l, at, default_of(block), magnetite_block::flags::CLIENTS);
    });
    let pos = [4.5, f64::from(y) + 0.05, 4.5];
    let id = s.game.summon(kind, pos).expect("an entity");
    fake::listen();
    fake::clear_answers();
    fake::fired();
    (s, id, at)
}

// Moves a player and lets the block scan see it.
fn stand(s: &mut TestServer, id: i32, pos: Vec3) {
    let e = s.game.entities.get_mut(id).expect("a player");
    e.pos = pos;
    e.start_way();
    e.on_ground = false;
    let now = e.pub_state();
    s.game
        .entities
        .published(id)
        .expect("a player")
        .publish(&now);
}

fn told(id: u16) -> bool {
    fake::fired().iter().any(|f| f.0 == id)
}

fn has(s: &TestServer, id: i32, effect: &str) -> bool {
    s.game.ent(id).expect("an entity").has_mob_effect(effect)
}

#[test]
fn a_ravager_tramples_crops_and_a_cow_walks_through() {
    let (mut s, _, at) = touching("feel-crops", "minecraft:wheat", "minecraft:cow");
    s.feel();
    assert!(told(ids::INSIDE_BLOCK));
    assert_eq!(s.game.bs(at), default_of("minecraft:wheat"));

    let (mut s, _, at) = touching("feel-trample", "minecraft:wheat", "minecraft:ravager");
    fake::answer(ids::ENTITY_CHANGE_BLOCK, vec![CANCELLED]);
    s.feel();
    assert_eq!(s.game.bs(at), default_of("minecraft:wheat"));
    fake::clear_answers();
    s.game.run_console_capture("gamerule mob_griefing false");
    s.feel();
    assert!(told(ids::ENTITY_CHANGE_BLOCK));
    assert_eq!(s.game.bs(at), default_of("minecraft:wheat"));
    s.game.run_console_capture("gamerule mob_griefing true");
    s.feel();
    assert_eq!(s.game.bs(at), 0);
}

#[test]
fn boats_break_lily_pads() {
    let (mut s, _, at) = touching("feel-lily", "minecraft:lily_pad", "minecraft:oak_boat");
    s.feel();
    assert_eq!(s.game.bs(at), 0);
}

#[test]
fn wither_roses_and_open_eyeblossoms_give_effects() {
    let (mut s, cow, _) = touching("feel-rose", "minecraft:wither_rose", "minecraft:cow");
    s.game.run_console_capture("difficulty peaceful");
    s.feel();
    assert!(!has(&s, cow, "wither"));
    s.game.run_console_capture("difficulty normal");
    s.feel();
    assert!(has(&s, cow, "wither"));

    let open = "minecraft:open_eyeblossom";
    let (mut s, bee, _) = touching("feel-bee", open, "minecraft:bee");
    s.feel();
    assert!(has(&s, bee, "poison"));
    let shut = "minecraft:closed_eyeblossom";
    let (mut s, bee, _) = touching("feel-shut", shut, "minecraft:bee");
    s.feel();
    assert!(!has(&s, bee, "poison") && told(ids::INSIDE_BLOCK));
}

#[test]
fn blocks_never_touch_a_vex_or_a_spectator() {
    let (mut s, _, _) = touching("feel-vex", "minecraft:wither_rose", "minecraft:vex");
    s.feel();
    assert!(!told(ids::INSIDE_BLOCK));
    let id = *s.game.views.keys().next().expect("a player");
    let y = f64::from(s.game.spawn[1].floor() as i32);
    s.game.run_console_capture("kill @e[type=vex]");
    s.game.run_console_capture("gamemode spectator @a");
    stand(&mut s, id, Vec3::new(4.5, y, 4.5));
    fake::fired();
    s.feel();
    assert!(!told(ids::INSIDE_BLOCK));
}

#[test]
fn a_player_slides_down_honey_without_falling() {
    let (mut s, id, y) = world("feel-honey");
    let at = [4, y + 3, 4];
    s.game.with_level(|l| {
        magnetite_block::set_block(
            l,
            at,
            default_of("minecraft:honey_block"),
            magnetite_block::flags::CLIENTS,
        );
    });
    // Pressed against the side of the block.
    let side = Vec3::new(5.0 - 0.0625 + 0.3, f64::from(at[1]) + 0.4, 4.5);
    stand(&mut s, id, side);
    let p = s.game.entities.get_mut(id).expect("a player");
    p.fall_distance = 12.0;
    p.player_mut().expect("a player").survival.fell = -0.4;
    s.feel();
    assert_eq!(s.game.ent(id).expect("a player").fall_distance, 0.0);
}

#[test]
fn a_plugin_keeps_a_player_from_burning_in_fire() {
    let (mut s, id, y) = world("feel-fire");
    let at = [4, y, 4];
    s.game.with_level(|l| {
        magnetite_block::set_block(
            l,
            at,
            default_of("minecraft:fire"),
            magnetite_block::flags::CLIENTS,
        );
    });
    stand(&mut s, id, Vec3::new(4.5, f64::from(y), 4.5));
    let burns = |s: &TestServer| {
        let e = s.game.ent(id).expect("a player");
        e.player().expect("a player").survival.fire_ticks > 0
    };
    let stay = |s: &mut TestServer, ticks: u32| {
        for _ in 0..ticks {
            s.game.tick += 1;
            s.feel();
        }
    };
    fake::listen();
    fake::answer(ids::INSIDE_BLOCK, vec![CANCELLED]);
    stay(&mut s, 30);
    assert!(!burns(&s));
    fake::clear_answers();
    stay(&mut s, 19);
    assert!(!burns(&s), "fire takes a second to catch on");
    stay(&mut s, 1);
    assert!(burns(&s));
}

#[test]
fn powder_snow_slows_a_mob_and_flies_up_around_it() {
    use magnetite_protocol::Packet;
    use magnetite_protocol::packets::play::LevelParticles;
    let (mut s, cow, at) = touching("feel-snow", "minecraft:powder_snow", "minecraft:cow");
    s.feel();
    let stuck = s.game.ent(cow).expect("a cow").stuck;
    assert_eq!(stuck, Vec3::new(0.9, 1.5, 0.9));
    s.drain();
    s.game.snowflake(cow, f64::from(at[1] + 1));
    s.tick();
    let flake = s.packets(0).into_iter().any(|b| {
        magnetite_protocol::read_varint(&mut b.as_slice()).ok() == Some(LevelParticles::ID)
    });
    assert!(flake);
}
