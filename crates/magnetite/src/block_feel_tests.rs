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

#[test]
fn comparators_read_an_item_frame_behind_a_block() {
    use magnetite_block::{Dir, Level};
    let (mut s, _, y) = world("feel-frame");
    let put = |s: &mut TestServer, x: i32, state: u32| {
        s.game.with_level(|l| {
            magnetite_block::set_block(l, [x, y, 4], state, magnetite_block::flags::ALL);
        });
    };
    let frame = format!(
        "summon item_frame 6 {y} 4 {{Facing:5b,ItemRotation:3b,\
         Item:{{id:\"minecraft:stone\",count:1}}}}"
    );
    put(&mut s, 5, default_of("minecraft:stone"));
    s.game.run_console_capture(&frame);
    let shown = |s: &mut TestServer| {
        let mut found = None;
        s.game
            .with_level(|l| found = l.item_frame_signal([6, y, 4], Dir::East));
        found
    };
    assert_eq!(shown(&mut s), Some(4));
    let comparator = default_of("minecraft:comparator");
    let comparator = magnetite_block::state::with(comparator, "facing", "east");
    put(&mut s, 4, comparator);
    // A change next to it lets the comparator look again.
    put(&mut s, 5, default_of("minecraft:andesite"));
    for _ in 0..6 {
        s.tick();
    }
    let on = magnetite_block::state::flag(s.game.bs([4, y, 4]), "powered");
    assert!(on, "it reads the frame through the stone");
    s.game.run_console_capture(&frame);
    assert_eq!(shown(&mut s), None, "two frames cancel each other out");
}

#[test]
fn slime_blocks_slow_down_what_walks_on_them() {
    let (mut s, id, at) = touching("feel-slime", "minecraft:slime_block", "minecraft:cow");
    let e = s.game.entities.get_mut(id).expect("a cow");
    e.pos.y = f64::from(at[1]) + 1.0;
    e.start_way();
    e.on_ground = true;
    e.vel = Vec3::new(1.0, 0.0, 0.0);
    let now = e.pub_state();
    let shown = s.game.entities.published(id).expect("a cow");
    shown.publish(&now);
    s.feel();
    let vel = s.game.ent(id).expect("a cow").vel;
    assert!((vel.x - 0.4).abs() < 1e-9, "{vel:?}");
}

#[test]
fn growing_snow_lifts_what_stands_on_it() {
    let (mut s, id, at) = touching("feel-snow-lift", "minecraft:snow", "minecraft:cow");
    let e = s.game.entities.get_mut(id).expect("a cow");
    e.pos.y = f64::from(at[1]);
    let one = default_of("minecraft:snow");
    let more = magnetite_block::state::with(one, "layers", "3");
    s.game.with_level(|l| {
        use magnetite_block::Level;
        l.push_entities_up(at, one, more);
        magnetite_block::set_block(l, at, more, magnetite_block::flags::CLIENTS);
    });
    s.tick();
    let y = s.game.ent(id).expect("a cow").pos.y;
    assert!(y >= f64::from(at[1]) + 0.25 - 1e-6, "{y}");
}

#[test]
fn ducking_cats_step_carefully() {
    use magnetite_entity::pose;
    let (mut s, _, y) = world("feel-cats");
    let mut careful = |kind: &str| {
        let at = [4.5, f64::from(y), 4.5];
        let id = s.game.summon(kind, at).expect("a mob");
        let e = s.game.entities.get_mut(id).expect("a mob");
        e.take_pose(pose::CROUCHING);
        crate::block_effects::steps_carefully(e)
    };
    assert!(careful("minecraft:cat"));
    assert!(careful("minecraft:ocelot"));
    assert!(!careful("minecraft:pig"));
}
