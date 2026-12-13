use crate::game::test_server::TestServer;
use magnetite_protocol::packets::play::{self, SystemChat};
use magnetite_protocol::{Decode, Packet};

// Translation keys of the overlay messages player zero got.
fn overlay_keys(s: &mut TestServer) -> Vec<String> {
    s.packets(0)
        .iter()
        .filter_map(|p| {
            let mut r = p.as_slice();
            let id = magnetite_protocol::read_varint(&mut r).ok()?;
            (id == SystemChat::ID).then_some(())?;
            let c = SystemChat::decode(&mut r).ok()?;
            match (c.overlay, c.message.content) {
                (true, magnetite_text::Content::Translate { key, .. }) => Some(key),
                _ => None,
            }
        })
        .collect()
}

#[test]
fn a_lily_pad_on_water_at_the_top_of_the_world_says_it_is_too_high() {
    let mut s = TestServer::new("lily-pad-limit");
    s.join(0, 1, false);
    s.ingest();
    let pid = *s.game.views.keys().next().expect("player");
    let sp = s.game.spawn;
    let water = [sp[0].floor() as i32, 319, sp[2].floor() as i32];
    let state = magnetite_data::blocks::default_state("minecraft:water").unwrap();
    s.game.set_blocks_with_light(&[(water, state)]);
    s.game.run_console_capture("gamemode creative @a");
    s.game
        .run_console_capture("item replace entity @a weapon.mainhand with minecraft:lily_pad");
    if let Some(e) = s.game.entities.get_mut(pid) {
        crate::game::teleport(
            e,
            [f64::from(water[0]) + 0.5, 320.0, f64::from(water[2]) + 0.5],
        );
        if let Some(p) = e.player_mut() {
            p.awaiting_teleport = None;
        }
        e.pitch = 90.0;
    }
    s.tick();
    s.packets(0);
    let bytes = play::UseItem {
        hand: play::EntityHand::Main,
        sequence: 1,
        yaw: 0.0,
        pitch: 90.0,
    }
    .to_bytes();
    let mut r = bytes.as_slice();
    let id = magnetite_protocol::read_varint(&mut r).unwrap();
    s.game.views[&pid]
        .link
        .inbound
        .push(play::Inbound::Other(id, r.to_vec()));
    s.tick();
    s.tick();
    assert!(overlay_keys(&mut s).contains(&"build.tooHigh".to_owned()));
}
