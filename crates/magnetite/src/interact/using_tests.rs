// In process checks of horns and food, what others hear and how long they take.

use crate::game::test_server::TestServer;
use magnetite_protocol::packets::play::{self, Inbound, Sound};
use magnetite_protocol::types::Holder;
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
