// Beacon pulses per world.

use super::*;
use crate::cmd_host::bounds_tests::{load_square, pack_world, state};
use crate::game::Game;
use crate::game::test_server::TestServer;
use magnetite_data::dims;
use magnetite_entity::{Aabb, Vec3};
use magnetite_world::{BlockEntity, ChunkPos};

fn pulse(id: u64, dim: u8, primary: Option<&str>, secondary: Option<&str>, levels: i32) -> Pulse {
    Pulse {
        id,
        time: 0,
        dim,
        pos: [0, 64, 0],
        range: f64::from(levels * 10 + 10),
        levels,
        primary: primary.map(str::to_owned),
        secondary: secondary.map(str::to_owned),
        height: 384.0,
    }
}

fn gift(effect: &str, amplifier: i32, ticks: i32) -> Gift {
    Gift {
        beacon: [0, 64, 0],
        effect: effect.to_owned(),
        amplifier,
        ticks,
        primary: true,
    }
}

fn player_box(x: f64, y: f64) -> Aabb {
    Aabb {
        min: Vec3::new(x - 0.3, y, -0.3),
        max: Vec3::new(x + 0.3, y + 1.8, 0.3),
    }
}

#[test]
fn pulses_reach_only_players_of_their_own_world() {
    let speed = Some("minecraft:speed");
    let list = [
        pulse(1, 0, speed, None, 1),
        pulse(2, 7, Some("minecraft:haste"), None, 1),
        pulse(3, 0, None, Some("minecraft:regeneration"), 4),
    ];
    let here = player_box(0.5, 64.0);
    let (newest, got) = pulse_effects(&list, 0, Some(0), &here);
    assert_eq!(newest, 3, "pulses of other worlds are seen too");
    assert_eq!(got, vec![gift("minecraft:speed", 0, 220)]);
    let (_, got) = pulse_effects(&list, 0, Some(7), &here);
    assert_eq!(got, vec![gift("minecraft:haste", 0, 220)]);
    // Spectators are left out.
    assert_eq!(pulse_effects(&list, 0, None, &here), (3, Vec::new()));
    assert_eq!(pulse_effects(&list, 3, Some(0), &here), (3, Vec::new()));
    // The box reaches the build height of the world above the range and nothing past it.
    let top = 64.0 + 1.0 + 20.0 + 384.0;
    assert_eq!(
        pulse_effects(&list, 0, Some(0), &player_box(0.5, top - 1.0))
            .1
            .len(),
        1
    );
    assert!(
        pulse_effects(&list, 0, Some(0), &player_box(0.5, top))
            .1
            .is_empty()
    );
    assert!(
        pulse_effects(&list, 0, Some(0), &player_box(21.5, 64.0))
            .1
            .is_empty()
    );
    // Level four with the same power twice gives level two.
    let strong = [pulse(4, 0, speed, speed, 4)];
    assert_eq!(
        pulse_effects(&strong, 0, Some(0), &here).1,
        vec![gift("minecraft:speed", 1, 340)]
    );
    let two = [pulse(5, 0, speed, Some("minecraft:regeneration"), 4)];
    let both = pulse_effects(&two, 0, Some(0), &here).1;
    assert_eq!(
        both.iter().map(|g| g.primary).collect::<Vec<_>>(),
        [true, false]
    );
}

// A beacon with speed over square layers of iron blocks.
fn build(g: &mut Game, pos: [i32; 3], layers: i32) {
    let iron = state("minecraft:iron_block");
    let mut writes = vec![(pos, state("minecraft:beacon"))];
    for i in 1..=layers {
        for x in pos[0] - i..=pos[0] + i {
            for z in pos[2] - i..=pos[2] + i {
                writes.push(([x, pos[1] - i, z], iron));
            }
        }
    }
    g.set_blocks_with_light(&writes);
    let c = g
        .chunks
        .get_mut(&ChunkPos::new(pos[0] >> 4, pos[2] >> 4))
        .expect("chunk")
        .inner_mut();
    let mut be = BlockEntity::new("minecraft:beacon");
    be.data.insert(
        "primary_effect".into(),
        Tag::String("minecraft:speed".into()),
    );
    c.set_block_entity(pos[0], pos[1], pos[2], be);
}

// Ticks the beacon at a game time that pulses and returns its pulse.
fn tick_at(g: &mut Game, pos: [i32; 3], time: i64) -> Option<(u8, i32, f64)> {
    g.world.game_time = time;
    g.with_level(|l| tick_beacon(l, pos));
    pulses()
        .lock()
        .1
        .iter()
        .find(|p| p.pos == pos && p.time == time)
        .map(|p| (p.dim, p.levels, p.height))
}

fn levels(g: &Game, pos: [i32; 3]) -> Option<i64> {
    // Safe because tests run outside the stages.
    let c = unsafe {
        g.chunks
            .get(&ChunkPos::new(pos[0] >> 4, pos[2] >> 4))?
            .get()
    };
    c.block_entity(pos[0], pos[1], pos[2])?
        .data
        .get("Levels")
        .and_then(Tag::as_i64)
}

#[test]
fn beacons_pulse_in_their_own_world_with_its_blocks_and_height() {
    let mut s = TestServer::new("beacon-worlds");
    let tall = pack_world(&mut s, "beacon_test:tall", -64, 512);
    let low = pack_world(&mut s, "beacon_test:low", 64, 64);
    load_square(&mut s.game, 1);
    s.join(0, 1, false);
    s.ingest();
    let pid = *s.game.views.keys().next().expect("player");
    let p = s.game.entities.get(pid).expect("player").pos;
    let at = [p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32];
    let obsidian = state("minecraft:obsidian");
    let pos = [at[0], -40, at[2]];
    s.game
        .with_dim(tall, |g| {
            load_square(g, 1);
            build(g, pos, 1);
            // A block above the overworld top but inside this world still stops the beam.
            g.set_blocks_with_light(&[([pos[0], 400, pos[2]], obsidian)]);
            assert_eq!(tick_at(g, pos, 80), None);
            assert_eq!(levels(g, pos), None, "no base check while the beam is down");
            g.set_blocks_with_light(&[([pos[0], 400, pos[2]], 0)]);
            assert_eq!(tick_at(g, pos, 160), Some((tall, 1, 512.0)));
            assert_eq!(levels(g, pos), Some(1));
            // A blocked beam keeps the last levels.
            g.set_blocks_with_light(&[([pos[0], 447, pos[2]], obsidian)]);
            assert_eq!(tick_at(g, pos, 240), None);
            assert_eq!(levels(g, pos), Some(1));
            g.set_blocks_with_light(&[([pos[0], 447, pos[2]], 0)]);
            assert!(tick_at(g, pos, 320).is_some());
        })
        .expect("tall world");
    // The overworld player stands inside the tall world pulse box but gets nothing from it.
    s.tick();
    let e = s.game.entities.get(pid).expect("player");
    assert!(
        !crate::survival::effects::has_effect(e, "speed"),
        "a pulse of another world"
    );
    // The base of a short world ends at its own bottom.
    let low_pos = [at[0] + 2, 66, at[2]];
    s.game
        .with_dim(low, |g| {
            load_square(g, 1);
            build(g, low_pos, 2);
            // Open the floor above the beacon so the beam reaches the top at 127.
            let air: Vec<_> = (67..=84)
                .map(|y| ([low_pos[0], y, low_pos[2]], 0))
                .collect();
            g.set_blocks_with_light(&air);
            assert_eq!(tick_at(g, low_pos, 400), Some((low, 2, 64.0)));
            g.set_blocks_with_light(&[([low_pos[0], 127, low_pos[2]], obsidian)]);
            assert_eq!(tick_at(g, low_pos, 480), None);
        })
        .expect("low world");
    // A beacon of the player world reaches the player.
    let here = [at[0] + 3, at[1], at[2]];
    build(&mut s.game, here, 1);
    let time = (s.game.world.game_time / 80 + 1) * 80;
    assert_eq!(
        tick_at(&mut s.game, here, time),
        Some((dims::OVERWORLD, 1, 384.0))
    );
    s.tick();
    let e = s.game.entities.get(pid).expect("player");
    assert!(
        crate::survival::effects::has_effect(e, "speed"),
        "a pulse of its own world"
    );
}

#[test]
fn players_who_join_later_get_no_old_pulses() {
    let mut s = TestServer::new("beacon-late");
    load_square(&mut s.game, 1);
    s.join(0, 1, false);
    s.ingest();
    let pid = *s.game.views.keys().next().expect("player");
    // High above the ground where no other test stands.
    let high = Vec3::new(9.5, 290.0, 9.5);
    s.game.entities.get_mut(pid).expect("player").pos = high;
    let mut old = pulse(0, 0, Some("minecraft:speed"), None, 1);
    old.pos = [9, 290, 9];
    old.range = 8.0;
    {
        let mut all = pulses().lock();
        all.0 += 1;
        old.id = all.0;
        old.time = i64::MAX;
        all.1.push(old);
    }
    s.tick();
    s.tick();
    let e = s.game.entities.get(pid).expect("player");
    let fast = crate::survival::effects::has_effect(e, "speed");
    pulses().lock().1.retain(|x| x.time != i64::MAX);
    assert!(!fast, "the pulse is older than the player");
}
