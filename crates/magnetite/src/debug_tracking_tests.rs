// Debug subscriptions past chunk values.

use super::id;
use crate::game::test_server::TestServer;
use magnetite_command::lists::Profile;
use magnetite_protocol::packets::play::{self, DebugEvent, DebugSubscriptionRequest, DebugValue};
use magnetite_protocol::types::VarInt;
use magnetite_protocol::{Decode, Packet};
use magnetite_world::{BlockEntity, ChunkPos};

fn ids(s: &TestServer) -> Vec<i32> {
    let mut v: Vec<i32> = s.game.views.keys().copied().collect();
    v.sort_unstable();
    v
}

fn op(s: &mut TestServer, id: i32) {
    let link = s.game.views[&id].link.clone();
    s.game.lists.lock().op(Profile {
        uuid: link.uuid(),
        name: link.profile.name.clone(),
    });
}

fn subscribe(s: &TestServer, id: i32, subs: &[i32]) {
    let bytes = DebugSubscriptionRequest {
        subscriptions: subs.iter().map(|&i| VarInt(i)).collect(),
    }
    .to_bytes();
    let mut r = bytes.as_slice();
    let pid = magnetite_protocol::read_varint(&mut r).unwrap();
    s.game.views[&id]
        .link
        .inbound
        .push(play::Inbound::Other(pid, r.to_vec()));
}

fn got<P: Packet + Decode>(s: &mut TestServer, i: usize) -> Vec<P> {
    s.packets(i)
        .iter()
        .filter_map(|b| {
            let mut r = b.as_slice();
            let pid = magnetite_protocol::read_varint(&mut r).ok()?;
            (pid == P::ID).then(|| P::decode(&mut r).ok()).flatten()
        })
        .collect()
}

// Two players.
fn server(name: &str, subs: &[i32]) -> (TestServer, Vec<i32>, [i32; 3]) {
    let mut s = TestServer::new(name);
    s.join(0, 2, false);
    s.tick();
    let ids = ids(&s);
    op(&mut s, ids[0]);
    for _ in 0..5 {
        s.tick();
    }
    subscribe(&s, ids[0], subs);
    subscribe(&s, ids[1], subs);
    s.tick();
    s.drain();
    s.game.debug_tick_sample([0; 4]);
    let p = s.game.entities.get(ids[0]).unwrap().pos;
    let feet = [p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32];
    (s, ids, feet)
}

#[test]
fn neighbor_updates_and_game_events_reach_subscribed_operators() {
    use magnetite_entity::gameevent::{Emission, GameEvent};
    let (mut s, _, feet) = server("debug-events", &[id::NEIGHBOR_UPDATES, id::GAME_EVENTS]);
    assert!(s.game.world_info().debug_neighbors);
    let stone = magnetite_data::blocks::default_state("stone").expect("stone");
    let at = [feet[0] + 2, feet[1] + 1, feet[2] + 2];
    s.game.with_level(|l| {
        magnetite_block::set_block(l, at, stone, magnetite_block::flags::ALL);
    });
    let events = got::<DebugEvent>(&mut s, 0);
    let touched: Vec<[i32; 3]> = events
        .iter()
        .filter_map(|e| match &e.event.0 {
            DebugValue::NeighborUpdates(p) => Some([p.x, p.y, p.z]),
            _ => None,
        })
        .collect();
    // The six neighbours of the changed block are what the updater touches.
    assert!(touched.contains(&[at[0], at[1] + 1, at[2]]), "{touched:?}");
    assert!(touched.contains(&[at[0] - 1, at[1], at[2]]), "{touched:?}");
    assert!(got::<DebugEvent>(&mut s, 1).is_empty(), "not an operator");

    // A game event goes out once a listener was in range.
    let sensor = magnetite_data::blocks::default_state("sculk_sensor").expect("sensor");
    let spot = [feet[0] + 3, feet[1], feet[2] + 3];
    {
        let c = s
            .game
            .chunks
            .get_mut(&ChunkPos::new(spot[0] >> 4, spot[2] >> 4))
            .expect("chunk")
            .inner_mut();
        c.set_block(
            (spot[0] & 15) as usize,
            spot[1],
            (spot[2] & 15) as usize,
            sensor,
        );
        c.set_block_entity(
            spot[0] & 15,
            spot[1],
            spot[2] & 15,
            BlockEntity::new("minecraft:sculk_sensor"),
        );
    }
    let near = [
        f64::from(spot[0]) + 2.5,
        f64::from(spot[1]),
        f64::from(spot[2]) + 0.5,
    ];
    s.game
        .queue_game_event(Emission::new(GameEvent::BlockPlace, near));
    s.game.flush_player_events();
    let heard: Vec<_> = got::<DebugEvent>(&mut s, 0)
        .into_iter()
        .filter_map(|e| match e.event.0 {
            DebugValue::GameEvents(g) => Some(g),
            _ => None,
        })
        .collect();
    assert_eq!(heard.len(), 1, "{heard:?}");
    assert_eq!(heard[0].event, GameEvent::BlockPlace.id() as i32);
    assert_eq!([heard[0].x, heard[0].y, heard[0].z], near);
    // Far from every listener nothing goes out.
    let far = [near[0] + 200.0, near[1], near[2]];
    s.game
        .queue_game_event(Emission::new(GameEvent::BlockPlace, far));
    s.game.flush_player_events();
    assert!(got::<DebugEvent>(&mut s, 0).is_empty());

    // Once nobody subscribes the hot paths stop recording.
    subscribe(&s, ids(&s)[0], &[]);
    s.tick();
    s.game.debug_tick_sample([0; 4]);
    assert!(!s.game.world_info().debug_neighbors);
    assert_eq!(s.game.admin.debug_bits, 0);
}
