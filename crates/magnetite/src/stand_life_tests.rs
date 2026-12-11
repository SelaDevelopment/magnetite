// In process checks of armor stands in fire, lava and water, Paper canMove and mannequin eggs.

use super::super::{Val, apply};
use crate::game::test_server::TestServer;
use magnetite_command::rules::{Value, id as rule};
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::{Inbound, UseItemOn};
use magnetite_protocol::types::BlockPos;

fn world(name: &str) -> (TestServer, i32, i32) {
    let mut s = TestServer::new(name);
    s.join(0, 1, false);
    for _ in 0..3 {
        s.tick();
    }
    s.drain();
    s.game
        .world
        .cmd
        .rules
        .set(rule::SPAWN_MOBS, Value::Bool(false));
    s.game.run_command(None, "gamemode creative p0");
    s.game.run_command(None, "weather clear");
    let id = *s.game.views.keys().next().expect("player");
    let y = s.game.spawn[1].floor() as i32;
    (s, id, y)
}

fn ticks(s: &mut TestServer, n: usize) {
    for _ in 0..n {
        s.tick();
    }
}

fn stand(s: &mut TestServer, x: f64, y: i32, z: f64) -> i32 {
    s.game
        .summon("minecraft:armor_stand", [x, f64::from(y), z])
        .expect("stand")
}

fn health(s: &TestServer, id: i32) -> Option<f32> {
    s.game.ent(id).and_then(|e| e.stand_health())
}

fn alive(s: &TestServer, id: i32) -> bool {
    s.game.ent(id).is_some_and(|e| !e.removed)
}

#[test]
fn stands_burn_in_fire_and_after_lava_and_water_puts_them_out() {
    let (mut s, _, y) = world("stand-fire");
    // Fire sets the stand alight, then burns it a little each tick and four points a second.
    let lit = stand(&mut s, 4.5, y, 4.5);
    s.game
        .run_command(None, &format!("setblock 4 {y} 4 minecraft:fire"));
    ticks(&mut s, 2);
    assert!(s.game.ent(lit).and_then(|e| e.stand_fire()).unwrap_or(0) > 0);
    assert!(
        health(&s, lit).unwrap() < 20.0,
        "in fire hurts a burning stand"
    );
    let items = |s: &TestServer| {
        s.game
            .entities
            .ids()
            .into_iter()
            .filter(|&i| {
                s.game
                    .ent(i)
                    .is_some_and(|e| e.kind.name == "minecraft:item")
            })
            .count()
    };
    let before = items(&s);
    ticks(&mut s, 100);
    assert!(!alive(&s, lit), "the stand burned away");
    assert_eq!(items(&s), before, "a burned stand drops no stand item");
    // An invulnerable stand catches fire but takes no damage.
    let tough = stand(&mut s, 8.5, y, 4.5);
    assert!(apply(&mut s.game, tough, "invulnerable", &Val::Long(1)).is_some());
    s.game
        .run_command(None, &format!("setblock 8 {y} 4 minecraft:fire"));
    ticks(&mut s, 30);
    assert_eq!(health(&s, tough), Some(20.0));
    // Lava lights the stand, which only burns once it is out of the lava.
    let dipped = stand(&mut s, 14.5, y, 4.5);
    s.game
        .run_command(None, &format!("setblock 14 {y} 4 minecraft:lava"));
    ticks(&mut s, 60);
    assert!(alive(&s, dipped));
    assert_eq!(health(&s, dipped), Some(20.0), "lava does not hurt a stand");
    assert!(s.game.ent(dipped).and_then(|e| e.stand_fire()).unwrap() > 200);
    s.game
        .run_command(None, &format!("fill 13 {y} 3 15 {y} 5 minecraft:air"));
    ticks(&mut s, 25);
    let burnt = health(&s, dipped).unwrap();
    assert!(
        burnt <= 16.0,
        "out of the lava the fire burns, health {burnt}"
    );
    // Water puts the fire out at once.
    let wet = stand(&mut s, 22.5, y, 4.5);
    assert!(
        s.game
            .entities
            .get_mut(wet)
            .expect("stand")
            .set_stand_fire(100)
    );
    s.game
        .run_command(None, &format!("setblock 22 {y} 4 minecraft:water"));
    ticks(&mut s, 2);
    assert_eq!(s.game.ent(wet).and_then(|e| e.stand_fire()), Some(0));
    // The fire and health stay with the save.
    let saved =
        magnetite_entity::nbt::entity_to_nbt(s.game.entities.get_mut(dipped).expect("stand"))
            .expect("saved");
    let back = magnetite_entity::nbt::entity_from_tag(&saved, 9999).expect("loaded");
    assert_eq!(back.stand_health(), health(&s, dipped));
    assert_eq!(
        back.stand_fire(),
        s.game.ent(dipped).and_then(|e| e.stand_fire())
    );
}

#[test]
fn water_pushes_stands_unless_a_plugin_keeps_them_in_place() {
    let (mut s, _, y) = world("stand-current");
    // A source at x four spreads east and west along the flat ground.
    s.game
        .run_command(None, &format!("setblock 4 {y} 8 minecraft:water"));
    ticks(&mut s, 40);
    let free = stand(&mut s, 6.5, y, 8.5);
    let held = stand(&mut s, 6.5, y, 8.5);
    assert!(apply(&mut s.game, held, "can_move", &Val::Long(0)).is_some());
    assert_eq!(
        super::super::read(&s.game, s.game.ent(held).expect("stand"), "can_move"),
        Some(Val::Long(0))
    );
    ticks(&mut s, 40);
    let fx = s.game.ent(free).expect("stand").pos.x;
    let hx = s.game.ent(held).expect("stand").pos.x;
    assert!(fx > 7.0, "the current carried the stand east to {fx}");
    assert!((hx - 6.5).abs() < 1.0e-9, "the held stand stayed at {hx}");
    // Held in the air it does not fall either, and it may move again later.
    let high = stand(&mut s, 2.5, y + 4, 2.5);
    assert!(apply(&mut s.game, high, "can_move", &Val::Long(0)).is_some());
    ticks(&mut s, 20);
    assert_eq!(s.game.ent(high).expect("stand").pos.y, f64::from(y + 4));
    assert!(apply(&mut s.game, high, "can_move", &Val::Long(1)).is_some());
    ticks(&mut s, 40);
    assert!((s.game.ent(high).expect("stand").pos.y - f64::from(y)).abs() < 0.01);
}

#[test]
fn pistons_skip_stands_a_plugin_keeps_in_place() {
    let (mut s, _, y) = world("stand-piston");
    let push = |s: &mut TestServer, z: i32, keep: bool| {
        s.game.run_command(
            None,
            &format!("setblock 4 {y} {z} minecraft:piston[facing=east]"),
        );
        let id = stand(s, 5.5, y, f64::from(z) + 0.5);
        if keep {
            assert!(apply(&mut s.game, id, "can_move", &Val::Long(0)).is_some());
        }
        s.game.run_command(
            None,
            &format!("setblock 3 {y} {z} minecraft:redstone_block"),
        );
        id
    };
    let moved = push(&mut s, 12, false);
    let kept = push(&mut s, 16, true);
    ticks(&mut s, 10);
    let mx = s.game.ent(moved).expect("stand").pos.x;
    let kx = s.game.ent(kept).expect("stand").pos.x;
    assert!(mx > 6.0, "the piston pushed the stand to {mx}");
    assert!((kx - 5.5).abs() < 1.0e-9, "the held stand stayed at {kx}");
}

// Right clicks the top of a block with the main hand, like a client.
fn click(s: &mut TestServer, pid: i32, at: [i32; 3]) {
    let p = UseItemOn {
        hand: 0,
        pos: BlockPos {
            x: at[0],
            y: at[1],
            z: at[2],
        },
        face: 1,
        click_x: 0.5,
        click_y: 1.0,
        click_z: 0.5,
        inside: false,
        world_border: false,
        sequence: 1,
    };
    let bytes = p.to_bytes();
    let mut r = bytes.as_slice();
    let id = magnetite_protocol::read_varint(&mut r).expect("packet id");
    s.game.views[&pid]
        .link
        .inbound
        .push(Inbound::Other(id, r.to_vec()));
    ticks(s, 3);
}

fn mannequin_at(s: &TestServer, x: i32, z: i32) -> Option<i32> {
    s.game.entities.ids().into_iter().find(|&i| {
        s.game.ent(i).is_some_and(|e| {
            e.kind.name == "minecraft:mannequin"
                && e.pos.x.floor() as i32 == x
                && e.pos.z.floor() as i32 == z
        })
    })
}

fn profile_name(s: &TestServer, id: i32) -> Option<String> {
    match s.game.ent(id)?.mannequin_profile().profile {
        magnetite_protocol::types::ProfileData::Full(g) => Some(g.name),
        magnetite_protocol::types::ProfileData::Partial(g) => g.name,
    }
}

#[test]
fn spawn_eggs_give_mannequins_their_profile_and_data() {
    let (mut s, pid, y) = world("stand-egg");
    if let Some(p) = s.game.entities.get_mut(pid).and_then(|e| e.player_mut()) {
        p.awaiting_teleport = None;
    }
    let ground = y - 1;
    // A profile component on an egg that spawns a mannequin, like applyImplicitComponents.
    s.game.run_command(
        None,
        "item replace entity p0 weapon.mainhand with minecraft:pig_spawn_egg[entity_data={id:\"minecraft:mannequin\"},profile={name:\"Steve\"},custom_name=\"Shopkeeper\"]",
    );
    click(&mut s, pid, [3, ground, 3]);
    let first = mannequin_at(&s, 3, 3).expect("the egg made a mannequin");
    assert_eq!(profile_name(&s, first).as_deref(), Some("Steve"));
    let named = s.game.ent(first).and_then(|e| {
        match e
            .meta
            .get(magnetite_data::entity_data::entity::DATA_CUSTOM_NAME.index)
        {
            Some(magnetite_protocol::types::MetaValue::OptionalComponent(Some(c))) => {
                Some(c.plain_text())
            }
            _ => None,
        }
    });
    assert_eq!(named.as_deref(), Some("Shopkeeper"));
    // Entity data merges over the new mannequin after the components, like updateCustomEntityTag.
    s.game.run_command(
        None,
        "item replace entity p0 weapon.mainhand with minecraft:pig_spawn_egg[entity_data={id:\"minecraft:mannequin\",profile:{name:\"Alex\"},immovable:1b,hide_description:1b},profile={name:\"Steve\"}]",
    );
    // Within reach of the player at the spawn, like the block interaction range.
    click(&mut s, pid, [-3, ground, 3]);
    let second = mannequin_at(&s, -3, 3).expect("the second egg made a mannequin");
    assert_eq!(profile_name(&s, second).as_deref(), Some("Alex"));
    let e = s.game.ent(second).expect("mannequin");
    assert!(e.mannequin_immovable());
    assert_eq!(e.mannequin_description(), None);
    assert_ne!(e.uuid, uuid::Uuid::nil());
    // A plain pig egg still makes a pig.
    s.game.run_command(
        None,
        "item replace entity p0 weapon.mainhand with minecraft:pig_spawn_egg",
    );
    let pigs = |s: &TestServer| {
        s.game
            .entities
            .ids()
            .into_iter()
            .filter(|&i| {
                s.game
                    .ent(i)
                    .is_some_and(|e| e.kind.name == "minecraft:pig")
            })
            .count()
    };
    let before = pigs(&s);
    click(&mut s, pid, [3, ground, -3]);
    assert_eq!(pigs(&s), before + 1);
}
