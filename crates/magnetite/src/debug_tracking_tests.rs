// Debug subscriptions past chunk values, on a test server with detached links.

use super::id;
use crate::game::test_server::TestServer;
use magnetite_command::lists::Profile;
use magnetite_protocol::packets::play::{
    self, DebugBlockValue, DebugEntityValue, DebugEvent, DebugSubscriptionRequest, DebugUpdate,
    DebugValue,
};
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

// Two players, the first an operator, asking for the same subscriptions, ticked until views fill.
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
    // Like vanilla, the six neighbours of the changed block are what the updater touches.
    assert!(touched.contains(&[at[0], at[1] + 1, at[2]]), "{touched:?}");
    assert!(touched.contains(&[at[0] - 1, at[1], at[2]]), "{touched:?}");
    assert!(got::<DebugEvent>(&mut s, 1).is_empty(), "not an operator");

    // A game event goes out once a listener was in range, here a sculk sensor.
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

#[test]
fn points_of_interest_village_sections_and_hives_follow_changes() {
    let (mut s, _, feet) = server(
        "debug-pois",
        &[id::POIS, id::VILLAGE_SECTIONS, id::BEE_HIVES],
    );
    assert!(s.game.dims.cur.pois.debug_log.is_some());
    s.drain();
    let composter = magnetite_data::blocks::default_state("composter").expect("composter");
    let at = [feet[0] + 3, feet[1], feet[2] + 1];
    s.game.with_level(|l| {
        magnetite_block::set_block(l, at, composter, magnetite_block::flags::ALL);
    });
    s.game.debug_tick_sample([0; 4]);
    let values = got::<DebugBlockValue>(&mut s, 0);
    let poi = values
        .iter()
        .find_map(|v| match &v.update {
            DebugUpdate::Set(DebugValue::Pois(p)) => Some(p.clone()),
            _ => None,
        })
        .expect("the composter point of interest");
    assert_eq!([poi.pos.x, poi.pos.y, poi.pos.z], at);
    assert_eq!(poi.free_ticket_count, 1);
    let farmer = magnetite_data::registries::POINT_OF_INTEREST_TYPE
        .id("minecraft:farmer")
        .unwrap() as i32;
    assert_eq!(poi.poi_type, farmer);
    // An unclaimed job site makes no village yet.
    assert!(
        !values
            .iter()
            .any(|v| matches!(v.update, DebugUpdate::Set(DebugValue::VillageSections)))
    );
    assert!(
        got::<DebugBlockValue>(&mut s, 1).is_empty(),
        "not an operator"
    );

    // A villager claims it, the free tickets drop and the sections around become a village.
    assert!(s.game.dims.cur.pois.take(at));
    s.game.debug_tick_sample([0; 4]);
    let values = got::<DebugBlockValue>(&mut s, 0);
    assert!(values.iter().any(|v| matches!(
        &v.update,
        DebugUpdate::Set(DebugValue::Pois(p)) if p.free_ticket_count == 0
    )));
    let sections: Vec<[i32; 3]> = values
        .iter()
        .filter(|v| matches!(v.update, DebugUpdate::Set(DebugValue::VillageSections)))
        .map(|v| [v.pos.x, v.pos.y, v.pos.z])
        .collect();
    let center = [
        (at[0] >> 4) * 16 + 8,
        (at[1] >> 4) * 16 + 8,
        (at[2] >> 4) * 16 + 8,
    ];
    assert!(sections.contains(&center), "{sections:?}");
    assert!(sections.len() >= 9, "{sections:?}");

    // Breaking it clears the point of interest.
    s.game.with_level(|l| {
        magnetite_block::set_block(l, at, 0, magnetite_block::flags::ALL);
    });
    s.game.debug_tick_sample([0; 4]);
    let values = got::<DebugBlockValue>(&mut s, 0);
    assert!(
        values.iter().any(|v| [v.pos.x, v.pos.y, v.pos.z] == at
            && matches!(v.update, DebugUpdate::Clear(id::POIS)))
    );

    // A hive reports its block, bees and honey, and clears once it is gone.
    let hive_state = magnetite_data::blocks::default_state("beehive").expect("beehive");
    let hive = [feet[0] - 2, feet[1], feet[2] - 2];
    let cell = ChunkPos::new(hive[0] >> 4, hive[2] >> 4);
    {
        let c = s.game.chunks.get_mut(&cell).expect("chunk").inner_mut();
        c.set_block(
            (hive[0] & 15) as usize,
            hive[1],
            (hive[2] & 15) as usize,
            hive_state,
        );
        c.set_block_entity(
            hive[0] & 15,
            hive[1],
            hive[2] & 15,
            BlockEntity::new("minecraft:beehive"),
        );
    }
    s.game.debug_tick_sample([0; 4]);
    let values = got::<DebugBlockValue>(&mut s, 0);
    let info = values
        .iter()
        .find_map(|v| match &v.update {
            DebugUpdate::Set(DebugValue::BeeHives(h)) if [v.pos.x, v.pos.y, v.pos.z] == hive => {
                Some(h.clone())
            }
            _ => None,
        })
        .expect("the hive value");
    assert_eq!(
        info.block,
        magnetite_block::state::block_id(hive_state) as i32
    );
    assert_eq!(
        (info.occupant_count, info.honey_level, info.sedated),
        (0, 0, false)
    );
    s.game.debug_tick_sample([0; 4]);
    assert!(
        got::<DebugBlockValue>(&mut s, 0).is_empty(),
        "nothing changed"
    );
    s.game
        .chunks
        .get_mut(&cell)
        .expect("chunk")
        .inner_mut()
        .remove_block_entity(hive[0] & 15, hive[1], hive[2] & 15);
    s.game.debug_tick_sample([0; 4]);
    assert!(
        got::<DebugBlockValue>(&mut s, 0)
            .iter()
            .any(|v| matches!(v.update, DebugUpdate::Clear(id::BEE_HIVES)))
    );
}

#[test]
fn entity_values_go_to_operators_tracking_the_mob() {
    let (mut s, ids, feet) = server("debug-entities", &[id::GOAL_SELECTORS, id::BRAINS]);
    s.game.console_line(&format!(
        "summon minecraft:zombie {} {} {}",
        feet[0] + 3,
        feet[1],
        feet[2] + 3
    ));
    s.game.console_line(&format!(
        "summon minecraft:villager {} {} {}",
        feet[0] - 3,
        feet[1],
        feet[2] - 3
    ));
    for _ in 0..5 {
        s.tick();
    }
    s.drain();
    let zombie = s
        .game
        .entities
        .ids()
        .into_iter()
        .find(|&e| {
            s.game
                .entities
                .get(e)
                .is_some_and(|e| e.kind.name == "minecraft:zombie")
        })
        .expect("the zombie");
    assert!(s.game.views[&ids[0]].tracks(zombie));
    s.game.debug_tick_sample([0; 4]);
    let values = got::<DebugEntityValue>(&mut s, 0);
    let goals = values
        .iter()
        .find_map(|v| match &v.update {
            DebugUpdate::Set(DebugValue::GoalSelectors(g)) if v.entity_id == zombie => {
                Some(g.clone())
            }
            _ => None,
        })
        .expect("zombie goals");
    assert!(!goals.goals.is_empty());
    assert!(
        goals.goals.iter().all(|g| g.name.ends_with("Goal")),
        "{goals:?}"
    );
    let brain = values
        .iter()
        .find_map(|v| match &v.update {
            DebugUpdate::Set(DebugValue::Brains(b)) => Some(b.clone()),
            _ => None,
        })
        .expect("the villager brain");
    assert!(brain.activities.first().is_some_and(|a| a == "core"));
    assert!(!brain.name.is_empty());
    assert!(
        !values.iter().any(|v| v.entity_id == zombie
            && matches!(v.update, DebugUpdate::Set(DebugValue::Brains(_)))),
        "a zombie keeps no brain"
    );
    assert!(
        got::<DebugEntityValue>(&mut s, 1).is_empty(),
        "not an operator"
    );
}

#[test]
fn entity_names_follow_the_vanilla_generator() {
    // java.util.Random seeded with the uuid hash shifted by two picks 25 and 25.
    let uuid = uuid::Uuid::from_u128(0x1234_5678_9abc_def0_1122_3344_5566_7788);
    assert_eq!(super::entity_name(uuid), "StinkEar");
}
