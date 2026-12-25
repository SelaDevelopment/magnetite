// In process checks of beds.

use super::*;
use crate::game::test_server::TestServer;
use magnetite_block::flags;
use magnetite_block::state::{flag, with};
use magnetite_command::rules::{Value as RuleValue, id as rule};
use magnetite_protocol::packets::play::{Inbound, UseItemOn};
use magnetite_protocol::{Decode, Packet};
use magnetite_text::Content;

const NIGHT: i64 = 18_000;
// A flat world at night with players next to a bed whose head is south of its foot.
fn world(name: &str, players: usize) -> (TestServer, Vec<i32>, [i32; 3]) {
    let mut s = TestServer::new(&format!("sleep-{name}"));
    s.join(0, players, false);
    for _ in 0..3 {
        s.tick();
    }
    let rules = &mut s.game.world.cmd.rules;
    rules.set(rule::SPAWN_MOBS, RuleValue::Bool(false));
    let mut ids: Vec<i32> = s.game.views.keys().copied().collect();
    ids.sort_unstable();
    let y = s.game.spawn[1].floor() as i32;
    let head = [0, y, 1];
    put_bed(&mut s, "red_bed", head);
    s.game.world.set_day_time(NIGHT);
    for &id in &ids {
        place(&mut s, id, Vec3::new(1.5, f64::from(y), 0.5));
    }
    s.tick();
    s.drain();
    (s, ids, head)
}

fn put_bed(s: &mut TestServer, kind: &str, head: [i32; 3]) {
    let bed = magnetite_data::blocks::default_state(kind).expect("bed");
    let bed = with(bed, "facing", "south");
    let foot = [head[0], head[1], head[2] - 1];
    s.game.with_level(|l| {
        // Halves of another bed would take the new ones with them.
        magnetite_block::set_block(l, foot, 0, flags::ALL);
        magnetite_block::set_block(l, head, 0, flags::ALL);
        magnetite_block::set_block(l, foot, with(bed, "part", "foot"), flags::CLIENTS);
        magnetite_block::set_block(l, head, with(bed, "part", "head"), flags::CLIENTS);
    });
}

fn place(s: &mut TestServer, id: i32, at: Vec3) {
    let e = s.game.entities.get_mut(id).expect("player");
    (e.pos, e.vel, e.on_ground) = (at, Vec3::ZERO, true);
    if let Some(p) = e.player_mut() {
        p.awaiting_teleport = None;
    }
}

// Right clicks a bed and runs a tick.
fn click(s: &mut TestServer, id: i32, at: [i32; 3]) {
    let p = UseItemOn {
        hand: 0,
        pos: BlockPos {
            x: at[0],
            y: at[1],
            z: at[2],
        },
        face: 1,
        click_x: 0.5,
        click_y: 0.5,
        click_z: 0.5,
        inside: false,
        world_border: false,
        sequence: 1,
    };
    let bytes = p.to_bytes();
    let mut r = bytes.as_slice();
    let packet = magnetite_protocol::read_varint(&mut r).expect("packet id");
    let inbound = &s.game.views[&id].link.inbound;
    inbound.push(Inbound::Other(packet, r.to_vec()));
    s.tick();
}

// Keys of the translated messages a client got.
fn messages(s: &mut TestServer, index: usize) -> Vec<String> {
    s.packets(index)
        .into_iter()
        .filter_map(|p| {
            let mut r = p.as_slice();
            let id = magnetite_protocol::read_varint(&mut r).ok()?;
            (id == SystemChat::ID).then_some(())?;
            match SystemChat::decode(&mut r).ok()?.message.content {
                Content::Translate { key, .. } => Some(key),
                _ => None,
            }
        })
        .collect()
}

fn sleeping(s: &mut TestServer, id: i32) -> bool {
    let e = s.game.entities.get_mut(id).expect("player");
    state(e).expect("state").sleeping.is_some()
}

#[test]
fn a_player_lies_down_at_night_and_gets_up_beside_the_bed() {
    let (mut s, ids, head) = world("night", 1);
    click(&mut s, ids[0], head);
    assert!(sleeping(&mut s, ids[0]));
    assert!(flag(s.game.bs(head), "occupied"));
    let foot = [head[0], head[1], head[2] - 1];
    assert!(flag(s.game.bs(foot), "occupied"), "both halves are taken");
    let at = s.game.ent(ids[0]).expect("player").pos;
    assert!((at.y - f64::from(head[1]) - 0.6875).abs() < 1e-9, "{at:?}");
    let heard = messages(&mut s, 0);
    assert!(heard.contains(&"block.minecraft.set_spawn".to_owned()));
    assert!(heard.contains(&"sleep.skipping_night".to_owned()));
    wake_up(&mut s.game, ids[0]);
    assert!(!sleeping(&mut s, ids[0]));
    assert!(!flag(s.game.bs(head), "occupied"));
    let at = s.game.ent(ids[0]).expect("player").pos;
    assert_eq!(at.y, f64::from(head[1]));
    assert!((at.x - 0.5).abs() >= 1.0 || !(0.0..2.0).contains(&at.z));
}

#[test]
fn plugins_hear_of_the_turn_beside_the_bed() {
    use crate::plugin_events::{cause, fake};
    use magnetite_jvm::events::TELEPORT;
    let (mut s, ids, head) = world("turn", 1);
    click(&mut s, ids[0], head);
    let causes = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let seen = causes.clone();
    fake::answer(TELEPORT, move |p| {
        let mut r = magnetite_jvm::wire::WireReader::new(p);
        r.int();
        seen.borrow_mut().push(r.int());
        vec![0]
    });
    let e = s.game.entities.get_mut(ids[0]).expect("player");
    e.yaw = 13.0;
    wake_up(&mut s.game, ids[0]);
    fake::forget();
    assert_eq!(causes.take(), [Some(cause::EXIT_BED)]);
    assert_ne!(s.game.ent(ids[0]).expect("player").yaw, 13.0);
}

#[test]
fn the_night_is_over_after_a_hundred_ticks_in_bed() {
    let (mut s, ids, head) = world("skip", 1);
    click(&mut s, ids[0], head);
    for _ in 0..60 {
        s.tick();
    }
    assert!(sleeping(&mut s, ids[0]), "it takes longer");
    for _ in 0..50 {
        s.tick();
    }
    assert!(!sleeping(&mut s, ids[0]));
    assert!(s.game.world.day_time().rem_euclid(24_000) < 200);
}

#[test]
fn a_player_gets_up_when_its_bed_is_gone_or_it_gets_hurt() {
    let (mut s, ids, head) = world("gone", 1);
    click(&mut s, ids[0], head);
    s.game.with_level(|l| {
        magnetite_block::set_block(l, head, 0, flags::ALL);
    });
    s.tick();
    assert!(!sleeping(&mut s, ids[0]));
    put_bed(&mut s, "red_bed", head);
    place(&mut s, ids[0], Vec3::new(1.5, f64::from(head[1]), 0.5));
    click(&mut s, ids[0], head);
    assert!(sleeping(&mut s, ids[0]));
    let mut fx = Vec::new();
    let e = s.game.entities.get_mut(ids[0]).expect("player");
    let src = magnetite_entity::DamageSource::named("generic");
    assert!(crate::survival::damage::hurt_simple(
        e, &src, 1.0, 1_000, &mut fx
    ));
    s.game.apply_effects(fx);
    assert!(!sleeping(&mut s, ids[0]));
    assert!(!flag(s.game.bs(head), "occupied"));
}
