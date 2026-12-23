// Checks of the server and world settings plugins change.

use super::setting;
use crate::game::test_server::TestServer;
use crate::plugin_client::{border, sub as client};
use crate::plugin_player::{act, bit, rec, sub as player};
use crate::plugin_server::sub;
use crate::world_access;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_protocol::packets::play::{
    self, SetBorderLerpSize, SetBorderSize, SetDefaultSpawnPosition,
};
use magnetite_protocol::{Decode, Packet};

fn record(build: impl FnOnce(&mut WireWriter)) -> Vec<u8> {
    let mut w = WireWriter::new();
    build(&mut w);
    w.finish()
}

// One server call of a plugin.
fn call(s: &TestServer, main: bool, build: impl FnOnce(&mut WireWriter)) -> Result<Vec<u8>, i32> {
    let bytes = record(build);
    let mut out = WireWriter::new();
    if main {
        world_access::bind(&s.game);
    }
    let r = s
        .game
        .host
        .plugin_server(&mut WireReader::new(&bytes), &mut out);
    world_access::unbind();
    r.map(|()| out.finish())
}

fn set(s: &TestServer, main: bool, field: i32, value: i32) -> Result<(), i32> {
    call(s, main, |w| {
        w.int(sub::SETTINGS).int(field).int(value);
    })
    .map(|_| ())
}

// The numbers and the message of the running server.
fn running(s: &TestServer, main: bool) -> ([i32; 7], String) {
    let out = call(s, main, |w| {
        w.int(sub::RUNNING);
    })
    .expect("state");
    let mut r = WireReader::new(&out);
    let numbers = std::array::from_fn(|_| r.int().expect("number"));
    (numbers, r.str().expect("message").to_owned())
}

fn saved(s: &TestServer, line: &str) -> bool {
    let path = s.game.config.server_dir.join("server.properties");
    std::fs::read_to_string(path).is_ok_and(|t| t.lines().any(|l| l == line))
}

#[test]
fn settings_land_at_once_on_the_main_thread_and_later_from_others() {
    let mut s = TestServer::new("settings-land");
    let path = s.game.config.server_dir.join("server.properties");
    std::fs::write(path, "").expect("properties");
    set(&s, true, setting::SPAWN_PROTECTION, 3).expect("protection");
    set(&s, true, setting::IDLE_TIMEOUT, 7).expect("idle");
    set(&s, true, setting::GAME_MODE, 2).expect("mode");
    assert_eq!(s.game.config.spawn_protection, 3);
    assert_eq!(s.game.world.idle_timeout, 7);
    assert_eq!(s.game.world.default_game_mode.name(), "adventure");
    assert!(saved(&s, "spawn-protection=3") && saved(&s, "player-idle-timeout=7"));
    assert_eq!(set(&s, true, setting::GAME_MODE, 9), Err(-1));
    assert_eq!(set(&s, true, 99, 1), Err(-1));

    set(&s, false, setting::PAUSE_SECONDS, 11).expect("pause");
    assert_eq!(running(&s, false).0[3], 11, "the queued value shows");
    assert_ne!(s.game.config.pause_when_empty_seconds, 11);
    s.game.apply_server_ops();
    assert_eq!(s.game.config.pause_when_empty_seconds, 11);
    assert_eq!(running(&s, true).0[..5], [0, 3, 7, 11, 2]);
}

#[test]
fn the_server_list_message_changes_for_now_or_for_good() {
    let s = TestServer::new("settings-motd");
    let path = s.game.config.server_dir.join("server.properties");
    std::fs::write(path, "").expect("properties");
    call(&s, true, |w| {
        w.int(sub::MOTD).int(0).str("§aHello");
    })
    .expect("legacy");
    assert!(running(&s, true).1.contains("Hello"));
    assert_eq!(s.game.config.motd, "§aHello");
    assert!(saved(&s, "motd=§aHello") || saved(&s, "motd=\\u00A7aHello"));
    call(&s, true, |w| {
        w.int(sub::MOTD).int(1).str(r#"{"text":"Event"}"#);
    })
    .expect("component");
    s.game.sync_live();
    assert!(running(&s, true).1.contains("Event"));
    assert_eq!(s.game.config.motd, "§aHello", "only the shown one changes");
}

#[test]
fn a_plugin_keeps_an_empty_server_awake() {
    let mut s = TestServer::new("settings-awake");
    set(&s, true, setting::PAUSE_SECONDS, 1).expect("pause");
    for _ in 0..25 {
        s.game.paused_for_empty(false);
    }
    assert_eq!(running(&s, true).0[0], 1, "an empty server pauses");
    set(&s, true, setting::KEEP_AWAKE, 1).expect("awake");
    assert!(!s.game.paused_for_empty(false));
    assert_eq!(running(&s, true).0[0], 0);
}

#[test]
fn players_without_a_bed_appear_in_the_respawn_world() {
    let mut s = TestServer::new("settings-respawn");
    s.join(0, 1, false);
    s.tick();
    let id = *s.game.views.keys().next().expect("player");
    assert_eq!(s.game.respawn_target(id).0, 0);
    set(&s, true, setting::RESPAWN_WORLD, 1).expect("world");
    let (dim, spot, lost) = s.game.respawn_target(id);
    assert_eq!((dim, lost), (1, false));
    assert!(spot.pos.iter().all(|v| v.abs() < 1.0e6), "{spot:?}");
    assert_eq!(s.game.saved_place(None).world, 1);
    set(&s, true, setting::RESPAWN_WORLD, 77).expect("unknown");
    assert_eq!(
        running(&s, true).0[6],
        1,
        "an unknown world changes nothing"
    );
}

#[test]
fn one_world_leaves_the_automatic_save() {
    let mut s = TestServer::new("settings-autosave");
    s.game.world.autosave = true;
    s.game.publish_worlds();
    s.game.apply_server_ops();
    let host = s.game.host.clone();
    host.set_autosave(1, false).expect("off");
    assert!(host.autosaves(0) && !host.autosaves(1));
    s.game.apply_server_ops();
    assert!(host.autosaves(0) && !host.autosaves(1));
    // One world in while the save is off leaves the others out.
    s.game.world.autosave = false;
    s.game.apply_server_ops();
    host.set_autosave(1, true).expect("on");
    s.game.apply_server_ops();
    assert!(s.game.world.autosave);
    s.game.apply_server_ops();
    assert!(host.autosaves(1) && !host.autosaves(0));
}

fn joined(name: &str, n: usize) -> (TestServer, Vec<i32>) {
    let mut s = TestServer::new(name);
    s.join(0, n, false);
    for _ in 0..5 {
        s.tick();
    }
    let mut ids: Vec<i32> = s.game.views.keys().copied().collect();
    ids.sort_unstable();
    (s, ids)
}

fn sent<P: Packet + Decode>(s: &mut TestServer) -> Vec<P> {
    let all = s.packets(0);
    let read = |p: &std::sync::Arc<Vec<u8>>| {
        let mut r = p.as_slice();
        let id = magnetite_protocol::read_varint(&mut r).ok()?;
        (id == P::ID).then_some(())?;
        P::decode(&mut r).ok()
    };
    all.iter().filter_map(read).collect()
}

fn show(s: &TestServer, id: i32, op: i32, build: impl FnOnce(&mut WireWriter)) -> Result<(), i32> {
    let bytes = record(|w| {
        w.int(id).int(op);
        build(w);
    });
    s.game.host.plugin_client(&mut WireReader::new(&bytes))
}

#[test]
fn a_player_gets_a_border_and_a_compass_of_its_own() {
    let (mut s, ids) = joined("settings-border", 1);
    let bits = |v: f64| v.to_bits() as i64;
    s.drain();
    show(&s, ids[0], client::BORDER, |w| {
        w.int(border::SIZE).long(bits(64.0));
    })
    .expect("size");
    assert_eq!(sent::<SetBorderSize>(&mut s)[0].size, 64.0);
    show(&s, ids[0], client::BORDER, |w| {
        w.int(border::LERP)
            .long(bits(64.0))
            .long(bits(8.0))
            .long(40);
    })
    .expect("change");
    let moving = sent::<SetBorderLerpSize>(&mut s);
    assert_eq!((moving[0].new_size, moving[0].lerp_time), (8.0, 40));
    assert_eq!(
        show(&s, ids[0], client::BORDER, |w| {
            w.int(9);
        }),
        Err(-1)
    );
    show(&s, ids[0], client::COMPASS, |w| {
        w.str("minecraft:the_nether")
            .int(5)
            .int(6)
            .int(7)
            .long(bits(90.0))
            .long(0);
    })
    .expect("compass");
    let to = sent::<SetDefaultSpawnPosition>(&mut s);
    assert_eq!(to[0].pos.dimension, "minecraft:the_nether");
    assert_eq!((to[0].pos.pos.x, to[0].yaw), (5, 90.0));
}

fn write(s: &mut TestServer, id: i32, op: i32, build: impl FnOnce(&mut WireWriter)) {
    let bytes = record(|w| {
        w.int(id).int(op);
        build(w);
    });
    let mut out = WireWriter::new();
    let host = &s.game.host;
    host.plugin_player(&mut WireReader::new(&bytes), &mut out)
        .expect("player call");
    s.game.apply_player_ops();
}

#[test]
fn the_inventory_goes_out_again_when_a_plugin_asks() {
    let (mut s, ids) = joined("settings-refresh", 1);
    s.tick();
    s.drain();
    s.tick();
    assert!(sent::<play::ContainerSetContent>(&mut s).is_empty());
    write(&mut s, ids[0], player::ACTION, |w| {
        w.int(act::REFRESH_MENU).int(0).bytes(&[]);
    });
    s.tick();
    s.tick();
    let full = sent::<play::ContainerSetContent>(&mut s);
    assert_eq!(full.len(), 1);
    assert_eq!(full[0].container_id, 0);
}

#[test]
fn a_left_out_player_does_not_hold_up_the_night() {
    let (mut s, ids) = joined("settings-sleep", 2);
    s.game.run_command(None, "time set midnight");
    s.tick();
    let sleeper = ids[0];
    write(&mut s, ids[1], player::WRITE, |w| {
        w.int(rec::FLAGS).long(bit::SLEEP_IGNORED << 1 | 1);
    });
    s.tick();
    assert!(s.game.world.day_time().rem_euclid(24_000) > 13_000);
    let at = s.game.ent(sleeper).expect("player").pos;
    let head = [
        at.x.floor() as i32 + 1,
        at.y.floor() as i32,
        at.z.floor() as i32,
    ];
    let [x, y, z] = head;
    let foot = z - 1;
    s.game.run_command(
        None,
        &format!("setblock {x} {y} {foot} red_bed[part=foot,facing=south]"),
    );
    s.game.run_command(
        None,
        &format!("setblock {x} {y} {z} red_bed[part=head,facing=south]"),
    );
    write(&mut s, sleeper, player::ACTION, |w| {
        w.int(act::SLEEP).int(4);
        for v in [x, y, z, 1] {
            w.long(i64::from(v));
        }
        w.bytes(&[]);
    });
    for _ in 0..115 {
        s.tick();
    }
    assert!(
        s.game.world.day_time().rem_euclid(24_000) < 1_000,
        "morning"
    );
}

#[test]
fn a_chunk_goes_out_again_and_block_entities_are_counted() {
    let (mut s, ids) = joined("settings-chunk", 1);
    for _ in 0..40 {
        s.tick();
    }
    let at = s.game.ent(ids[0]).expect("player").pos;
    let (x, y, z) = (
        at.x.floor() as i32,
        at.y.floor() as i32,
        at.z.floor() as i32,
    );
    let count = |s: &TestServer| {
        let bytes = record(|w| {
            w.int(crate::host_level::settings::TILES);
        });
        let mut out = WireWriter::new();
        world_access::bind(&s.game);
        let op = crate::host_level::op::WORLD_SETTINGS;
        let mut r = WireReader::new(&bytes);
        s.game
            .host
            .level_call(op, 0, &mut r, &mut out)
            .expect("count");
        world_access::unbind();
        let out = out.finish();
        let mut r = WireReader::new(&out);
        [r.int().expect("all"), r.int().expect("ticking")]
    };
    let before = count(&s);
    for (dx, name) in [(1, "chest"), (2, "furnace")] {
        s.game.run_command(
            None,
            &format!("setblock {} {y} {z} minecraft:{name}", x + dx),
        );
    }
    s.tick();
    let after = count(&s);
    assert_eq!([after[0] - before[0], after[1] - before[1]], [2, 1]);

    s.drain();
    let again = |s: &TestServer, cx: i32, cz: i32| {
        let bytes = record(|w| {
            w.int(crate::host_level::chunk::RESEND).int(cx).int(cz);
        });
        let mut out = WireWriter::new();
        world_access::bind(&s.game);
        let op = crate::host_level::op::CHUNK;
        let mut r = WireReader::new(&bytes);
        let done = s.game.host.level_call(op, 0, &mut r, &mut out);
        world_access::unbind();
        done.expect("chunk");
        WireReader::new(&out.finish()).int()
    };
    assert_eq!(again(&s, x >> 4, z >> 4), Some(1));
    assert_eq!(again(&s, 5_000, 5_000), Some(0));
    for _ in 0..3 {
        s.tick();
    }
    let chunk = play::LevelChunkWithLight::ID;
    let sent = s.packets(0).iter().any(|p| {
        let mut r = p.as_slice();
        magnetite_protocol::read_varint(&mut r).ok() == Some(chunk)
            && i32::from_be_bytes([r[0], r[1], r[2], r[3]]) == x >> 4
    });
    assert!(sent, "the chunk reaches the player again");
}

#[test]
fn the_query_line_and_explorer_maps_come_from_plugins() {
    let s = TestServer::new("settings-services");
    call(&s, true, |w| {
        w.int(sub::SOFTWARE).str("Shop 1.0");
    })
    .expect("line");
    assert_eq!(*s.game.host.software.lock(), "Shop 1.0");
    let map = call(&s, true, |w| {
        w.int(sub::MAP_EXPLORER)
            .int(0)
            .int(300)
            .int(-40)
            .str("minecraft:mansion");
    })
    .expect("map");
    let has = |what: &str| map.windows(what.len()).any(|w| w == what.as_bytes());
    assert!(has("minecraft:mansion"), "the marker is on the map");
    let lost = call(&s, true, |w| {
        w.int(sub::MAP_EXPLORER).int(99).int(0).int(0).str("a");
    });
    assert_eq!(lost, Err(-1), "no such world");
}

#[test]
fn plugins_store_maps_under_ids_they_choose() {
    let s = TestServer::new("settings-maps");
    let last = |at_least: i32| {
        let out = call(&s, true, |w| {
            w.int(sub::MAP_LAST).int(at_least);
        });
        WireReader::new(&out.expect("last")).int()
    };
    let put = |id: i32| {
        let out = call(&s, true, |w| {
            w.int(sub::MAP_PUT).int(id).str("minecraft:the_nether");
            w.int(64).int(-64).int(2).int(1).int(0).int(1);
        });
        WireReader::new(&out.expect("put")).int()
    };
    assert_eq!(last(-1), Some(-1), "a new world has no maps");
    assert_eq!(put(7), Some(1));
    assert_eq!(last(-1), Some(7));
    let out = call(&s, true, |w| {
        w.int(sub::MAP_GET).int(7);
    })
    .expect("map");
    let mut r = WireReader::new(&out);
    assert_eq!(r.int(), Some(1));
    assert_eq!(r.str(), Some("minecraft:the_nether"));
    let fields: Vec<_> = (0..6).map(|_| r.int()).collect();
    assert_eq!(fields, [64, -64, 2, 1, 0, 1].map(Some));
    assert_eq!(put(-1), Some(0));
    assert_eq!(put(i32::MAX), Some(0));
    assert_eq!(last(12), Some(12));
    assert_eq!(last(3), Some(12), "the number never goes down");
    let made = call(&s, true, |w| {
        w.int(sub::MAP_CREATE).str("minecraft:overworld");
    });
    assert_eq!(WireReader::new(&made.expect("create")).int(), Some(13));
}

#[test]
fn plugins_draw_only_what_changes_on_a_map() {
    let s = TestServer::new("settings-map-draw");
    let made = call(&s, true, |w| {
        w.int(sub::MAP_CREATE).str("minecraft:overworld");
    });
    let id = WireReader::new(&made.expect("create")).int().expect("id");
    let draw = |x: i32, y: i32, width: i32, height: i32, colors: &[u8]| {
        call(&s, true, |w| {
            w.int(sub::MAP_DRAW).int(id).int(x).int(y);
            w.int(width).int(height).bytes(colors);
        })
        .map(|out| WireReader::new(&out).int())
    };
    let picture = vec![9u8; 128 * 128];
    assert_eq!(draw(0, 0, 128, 128, &picture), Ok(Some(1)));
    assert_eq!(draw(0, 0, 128, 128, &picture), Ok(Some(0)), "nothing new");
    assert_eq!(draw(126, 3, 2, 1, &[4, 9]), Ok(Some(1)));
    let out = call(&s, true, |w| {
        w.int(sub::MAP_RENDER).int(id);
    })
    .expect("render");
    let mut r = WireReader::new(&out);
    assert_eq!(r.int(), Some(1));
    let colors = r.bytes().expect("colors");
    assert_eq!((colors[3 * 128 + 126], colors[3 * 128 + 127]), (4, 9));
    // A part outside the map changes nothing.
    assert!(draw(127, 0, 2, 1, &[1, 1]).is_err());
    assert!(draw(0, 128, 1, 1, &[1]).is_err());
    assert!(draw(0, 0, 2, 2, &[1]).is_err());
    assert!(draw(-1, 0, 1, 1, &[1]).is_err());
}

#[test]
fn the_world_spawn_moves_to_the_world_of_the_command() {
    let mut s = TestServer::new("settings-spawn");
    s.join(0, 1, false);
    s.tick();
    s.drain();
    let home = s.game.world.spawn;
    s.game
        .run_console_capture("execute in minecraft:the_nether run setworldspawn 5 64 7 90 0");
    s.tick();
    assert_eq!(s.game.worlds.respawn, 1);
    let packet = s.game.spawn_packet();
    assert_eq!(packet.pos.dimension.to_string(), "minecraft:the_nether");
    assert_eq!((packet.pos.pos.x, packet.yaw), (5, 90.0));
    assert_eq!(s.game.world.spawn, home, "the overworld keeps its own");
    s.game.run_console_capture("setworldspawn 1 70 2");
    s.tick();
    assert_eq!(s.game.worlds.respawn, 0);
    assert_eq!(s.game.world.spawn, [1, 70, 2]);
}
